//! Trace Image's Cross Stitch side: its settings, the crosses drawn in
//! the preview, and drawing or erasing them there by hand.
use super::*;
use crate::icons::Icon;
use crate::preview_zoom::{INSET, square, tool};
use std::collections::BTreeMap;
use zigzag::trace::cross::{CELL_MM, COLORS, CrossOptions, Crossed, SPECKS};

/// Crosses changed by hand: see [`CrossOptions::edits`].
type Edits = BTreeMap<u32, Option<[u8; 3]>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HandTool {
    Draw,
    Erase,
}

/// What's drawing crosses by hand is at.
#[derive(Default)]
pub(super) struct Hand {
    pub tool: Option<HandTool>,
    /// The thread picked in the swatches.
    pub thread: Option<[u8; 3]>,
    /// What the edits were before each stroke.
    undo: Vec<Edits>,
    /// Where the stroke being drawn was last, in crosses.
    last: Option<(i64, i64)>,
    /// What the edits were made on: how many crosses there are of which
    /// part of the picture. On any other they'd be somewhere else in it.
    on: Option<((usize, usize), Option<[u32; 4]>)>,
}

/// The crosses, as they're sewn: an X in each cell, on nothing.
pub(super) fn rasterize_cross(c: &Crossed, max: Vec2) -> Option<egui::ColorImage> {
    use resvg::tiny_skia;
    let s = ((max.x * 2.) / c.cols as f32).min((max.y * 2.) / c.rows as f32);
    let px = |n: usize| ((n as f32 * s).round() as u32).max(1);
    let mut pm = tiny_skia::Pixmap::new(px(c.cols), px(c.rows))?;
    let stroke = tiny_skia::Stroke { width: thread_width(c) * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
    for color in c.sewn() {
        let mut pb = tiny_skia::PathBuilder::new();
        for (k, _) in c.cells.iter().enumerate().filter(|(_, cell)| **cell == Some(color)) {
            for [a, b] in arms((k % c.cols) as f32, (k / c.cols) as f32) {
                pb.move_to(a.x * s, a.y * s);
                pb.line_to(b.x * s, b.y * s);
            }
        }
        if let Some(path) = pb.finish() {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color_rgba8(color[0], color[1], color[2], 255);
            pm.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
        }
    }
    Some(egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data()))
}

/// How wide the thread is, as a part of a cell: 0.4 mm, more of it each
/// time it's sewn over.
fn thread_width(c: &Crossed) -> f32 {
    let mm = 0.4 + 0.15 * (c.times as f32 - 1.);
    (mm / c.cell_mm as f32).clamp(0.06, 0.5)
}

/// The two arms of the cross in a cell, in cells.
fn arms(x: f32, y: f32) -> [[Vec2; 2]; 2] {
    let v = egui::vec2;
    [[v(x, y), v(x + 1., y + 1.)], [v(x + 1., y), v(x, y + 1.)]]
}

impl TraceUi {
    /// The crosses made last.
    fn crossed(&self) -> Option<&Crossed> {
        match &self.result {
            Some(Ok(Made::Cross(c))) if self.mode == Mode::Cross => Some(c),
            _ => None,
        }
    }

    /// The options the picture is crossed with now.
    pub(super) fn cross_options(&self) -> CrossOptions {
        CrossOptions {
            width_mm: self.opts.width_mm,
            remove_background: self.opts.remove_background,
            ..self.cross.clone()
        }
    }

    /// Crosses drawn on another grid than there is now are let go of.
    pub(super) fn keep_edits(&mut self) {
        if self.mode != Mode::Cross {
            return;
        }
        let (w, h) = self.image.size();
        let [x, y, r, b] = self.edits.crop.unwrap_or([0, 0, w, h]);
        let on = (self.cross_options().grid((r - x, b - y)), self.edits.crop);
        if self.hand.on.replace(on).is_some_and(|was| was != on) {
            self.cross.edits.clear();
            self.hand.undo.clear();
        }
    }

    pub(super) fn cross_form(&mut self, ui: &mut egui::Ui, thread_choices: &[(Option<crate::palettes::Source>, String)]) {
        let auto = self.crossed().map(|c| f64::from(c.wanted));
        let grid = self.crossed().map(|c| (c.cols, c.rows));
        theme::form(ui, "cross-form", |f| {
            let mut n = if self.cross.colors == 0 { auto.unwrap_or(8.) } else { f64::from(self.cross.colors) };
            let was = n;
            controls::slider(f, tr("Colors"), &mut n, was, f64::from(*COLORS.start())..=f64::from(*COLORS.end()), "");
            if n != was {
                self.cross.colors = n.round() as u32;
            }
            controls::threads_row(f, &mut self.threads, &mut self.opts, thread_choices);
            // Apply retains the existing frame. Resize it on the canvas.
            if self.editing.is_none() {
                controls::dimensions(f, &mut self.opts.width_mm, self.aspect);
            }
            f.row(tr("Cross size"), |ui, l| {
                // (As big as they are where it's placed, if it was resized.)
                let mut mm = self.cross.cell_mm * self.cross_scale;
                if ui.add(crate::units::drag_mm(&mut mm, CELL_MM, 0.05)).labelled_by(l).changed() {
                    self.cross.cell_mm = mm / self.cross_scale;
                }
                if let Some((cols, rows)) = grid {
                    theme::caption(ui, format!("{} × {}", cols, rows));
                }
            });
            f.row(tr("Ignore specks"), |ui, l| {
                let range = f64::from(*SPECKS.start())..=f64::from(*SPECKS.end());
                let mut n = f64::from(self.cross.specks);
                ui.add(crate::units::drag(&mut n).range(range).speed(0.1).fixed_decimals(0)).labelled_by(l)
                    .on_hover_text(tr("Fewer crosses than this in one color take the color around them"));
                self.cross.specks = n.round() as u32;
                theme::caption(ui, tr("crosses"));
            });
            f.row(tr("Sewn"), |ui, _| {
                let mut n = self.cross.times as usize;
                if crate::dock::cross_times(ui, "trace-cross-times", &mut n, false) {
                    self.cross.times = n as u32;
                }
            });
        });
    }

    /// Draw, Erase and Undo, at the top left of the preview.
    pub(super) fn hand_tools(&mut self, ui: &mut egui::Ui, preview: egui::Rect) {
        if self.crossed().is_none() || self.view != View::Result {
            return;
        }
        let at = |k: f32| square(preview.left_top() + egui::vec2(INSET + 36. * k, INSET));
        for (k, which, name, icon) in [
            (0., HandTool::Draw, tr("Draw Crosses"), Icon::Pencil),
            (1., HandTool::Erase, tr("Erase Crosses"), Icon::Eraser),
        ] {
            let on = self.hand.tool == Some(which);
            let button = tool(ui, at(k), name, on, true);
            let color = if on { theme::pal_ui(ui).on_accent() } else { Color32::WHITE };
            crate::icons::paint(ui.painter(), button.rect.shrink(6.), icon, color);
            if button.clicked() {
                self.hand.tool = (!on).then_some(which);
            }
        }
        if !self.hand.undo.is_empty() {
            let button = tool(ui, at(2.), tr("Undo"), false, true);
            crate::icons::paint(ui.painter(), button.rect.shrink(6.), Icon::Undo, Color32::WHITE);
            if button.clicked() && let Some(was) = self.hand.undo.pop() {
                self.cross.edits = was;
            }
        }
    }

    /// Draw or erase crosses over the picture, shown at `img` in `frame`:
    /// the other mouse button always erases.
    pub(super) fn draw_crosses(&mut self, ui: &mut egui::Ui, img: egui::Rect, frame: egui::Rect, cloth: [u8; 3]) {
        let Some(c) = self.crossed() else { return };
        let (cols, rows, wide) = (c.cols, c.rows, thread_width(c));
        let cell = egui::vec2(img.width() / cols as f32, img.height() / rows as f32);
        let picked = self.hand.thread.filter(|t| c.colors.contains(t)).or(c.colors.first().copied());
        if let Some(which) = self.hand.tool {
            let r = ui
                .interact(img.intersect(frame), ui.scope_id().with("cross-draw"), egui::Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::Crosshair);
            let (down, other) = ui.input(|i| (i.pointer.any_down(), i.pointer.secondary_down()));
            if r.is_pointer_button_down_on() && down {
                if let Some(p) = r.interact_pointer_pos() {
                    let to = (((p.x - img.left()) / cell.x).floor() as i64, ((p.y - img.top()) / cell.y).floor() as i64);
                    let from = match self.hand.last.replace(to) {
                        Some(from) => from,
                        None => {
                            self.hand.undo.push(self.cross.edits.clone());
                            to
                        }
                    };
                    let with = if which == HandTool::Erase || other { None } else { picked };
                    // (Every cross on the way: the pointer skips some when it's quick.)
                    let steps = (to.0 - from.0).abs().max((to.1 - from.1).abs()).max(1);
                    for k in 0..=steps {
                        let on = |a: i64, b: i64| a + ((b - a) as f64 * k as f64 / steps as f64).round() as i64;
                        let (x, y) = (on(from.0, to.0), on(from.1, to.1));
                        if (0..cols as i64).contains(&x) && (0..rows as i64).contains(&y) {
                            self.cross.edits.insert((y * cols as i64 + x) as u32, with);
                        }
                    }
                }
            } else if self.hand.last.take().is_some() && self.hand.undo.last() == Some(&self.cross.edits) {
                self.hand.undo.pop();
            }
        }
        // Until they're in the picture made in the background, what's
        // changed is painted over it.
        let Some(c) = self.crossed() else { return };
        let painter = ui.painter_at(frame);
        for (&k, &with) in &self.cross.edits {
            let k = k as usize;
            let left_out = with.is_some_and(|w| c.left_out.contains(&w));
            if c.cells.get(k).is_none_or(|&now| now == with || left_out) {
                continue;
            }
            let on = |v: Vec2| img.min + v * cell;
            let (x, y) = ((k % cols) as f32, (k / cols) as f32);
            painter.rect_filled(egui::Rect::from_min_size(on(egui::vec2(x, y)), cell), 0., Color32::from_rgb(cloth[0], cloth[1], cloth[2]));
            if let Some(t) = with {
                for [a, b] in arms(x, y) {
                    painter.line_segment([on(a), on(b)], egui::Stroke::new(wide * cell.x, Color32::from_rgb(t[0], t[1], t[2])));
                }
            }
        }
    }

    /// The threads, to pick the one to draw with or leave one out.
    pub(super) fn cross_swatches(&mut self, ui: &mut egui::Ui) {
        let Some(c) = self.crossed() else { return };
        let (colors, left_out) = (c.colors.clone(), c.left_out.clone());
        let picked = self.hand.thread.filter(|t| colors.contains(t)).or(colors.first().copied());
        let p = theme::pal_ui(ui);
        // (All of them, with room for the button: smaller where there are many.)
        let room = (ui.available_width() - 110.) / colors.len().max(1) as f32 - space::XS;
        let size = room.clamp(6., theme::LIST_SWATCH).floor();
        for (k, &t) in colors.iter().enumerate() {
            let out = left_out.contains(&t);
            let (r, sw) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
            let name = tr!("Color {n}", n = k + 1);
            sw.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, picked == Some(t), &name));
            let color = Color32::from_rgb(t[0], t[1], t[2]);
            ui.painter().rect_filled(r, 3., if out { color.gamma_multiply(0.25) } else { color });
            let (w, line) = if picked == Some(t) { (2., p.accent) } else { (1., p.separator) };
            ui.painter().rect_stroke(r, 3., egui::Stroke::new(w, line), egui::StrokeKind::Outside);
            if out {
                ui.painter().line_segment([r.left_bottom(), r.right_top()], egui::Stroke::new(1.5, p.text));
            }
            if sw.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.hand.thread = Some(t);
            }
        }
        let Some(t) = picked else { return };
        let out = left_out.contains(&t);
        ui.add_space(space::S);
        if ui.small_button(if out { tr("Sew This Color") } else { tr("Leave Out") }).clicked() {
            // (All those left out, as they're called now.)
            self.cross.left_out = left_out;
            if out {
                self.cross.left_out.retain(|&c| c != t);
            } else {
                self.cross.left_out.push(t);
            }
        }
    }
}
