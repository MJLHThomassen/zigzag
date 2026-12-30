//! Trace Image's Cross Stitch side: its settings, the crosses drawn in
//! the preview, and drawing or erasing them there by hand.
use super::*;
use crate::icons::Icon;
use crate::preview_zoom::{INSET, square, tool};
use zigzag::trace::cross::{CELL_MM, COLORS, CrossOptions, Crossed, Drawn, Edits, SPECKS, left_out, on_grid};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HandTool {
    Draw,
    Erase,
}

// Absence of an edit and an explicit erasure are different. Only keep
// the first previous value of each cell visited during a stroke.
#[derive(Default)]
struct Stroke {
    before: std::collections::BTreeMap<(usize, u32), Option<Option<[u8; 3]>>>,
    left_out: Option<[u8; 3]>,
}

impl Hand {
    fn paint(&mut self, (grid, of): Grid, edits: Edits, projected: &mut Edits) -> bool {
        if edits.is_empty() {
            return false;
        }
        if self.drawn.last().is_none_or(|d| (d.grid, d.of) != (grid, of)) {
            self.drawn.push(Drawn { grid, of, crosses: Edits::new() });
        }
        let layer = self.drawn.len() - 1;
        let cells = &mut self.drawn[layer].crosses;
        let current = self.on == Some((grid, of));
        let mut changed = false;
        for (k, color) in edits {
            let old = cells.get(&k).copied();
            if old == Some(color) {
                continue;
            }
            if let Some(stroke) = &mut self.stroke {
                stroke.before.entry((layer, k)).or_insert(old);
            }
            cells.insert(k, color);
            if current {
                projected.insert(k, color);
            }
            changed = true;
        }
        changed && !current
    }

    fn finish_stroke(&mut self) {
        let Some(mut stroke) = self.stroke.take() else { return };
        stroke.before.retain(|&(layer, k), old| self.drawn[layer].crosses.get(&k) != old.as_ref());
        if stroke.before.is_empty() && stroke.left_out.is_none() {
            return;
        }
        self.undo.push_back(stroke);
        // Keep even a full grid's last stroke undoable.
        let mut cells: usize = self.undo.iter().map(|s| s.before.len()).sum();
        while self.undo.len() > 1 && (self.undo.len() > 256 || cells > 320_000) {
            if let Some(old) = self.undo.pop_front() {
                cells -= old.before.len();
            }
        }
    }

    fn undo_stroke(&mut self, left_out: &mut Vec<[u8; 3]>) {
        let Some(stroke) = self.undo.pop_back() else { return };
        left_out.extend(stroke.left_out);
        for ((layer, k), old) in stroke.before {
            let edits = &mut self.drawn[layer].crosses;
            if let Some(color) = old {
                edits.insert(k, color);
            } else {
                edits.remove(&k);
            }
        }
        while self.drawn.last().is_some_and(|d| d.crosses.is_empty()) {
            self.drawn.pop();
        }
    }
}

/// What's drawing crosses by hand is at.
#[derive(Default)]
pub(super) struct Hand {
    pub tool: Option<HandTool>,
    /// The thread picked in the swatches.
    pub thread: Option<[u8; 3]>,
    /// What's been drawn, each time on another grid by itself.
    pub drawn: Vec<Drawn>,
    undo: std::collections::VecDeque<Stroke>,
    stroke: Option<Stroke>,
    /// Where the stroke being drawn was last, in crosses.
    last: Option<(i64, i64)>,
    /// The grid [`CrossOptions::edits`] were last worked out for: how many
    /// crosses there are, of which part of the picture.
    on: Option<Grid>,
    /// The part of the picture that's in the preview, and what drawn by hand
    /// is in it already.
    shown: ([u32; 4], Edits),
}

/// How many crosses across and down, of which part of the picture.
type Grid = ((usize, usize), [u32; 4]);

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

    /// The part of the picture that's made into crosses, in pixels.
    fn part(&self) -> [u32; 4] {
        let (w, h) = self.image.size();
        self.edits.crop.unwrap_or([0, 0, w, h])
    }

    /// Put what's been drawn on the grid there is now, wherever it was drawn.
    pub(super) fn keep_edits(&mut self) {
        if self.mode != Mode::Cross {
            return;
        }
        let of @ [x, y, r, b] = self.part();
        let size = CrossOptions { width_mm: self.opts.width_mm, cell_mm: self.cross.cell_mm, ..Default::default() };
        let on = (size.grid((r - x, b - y)), of);
        if self.hand.on.replace(on) != Some(on) {
            self.cross.edits = on_grid(&self.hand.drawn, on.0, on.1);
        }
    }

    /// Crosses are changed by hand: on the grid that's shown.
    pub(super) fn draw(&mut self, crosses: Edits) {
        let Some(grid) = self.crossed().map(|c| (c.cols, c.rows)) else { return };
        let of = self.hand.shown.0;
        if self.hand.paint((grid, of), crosses, &mut self.cross.edits) {
            self.drawn_changed();
        }
    }

    /// What's been drawn has changed.
    pub(super) fn drawn_changed(&mut self) {
        self.hand.on = None;
        self.keep_edits();
    }

    /// Whether there's a stroke to undo.
    pub(crate) fn can_undo_stroke(&self) -> bool {
        self.mode == Mode::Cross && self.hand.stroke.is_none() && !self.hand.undo.is_empty()
    }

    /// Undo what was drawn or erased last.
    pub(crate) fn undo_stroke(&mut self) {
        if self.can_undo_stroke() {
            self.hand.undo_stroke(&mut self.cross.left_out);
            self.drawn_changed();
        }
    }

    /// Put the pencil or the eraser away. False when neither's out.
    pub(super) fn put_away(&mut self) -> bool {
        self.mode == Mode::Cross && self.hand.tool.take().is_some()
    }

    /// The crosses that were being made are the ones in the preview now.
    pub(super) fn crosses_shown(&mut self) {
        let (w, h) = self.image.size();
        let made = self.traced.as_ref();
        self.hand.shown = (
            made.and_then(|w| w.edits.crop).unwrap_or([0, 0, w, h]),
            made.and_then(|w| w.cross.as_ref()).map_or(Edits::new(), |o| o.edits.clone()),
        );
    }

    /// The threads left out, as they're called now.
    fn left_out(&self) -> Vec<[u8; 3]> {
        self.crossed().map_or(Vec::new(), |c| left_out(&c.colors, &self.cross.left_out))
    }

    /// The thread to draw with: the one picked, or the first that's sewn.
    fn picked(&self) -> Option<[u8; 3]> {
        let c = self.crossed()?;
        let out = self.left_out();
        let sewn = || c.colors.iter().find(|t| !out.contains(t)).or(c.colors.first()).copied();
        self.hand.thread.filter(|t| c.colors.contains(t)).or_else(sewn)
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
                // (As big as they are where it's placed, if it was resized:
                // smaller or bigger than they can be made, too.)
                let mut mm = self.cross.cell_mm * self.cross_scale;
                let field = crate::units::drag_mm(&mut mm, CELL_MM, 0.05).clamp_existing_to_range(false);
                if ui.add(field).labelled_by(l).changed() {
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
            if button.clicked() {
                self.undo_stroke();
            }
        }
    }

    /// Draw or erase crosses over the picture, shown at `img` in `frame`:
    /// the other mouse button always erases.
    pub(super) fn draw_crosses(&mut self, ui: &mut egui::Ui, img: egui::Rect, frame: egui::Rect, cloth: [u8; 3]) {
        let Some(c) = self.crossed() else { return };
        let (cols, rows, wide) = (c.cols, c.rows, thread_width(c));
        let cell = egui::vec2(img.width() / cols as f32, img.height() / rows as f32);
        let (picked, out) = (self.picked(), self.left_out());
        if let Some(which) = self.hand.tool {
            let r = ui
                .interact(img.intersect(frame), ui.scope_id().with("cross-draw"), egui::Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::Crosshair);
            let (down, other) = ui.input(|i| (i.pointer.any_down(), i.pointer.secondary_down()));
            if r.is_pointer_button_down_on() && down {
                if let Some(p) = r.interact_pointer_pos() {
                    let to = (((p.x - img.left()) / cell.x).floor() as i64, ((p.y - img.top()) / cell.y).floor() as i64);
                    let with = if which == HandTool::Erase || other { None } else { picked };
                    let from = match self.hand.last.replace(to) {
                        Some(from) => from,
                        None => {
                            // (Drawn with, one that was left out is sewn again.)
                            let back = with.filter(|t| out.contains(t));
                            if back.is_some() {
                                self.cross.left_out = out;
                                self.cross.left_out.retain(|&t| Some(t) != back);
                            }
                            self.hand.stroke = Some(Stroke { left_out: back, ..Default::default() });
                            to
                        }
                    };
                    let mut crosses = Edits::new();
                    // (Every cross on the way: the pointer skips some when it's quick.)
                    let steps = (to.0 - from.0).abs().max((to.1 - from.1).abs()).max(1);
                    for k in 0..=steps {
                        let on = |a: i64, b: i64| a + ((b - a) as f64 * k as f64 / steps as f64).round() as i64;
                        let (x, y) = (on(from.0, to.0), on(from.1, to.1));
                        let seen = egui::Rect::from_min_size(img.min + egui::vec2(x as f32, y as f32) * cell, cell).intersects(frame);
                        if seen && (0..cols as i64).contains(&x) && (0..rows as i64).contains(&y) {
                            crosses.insert((y * cols as i64 + x) as u32, with);
                        }
                    }
                    self.draw(crosses);
                }
            } else if self.hand.last.take().is_some() {
                self.hand.finish_stroke();
            }
        }
        // Until they're in the picture made in the background, what's
        // changed is painted over it.
        let Some(c) = self.crossed() else { return };
        let (of, shown) = &self.hand.shown;
        let on_shown = (self.hand.on != Some(((cols, rows), *of))).then(|| on_grid(&self.hand.drawn, (cols, rows), *of));
        let out = self.left_out();
        let painter = ui.painter_at(frame);
        for (&k, &with) in on_shown.as_ref().unwrap_or(&self.cross.edits) {
            // (Nor what's in it, but in another thread since.)
            let left_out = with.is_some_and(|w| out.contains(&w)) || shown.get(&k) == Some(&with);
            let k = k as usize;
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
        let colors = c.colors.clone();
        let (picked, left_out) = (self.picked(), self.left_out());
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
            self.cross.left_out = left_out;
            if out {
                self.cross.left_out.retain(|&c| c != t);
            } else {
                self.cross.left_out.push(t);
                // The next one that's sewn is picked, to draw with.
                let at = colors.iter().position(|&c| c == t).unwrap_or(0);
                let next = colors[at..].iter().chain(&colors[..at]).find(|c| !self.cross.left_out.contains(c));
                self.hand.thread = Some(next.copied().unwrap_or(t));
            }
        }
    }
}

#[test]
fn undo_keeps_only_touched_cells_and_distinguishes_erasures() {
    let mut hand = Hand::default();
    let grid = ((40, 40), [0, 0, 40, 40]);
    hand.on = Some(grid);
    let mut edits = Edits::new();
    for k in 0..1000 {
        hand.stroke = Some(Stroke::default());
        assert!(!hand.paint(grid, [(k, None)].into(), &mut edits));
        hand.finish_stroke();
    }
    assert_eq!(edits.len(), 1000);
    assert_eq!(hand.undo.len(), 256);
    assert!(hand.undo.iter().all(|s| s.before.len() == 1));
    let red = [255, 0, 0];
    hand.stroke = Some(Stroke { left_out: Some(red), ..Default::default() });
    hand.paint(grid, [(999, Some(red)), (1000, Some(red))].into(), &mut edits);
    hand.paint(grid, [(999, Some([0; 3]))].into(), &mut edits);
    hand.finish_stroke();
    let mut out = vec![];
    hand.undo_stroke(&mut out);
    assert_eq!(out, [red]);
    assert_eq!(hand.drawn[0].crosses.get(&999), Some(&None));
    assert!(!hand.drawn[0].crosses.contains_key(&1000));
}
