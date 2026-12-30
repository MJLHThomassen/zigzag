//! The Library panel (Window › Library), and a shape dragged from it onto
//! the canvas.
use super::{Key, ShapeLibrary, folder_label, folder_typed, is_starter_folder, starter_folders};
use crate::app::Studio;
use crate::dock::Place;
use crate::flyout::{RowIcon, menu_row, menu_separator};
use crate::icons::{self, Icon};
use crate::{dialog, theme};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use zigzag::geom::P;
use zigzag::i18n::tr;
use zigzag::tr;

/// The least a tile's width is: as many go in a row as fit, six in a dock as
/// wide as it usually is.
const TILE_W: f32 = 42.0;
const TILE_H: f32 = 42.0;
const NAME_H: f32 = 18.0;
const GAP: f32 = theme::space::XS + 1.0;
/// A row of tiles with their names, and the space under it.
const ROW: f32 = TILE_H + NAME_H + GAP;
/// How tall the tiles are among a dock's other panels: some of the fourth
/// row shows that there's more.
const TILES_H: f32 = 3.4 * ROW;
/// The least they're made.
const TILES_MIN: f32 = ROW;

#[derive(Default)]
pub(super) struct PanelUi {
    pub query: String,
    /// The search field is showing, and whether it was just opened.
    searching: Option<bool>,
    /// The folder chosen (`None`: all of them).
    pub folder: Option<String>,
    /// The name being typed for one of yours: whose, the text, and whether
    /// its field was just opened.
    pub(super) renaming: Option<(u64, String, bool)>,
    /// The name being typed for a new folder, for this one to go in.
    new_folder: Option<(u64, String, bool)>,
    /// The tile to bring into view.
    reveal: Option<Key>,
    /// Asked about before it's deleted.
    deleting: Option<u64>,
    /// The tile clicked last, and when (s).
    clicked: Option<(Key, f64)>,
    /// The mouse button went down to close a menu, finish a name or bring
    /// the window to the front: that click adds nothing.
    leaving: bool,
    /// When the window came to the front (s).
    fronted: Option<f64>,
}

/// Clicks on a tile closer together than this (s) are one: a double-click
/// adds one shape.
const ONE_CLICK: f64 = 0.5;
/// A click this soon (s) after the window came to the front brought it there.
const FRONTED: f64 = 0.2;
/// How far a copy goes from the one it would cover, in points on screen.
const COPY_STEP: f32 = 16.0;

/// A shape being dragged.
pub(crate) struct ShapeDrag(pub Key);

enum Act {
    Place(Key),
    Rename(u64),
    Named(u64, String),
    Move(u64, String),
    NewFolder(u64),
    Delete(u64),
}

/// Draw one of the library's shapes: its area, or its outline.
pub(crate) fn paint(
    painter: &egui::Painter,
    library: &ShapeLibrary,
    key: Key,
    outline: bool,
    to: impl Fn(P) -> Pos2,
    color: Color32,
    width: f32,
) {
    let Some(item) = library.get(key) else { return };
    let d = item.drawn();
    let solid = !outline && !d.triangles.is_empty();
    if solid {
        let mut mesh = egui::Mesh::default();
        for &p in &d.triangles {
            mesh.colored_vertex(to(p), color);
        }
        mesh.indices.extend(0..d.triangles.len() as u32);
        painter.add(mesh);
    }
    // (Over a solid one, a thin line softens the triangles' edges.)
    let stroke = Stroke::new(if solid { 0.7 } else { width }, color);
    for (l, closed) in &d.lines {
        let pts: Vec<Pos2> = l.iter().map(|&p| to(p)).collect();
        painter.add(if *closed {
            zigzag::editor::overlay::loop_line(pts, stroke)
        } else {
            egui::Shape::line(pts, stroke)
        });
    }
}

/// [`paint`], as large as fits in `rect`.
pub(crate) fn paint_in(
    painter: &egui::Painter,
    library: &ShapeLibrary,
    key: Key,
    outline: bool,
    rect: Rect,
    color: Color32,
    width: f32,
) {
    let Some(item) = library.get(key) else { return };
    let b = item.drawn().bounds;
    let k = (rect.width() / b.width().max(1.0) as f32).min(rect.height() / b.height().max(1.0) as f32);
    let c = b.center();
    let to = |p: P| rect.center() + Vec2::new((p.x - c.x) as f32, (p.y - c.y) as f32) * k;
    paint(painter, library, key, outline, to, color, width);
}

/// A search field, with its glass.
pub(crate) fn search_field(ui: &mut egui::Ui, query: &mut String) -> egui::Response {
    let r = ui.add(
        egui::TextEdit::singleline(query)
            .hint_text(tr("Search"))
            .char_limit(64)
            .margin(egui::Margin { left: 26, right: 6, top: 3, bottom: 3 })
            .desired_width(f32::INFINITY),
    );
    r.widget_info(|| egui::WidgetInfo::text_edit(true, "", query.as_str(), tr("Search")));
    let glass = Rect::from_center_size(Pos2::new(r.rect.left() + 14.0, r.rect.center().y), Vec2::splat(12.0));
    icons::paint(ui.painter(), glass, Icon::Search, theme::pal_ui(ui).secondary);
    r
}

impl ShapeLibrary {
    pub(crate) fn searching(&self) -> bool {
        self.ui.searching.is_some()
    }

    /// Show the search field, to be typed in, or put it away: everything's
    /// listed again.
    pub(crate) fn search(&mut self, on: bool) {
        self.ui.searching = on.then_some(true);
        self.ui.query.clear();
    }

    /// Bring a shape just added into view, its name to be typed.
    pub(super) fn show_new(&mut self, key: Key, folder: String) {
        self.ui.query.clear();
        if self.ui.folder.is_some() {
            self.ui.folder = Some(folder);
        }
        self.ui.reveal = Some(key);
        // (A line drawing isn't among the solid ones.)
        if !self.outline() && self.get(key).is_some_and(|s| !s.fills()) {
            self.set_outline(true);
        }
        if let Key::Mine(id) = key {
            self.ui.renaming = Some((id, self.name(key).to_owned(), true));
        }
    }

    /// What's listed, in the folder chosen and by what's typed, and whether
    /// there's a choice of Solid or Outline. Solid lists only what can be
    /// filled; if it's all line drawings, it's those either way.
    pub(super) fn listed(&self) -> (std::rc::Rc<[Key]>, bool) {
        let of = |solid| self.list_of(self.ui.folder.as_deref(), &self.ui.query, solid);
        let (all, solid) = (of(false), of(true));
        let choice = all.is_empty() || !solid.is_empty();
        (if choice && !self.outline() { solid } else { all }, choice)
    }

    /// The menu of folders: yours, then those that come with ZigZag.
    fn folder_menu(&mut self, ui: &mut egui::Ui) {
        let folders = self.folders(false);
        // (The last thing in it was moved or deleted.)
        if self.ui.folder.as_ref().is_some_and(|f| !folders.contains(f)) {
            self.ui.folder = None;
        }
        let shown = self.ui.folder.as_deref().map_or(tr("All"), folder_label).to_owned();
        let mut pick = self.ui.folder.clone();
        let r = egui::ComboBox::from_id_salt("library-folder")
            .selected_text((crate::patterns::folder_icon(), shown.as_str()))
            .width(ui.available_width())
            .height(390.0)
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut pick, None, tr("All"));
                let mut mine = folders.iter().filter(|f| !is_starter_folder(f)).peekable();
                let any = mine.peek().is_some();
                for f in mine {
                    ui.selectable_value(&mut pick, Some(f.clone()), folder_label(f));
                }
                if any {
                    ui.separator();
                }
                for f in starter_folders() {
                    ui.selectable_value(&mut pick, Some(f.to_owned()), tr(f));
                }
            })
            .response;
        r.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Folder"));
            info.current_text_value = Some(shown.clone());
            info
        });
        r.on_hover_text(shown);
        self.ui.folder = pick;
    }

    /// A tile's own menu. `takes`: there's a design to add it to.
    fn tile_menu(&self, ui: &mut egui::Ui, key: Key, takes: bool) -> Option<Act> {
        let mut act = None;
        ui.set_min_width(200.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        if menu_row(ui, RowIcon::Icon(Icon::Plus), tr("Add to Design"), "", false, takes).clicked() {
            act = Some(Act::Place(key));
        }
        if let (Key::Mine(id), Some(item)) = (key, self.get(key)) {
            menu_separator(ui);
            if menu_row(ui, RowIcon::Icon(Icon::Pencil), tr("Rename"), "", false, true).clicked() {
                act = Some(Act::Rename(id));
            }
            // (In line with the rows that have an icon.)
            let indent = egui::Atom::paint([42.0 - ui.spacing().icon_spacing, 1.0], |_, _| {});
            ui.menu_button((indent, tr("Move to Folder")), |ui| {
                for f in self.my_folders() {
                    if ui.selectable_label(item.folder == f, folder_label(&f)).clicked() {
                        act = Some(Act::Move(id, f));
                    }
                }
                ui.separator();
                for f in starter_folders() {
                    if ui.selectable_label(item.folder == f, tr(f)).clicked() {
                        act = Some(Act::Move(id, f.to_owned()));
                    }
                }
                ui.separator();
                if ui.button(tr("New Folder…")).clicked() {
                    act = Some(Act::NewFolder(id));
                }
            });
            if menu_row(ui, RowIcon::Icon(Icon::Close), tr("Delete"), "", false, true).clicked() {
                act = Some(Act::Delete(id));
            }
        }
        if act.is_some() {
            ui.close();
        }
        act
    }

    /// One tile: the shape, and its name under it.
    fn tile(&mut self, ui: &mut egui::Ui, key: Key, rect: Rect, takes: bool) -> Option<Act> {
        let p = theme::pal_ui(ui);
        let square = Rect::from_min_size(rect.min, Vec2::new(rect.width(), TILE_H));
        let id = ui.make_persistent_id(("library", key));
        let r = ui.interact(rect, id, Sense::click_and_drag());
        let name = self.name(key).to_owned();
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        ui.painter().rect_filled(square, 5.0, p.control);
        let editing = matches!((&self.ui.renaming, key), (Some(e), Key::Mine(id)) if e.0 == id);
        if r.hovered() || r.dragged() || r.context_menu_opened() || r.has_focus() || editing {
            let stroke = Stroke::new(if editing || r.has_focus() { 2.0 } else { 1.0 }, p.accent);
            ui.painter().rect_stroke(square, 5.0, stroke, egui::StrokeKind::Inside);
        }
        paint_in(ui.painter(), self, key, self.outline(), square.shrink(8.0), p.text, 1.4);
        let label = Rect::from_min_max(Pos2::new(rect.left(), square.bottom()), rect.max);
        let mut act = None;
        let mut cut = false;
        if editing {
            if let Some((id, text, fresh)) = &mut self.ui.renaming {
                let id = *id;
                if let Some(keep) = crate::dock::name_field(ui, label, text, fresh, tr("Shape name")) {
                    let text = std::mem::take(text);
                    self.ui.renaming = None;
                    act = keep.then_some(Act::Named(id, text));
                }
            }
        } else {
            // (Into half the gap on either side, less a hair.)
            let label = label.expand2(Vec2::new(GAP / 2.0 - 0.5, 0.0));
            let font = egui::FontId::proportional(10.0);
            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), font, p.text);
            job.wrap = egui::text::TextWrapping::truncate_at_width(label.width());
            let galley = ui.painter().layout_job(job);
            cut = galley.elided;
            ui.painter().galley(label.center() - galley.size() / 2.0, galley, p.text);
        }
        if self.ui.reveal == Some(key) {
            self.ui.reveal = None;
        }
        r.dnd_set_drag_payload(ShapeDrag(key));
        // (Or Return with the keyboard on it, or an assistive tool's click.)
        if r.clicked() {
            let mut adds = takes && !editing;
            if r.clicked_by(egui::PointerButton::Primary) {
                if self.ui.leaving {
                    adds = false;
                } else {
                    let now = ui.input(|i| i.time);
                    let last = self.ui.clicked.replace((key, now));
                    adds &= last.is_none_or(|(k, at)| k != key || now - at > ONE_CLICK);
                }
            }
            if adds {
                act = Some(Act::Place(key));
            }
        }
        r.context_menu(|ui| act = self.tile_menu(ui, key, takes).or(act.take()));
        if cut {
            r.on_hover_text(name);
        }
        act
    }
}

impl Studio {
    pub(crate) fn library_body(&mut self, ui: &mut egui::Ui) {
        let top = ui.cursor().top();
        ui.spacing_mut().item_spacing.y = theme::space::S;
        let mut act = None;
        let l = &mut self.shapes.ui;
        // (On a Mac, the click that brings the window forward comes here too.)
        let (now, front, came, pressed) = ui.input(|i| {
            let came = i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true)));
            (i.time, i.focused, came, i.pointer.primary_pressed())
        });
        if came {
            l.fronted = Some(now);
        }
        if pressed {
            l.leaving = !front
                || l.fronted.is_some_and(|at| now - at < FRONTED)
                || l.renaming.is_some()
                || egui::Popup::is_any_open(ui.ctx());
        }
        if let Some(fresh) = &mut l.searching {
            let r = search_field(ui, &mut l.query);
            if std::mem::take(fresh) {
                r.request_focus();
            }
        }
        // (The tiles give it the room: the panels under this one stay put.)
        let search_h = ui.cursor().top() - top;
        let takes = self.takes_shapes();
        let (_, choice) = self.shapes.listed();
        let mut outline = self.shapes.outline() || !choice;
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 24.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let options = [(false, zigzag::i18n::trc("one color", "Solid")), (true, tr("Outline"))];
                ui.add_enabled_ui(choice, |ui| theme::segmented(ui, "library-style", &mut outline, &options));
                // A new folder's name is typed where the folders are.
                let l = &mut self.shapes;
                if let Some((id, text, fresh)) = &mut l.ui.new_folder {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
                    if let Some(keep) = crate::dock::name_field(ui, rect, text, fresh, tr("Folder name")) {
                        let (id, name) = (*id, folder_typed(text));
                        l.ui.new_folder = None;
                        act = (keep && !name.is_empty()).then_some(Act::Move(id, name));
                    }
                } else {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| l.folder_menu(ui));
                }
            },
        );
        if choice && outline != self.shapes.outline() {
            self.shapes.set_outline(outline);
        }
        // (In the folder just chosen.)
        let (list, _) = self.shapes.listed();
        let count = list.len();
        let bar = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin;
        let width = (ui.available_width() - bar).max(TILE_W);
        let cols = (((width + GAP) / (TILE_W + GAP)) as usize).max(1);
        let tile_w = (width + GAP) / cols as f32 - GAP;
        let rows = count.div_ceil(cols);
        let above = ui.cursor().top() - top + theme::pad().sum().y;
        // As the Layers list: all of its dock when it's alone there, else as
        // tall as its edge was dragged to. (One height whatever's found.)
        let height = match self.dock_ui.current() {
            Some(side @ (Place::Left | Place::Right)) if !self.dock_iconic(side) => {
                match self.dock_ui.set_height() {
                    Some(h) => h - above,
                    None if self.panels_in(side).len() > 1 => TILES_H - search_h,
                    None => self.dock_ui.column_height(side) - crate::dock::HEADER_H - above,
                }
            }
            _ => TILES_H + ROW - search_h,
        }
        .max(TILES_MIN);
        let l = &mut self.shapes;
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("library", &l.ui.folder))
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, false]);
        if let Some(k) = l.ui.reveal.and_then(|key| list.iter().position(|&x| x == key)) {
            area = area.vertical_scroll_offset((k / cols) as f32 * ROW);
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        area.show_rows(ui, ROW, rows.max(1), |ui, range| {
            if count == 0 {
                ui.label(egui::RichText::new(tr("No matches")).color(theme::pal_ui(ui).secondary));
                return;
            }
            for row in range {
                let (line, _) = ui.allocate_exact_size(Vec2::new(width, ROW), Sense::hover());
                for col in 0..cols {
                    let Some(&key) = list.get(row * cols + col) else { break };
                    let at = line.min + Vec2::new(col as f32 * (tile_w + GAP), 0.0);
                    let rect = Rect::from_min_size(at, Vec2::new(tile_w, TILE_H + NAME_H));
                    act = l.tile(ui, key, rect, takes).or(act.take());
                }
            }
        });
        self.dock_ui.library_rows_h = rows as f32 * ROW;
        self.dock_ui.library_overhead = above;
        if let Some(act) = act {
            self.library_act(act);
        }
    }

    fn library_act(&mut self, act: Act) {
        match act {
            Act::Place(key) => {
                self.drop_shape(key, self.free_middle(key));
            }
            Act::Rename(id) => {
                let name = self.shapes.name(Key::Mine(id)).to_owned();
                self.shapes.ui.renaming = Some((id, name, true));
            }
            Act::NewFolder(id) => self.shapes.ui.new_folder = Some((id, String::new(), true)),
            Act::Delete(id) => self.shapes.ui.deleting = Some(id),
            Act::Named(id, name) => self.shapes.rename(id, &name),
            Act::Move(id, folder) => self.shapes.move_to(id, folder),
        }
    }

    /// The middle of the view, or a step or more from it where a copy of
    /// this shape is there already: it would be right on top of it.
    fn free_middle(&self, key: Key) -> P {
        let (view, rect) = (&self.ws.view, self.ws.canvas_rect);
        let middle = view.to_design(rect, rect.center());
        let Some(size) = self.shapes.get(key).map(|item| zigzag::bezier::bounds(&item.path)) else { return middle };
        let near = |a: f64, b: f64| (a - b).abs() < 5.0;
        let copies: Vec<P> = (self.ed.doc.shapes.iter())
            .map(zigzag::editor::objects::shape_bounds)
            .filter(|b| near(b.width(), size.width()) && near(b.height(), size.height()))
            .map(|b| b.center())
            .collect();
        (0..=copies.len())
            .map(|k| view.to_design(rect, rect.center() + Vec2::splat(k as f32 * COPY_STEP)))
            .find(|&at| !copies.iter().any(|c| near(c.x, at.x) && near(c.y, at.y)))
            .unwrap_or(middle)
    }

    /// Place a shape by hand, ready to be moved and sized.
    fn drop_shape(&mut self, key: Key, at: P) {
        let outline = self.shapes.outline();
        match self.place_from_library(key, at, 1.0, outline) {
            Ok(_) => self.set_tool(crate::app::Tool::Select),
            Err(e) => {
                self.ws.status = tr!("Couldn't add the shape: {error}", error = format!("{e:#}"));
            }
        }
    }

    /// A shape dragged from the panel: over the canvas it's shown as it
    /// would land, its middle at the pointer.
    pub(crate) fn library_drag(&mut self, ctx: &egui::Context) {
        let Some(drag) = egui::DragAndDrop::payload::<ShapeDrag>(ctx) else { return };
        let Some(at) = ctx.pointer_interact_pos() else { return };
        let rect = self.ws.canvas_rect;
        // (Not over a panel or a window that floats there.)
        let over = rect.contains(at)
            && ctx.layer_id_at(at).is_none_or(|l| l.order == egui::Order::Background);
        if ctx.input(|i| i.pointer.any_released()) {
            egui::DragAndDrop::clear_payload(ctx);
            if over && self.takes_shapes() {
                self.drop_shape(drag.0, self.ws.view.to_design(rect, at));
            }
            return;
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("library-drag"));
        let [r, g, b] = self.ed.new_shape_color();
        let color = Color32::from_rgba_unmultiplied(r, g, b, 150);
        let (l, outline) = (&self.shapes, self.shapes.outline());
        if over {
            let painter = ctx.layer_painter(layer).with_clip_rect(rect);
            let (view, middle) = (&self.ws.view, self.ws.view.to_design(rect, at));
            let to = |p: P| view.to_screen(rect, middle + p);
            paint(&painter, l, drag.0, outline, to, color, 1.5);
        } else {
            let tile = Rect::from_center_size(at, Vec2::splat(32.0));
            paint_in(&ctx.layer_painter(layer), l, drag.0, outline, tile, theme::pal(ctx).text, 1.4);
        }
        ctx.request_repaint();
    }

    /// Whether the canvas is the design, to put a shape in.
    fn takes_shapes(&self) -> bool {
        self.review.showing.is_none() && !self.convert_side() && !self.teach.beside()
    }

    /// Asked before one of yours is deleted: there's no undo for it.
    pub(crate) fn library_delete_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.shapes.ui.deleting else { return };
        let name = self.shapes.name(Key::Mine(id)).to_owned();
        let mut answer = None;
        let shown = dialog::show(ctx, egui::Id::unique("library-delete"), dialog::Place::Center, |ui| {
            dialog::heading(ui, &tr!("Delete “{name}” from the library?", name = name));
            dialog::buttons(ui, |ui| {
                if dialog::primary(ui, tr("Delete"), true).clicked() {
                    answer = Some(true);
                }
                if dialog::secondary(ui, tr("Cancel")).clicked() {
                    answer = Some(false);
                }
            });
        });
        if shown.should_close() && answer.is_none() {
            answer = Some(false);
        }
        if let Some(yes) = answer {
            self.shapes.ui.deleting = None;
            if yes {
                self.shapes.delete(id);
            }
        }
    }
}
