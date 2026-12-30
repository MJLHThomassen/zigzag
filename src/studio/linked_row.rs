//! The Stitch panel's Linked row: the objects a Background or a shape made
//! with Shape Around goes around, each a small button that selects it, with
//! a × to unlink it.

use std::rc::Rc;

use crate::app::Studio;
use crate::icons::{self, Icon};
use crate::theme::{self, Form, pal_ui, space};
use crate::thumbs::{Key, Stamp, Thumbs};
use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, Stroke, Vec2};
use zigzag::document::Document;
use zigzag::i18n::{tr, trc};
use zigzag::tr;
use zigzag::svg::Shape;

/// Large backgrounds are redrawn away from the UI thread. No result
/// replaces a newer edit, a different document or a Save As.
pub(crate) struct BackgroundEdit {
    tab: u32,
    /// For an edit to a surround's sliders, whether to join the preceding undo step.
    surround: Option<bool>,
    rx: std::sync::mpsc::Receiver<anyhow::Result<(Document, Document)>>,
}

/// An object the selected shape goes around: a button of the row.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    /// Its shapes' uids: a text's letters, a shape and its outline.
    pub uids: Vec<usize>,
}

/// What the items were last found for: the tab, the document's revision and
/// how many times it's been planned, and the shapes selected (uids).
type Asked = (usize, u64, u64, Vec<usize>);

/// The items, and what they were found for: the panel asks every frame, and
/// finding them reads the document.
#[derive(Default)]
pub struct Found {
    asked: Option<Asked>,
    items: Option<Rc<Vec<Item>>>,
}

/// The Linked row, and what's been clicked in it.
pub struct Row<'a> {
    pub items: &'a [Item],
    pub thumbs: &'a mut Thumbs,
    pub shapes: &'a [Shape],
    pub stamp: Stamp,
    pub hold: bool,
    pub clicked: Option<usize>,
    /// The one whose × was clicked.
    pub gone: Option<usize>,
}

const HEIGHT: f32 = 22.0;
/// An object's picture, as big as in Layers: they're the same pictures.
const PICTURE: f32 = 18.0;
/// The widest a name is in the row, and in the menu of the rest.
const NAME_W: f32 = 84.0;
const MENU_NAME_W: f32 = 200.0;
/// The width at the right end of a button that its × is clicked in, and of
/// the fade before it, where the name goes under.
const CROSS: f32 = 18.0;
const FADE: f32 = 14.0;
/// More buttons than fit in the row, however short their names.
const MOST: usize = 24;

/// How many of the buttons (as wide as `widths`) go in each line, of at
/// most `lines` of `room`, with the button (`more` wide) that has the rest
/// at the end of the last one, if there are any. That's never on a line of
/// its own, unless there isn't room for one button with it. `total`: of
/// them all.
fn fitting(widths: &[f32], total: usize, room: f32, lines: usize, more: f32) -> Vec<usize> {
    let split = |n: usize| {
        let (mut line, mut x) = (vec![0], 0.0);
        for &w in &widths[..n] {
            let after = if x > 0.0 { x + space::XS + w } else { w };
            if after > room && x > 0.0 {
                line.push(1);
                x = w;
            } else {
                *line.last_mut().unwrap() += 1;
                x = after;
            }
        }
        let fits = line.len() <= lines && (n == total || n == 0 || x + space::XS + more <= room);
        fits.then_some(line)
    };
    (0..=widths.len()).rev().find_map(split).unwrap_or_default()
}

fn name_width(ui: &egui::Ui, name: &str, most: f32) -> (std::sync::Arc<egui::Galley>, bool) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(name.to_string(), egui::FontId::proportional(12.0), Color32::PLACEHOLDER);
    job.wrap = egui::text::TextWrapping::truncate_at_width(most);
    let galley = ui.painter().layout_job(job);
    let cut = galley.elided;
    (galley, cut)
}

impl Row<'_> {
    fn width(ui: &egui::Ui, item: &Item) -> f32 {
        // (However short the name, its × is clear of the picture.)
        (2.0 + PICTURE + space::XS + name_width(ui, &item.name, NAME_W).0.size().x.ceil() + 6.0).max(2.0 + PICTURE + CROSS)
    }

    /// Whether it can be selected: not all locked or hidden.
    fn free(&self, item: &Item) -> bool {
        self.shapes.iter().any(|s| item.uids.contains(&s.uid) && !s.params.locked() && !s.params.hidden())
    }

    /// Object `k`'s button, `w` wide: its picture and its name. In a
    /// `menu`, a line with nothing round it.
    fn button(&mut self, ui: &mut egui::Ui, k: usize, w: f32, menu: bool) -> Response {
        let item = &self.items[k];
        let free = self.free(item);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, HEIGHT), if free { Sense::click() } else { Sense::hover() });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, free, &item.name));
        let p = pal_ui(ui);
        let painter = ui.painter();
        // (Lit with the pointer on its × too, which is over it.)
        let over = ui.rect_contains_pointer(rect);
        let wash = match free {
            true if resp.is_pointer_button_down_on() => p.pressed,
            true if over => p.hover,
            _ => Color32::TRANSPARENT,
        };
        if !menu {
            painter.rect(rect, 5.0, p.control, Stroke::new(1.0, p.control_border), egui::StrokeKind::Inside);
        }
        painter.rect_filled(rect, 5.0, wash);
        let shapes: Vec<&Shape> = self.shapes.iter().filter(|s| item.uids.contains(&s.uid)).collect();
        let picture = Rect::from_min_size(rect.min + Vec2::splat(2.0), Vec2::splat(PICTURE));
        let key = match item.uids[..] {
            [uid] => Key::Shape(uid),
            // (A name no group in Layers has, which would be drawn over.)
            _ => Key::Group("linked row".into(), item.uids[0]),
        };
        self.thumbs.paint(painter, picture, key, &shapes, self.stamp, self.hold);
        let left = picture.right() + space::XS;
        let (name, cut) = name_width(ui, &item.name, if menu { MENU_NAME_W } else { NAME_W }.min(rect.right() - 4.0 - left).max(0.0));
        let ink = if free { p.text } else { p.tertiary };
        ui.painter().galley_with_override_text_color(Pos2::new(left, rect.center().y - name.size().y / 2.0), name, ink);
        if resp.clicked() {
            self.clicked = Some(k);
        }
        // (A name cut short is said in full.)
        let resp = if cut { resp.on_hover_text(&item.name) } else { resp };
        if over {
            // (In the menu there's room for it after the names.)
            let ground = (!menu).then(|| p.dock.blend(p.control).blend(wash));
            self.cross(ui, k, rect, picture.right(), ground);
        }
        resp
    }

    /// The × of object `k`, at the right end of its button, `button`, while
    /// that's pointed at. The name goes under it, fading into the button's
    /// `ground`, and the picture, which ends at `from`, doesn't.
    fn cross(&mut self, ui: &egui::Ui, k: usize, button: Rect, from: f32, ground: Option<Color32>) {
        let hit = button.with_min_x(button.right() - CROSS);
        let id = ui.scope_id().with(("unlink", self.items[k].uids[0]));
        let resp = ui.interact(hit, id, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trc("an object from the shape around it", "Unlink")));
        let p = pal_ui(ui);
        if let Some(ground) = ground {
            // (Inside the button's border.)
            let end = hit.shrink2(Vec2::new(0.0, 1.0)).with_max_x(hit.right() - 1.0);
            let fade = Rect::from_min_max(Pos2::new((end.left() - FADE).max(from), end.top()), end.left_bottom());
            let mut mesh = egui::Mesh::default();
            for (x, color) in [(fade.left(), Color32::TRANSPARENT), (fade.right(), ground)] {
                mesh.colored_vertex(Pos2::new(x, fade.top()), color);
                mesh.colored_vertex(Pos2::new(x, fade.bottom()), color);
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 3, 2);
            ui.painter().add(mesh);
            ui.painter().rect_filled(end, egui::CornerRadius { ne: 4, se: 4, ..Default::default() }, ground);
        }
        let ink = if resp.hovered() { p.text } else { p.secondary };
        icons::paint(ui.painter(), Rect::from_center_size(hit.center(), Vec2::splat(9.0)), Icon::Close, ink);
        if resp.on_hover_text(trc("an object from the shape around it", "Unlink")).clicked() {
            self.gone = Some(k);
        }
    }

    /// The row: as many of the objects as fit in two lines (one, in a
    /// narrow panel), and a menu of the others.
    pub fn show(&mut self, fm: &mut Form) {
        fm.row(trc("the objects a shape goes around", "Linked"), |ui, _| {
            if self.items.is_empty() {
                let ink = pal_ui(ui).tertiary;
                ui.label(egui::RichText::new(tr("No objects")).color(ink));
                return;
            }
            ui.spacing_mut().item_spacing = Vec2::splat(space::XS);
            let room = ui.available_width() - 0.5;
            let lines = if theme::snug(ui) || !ui.layout().main_wrap() { 1 } else { 2 };
            let total = self.items.len();
            let more_w = theme::small_button_w(ui, &format!("+{total}"));
            // (None's too wide to have the menu's button beside it.)
            let most = (room - space::XS - more_w).max(HEIGHT);
            let widths: Vec<f32> = self.items.iter().take(MOST).map(|i| Self::width(ui, i).min(most)).collect();
            let split = fitting(&widths, total, room, lines, more_w);
            let n: usize = split.iter().sum();
            let mut k = 0;
            for (line, count) in split.into_iter().enumerate() {
                // (Broken here, not left to the panel to wrap: its rounding
                // could put the last button on another line.)
                if line > 0 {
                    ui.end_row();
                }
                for _ in 0..count {
                    self.button(ui, k, widths[k], false);
                    k += 1;
                }
            }
            if n < total {
                // (The menu's the same one however many buttons are before
                // it: it stays open while its objects are unlinked.)
                ui.skip_ahead_auto_ids(MOST - n);
                let said = format!("+{}", total - n);
                ui.menu_button(said, |ui| self.rest(ui, n));
            }
        });
    }

    /// The menu of the objects there's no room for, from the `from`th.
    fn rest(&mut self, ui: &mut egui::Ui, from: usize) {
        let widest = self.items[from..]
            .iter()
            .map(|i| name_width(ui, &i.name, MENU_NAME_W).0.size().x)
            .fold(80.0, f32::max);
        let w = 2.0 + PICTURE + space::XS + widest.ceil() + space::XS + CROSS;
        let most = (ui.ctx().content_rect().height() * 0.5).max(4.0 * HEIGHT);
        let step = HEIGHT + ui.spacing().item_spacing.y;
        let tall = ((self.items.len() - from) as f32 * step).min(most);
        egui::ScrollArea::vertical().max_height(most).min_scrolled_height(tall).show_rows(
            ui,
            HEIGHT,
            self.items.len() - from,
            |ui, rows| {
                for k in rows {
                    if self.button(ui, from + k, w, true).clicked() {
                        ui.close();
                    }
                }
            },
        );
    }
}

impl Studio {
    /// The objects the shapes `idx` go around, or follow, each element once:
    /// None if none of the shapes is linked to any.
    pub fn linked_items(&mut self, idx: &[usize]) -> Option<Rc<Vec<Item>>> {
        let uids = idx.iter().filter_map(|&i| self.ed.doc.shapes.get(i)).map(|s| s.uid).collect();
        let asked = Some((self.active_tab(), self.ed.doc.rev(), self.ed.replans, uids));
        if self.dock_ui.linked.asked != asked {
            let linked = self.ed.doc.linked_to(idx);
            let items = (!linked.is_empty()).then(|| {
                let mut of: Vec<usize> = linked.into_iter().flat_map(|(_, src)| src).collect();
                of.sort_unstable();
                of.dedup();
                // (By element: a shape and its outline are one object, and
                // so are the letters of a text.)
                let mut items: Vec<Item> = Vec::new();
                let mut at = std::collections::HashMap::new();
                for i in of {
                    let s = &self.ed.doc.shapes[i];
                    if !s.id.is_empty()
                        && let Some(&k) = at.get(&s.id)
                    {
                        let item: &mut Item = &mut items[k];
                        item.uids.push(s.uid);
                        continue;
                    }
                    at.insert(s.id.clone(), items.len());
                    let name = self.ed.names.get(i).map_or("", String::as_str);
                    let name = name.strip_suffix(" (outline)").unwrap_or(name).to_string();
                    items.push(Item { name, uids: vec![s.uid] });
                }
                Rc::new(items)
            });
            self.dock_ui.linked = Found { asked, items };
        }
        self.dock_ui.linked.items.clone()
    }

    /// An object of the Linked row clicked: selected, as it is from its row
    /// in Layers.
    pub(crate) fn select_linked_item(&mut self, item: &Item) {
        let idx: Vec<usize> = (0..self.ed.doc.shapes.len())
            .filter(|&i| item.uids.contains(&self.ed.doc.shapes[i].uid) && self.ed.free(i))
            .collect();
        if !idx.is_empty() {
            self.set_selection(&idx);
        }
    }

    /// Small designs change immediately. Keep the canvas responsive for
    /// larger ones, with one undo step once the new path is ready.
    pub(crate) fn change_background_links(&mut self, of: Vec<usize>, on: bool) {
        if self.dock_ui.background_edit.is_some() {
            return;
        }
        let doc = &self.ed.doc;
        if doc.shapes.len() < 128 && doc.background().is_none_or(|i| {
            doc.shapes[i].geometry.points().nth(4096).is_none()
        }) {
            self.apply_background_links(|d| d.link_to_background(&of, on));
            return;
        }
        self.start_linked_edit(None, move |d| d.link_to_background(&of, on));
    }

    pub(crate) fn start_linked_edit(
        &mut self, surround: Option<bool>,
        edit: impl FnOnce(&mut Document) -> anyhow::Result<()> + Send + 'static,
    ) {
        if self.dock_ui.background_edit.is_some() { return; }
        let before = self.ed.doc.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let work = move || {
            let mut next = before.clone();
            let result = edit(&mut next).map(|()| (before, next));
            let _ = tx.send(result);
        };
        match std::thread::Builder::new().name("background-links".into()).spawn(work) {
            Ok(_) => self.dock_ui.background_edit = Some(BackgroundEdit { tab: self.session.rec, surround, rx }),
            Err(e) => self.ws.status = tr!("Couldn't change it: {error}", error = e),
        }
    }

    pub(crate) fn finish_background_links(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some(job) = self.dock_ui.background_edit.take() else { return };
        if job.tab != self.session.rec || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.ws.landed_around(&mut self.ed);
            self.ws.status = tr("Cancelled.").into();
            return;
        }
        let result = match job.rx.try_recv() {
            Err(TryRecvError::Empty) => {
                self.dock_ui.background_edit = Some(job);
                // Keep the document available for drawing without letting a
                // second edit race this one. Escape cancels the pending edit.
                egui::Modal::new(egui::Id::unique("background-links"))
                    .backdrop_color(Color32::TRANSPARENT)
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| { ui.spinner(); });
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!(tr("Cancelled."))),
            Ok(result) => result,
        };
        self.ws.landed_around(&mut self.ed);
        let (before, next) = match result {
            Ok(pair) => pair,
            Err(e) => {
                self.ws.status = tr!("Couldn't change it: {error}", error = e);
                return;
            }
        };
        let now = &self.ed.doc;
        if now.rev() != before.rev() || now.path != before.path || now.name != before.name
            || !zigzag::editor::history::docs_snap_eq(now, &before)
        {
            self.ws.status = tr("Cancelled.").into();
            return;
        }
        let replace = |doc: &mut Document| {
            *doc = next;
            Ok(())
        };
        if let Some(joins) = job.surround {
            self.apply_around(joins, replace);
        } else {
            self.apply_background_links(replace);
        }
    }

    /// Call off a shape around's change that's being written.
    pub(crate) fn cancel_around_edit(&mut self) {
        if self.dock_ui.background_edit.as_ref().is_some_and(|job| job.surround.is_some()) {
            self.dock_ui.background_edit = None;
            self.ws.landed_around(&mut self.ed);
        }
    }

    fn apply_background_links(&mut self, edit: impl FnOnce(&mut Document) -> anyhow::Result<()>) {
        let selected: Vec<_> = self.sel_indices().iter().map(|&i| self.ed.doc.shapes[i].uid).collect();
        if let Err(e) = self.structural(edit) {
            self.ws.status = tr!("Couldn't change it: {error}", error = e);
        }
        self.restore_selection(&selected);
    }

    /// An object's × clicked: the shapes `idx` no longer go around it. It
    /// stays in the design as it is, one undo step.
    pub(crate) fn unlink_item(&mut self, idx: &[usize], item: &Item) {
        let of: Vec<usize> =
            (0..self.ed.doc.shapes.len()).filter(|&i| item.uids.contains(&self.ed.doc.shapes[i].uid)).collect();
        if let [i] = idx && self.ed.doc.shapes[*i].background {
            self.change_background_links(of, false);
            return;
        }
        let selected: Vec<_> = self.sel_indices().iter().map(|&i| self.ed.doc.shapes[i].uid).collect();
        let mut followed = true;
        match self.structural(|d| {
            followed = d.unlink_from(idx, &of)?;
            Ok(())
        }) {
            Ok(()) if !followed => self.ws.status = tr("Unlinked: it no longer follows its objects.").to_string(),
            Ok(()) => {}
            Err(e) => self.ws.status = tr!("Couldn't change it: {error}", error = format!("{e:#}")),
        }
        self.restore_selection(&selected);
    }
}

#[cfg(test)]
mod tests {
    use super::{Document, Studio, egui, fitting};
    use egui_kittest::Harness;

    fn large_design() -> Harness<'static, Studio> {
        let mut studio = Studio::with_file(None, None);
        let art: String = (0..128).map(|k| format!(
            r#"<rect x="{}" y="{}" width="2" height="2"/>"#, 8 + (k % 16) * 5, 8 + (k / 16) * 5
        )).collect();
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">{art}</svg>"#);
        let mut d = Document::from_svg(&svg, "test", None).unwrap();
        d.settings.set_hoop(zigzag::hoop::Hoop::rect(100., 100.), None);
        d.add_background(50., 10.).unwrap();
        studio.set_document(d);
        studio.set_selection(&[2]);
        Harness::builder().build_ui_state(|ui, s: &mut Studio| s.finish_background_links(ui.ctx()), studio)
    }

    fn finish(h: &mut Harness<'static, Studio>) {
        for _ in 0..500 {
            h.run_steps(1);
            if !h.state().previewing() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("Background edit did not finish");
    }

    #[test]
    fn a_large_surround_previews_the_latest_distance_and_commits_once() {
        let mut s = Studio::with_file(None, None);
        let path: String = (0..64).map(|k| format!("M{} {}h1v1h-1z", 4 * (k % 8), 4 * (k / 8))).collect();
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="40mm" viewBox="0 0 40 40"><path d="{path}"/></svg>"#);
        let mut d = Document::from_svg(&svg, "test", None).unwrap();
        let i = d.add_shape_around(&[0], 5., None, None).unwrap();
        s.set_document(d);
        s.set_selection(&[i]);
        s.ws.around_distances(&s.ed, &[i]);
        assert!(s.ws.large_around());
        let mut expected = s.ed.doc.clone();
        s.ws.show_around_joined(&mut s.ed, true);
        s.ws.show_around(&mut s.ed, 6.);
        s.ws.show_around(&mut s.ed, 7.);
        let start = std::time::Instant::now();
        while s.ws.poll_around(&mut s.ed) {
            assert!(start.elapsed().as_secs() < 15);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let path = expected.arounds(&[i])[0].drawn(7., None, zigzag::document::Fit { joined: true, smooth: 0. });
        expected.preview_path(i, &path);
        let points = |d: &Document| d.shapes[i].geometry.points().copied().collect::<Vec<_>>();
        assert_eq!(points(&s.ed.doc), points(&expected));
        s.keep_around();
        assert!(s.previewing());
        // (What's been let go stays on the canvas and in the panel.)
        assert_eq!(points(&s.ed.doc), points(&expected));
        assert_eq!(s.ws.around_distances(&s.ed, &[i]), [7.]);
        let mut h = Harness::builder().build_ui_state(|ui, s: &mut Studio| s.finish_background_links(ui.ctx()), s);
        finish(&mut h);
        let a = &h.state().ed.doc.arounds(&[i])[0];
        assert!(a.fit.joined && (a.by - 7.).abs() < 1e-6);
        assert_eq!(h.state().sel_indices(), [i]);
        assert!(h.state_mut().apply_history(zigzag::editor::History::Undo));
        let old = &h.state().ed.doc.arounds(&[i])[0];
        assert!(!old.fit.joined && (old.by - 5.).abs() < 1e-6);
    }

    /// Dragged on before it's drawn, each one that's drawn is shown, and
    /// called off once let go, it's as it was.
    #[test]
    fn a_large_surround_shows_each_distance_thats_drawn() {
        let mut s = Studio::with_file(None, None);
        let path: String = (0..64).map(|k| format!("M{} {}h1v1h-1z", 4 * (k % 8), 4 * (k / 8))).collect();
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="40mm" viewBox="0 0 40 40"><path d="{path}"/></svg>"#);
        let mut d = Document::from_svg(&svg, "test", None).unwrap();
        let i = d.add_shape_around(&[0], 5., None, None).unwrap();
        s.set_document(d);
        s.set_selection(&[i]);
        s.ws.around_distances(&s.ed, &[i]);
        let right = |s: &Studio| s.ed.doc.shapes[i].geometry.points().map(|p| p.x).fold(f64::MIN, f64::max);
        let before = right(&s);
        s.ws.show_around(&mut s.ed, 10.);
        let start = std::time::Instant::now();
        let mut by = 10.;
        while right(&s) < before + 4. {
            // (Another value each time it's looked at, as a drag has.)
            by += 0.01;
            s.ws.show_around(&mut s.ed, by);
            s.ws.poll_around(&mut s.ed);
            assert!(start.elapsed().as_secs() < 15);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        s.keep_around();
        assert!(s.previewing() && right(&s) > before + 4.);
        s.cancel_previews();
        assert!(!s.previewing() && right(&s) == before);
        assert_eq!(s.ws.around_distances(&s.ed, &[i]), [5.]);
    }

    #[test]
    fn background_worker_preserves_selection_and_undo() {
        let mut h = large_design();
        h.state_mut().change_background_links(vec![1], false);
        assert!(h.state().previewing());
        finish(&mut h);
        assert_eq!(h.state().ed.doc.background_linked(1), Some(false));
        assert_eq!(h.state().sel_indices(), [2]);
        assert!(h.state_mut().apply_history(zigzag::editor::History::Undo));
        assert_eq!(h.state().ed.doc.background_linked(1), Some(true));
    }

    #[test]
    fn background_worker_discards_cancelled_and_stale_results() {
        let mut h = large_design();
        h.state_mut().change_background_links(vec![1], false);
        h.key_press(egui::Key::Escape);
        h.run_steps(1);
        assert!(!h.state().previewing());
        assert_eq!(h.state().ed.doc.background_linked(1), Some(true));
        h.state_mut().change_background_links(vec![1], false);
        h.state_mut().ed.doc.shapes[2].color = [50, 60, 70];
        finish(&mut h);
        assert_eq!(h.state().ed.doc.shapes[2].color, [50, 60, 70]);
        assert_eq!(h.state().ed.doc.background_linked(1), Some(true));
    }

    #[test]
    fn as_many_buttons_as_fit_with_room_for_the_rest() {
        // (4 between them: three of 40 are 128 wide.)
        assert_eq!(fitting(&[40.0; 3], 3, 128.0, 1, 30.0), [3], "all of them, exactly");
        assert_eq!(fitting(&[40.0; 3], 3, 127.0, 1, 30.0), [2], "and room for +1");
        assert_eq!(fitting(&[40.0; 3], 3, 100.0, 1, 30.0), [1], "two, and +1 wouldn't fit");
        assert_eq!(fitting(&[40.0; 9], 9, 128.0, 2, 30.0), [3, 2], "the last line has +4 at its end");
        assert_eq!(fitting(&[40.0; 6], 6, 128.0, 2, 30.0), [3, 3]);
        assert_eq!(fitting(&[40.0; 6], 60, 128.0, 2, 30.0), [3, 2], "more than were measured");
        assert_eq!(fitting(&[40.0; 3], 3, 20.0, 1, 30.0), [0], "too narrow for one: just the menu");
        assert_eq!(fitting(&[], 0, 128.0, 2, 30.0), [0]);
        // Three fill the first line and the fourth takes all of the second:
        // the menu's button goes after two, not on a line of its own.
        assert_eq!(fitting(&[40.0, 40.0, 40.0, 120.0, 40.0], 5, 128.0, 2, 30.0), [2]);
    }

    /// However long the names are: two lines at most, none too long, and the
    /// menu's button after another one.
    #[test]
    fn the_menus_button_is_never_alone_on_a_line() {
        let (room, more) = (212.0, 34.0);
        for seed in 0..5000_u32 {
            let widths: Vec<f32> = (0..9_u32)
                .map(|i| 38.0 + (seed.wrapping_mul(2_654_435_761).rotate_left(i * 3) % 77) as f32)
                .collect();
            for total in 1..=widths.len() {
                let split = fitting(&widths[..total], total, room, 2, more);
                let n: usize = split.iter().sum();
                assert!(split.len() <= 2 && split.iter().all(|&c| c > 0), "{split:?} of {widths:?}");
                let mut k = 0;
                for (line, &c) in split.iter().enumerate() {
                    let mut w = widths[k..k + c].iter().sum::<f32>() + 4.0 * (c - 1) as f32;
                    if line + 1 == split.len() && n < total {
                        w += 4.0 + more;
                    }
                    assert!(w <= room, "{w} wide: {split:?} of {widths:?}");
                    k += c;
                }
            }
        }
    }
}
