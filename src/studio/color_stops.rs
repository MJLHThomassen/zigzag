//! A fill's gradient, in the thread picker: the bar worked as VectorCraft's
//! (and Illustrator's) gradient slider is. Click the bar to add a stop, drag
//! one to move it, drag it off to remove it. The picker's chart is for the
//! stop that's selected; at 0% opacity it's bare fabric.

use crate::app::{Studio, Tool};
use crate::icons::Icon;
use crate::theme::{self, pal_ui};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2, epaint::Mesh};
use zigzag::i18n::{tr, trc};
use zigzag::params::{FadeStop, Kind, MAX_FADE_STOPS};
use zigzag::svg::Geometry;

const BAR_H: f32 = 10.0;
const HEIGHT: f32 = 25.0;
/// The picker's tabs and the icon buttons beside the bar.
const TAB: f32 = 22.0;
/// Half a stop's width: the bar's ends are this far in, so the first and
/// last stops aren't cut off.
const HALF: f32 = 5.0;
/// How far off the bar a stop is dragged to take it away.
const OFF: f32 = 18.0;

/// The two places a gradient's stops are worked in.
#[derive(Clone, Copy, PartialEq)]
enum Where {
    Picker,
    Canvas,
}

#[derive(Clone, Copy, Default)]
struct Held {
    /// The stop its row below the bar is for.
    selected: usize,
    /// It's being dragged: on the canvas, or in the picker.
    dragging: Option<Where>,
    off: bool,
}

/// The color and opacity `at` percent along the bar, between the stops
/// either side.
fn there(stops: &[FadeStop], own: [u8; 3], at: f64) -> ([u8; 3], f64) {
    let of = |s: &FadeStop| (s.color.unwrap_or(own), s.opacity);
    let k = stops.partition_point(|s| s.at <= at);
    let (Some(a), Some(b)) = (k.checked_sub(1).and_then(|k| stops.get(k)), stops.get(k)) else {
        return stops.get(k).or(stops.last()).map_or((own, 100.0), of);
    };
    let t = (at - a.at) / (b.at - a.at);
    let ((mut a, from), (mut b, to)) = (of(a), of(b));
    // (To bare fabric, the color beside it thins out: see `Blend`.)
    if from == 0.0 {
        a = b;
    } else if to == 0.0 {
        b = a;
    }
    let color = std::array::from_fn(|i| (a[i] as f64 + (b[i] as f64 - a[i] as f64) * t).round() as u8);
    (color, (from + (to - from) * t).round())
}

/// Move stop `i` to `at` percent, past others if that's where it is: its
/// place among them now.
fn move_stop(stops: &mut Vec<FadeStop>, i: usize, at: f64) -> usize {
    let mut s = stops.remove(i);
    let right = at > s.at;
    s.at = at.clamp(0.0, 100.0).round();
    let to = stops.partition_point(|t| if right { t.at <= s.at } else { t.at < s.at });
    stops.insert(to, s);
    to
}

/// Whether stop `i` is the only one in the object's own thread, which there
/// always is.
fn only_own(stops: &[FadeStop], i: usize) -> bool {
    stops.get(i).is_some_and(|s| s.color.is_none()) && stops.iter().filter(|s| s.color.is_none()).count() == 1
}

/// Whether stop `i` is the only one that's sewn in the object's own thread:
/// its thread is changed as the object's. (One left bare has none to show.)
pub(crate) fn is_own(stops: &[FadeStop], i: usize) -> bool {
    let sewn = |s: &FadeStop| s.color.is_none() && s.opacity > 0.0;
    stops.get(i).is_some_and(sewn) && stops.iter().filter(|s| sewn(s)).count() == 1
}

fn removable(stops: &[FadeStop], i: usize) -> bool {
    stops.len() > 2 && i < stops.len() && !only_own(stops, i)
}

/// The gradient a fill is first given: its own thread to bare fabric.
pub(crate) fn to_bare() -> Vec<FadeStop> {
    vec![FadeStop { color: None, at: 0.0, opacity: 100.0 }, FadeStop { color: None, at: 100.0, opacity: 0.0 }]
}

/// Have stop `i` the one the rows below the bar are for.
pub(crate) fn select(ctx: &egui::Context, id: egui::Id, i: usize) {
    ctx.data_mut(|d| d.insert_temp(id, Held { selected: i, ..Held::default() }));
}

pub(crate) fn flip(stops: &mut [FadeStop]) {
    stops.reverse();
    stops.iter_mut().for_each(|s| s.at = 100.0 - s.at);
}

/// Work the stops in one place this frame: press one to take hold of it or
/// clear of them for another there (`grab`: the one at a point), drag it
/// along (`at_of`: how far along a point is, percent), or off (`away`).
/// Whether they changed, and what's held.
#[allow(clippy::too_many_arguments)]
fn work(
    ui: &egui::Ui,
    r: &egui::Response,
    (place, id): (Where, egui::Id),
    stops: &mut Vec<FadeStop>,
    own: [u8; 3],
    thread: impl Fn([u8; 3]) -> [u8; 3],
    grab: impl Fn(&[FadeStop], Pos2) -> Option<usize>,
    at_of: impl Fn(Pos2) -> f64,
    away: impl Fn(Pos2) -> bool,
) -> (bool, Held) {
    let mut changed = false;
    let mut held: Held = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    held.selected = held.selected.min(stops.len().saturating_sub(1));
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let down = r.is_pointer_button_down_on();
    if let Some(p) = pointer
        && down
        && ui.input(|i| i.pointer.primary_pressed())
    {
        if let Some(i) = grab(stops, p) {
            held = Held { selected: i, dragging: Some(place), off: false };
        } else if stops.len() < MAX_FADE_STOPS {
            let at = at_of(p).round();
            let i = stops.partition_point(|s| s.at <= at);
            let (c, opacity) = there(stops, own, at);
            // (Between two of one thread, it's that one: the object's own
            // where that's what's beside it.)
            let beside = [i.checked_sub(1), Some(i)].into_iter().flatten().filter_map(|k| stops.get(k));
            let same = stops.iter().any(|s| s.color.unwrap_or(own) == c);
            let color = if c == own && beside.clone().any(|s| s.color.is_none()) {
                None
            } else {
                Some(if same { c } else { thread(c) })
            };
            stops.insert(i, FadeStop { color, at, opacity });
            held = Held { selected: i, dragging: Some(place), off: false };
            changed = true;
        }
    }
    let mine = held.dragging == Some(place);
    if mine && r.dragged() && let Some(p) = pointer {
        held.off = removable(stops, held.selected) && away(p);
        let at = at_of(p).round();
        if !held.off && at != stops[held.selected].at {
            held.selected = move_stop(stops, held.selected, at);
            changed = true;
        }
    }
    if mine && !down {
        if std::mem::take(&mut held.off) {
            stops.remove(held.selected);
            held.selected = held.selected.min(stops.len() - 1);
            changed = true;
        }
        held.dragging = None;
    }
    ui.data_mut(|d| d.insert_temp(id, held));
    (changed, held)
}

/// The stop nearest `along` pixels, of `places`, if it's within reach.
fn nearest(places: impl Iterator<Item = f32>, along: f32) -> Option<usize> {
    places
        .map(|x| (x - along).abs())
        .enumerate()
        .filter(|h| h.1 <= HALF + 2.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|h| h.0)
}

/// The bar, over a strip of the design's `cloth`. `thread` gives the thread nearest a color, for a new stop.
pub(crate) fn bar(
    ui: &mut egui::Ui,
    id: egui::Id,
    stops: &mut Vec<FadeStop>,
    own: [u8; 3],
    width: f32,
    cloth: [u8; 3],
    thread: impl Fn([u8; 3]) -> [u8; 3],
) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::hover());
    let r = ui.interact(rect, id, Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, ui.is_enabled(), tr("Color stops")));
    let track = Rect::from_min_max(
        Pos2::new(rect.left() + HALF, rect.top()),
        Pos2::new(rect.right() - HALF, rect.top() + BAR_H),
    );
    let x_of = |at: f64| track.left() + track.width() * (at / 100.0) as f32;
    let (changed, held) = work(
        ui,
        &r,
        (Where::Picker, id),
        stops,
        own,
        thread,
        |stops, p| nearest(stops.iter().map(|s| x_of(s.at)), p.x),
        |p| (((p.x - track.left()) / track.width()).clamp(0.0, 1.0) * 100.0) as f64,
        |p| p.y < rect.top() - OFF || p.y > rect.bottom() + OFF,
    );

    let p = pal_ui(ui);
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    // (One on its way off is left out, as it'll be.)
    let shown: Vec<FadeStop> = stops
        .iter()
        .enumerate()
        .filter(|(i, _)| !(held.off && *i == held.selected))
        .map(|(_, s)| *s)
        .collect();
    let painter = ui.painter();
    paint(painter, track, &shown, own, cloth);
    painter.rect_stroke(track, 2.0, Stroke::new(1.0, p.separator), egui::StrokeKind::Outside);
    for (i, s) in stops.iter().enumerate() {
        if held.off && i == held.selected {
            continue;
        }
        let (x, top) = (x_of(s.at), track.bottom() + 1.0);
        let edge = if i == held.selected { p.accent } else { p.secondary };
        let points = vec![
            Pos2::new(x, top),
            Pos2::new(x + HALF, top + 4.0),
            Pos2::new(x + HALF, top + 13.0),
            Pos2::new(x - HALF, top + 13.0),
            Pos2::new(x - HALF, top + 4.0),
        ];
        let line = Stroke::new(if i == held.selected { 2.0 } else { 1.0 }, edge);
        // (Bare fabric as the thread picker's None: white, with a red slash.)
        let bare = s.opacity == 0.0;
        let fill = if bare { Color32::WHITE } else { rgb(s.color.unwrap_or(own)) };
        painter.add(egui::Shape::convex_polygon(points, fill, line));
        if bare {
            painter.line_segment(
                [Pos2::new(x - HALF + 2.0, top + 11.0), Pos2::new(x + HALF - 2.0, top + 4.5)],
                Stroke::new(1.5, Color32::from_rgb(229, 37, 53)),
            );
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr(
        "Click to add a color. Drag it to move it, or off the bar to remove it.",
    ));
    changed
}

/// A gradient from left to right in `rect`, over the design's `cloth`
/// where it isn't opaque.
pub(crate) fn paint(painter: &egui::Painter, rect: Rect, stops: &[FadeStop], own: [u8; 3], cloth: [u8; 3]) {
    let mut mesh = Mesh::default();
    // (Where two stops share a place, the color changes there at once.)
    let ends = [0.0, 100.0].map(|at| (at, there(stops, own, at)));
    let each = stops.iter().map(|s| (s.at, (s.color.unwrap_or(own), s.opacity)));
    for (at, (c, opacity)) in std::iter::once(ends[0]).chain(each).chain([ends[1]]) {
        let n = mesh.vertices.len() as u32;
        let c = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (opacity * 2.55).round() as u8);
        let x = rect.left() + rect.width() * (at / 100.0) as f32;
        mesh.colored_vertex(Pos2::new(x, rect.top()), c);
        mesh.colored_vertex(Pos2::new(x, rect.bottom()), c);
        if n > 0 {
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    painter.rect_filled(rect, 0.0, Color32::from_rgb(cloth[0], cloth[1], cloth[2]));
    painter.add(mesh);
}

/// Solid or a gradient, as a picture of it: what the thread picker is set to.
fn paint_tab(ui: &mut egui::Ui, gradient: bool, on: bool) -> bool {
    let label = if gradient { tr("Gradient") } else { trc("one color", "Solid") };
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(TAB), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, label));
    let p = pal_ui(ui);
    if on || r.hovered() {
        ui.painter().rect_filled(rect, 6.0, if on { p.pressed } else { p.hover });
    }
    let ink = if on { p.accent } else { p.secondary };
    let tile = rect.shrink(5.0);
    if gradient {
        let mut mesh = Mesh::default();
        for (x, c) in [(tile.left(), ink), (tile.right(), Color32::TRANSPARENT)] {
            mesh.colored_vertex(Pos2::new(x, tile.top()), c);
            mesh.colored_vertex(Pos2::new(x, tile.bottom()), c);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        ui.painter().add(mesh);
    } else {
        ui.painter().rect_filled(tile, 2.0, ink);
    }
    ui.painter().rect_stroke(tile, 2.0, Stroke::new(1.2, ink), egui::StrokeKind::Inside);
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
    }
    r.on_hover_text(label).clicked()
}

/// The selected stop on one line: where it is, its opacity, and taking it
/// off.
fn stop_row(ui: &mut egui::Ui, id: egui::Id, stops: &mut Vec<FadeStop>) -> bool {
    let mut held: Held = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    held.selected = held.selected.min(stops.len().saturating_sub(1));
    let was = stops.clone();
    let percent = |ui: &mut egui::Ui, label: &str, tip: &str, v: &mut f64| {
        let l = ui.label(egui::RichText::new(label).size(12.0).color(pal_ui(ui).secondary));
        let (d, _) = theme::number_of(ui, v, false, "%", |d| d.range(0.0..=100.0));
        d.labelled_by(l.id).on_hover_text(tip);
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::space::XS;
        let mut place = stops[held.selected].at;
        percent(ui, tr("Position"), tr("Where this color is along the fill"), &mut place);
        ui.add_space(theme::space::S);
        let tip = tr("How much of the thread is sewn at this color: 0% is bare fabric");
        percent(ui, tr("Opacity"), tip, &mut stops[held.selected].opacity);
        if place != stops[held.selected].at {
            held.selected = move_stop(stops, held.selected, place);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let remove = ui.add_enabled_ui(removable(stops, held.selected), |ui| {
                theme::icon_button(ui, Icon::Trash, tr("Remove this color"), false, TAB).clicked()
            });
            if remove.inner {
                stops.remove(held.selected);
                held.selected = held.selected.min(stops.len() - 1);
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(id, held));
    *stops != was
}

/// The gradient the thread picker is open for: its stops, and the one the
/// chart is for.
pub(crate) struct Picked {
    pub stops: Vec<FadeStop>,
    pub at: usize,
}

impl Picked {
    pub fn stop(&self) -> &FadeStop {
        &self.stops[self.at]
    }
    pub fn bare(&self) -> bool {
        self.stop().opacity == 0.0
    }
}

impl Studio {
    /// Whether every one of `sel` is a fill, which can have a gradient.
    fn take_gradients(&self, sel: &[usize]) -> bool {
        !sel.is_empty()
            && sel.iter().all(|&i| {
                let s = &self.ed.doc.shapes[i];
                matches!(s.params.kind, None | Some(Kind::Fill))
                    && matches!(s.geometry, Geometry::Fill { .. })
                    // (A live trace's are sewn as it says.)
                    && !self.ed.doc.traced_path(i)
            })
    }

    fn stops_id(&self, i: usize) -> egui::Id {
        egui::Id::unique(("color-stops", self.ed.doc.shapes[i].uid))
    }

    /// The gradient `sel` all have, if it's the same one, and the stop
    /// selected on the picker's bar.
    pub(crate) fn picked_gradient(&self, ctx: &egui::Context, sel: &[usize]) -> Option<Picked> {
        if !self.take_gradients(sel) {
            return None;
        }
        let of = |i: usize| self.ed.doc.shapes[i].params.gradient();
        let stops = of(sel[0])?;
        if sel[1..].iter().any(|&i| of(i).as_ref() != Some(&stops)) {
            return None;
        }
        let held: Held = ctx.data(|d| d.get_temp(self.stops_id(sel[0]))).unwrap_or_default();
        Some(Picked { at: held.selected.min(stops.len() - 1), stops })
    }

    /// The gradient to show on the selection's swatch, and the thread its
    /// own stops are in.
    pub(crate) fn selection_gradient(&self, ctx: &egui::Context) -> Option<(Vec<FadeStop>, [u8; 3])> {
        let sel = self.subjects();
        let own = self.ed.doc.shapes[*sel.first()?].color;
        let one = sel.iter().all(|&i| self.ed.doc.shapes[i].color == own);
        one.then(|| self.picked_gradient(ctx, &sel)).flatten().map(|g| (g.stops, own))
    }

    /// The width of [`Studio::paint_tabs`] for `sel`, with the space after.
    pub(crate) fn paint_tabs_w(&self, sel: &[usize]) -> f32 {
        if self.take_gradients(sel) { 2.0 * TAB + theme::space::XS + theme::space::S } else { 0.0 }
    }

    /// The picker's tabs, solid or gradient. Not for anything but fills.
    pub(crate) fn paint_tabs(&mut self, ui: &mut egui::Ui, sel: &[usize]) {
        if !self.take_gradients(sel) {
            return;
        }
        let ctx = ui.ctx().clone();
        let first = sel.iter().find_map(|&i| self.ed.doc.shapes[i].params.gradient());
        let alike = self.picked_gradient(&ctx, sel).is_some();
        let mut chosen = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::space::XS;
            // (Neither, for several with gradients of their own.)
            for (gradient, on) in [(false, first.is_none()), (true, alike)] {
                if paint_tab(ui, gradient, on) && !on {
                    chosen = Some(gradient);
                }
            }
        });
        let Some(on) = chosen else { return };
        if on && first.is_none() {
            select(&ctx, self.stops_id(sel[0]), 1);
        }
        // (Several with their own: all as the first that has one.)
        let stops = first.unwrap_or_else(to_bare);
        for &i in sel {
            let s = &mut self.ed.doc.shapes[i];
            if on {
                s.params.stops = Some(stops.clone());
            } else {
                s.params.clear_gradient(!s.groups.is_empty());
            }
        }
        // (Its line's on the canvas now: moved off it, the once.)
        if on && let Some(at) = self.picker {
            self.picker = Some(self.clear_of_gradient(&ctx, at));
        }
    }

    /// The gradient `sel` have: its bar, and the selected stop's line.
    pub(crate) fn gradient_rows(&mut self, ui: &mut egui::Ui, sel: &[usize]) {
        let ctx = ui.ctx().clone();
        let Some(Picked { mut stops, .. }) = self.picked_gradient(&ctx, sel) else { return };
        let (id, own, brand) = (self.stops_id(sel[0]), self.ed.doc.shapes[sel[0]].color, self.brand);
        let cloth = self.ed.doc.settings.cloth;
        let (mut changed, mut flipped) = (false, false);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::space::XS;
            let w = ui.available_width() - TAB - theme::space::XS;
            changed = bar(ui, id, &mut stops, own, w, cloth, |c| crate::threads::nearest(brand, c).0);
            flipped = theme::icon_button(ui, Icon::FlipH, tr("Reverse Gradient"), false, TAB).clicked();
        });
        changed |= stop_row(ui, id, &mut stops);
        if flipped {
            flip(&mut stops);
            // (The same stop still.)
            let k = ctx.data(|d| d.get_temp::<Held>(id)).unwrap_or_default().selected;
            select(&ctx, id, stops.len() - 1 - k.min(stops.len() - 1));
        }
        for &i in sel.iter().filter(|_| changed || flipped) {
            let p = &mut self.ed.doc.shapes[i].params;
            if !changed && p.fill_stops().is_none() {
                // (A fade from before there were stops stays one.)
                p.fade = p.fade.map(|v| -v);
            } else {
                p.stops = Some(stops.clone());
            }
        }
    }

    /// The selected stop of `sel`'s gradient in thread `c`, or bare.
    pub(crate) fn set_stop_thread(&mut self, sel: &[usize], g: &Picked, c: Option<[u8; 3]>) {
        for &i in sel {
            let s = &mut self.ed.doc.shapes[i];
            let mut stops = g.stops.clone();
            match c {
                None => stops[g.at].opacity = 0.0,
                Some(c) => {
                    // (One that was bare is sewn now.)
                    if g.bare() {
                        stops[g.at].opacity = 100.0;
                    }
                    if is_own(&stops, g.at) {
                        s.color = c;
                    } else {
                        stops[g.at].color = Some(c);
                    }
                }
            }
            if stops != g.stops {
                s.params.stops = Some(stops);
            }
        }
    }
}

/// A gradient's line on the canvas, on the screen: from its start to its
/// end, its stops beside it (as VectorCraft's gradient annotator is).
#[derive(Clone, Copy)]
struct Line {
    a: Pos2,
    b: Pos2,
}

impl Line {
    /// How far off the line its stops are, and how big they are.
    const BESIDE: f32 = 14.0;
    const STOP: f32 = 6.5;
    /// Too short on the screen to work the stops along.
    const LEAST: f32 = 48.0;

    fn along(&self) -> Vec2 {
        (self.b - self.a).normalized()
    }
    /// Toward the stops.
    fn side(&self) -> Vec2 {
        let v = self.along();
        Vec2::new(v.y, -v.x)
    }
    fn off(&self, p: Pos2) -> f32 {
        (p - self.a).dot(self.side())
    }
    fn point(&self, at: f64) -> Pos2 {
        self.a + (self.b - self.a) * (at / 100.0) as f32
    }
    fn stop(&self, s: &FadeStop) -> Pos2 {
        self.point(s.at) + self.side() * Self::BESIDE
    }
    fn at(&self, p: Pos2) -> f64 {
        ((p - self.a).dot(self.along()) / self.a.distance(self.b)).clamp(0.0, 1.0) as f64 * 100.0
    }
    fn grab(&self, stops: &[FadeStop], p: Pos2) -> Option<usize> {
        // (The one drawn last is on top.)
        (0..stops.len()).rev().find(|&i| self.stop(&stops[i]).distance(p) <= Self::STOP + 2.0)
    }
    /// The end `p` is on: the line's, or its start (false).
    fn end(&self, p: Pos2) -> Option<bool> {
        let on = |q: Pos2| q.distance(p) <= 8.0;
        if on(self.b) { Some(true) } else { on(self.a).then_some(false) }
    }
    /// On a stop or an end, or on the line, where a press adds a stop.
    fn over(&self, stops: &[FadeStop], p: Pos2) -> bool {
        let along = (p - self.a).dot(self.along());
        self.grab(stops, p).is_some()
            || self.end(p).is_some()
            || ((0.0..=self.a.distance(self.b)).contains(&along)
                && (-6.0..=Self::BESIDE + Self::STOP).contains(&self.off(p)))
    }
}

/// A gradient being turned: by an end of its line, or drawn across the
/// fill with the Gradient tool.
pub(crate) struct Aim {
    uid: usize,
    /// As it was to begin with, and the stop then selected.
    was: zigzag::params::Params,
    selected: usize,
    by: AimBy,
}

#[derive(Clone, Copy)]
enum AimBy {
    /// Its line's end, or its start.
    End(bool),
    /// From where the pointer went down.
    Across(Pos2),
}

impl Studio {
    /// Whether one fill is selected, and it has a gradient.
    pub(crate) fn has_gradient_selected(&self) -> bool {
        matches!(self.subjects()[..], [i] if self.ed.doc.shapes[i].params.gradient().is_some())
    }

    /// The selected fill's gradient, where its line is on the canvas and
    /// there's room to work it. (One in hand stays, however short.)
    fn canvas_gradient(&self, ctx: &egui::Context) -> Option<(usize, Picked, Line)> {
        let (i, g, line) = self.gradient_on_canvas(ctx)?;
        let busy = self.gradient_aim.is_some() || self.stop_dragged(ctx, i, Where::Canvas);
        let least = if busy { 1.0 } else { Line::LEAST };
        (line.a.distance(line.b) >= least).then_some((i, g, line))
    }

    /// Whether the selected gradient's line is too short on the screen.
    pub(crate) fn gradient_line_short(&self, ctx: &egui::Context) -> bool {
        self.gradient_on_canvas(ctx).is_some() && self.canvas_gradient(ctx).is_none()
    }

    fn stop_dragged(&self, ctx: &egui::Context, i: usize, place: Where) -> bool {
        ctx.data(|d| d.get_temp::<Held>(self.stops_id(i))).unwrap_or_default().dragging == Some(place)
    }

    /// Esc while a gradient is being aimed, or one of its stops dragged:
    /// it's as it was before. Whether there was anything to call off.
    pub(crate) fn cancel_gradient_drag(&mut self, ctx: &egui::Context) -> bool {
        let sel = self.subjects();
        let stop = sel
            .first()
            .filter(|&&i| [Where::Canvas, Where::Picker].iter().any(|&w| self.stop_dragged(ctx, i, w)))
            .map(|&i| self.stops_id(i));
        if self.gradient_aim.take().is_none() && stop.is_none() {
            return false;
        }
        if let Some(id) = stop {
            let held: Held = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
            select(ctx, id, held.selected);
        }
        self.ed.call_off_in_place();
        true
    }

    /// The selected fill's gradient and its line, with the Gradient tool or
    /// the picker open for it.
    fn gradient_on_canvas(&self, ctx: &egui::Context) -> Option<(usize, Picked, Line)> {
        if self.ws.tool != Tool::Gradient && (self.picker.is_none() || self.picker_for.is_some()) {
            return None;
        }
        let [i] = self.subjects()[..] else { return None };
        if self.ed.doc.shapes[i].params.locked() {
            return None;
        }
        let g = self.picked_gradient(ctx, &[i])?;
        let (a, b) = zigzag::design::gradient_line(&self.ed.doc.shapes[i])?;
        let at = |p| self.ws.view.to_screen(self.ws.canvas_rect, p);
        let line = Line { a: at(a), b: at(b) };
        Some((i, g, line))
    }

    /// Where to have the picker for its gradient's line not to be under it:
    /// `at`, or beside the line where there's room.
    pub(crate) fn clear_of_gradient(&self, ctx: &egui::Context, at: Pos2) -> Pos2 {
        let Some((_, _, line)) = self.canvas_gradient(ctx) else { return at };
        // (About as tall as it is with a gradient.)
        let size = Vec2::new(crate::threads::PICKER_W + 2.0 * theme::space::M, 480.0);
        let (canvas, gap) = (self.ws.canvas_rect, 36.0);
        let taken = Rect::from_two_pos(line.a, line.b).expand(gap);
        // (It's kept on the screen, so may be higher than asked.)
        let y = at.y.min(ctx.content_rect().bottom() - size.y).max(canvas.top());
        if !Rect::from_min_size(Pos2::new(at.x, y), size).intersects(taken) {
            return at;
        }
        [taken.right(), taken.left() - size.x]
            .into_iter()
            .filter(|&x| x >= canvas.left() && x + size.x <= canvas.right())
            .min_by(|a, b| (a - at.x).abs().total_cmp(&(b - at.x).abs()))
            .map_or(at, |x| Pos2::new(x, at.y))
    }

    /// Whether `p` is on that line: a press there is for it, and leaves
    /// the picker open.
    pub(crate) fn over_gradient_line(&self, ctx: &egui::Context, p: Pos2) -> bool {
        self.ws.canvas_rect.contains(p) && self.canvas_gradient(ctx).is_some_and(|(_, g, l)| l.over(&g.stops, p))
    }

    /// Begin turning object `i`'s gradient.
    fn start_aim(&mut self, ctx: &egui::Context, i: usize, by: AimBy) {
        let held: Held = ctx.data(|d| d.get_temp(self.stops_id(i))).unwrap_or_default();
        let s = &self.ed.doc.shapes[i];
        self.gradient_aim = Some(Aim { uid: s.uid, was: s.params.clone(), selected: held.selected, by });
    }

    /// Turn it to where the pointer is, `p`: the way its colors go, to a
    /// degree (to 15 with Shift). The rows are across that.
    fn aim(&mut self, ctx: &egui::Context, p: Pos2) {
        let Some(aim) = &self.gradient_aim else { return };
        let Some(i) = self.ed.doc.shapes.iter().position(|s| s.uid == aim.uid) else {
            self.gradient_aim = None;
            return;
        };
        let mid = zigzag::editor::objects::shape_bounds(&self.ed.doc.shapes[i]).center();
        let mid = self.ws.view.to_screen(self.ws.canvas_rect, mid);
        let d = match aim.by {
            AimBy::End(true) => p - mid,
            AimBy::End(false) => mid - p,
            AimBy::Across(from) => p - from,
        };
        if d.length() < 8.0 {
            return;
        }
        let step = if ctx.input(|i| i.modifiers.shift) { 15.0 } else { 1.0 };
        let deg = ((-d.x as f64).atan2(d.y as f64).to_degrees() / step).round() * step;
        // (Rows have no direction, so 30° and 210° are one angle, with the
        // gradient from one side or the other.)
        let half = deg.rem_euclid(180.0);
        let angle = if half > 90.0 { half - 180.0 } else { half };
        let back = ((deg - angle) / 180.0).round().rem_euclid(2.0) == 1.0;
        let shape = &mut self.ed.doc.shapes[i].params;
        shape.stops = aim.was.stops.clone();
        shape.fade = aim.was.fade;
        shape.angle = Some(angle);
        shape.guide = None;
        let mut selected = aim.selected;
        if back {
            shape.reverse_gradient();
            selected = shape.gradient().map_or(0, |g| g.len() - 1).saturating_sub(selected);
        }
        select(ctx, self.stops_id(i), selected);
    }

    /// The Gradient tool's button. The fills selected have a gradient at
    /// once, each from its own thread to bare fabric, as a click on one with
    /// the tool gives it. (Those with one keep it. With anything else among
    /// them, or a locked one, it's only the tool that's chosen.)
    pub(crate) fn choose_gradient_tool(&mut self, ctx: &egui::Context) {
        self.set_tool(Tool::Gradient);
        let sel = self.subjects();
        let free = |i: usize| {
            let p = &self.ed.doc.shapes[i].params;
            !p.hidden() && !p.locked()
        };
        if self.take_gradients(&sel) && sel.iter().all(|&i| free(i)) {
            for i in sel {
                self.give_gradient(ctx, i);
            }
        }
    }

    /// The Gradient tool on the canvas, clear of the line: click a fill to
    /// select it and give it a gradient, or drag across it to aim one.
    pub(crate) fn gradient_tool(
        &mut self,
        ctx: &egui::Context,
        input: &crate::canvas_input::CanvasInput,
        rect: Rect,
        tol: f64,
    ) {
        use crate::canvas_input::Button;
        if input.hovered() {
            self.ws.want_cursor(zigzag::editor::cursor::Glyph::Cross(Some(Icon::Gradient)));
        }
        let under = |s: &Self, p: Pos2| {
            let shapes = &s.ed.doc.shapes;
            let q = s.ws.view.to_design(rect, p);
            let free = |i: usize| {
                s.ed.in_scope(i) && !s.ed.doc.shapes[i].params.hidden() && !s.ed.doc.shapes[i].params.locked()
            };
            // (The selected one first: it may be under another.)
            let own = s.subjects().into_iter().filter(|&i| free(i)).collect::<Vec<_>>();
            zigzag::editor::hit::hit_test_where(shapes, q, 0.0, |i| own.contains(&i))
                .or_else(|| zigzag::editor::hit::hit_test_where(shapes, q, tol, free))
        };
        if input.clicked() && let Some(p) = input.interact_pointer_pos() {
            match under(self, p) {
                Some(i) => {
                    self.set_selection(&[i]);
                    self.give_gradient(ctx, i);
                }
                None => self.set_selection(&[]),
            }
        }
        if input.drag_started_by(Button::Primary)
            && let Some(from) = input.press_origin
            && let Some(i) = under(self, from)
        {
            self.set_selection(&[i]);
            if self.give_gradient(ctx, i) {
                self.start_aim(ctx, i, AimBy::Across(from));
            }
        }
        if matches!(self.gradient_aim, Some(Aim { by: AimBy::Across(_), .. })) {
            if let Some(p) = input.interact_pointer_pos().filter(|_| input.dragged_by(Button::Primary)) {
                self.aim(ctx, p);
            } else if !input.buttons[Button::Primary.at()].down {
                self.gradient_aim = None;
            }
        }
    }

    /// Object `i` with a gradient, if it hasn't one: to bare fabric. Whether
    /// it can have one, which only a fill can.
    fn give_gradient(&mut self, ctx: &egui::Context, i: usize) -> bool {
        if !self.take_gradients(&[i]) {
            self.ws.status = if self.ed.doc.traced_path(i) {
                crate::app::live_trace_hint().into()
            } else {
                tr("Only a Fill object can have a gradient.").into()
            };
            return false;
        }
        if self.ed.doc.shapes[i].params.gradient().is_none() {
            self.ed.doc.shapes[i].params.stops = Some(to_bare());
            select(ctx, self.stops_id(i), 1);
        }
        true
    }

    /// Work the gradient's stops along its line on the canvas, and turn it
    /// by its ends. Whether the pointer is taken: the tools aren't to have
    /// it.
    pub(crate) fn gradient_line_input(&mut self, ui: &mut egui::Ui) -> bool {
        let ctx = ui.ctx().clone();
        let delete = std::mem::take(&mut self.gradient_delete);
        let found = self.canvas_gradient(&ctx);
        self.ws.gradient_line = found.is_some();
        let Some((i, Picked { mut stops, at }, line)) = found else { return false };
        let id = self.stops_id(i);
        if delete && removable(&stops, at) {
            stops.remove(at);
            select(&ctx, id, at.min(stops.len() - 1));
            self.ed.doc.shapes[i].params.stops = Some(stops);
            return false;
        }
        let dragging = self.stop_dragged(&ctx, i, Where::Canvas);
        let turning = matches!(self.gradient_aim, Some(Aim { by: AimBy::End(_), .. }));
        // (With Space held, a drag moves the view.)
        let space = ctx.input(|i| i.key_down(egui::Key::Space))
            && self.lettering.typing.is_none()
            && !crate::stitch_bar::typing(&ctx);
        if space && !dragging && !turning {
            return false;
        }
        let Some(p) = ctx.input(|i| i.pointer.interact_pos()) else { return false };
        // (Not while it's being drawn, nor under the picker or a panel.)
        let clear = self.gradient_aim.is_none()
            && self.ws.canvas_rect.contains(p)
            && ctx.layer_id_at(p).is_none_or(|l| l == ui.layer_id());
        // (Nor in the middle of a press that began off it.)
        let began = ctx.input(|i| if i.pointer.primary_down() { i.pointer.press_origin() } else { None });
        let ours = clear && line.over(&stops, p) && began.is_none_or(|b| line.over(&stops, b));
        if !dragging && !turning && !ours {
            return false;
        }
        let r = ui.interact(Rect::from_center_size(p, Vec2::splat(24.0)), id.with("canvas"), Sense::click_and_drag());
        // An end, where no stop is.
        let end = line.end(p).filter(|_| !dragging && line.grab(&stops, p).is_none());
        if turning || end.is_some() {
            let down = r.is_pointer_button_down_on();
            if let Some(end) = end
                && down
                && ctx.input(|i| i.pointer.primary_pressed())
            {
                self.start_aim(&ctx, i, AimBy::End(end));
            }
            if r.dragged() {
                self.aim(&ctx, p);
            }
            if !down {
                self.gradient_aim = None;
            }
            ctx.set_cursor_icon(if down { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
            return true;
        }
        let (own, brand) = (self.ed.doc.shapes[i].color, self.brand);
        let (changed, held) = work(
            ui,
            &r,
            (Where::Canvas, id),
            &mut stops,
            own,
            |c| crate::threads::nearest(brand, c).0,
            |stops, p| line.grab(stops, p),
            |p| line.at(p),
            |p| !(-OFF..=Line::BESIDE + OFF).contains(&line.off(p)),
        );
        if changed {
            self.ed.doc.shapes[i].params.stops = Some(stops.clone());
        }
        // A stop's thread, from the picker.
        if r.double_clicked() && self.picker.is_none() {
            self.open_picker(p + Vec2::new(24.0, -40.0), None);
            self.keep_picker_clear(&ctx);
        }
        ctx.set_cursor_icon(if held.off {
            egui::CursorIcon::NoDrop
        } else if held.dragging.is_some() {
            egui::CursorIcon::Grabbing
        } else if line.grab(&stops, p).is_some() {
            egui::CursorIcon::Grab
        } else {
            egui::CursorIcon::Copy
        });
        true
    }

    /// Draw it: a dark line with a light edge, to show on any thread, round
    /// where it starts and square where it ends.
    pub(crate) fn draw_gradient_line(&self, ctx: &egui::Context, painter: &egui::Painter) {
        let Some((i, g, line)) = self.canvas_gradient(ctx) else { return };
        let held: Held = ctx.data(|d| d.get_temp(self.stops_id(i))).unwrap_or_default();
        let own = self.ed.doc.shapes[i].color;
        let (dark, light) = (Color32::from_rgb(32, 32, 32), Color32::from_rgb(240, 240, 240));
        let accent = crate::theme::pal(ctx).accent;
        let shown = || g.stops.iter().enumerate().filter(|(k, _)| !(held.off && *k == held.selected));
        painter.line_segment([line.a, line.b], Stroke::new(4.0, light));
        for (_, s) in shown() {
            painter.line_segment([line.point(s.at), line.stop(s)], Stroke::new(3.5, light));
            painter.line_segment([line.point(s.at), line.stop(s)], Stroke::new(1.5, dark));
        }
        painter.line_segment([line.a, line.b], Stroke::new(2.0, dark));
        painter.circle(line.a, 4.5, dark, Stroke::new(1.5, light));
        painter.rect(
            Rect::from_center_size(line.b, Vec2::splat(8.0)),
            0.0,
            dark,
            Stroke::new(1.5, light),
            egui::StrokeKind::Outside,
        );
        for (k, s) in shown() {
            let at = line.stop(s);
            painter.circle_filled(at, Line::STOP + 3.0, if k == held.selected { accent } else { dark });
            painter.circle_filled(at, Line::STOP + 1.5, light);
            if s.opacity == 0.0 {
                let d = Vec2::new(1.0, -1.0) * (Line::STOP * 0.65);
                painter.line_segment([at - d, at + d], Stroke::new(2.0, Color32::from_rgb(229, 37, 53)));
            } else {
                let c = s.color.unwrap_or(own);
                painter.circle_filled(at, Line::STOP, Color32::from_rgb(c[0], c[1], c[2]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops(of: &[(Option<[u8; 3]>, f64)]) -> Vec<FadeStop> {
        of.iter().map(|&(color, at)| FadeStop { color, at, opacity: 100.0 }).collect()
    }

    #[test]
    fn a_stop_moves_past_others_and_keeps_its_color() {
        let mut s = stops(&[(None, 0.0), (Some([1; 3]), 50.0), (Some([2; 3]), 100.0)]);
        assert_eq!(move_stop(&mut s, 0, 70.4), 1);
        assert_eq!(s, stops(&[(Some([1; 3]), 50.0), (None, 70.0), (Some([2; 3]), 100.0)]));
        assert_eq!(move_stop(&mut s, 2, -5.0), 0);
        assert_eq!(s[0], FadeStop { color: Some([2; 3]), at: 0.0, opacity: 100.0 });
        assert!(!removable(&s, 2) && removable(&s, 0), "its own thread stays");
        assert!(!removable(&s[..2], 0), "and two at least");
        flip(&mut s);
        assert_eq!(s.iter().map(|s| s.at).collect::<Vec<_>>(), [30.0, 50.0, 100.0]);
    }

    #[test]
    fn a_new_stop_starts_as_the_color_there() {
        let s = stops(&[(None, 20.0), (Some([100, 200, 0]), 60.0)]);
        assert_eq!(there(&s, [0; 3], 0.0), ([0; 3], 100.0));
        assert_eq!(there(&s, [0; 3], 40.0), ([50, 100, 0], 100.0));
        assert_eq!(there(&s, [0; 3], 100.0), ([100, 200, 0], 100.0));
        assert_eq!(there(&to_bare(), [7; 3], 25.0), ([7; 3], 75.0));
    }

    use egui::accesskit::Role;
    use egui_kittest::{Harness, kittest::Queryable};

    fn with(svg: &str) -> Harness<'static, Studio> {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="90mm" height="60mm" viewBox="0 0 90 60">{svg}</svg>"##
        );
        let doc = zigzag::document::Document::from_svg(&svg, "gradient", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
        h.state_mut().set_document(doc);
        h.state_mut().set_selection(&[0]);
        h.run_steps(6);
        h
    }

    fn press(h: &mut Harness<'_, Studio>, path: &[Pos2]) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        h.hover_at(path[0]);
        h.run_steps(2);
        h.event(button(path[0], true));
        h.run_steps(2);
        for &p in &path[1..] {
            h.hover_at(p);
            h.run_steps(2);
        }
        h.event(button(*path.last().unwrap(), false));
        h.run_steps(20);
    }

    fn in_picker(h: &Harness<'_, Studio>, r: &Rect) -> bool {
        let at = h.state().picker.unwrap();
        (at.x..at.x + crate::threads::PICKER_W + 24.0).contains(&r.center().x) && r.center().y > at.y - 400.0
    }

    /// The picker's tab of that name (the Gradient tool has it too).
    fn tab_of(h: &Harness<'_, Studio>, name: &str) -> Pos2 {
        h.query_all_by_label(name).map(|n| n.rect()).find(|r| in_picker(h, r)).unwrap().center()
    }

    fn get(h: &Harness<'_, Studio>, i: usize) -> Vec<(Option<[u8; 3]>, f64, f64)> {
        let stops = h.state().ed.doc.shapes[i].params.stops.clone().unwrap_or_default();
        stops.iter().map(|s| (s.color, s.at, s.opacity)).collect()
    }

    const TWO: &str = r##"<rect id="a" x="5" y="5" width="30" height="30" fill="#1040d0"/>
        <rect id="b" x="45" y="5" width="30" height="30" fill="#1040d0"/>"##;

    #[test]
    fn a_fills_gradient_is_made_in_the_thread_picker() {
        let mut h = with(TWO);
        let blue = [0x10, 0x40, 0xd0];
        h.state_mut().open_picker(Pos2::new(100.0, 60.0), None);
        h.run_steps(4);
        assert!(h.query_by_label("Color stops").is_none(), "solid to begin with");
        let tab = tab_of(&h, "Gradient");
        press(&mut h, &[tab]);
        h.run_steps(6);
        // Nothing but the gradient's own under its palette, and from stop to
        // stop, bare or not, the picker keeps its size.
        assert!(h.query_by_label("In Other Threads").is_none());
        let foot = |h: &Harness<'_, Studio>| h.get_by_label("Custom Color").rect();
        let was = foot(&h);
        let id = h.state().stops_id(0);
        select(&h.ctx.clone(), id, 0);
        h.run_steps(6);
        assert_eq!(foot(&h), was);
        select(&h.ctx.clone(), id, 1);
        h.run_steps(6);
        // To bare fabric, that stop selected.
        assert_eq!(get(&h, 0), [(None, 0.0, 100.0), (None, 100.0, 0.0)]);
        let bar = h.get_by_role_and_label(Role::Slider, "Color stops").rect();
        let at = |t: f32| Pos2::new(bar.left() + HALF + (bar.width() - 2.0 * HALF) * t, bar.top() + 16.0);
        // A thread from the chart is the stop's, which is sewn then. The
        // object keeps its own.
        let (red, name, number) = crate::threads::chart(crate::threads::Brand::Brother)
            .iter()
            .copied()
            .find(|t| t.1 == "Red")
            .unwrap();
        let red_label = crate::threads::label(name, number);
        let chip = |h: &Harness<'_, Studio>| {
            h.query_all_by_label(&red_label).map(|n| n.rect()).find(|r| in_picker(h, r)).unwrap().center()
        };
        let c = chip(&h);
        press(&mut h, &[c]);
        assert_eq!(get(&h, 0), [(None, 0.0, 100.0), (Some(red), 100.0, 100.0)]);
        assert_eq!(h.state().ed.doc.shapes[0].color, blue);
        // Click the bar for another, drag it along, then off.
        press(&mut h, &[at(0.5)]);
        assert_eq!(get(&h, 0).len(), 3);
        press(&mut h, &[at(0.5), at(0.6), at(0.8)]);
        assert!((get(&h, 0)[1].1 - 80.0).abs() <= 1.0, "{:?}", get(&h, 0));
        let below = Vec2::new(0.0, 60.0);
        press(&mut h, &[at(0.8), at(0.8) + below * 0.5, at(0.8) + below]);
        assert_eq!(get(&h, 0).len(), 2);
        // The only stop in the object's thread can't be taken off. A thread
        // for it is the object's.
        press(&mut h, &[at(0.0), at(0.0) + below * 0.5, at(0.0) + below]);
        assert_eq!(get(&h, 0).len(), 2);
        press(&mut h, &[at(0.0)]);
        let c = chip(&h);
        press(&mut h, &[c]);
        assert_eq!((h.state().ed.doc.shapes[0].color, get(&h, 0)[0].0), (red, None));
        // None: bare fabric there, not an object that isn't sewn.
        let none = h.query_all_by_label("None").map(|n| n.rect()).find(|r| in_picker(&h, r)).unwrap().center();
        press(&mut h, &[none]);
        assert_eq!(get(&h, 0)[0], (None, 0.0, 0.0));
        assert_ne!(h.state().ed.doc.shapes[0].params.kind, Some(Kind::Skip));
        let flip = h.get_by_label("Reverse Gradient").rect().center();
        press(&mut h, &[flip]);
        assert_eq!(get(&h, 0), [(Some(red), 0.0, 100.0), (None, 100.0, 0.0)]);
        h.get_by_label("Solid").click();
        h.run_steps(6);
        assert!(h.state().ed.doc.shapes[0].params.gradient().is_none());
        assert!(h.query_by_label("Color stops").is_none() && h.state().picker.is_some());
        assert!(get(&h, 1).is_empty(), "the other one's left alone");
    }

    #[test]
    fn several_fills_share_a_gradient_and_other_stitches_have_none() {
        let mut h = with(TWO);
        h.state_mut().set_selection(&[0, 1]);
        h.state_mut().open_picker(Pos2::new(100.0, 60.0), None);
        h.run_steps(4);
        let tab = tab_of(&h, "Gradient");
        press(&mut h, &[tab]);
        h.run_steps(6);
        assert_eq!((get(&h, 0).len(), get(&h, 1)), (2, get(&h, 0)));
        // One of them satin: solid is all they can both be.
        h.state_mut().ed.doc.shapes[1].params.kind = Some(Kind::Satin);
        h.run_steps(4);
        assert!(h.query_by_label("Solid").is_none() && h.query_by_label("Color stops").is_none());
    }

    #[test]
    fn a_fade_from_before_is_shown_and_sewn_as_it_was_until_its_changed() {
        let mut h = with(TWO);
        h.state_mut().ed.doc.shapes[0].params.fade = Some(60.0);
        h.state_mut().open_picker(Pos2::new(100.0, 60.0), None);
        h.run_steps(6);
        let bar = h.get_by_role_and_label(Role::Slider, "Color stops").rect();
        let flip = h.get_by_label("Reverse Gradient").rect().center();
        press(&mut h, &[flip]);
        let p = &h.state().ed.doc.shapes[0].params;
        assert_eq!((p.fade, &p.stops), (Some(-60.0), &None));
        press(&mut h, &[Pos2::new(bar.center().x, bar.top() + 16.0)]);
        assert_eq!(get(&h, 0).iter().map(|s| s.2).collect::<Vec<_>>(), [40.0, 70.0, 100.0]);
        h.get_by_label("Solid").click();
        h.run_steps(6);
        let p = &h.state().ed.doc.shapes[0].params;
        assert!(p.gradient().is_none() && p.fade == Some(0.0));
    }

    #[test]
    fn a_gradients_stops_are_worked_on_the_canvas_while_the_picker_is_open() {
        let mut h = with(TWO);
        let red = [237, 23, 31];
        h.state_mut().ed.doc.shapes[0].params.stops = Some(vec![
            FadeStop { color: None, at: 0.0, opacity: 100.0 },
            FadeStop { color: Some(red), at: 100.0, opacity: 100.0 },
        ]);
        h.run_steps(6);
        let line = |h: &Harness<'_, Studio>| h.state().canvas_gradient(&h.ctx.clone()).map(|g| g.2);
        assert!(line(&h).is_none(), "only with the picker open");
        // (The picker clear of the shape.)
        h.state_mut().open_picker(Pos2::new(700.0, 560.0), None);
        h.run_steps(6);
        let l = line(&h).unwrap();
        // Down the middle of the shape, across its level rows.
        assert!((l.a.x - l.b.x).abs() < 0.5 && l.a.y < l.b.y, "{:?} {:?}", l.a, l.b);
        let rect = h.state().ws.canvas_rect;
        assert!({ let s = h.state(); s.ws.angle_indicator(&s.ed, rect, 0) }.is_none(), "in the direction line's place");
        let on = |t: f64| l.point(t) + l.side() * Line::BESIDE;
        let (was, view) = (zigzag::design::gradient_line(&h.state().ed.doc.shapes[0]), h.state().ws.view.center);
        // Press the line: a stop there, dragged on in the same press.
        press(&mut h, &[l.point(30.0), l.point(40.0), l.point(60.0)]);
        let stops = get(&h, 0);
        assert!(stops.len() == 3 && (stops[1].1 - 60.0).abs() <= 1.0, "{stops:?}");
        assert!(h.state().picker.is_some(), "the picker stays open, on that stop");
        assert_eq!(h.state().picked_gradient(&h.ctx.clone(), &[0]).unwrap().at, 1);
        // Take hold of one and move it past the other.
        press(&mut h, &[on(100.0), on(80.0), on(50.0)]);
        let stops = get(&h, 0);
        assert!((stops[1].1 - 50.0).abs() <= 1.0 && stops[1].0 == Some(red), "{stops:?}");
        // Off the line, it's gone.
        let away = l.side() * 70.0;
        press(&mut h, &[on(50.0), on(50.0) + away * 0.5, on(50.0) + away]);
        assert_eq!(get(&h, 0).len(), 2);
        // None of that was for the tools: the shape and view are where they were.
        assert_eq!(zigzag::design::gradient_line(&h.state().ed.doc.shapes[0]), was);
        assert!(h.state().ws.view.center == view && h.state().subjects() == [0]);
        // Its end turns it, and the rows with it, all the way round: it goes
        // where the end is dragged, from the thread it began with.
        let stops = get(&h, 0);
        let c = l.point(50.0);
        let round = |deg: f32| c + egui::emath::Rot2::from_angle(deg.to_radians()) * (l.b - c);
        let steps = [0.0, 30.0, 60.0, 90.0, 120.0, 150.0, 180.0].map(round);
        press(&mut h, &steps);
        let t = line(&h).unwrap();
        let mine = |h: &Harness<'_, Studio>, l: &Line| {
            if h.state().ed.doc.shapes[0].params.stops.as_ref().unwrap()[0].color.is_none() { l.a } else { l.b }
        };
        assert!(mine(&h, &t).distance(l.b) < 3.0, "half way round: {:?} {:?}", mine(&h, &t), l.b);
        assert_eq!(h.state().ed.doc.shapes[0].params.fill_angle().abs(), 0.0);
        press(&mut h, &steps.iter().rev().copied().collect::<Vec<_>>());
        assert!(h.state().picker.is_some() && get(&h, 0) == stops, "{:?}", get(&h, 0));
        // Opened over the line, the picker goes beside it.
        let over = l.a - Vec2::new(150.0, 40.0);
        let to = h.state().clear_of_gradient(&h.ctx.clone(), over);
        assert!(to.x > l.a.x + Line::BESIDE || to.x + crate::threads::PICKER_W < l.a.x, "{over:?} {to:?}");
        assert_eq!(h.state().clear_of_gradient(&h.ctx.clone(), Pos2::new(700.0, 560.0)), Pos2::new(700.0, 560.0));
        // A press anywhere else closes the picker, and the line goes.
        press(&mut h, &[rect.left_top() + Vec2::new(40.0, 60.0)]);
        assert!(h.state().picker.is_none() && line(&h).is_none());
    }

    #[test]
    fn the_gradient_tool_gives_a_fill_a_gradient_and_aims_it() {
        let mut h = with(TWO);
        h.state_mut().set_selection(&[]);
        h.get_by_label("Gradient").click();
        h.run_steps(6);
        assert_eq!(h.state().ws.tool, Tool::Gradient);
        let rect = h.state().ws.canvas_rect;
        let at = |h: &Harness<'_, Studio>, x: f64, y: f64| {
            // (mm on the page, whose origin is the design's middle.)
            let s = h.state();
            let b = zigzag::editor::objects::shape_bounds(&s.ed.doc.shapes[0]);
            s.ws.view.to_screen(rect, b.min + zigzag::geom::P::new(x, y) * 10.0)
        };
        // A click: it's selected, and fades to bare fabric.
        let p = at(&h, 6.0, 8.0);
        press(&mut h, &[p]);
        assert_eq!((h.state().subjects(), get(&h, 0).len()), (vec![0], 2));
        assert!(get(&h, 1).is_empty() && h.state().picker.is_none());
        // Dragged across from right to left: that's the way it goes, and the
        // rows run up and down.
        let (from, to) = (at(&h, 26.0, 7.0), at(&h, 5.0, 7.0));
        press(&mut h, &[from, from + (to - from) * 0.5, to]);
        let angle = h.state().ed.doc.shapes[0].params.fill_angle();
        assert_eq!(angle.abs(), 90.0);
        let l = h.state().canvas_gradient(&h.ctx.clone()).unwrap().2;
        let stops = get(&h, 0);
        let solid = l.point(stops.iter().find(|s| s.2 == 100.0).unwrap().1);
        let bare = l.point(stops.iter().find(|s| s.2 == 0.0).unwrap().1);
        assert!(solid.x > bare.x + 50.0, "{solid:?} {bare:?}");
        // A color added on the line, then Delete: the color goes, not the
        // object. With two left it does nothing.
        press(&mut h, &[l.point(50.0)]);
        assert_eq!(get(&h, 0).len(), 3);
        for left in [2, 2] {
            h.key_press(egui::Key::Delete);
            h.run_steps(6);
            assert_eq!((get(&h, 0).len(), h.state().ed.doc.shapes.len()), (left, 2));
        }
        // A double-click on a color: its thread, in the picker.
        let l = h.state().canvas_gradient(&h.ctx.clone()).unwrap().2;
        let stop = l.point(100.0) + l.side() * Line::BESIDE;
        h.hover_at(stop);
        h.run_steps(2);
        for _ in 0..2 {
            h.drag_at(stop);
            h.run_steps(1);
            h.drop_at(stop);
            h.run_steps(1);
        }
        h.run_steps(6);
        assert!(h.state().picker.is_some());
        // Off every object: nothing's selected. Not a fill: it says so.
        h.state_mut().close_picker();
        h.state_mut().ed.doc.shapes[1].params.kind = Some(Kind::Satin);
        let p = at(&h, 50.0, 15.0);
        press(&mut h, &[p]);
        assert!(h.state().subjects() == [1] && get(&h, 1).is_empty());
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        assert_eq!(h.state().ws.tool, Tool::Select);
    }

    /// With fills selected, the tool's button is enough: each fades from
    /// its own thread to bare fabric, in one undo step. One that has a
    /// gradient keeps it, and what can't have one is left as it is.
    #[test]
    fn choosing_the_gradient_tool_gives_the_selected_fills_one() {
        let mut h = with(TWO);
        let choose = |h: &mut Harness<'_, Studio>, sel: &[usize]| {
            h.state_mut().set_tool(Tool::Select);
            h.state_mut().set_selection(sel);
            h.run_steps(6);
            h.get_by_label("Gradient").click();
            h.run_steps(20);
            assert_eq!((h.state().ws.tool, h.state().subjects()), (Tool::Gradient, sel.to_vec()));
        };
        let fade = [(None, 0.0, 100.0), (None, 100.0, 0.0)];
        let undo = h.state().ed.undo.len();
        choose(&mut h, &[0]);
        assert_eq!((get(&h, 0), get(&h, 1)), (fade.to_vec(), vec![]));
        assert_eq!(h.state().ed.undo.len(), undo + 1);
        // Its line's there to work, the bare end selected as a click has it.
        let ctx = h.ctx.clone();
        let (_, g, _) = h.state().canvas_gradient(&ctx).expect("its line");
        assert!(g.bare());
        // Both: the one that has its own keeps it.
        let mine = vec![(None, 0.0, 100.0), (Some([237, 23, 31]), 100.0, 100.0)];
        h.state_mut().ed.doc.shapes[0].params.stops =
            Some(mine.iter().map(|&(color, at, opacity)| FadeStop { color, at, opacity }).collect());
        let doc = h.state().ed.doc.clone();
        h.state_mut().ed.stable = doc;
        choose(&mut h, &[0, 1]);
        assert_eq!((get(&h, 0), get(&h, 1)), (mine.clone(), fade.to_vec()));
        // Undone, it's solid again.
        h.state_mut().run_action(crate::commands::Action::Undo);
        h.run_steps(6);
        assert_eq!((get(&h, 0), get(&h, 1)), (mine, vec![]));
        // Not a locked one, nor with a satin among them, nor with nothing
        // selected.
        h.state_mut().ed.doc.shapes[1].params.lock = Some(true);
        choose(&mut h, &[1]);
        assert!(get(&h, 1).is_empty());
        h.state_mut().ed.doc.shapes[1].params.lock = None;
        h.state_mut().ed.doc.shapes[0].params.stops = None;
        h.state_mut().ed.doc.shapes[0].params.kind = Some(Kind::Satin);
        for sel in [&[0, 1][..], &[]] {
            choose(&mut h, sel);
            assert!(get(&h, 0).is_empty() && get(&h, 1).is_empty(), "{sel:?}");
        }
    }

    /// Two fills in blue, the first blending to yellow by way of red.
    fn sunset() -> Harness<'static, Studio> {
        with(&TWO.replace(r##"id="a""##, r##"id="fill stops=own:0+ed171f:50+ffff00:100""##))
    }

    #[test]
    fn a_gradients_threads_are_listed_converted_and_matched() {
        use crate::threads::{Brand, exact};
        let mut h = sunset();
        let (blue, red, yellow) = ([0x10, 0x40, 0xd0], [0xed, 0x17, 0x1f], [0xff, 0xff, 0]);
        // Once each, with the objects and stitches in each: all there are.
        let threads = h.state().design_threads();
        assert_eq!(threads.iter().map(|t| (t.0, t.1.clone())).collect::<Vec<_>>(),
            [(blue, vec![0, 1]), (red, vec![0]), (yellow, vec![0])]);
        assert!(threads.iter().all(|t| t.2 > 0), "{threads:?}");
        let all: usize = h.state().ed.design.per_shape.iter().sum();
        assert_eq!(threads.iter().map(|t| t.2).sum::<usize>(), all);
        // Converted, every one of them is the new maker's, in one step.
        let to = Brand::from_id("marathon-polyester").unwrap();
        h.state_mut().open_convert();
        h.state_mut().layout.convert_dialog.as_mut().unwrap().to = to;
        h.run_steps(4);
        h.get_by_label("Convert 3 Threads").click();
        h.run_steps(6);
        let sewn = h.state().ed.doc.shapes[0].threads();
        assert!(sewn.len() == 3 && sewn.iter().all(|c| exact(to, *c).is_some()), "{sewn:?}");
        assert_eq!(h.state().ed.undo.len(), 1);
        // Two swapped for one another change places.
        let (a, b) = (sewn[1], sewn[2]);
        h.state_mut().recolor_objects(&[(a, b), (b, a)], None);
        assert_eq!(h.state().ed.doc.shapes[0].threads(), [sewn[0], b, a]);
        // Only the object chosen.
        let other = h.state().ed.doc.shapes[1].uid;
        h.state_mut().recolor_objects(&[(sewn[0], red)], Some(&[other]));
        assert_eq!((h.state().ed.doc.shapes[0].color, h.state().ed.doc.shapes[1].color), (sewn[0], red));
        // Match All to Palette.
        h.state_mut().match_to_palette(&[blue, yellow]);
        assert!(h.state().ed.doc.shapes[0].threads().iter().all(|c| [blue, yellow].contains(c)));
    }

    #[test]
    fn the_threads_panel_changes_a_gradients_one_thread() {
        let mut h = sunset();
        h.state_mut().open_recolor();
        let listed = h.state().layout.recolor_dialog.as_ref().unwrap().threads.len();
        assert_eq!(listed, 3, "in Recolor Artwork too");
        h.state_mut().layout.recolor_dialog = None;
        let red = [0xed, 0x17, 0x1f];
        // As the red row's swatch opens it.
        h.state_mut().set_selection(&[0]);
        h.state_mut().open_picker(Pos2::new(100.0, 60.0), None);
        h.state_mut().picker_swap = Some(red);
        h.run_steps(6);
        let (green, name, number) = crate::threads::chart(crate::threads::Brand::Brother)
            .iter()
            .copied()
            .find(|t| t.1.contains("Green"))
            .unwrap();
        let c = tab_of(&h, &crate::threads::label(name, number));
        press(&mut h, &[c]);
        let s = &h.state().ed.doc.shapes[0];
        assert_eq!((s.color, s.threads()[1]), ([0x10, 0x40, 0xd0], green), "the others stay");
        assert_eq!(h.state().picker_swap, Some(green), "and it's that one from now on");
    }

    /// Two stops at one place: each side of it is its own color.
    #[test]
    fn stops_at_one_place_are_drawn_as_an_edge() {
        let ctx = egui::Context::default();
        let (white, red, black) = ([255; 3], [255, 0, 0], [0; 3]);
        let s = stops(&[(None, 0.0), (Some(red), 50.0), (Some(black), 50.0), (Some(white), 100.0)]);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            paint(ui.painter(), Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 10.0)), &s, white, [0; 3]);
        });
        out.textures_delta.clear();
        let mesh = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Mesh(m) => Some(m.clone()),
            _ => None,
        });
        let at_edge: Vec<_> = mesh.unwrap().vertices.iter().filter(|v| v.pos.x == 50.0).map(|v| v.color).collect();
        assert_eq!(at_edge, [Color32::RED, Color32::RED, Color32::BLACK, Color32::BLACK]);
    }

    /// The solid end of one to bare fabric is the object's own thread, and a
    /// color added between two of its own follows it.
    #[test]
    fn a_new_gradients_solid_end_is_recolored_as_the_object() {
        let mut h = with(TWO);
        let (ctx, red) = (h.ctx.clone(), [237, 23, 31]);
        h.state_mut().ed.doc.shapes[0].params.stops = Some(to_bare());
        let id = h.state().stops_id(0);
        select(&ctx, id, 0);
        let g = h.state().picked_gradient(&ctx, &[0]).unwrap();
        h.state_mut().set_stop_thread(&[0], &g, Some(red));
        let s = &h.state().ed.doc.shapes[0];
        assert_eq!((s.color, s.params.stops.clone()), (red, Some(to_bare())));
        // The bare end sewn in a thread is that stop's.
        select(&ctx, id, 1);
        let g = h.state().picked_gradient(&ctx, &[0]).unwrap();
        h.state_mut().set_stop_thread(&[0], &g, Some([1, 2, 3]));
        assert_eq!(get(&h, 0), [(None, 0.0, 100.0), (Some([1, 2, 3]), 100.0, 100.0)]);
        assert_eq!(h.state().ed.doc.shapes[0].color, red);
        h.state_mut().ed.doc.shapes[0].params.stops = Some(to_bare());
        h.state_mut().set_tool(Tool::Gradient);
        h.run_steps(6);
        let l = h.state().canvas_gradient(&ctx).unwrap().2;
        press(&mut h, &[l.point(50.0)]);
        assert_eq!(get(&h, 0).iter().map(|s| s.0).collect::<Vec<_>>(), [None; 3]);
    }

    /// Fills with one gradient in threads of their own: the stop in them is
    /// several threads, and the one picked is all of theirs.
    #[test]
    fn a_shared_gradients_own_stop_shows_several_threads() {
        let mut h = with(&TWO.replace(r##"height="30" fill="#1040d0"/>
"##, r##"height="30" fill="#ed171f"/>
"##));
        let yellow = [255, 255, 0];
        for i in 0..2 {
            h.state_mut().ed.doc.shapes[i].params.stops = Some(vec![
                FadeStop { color: None, at: 0.0, opacity: 100.0 },
                FadeStop { color: Some(yellow), at: 100.0, opacity: 100.0 },
            ]);
        }
        h.state_mut().set_selection(&[0, 1]);
        h.state_mut().open_picker(Pos2::new(100.0, 60.0), None);
        h.run_steps(6);
        assert_eq!(h.query_all_by_label("Several threads").count(), 1);
        // The first one's own thread, for them both.
        let (c, name, number) = crate::threads::chart(crate::threads::Brand::Brother)
            .iter()
            .copied()
            .find(|t| t.1 == "Red")
            .unwrap();
        h.state_mut().ed.doc.shapes[0].color = c;
        h.state_mut().ed.doc.shapes[1].color = [0x10, 0x40, 0xd0];
        h.run_steps(6);
        let chip = tab_of(&h, &crate::threads::label(name, number));
        press(&mut h, &[chip]);
        assert_eq!([0, 1].map(|i| h.state().ed.doc.shapes[i].color), [c; 2]);
        assert_eq!(h.query_all_by_label("Several threads").count(), 0);
        // On the other stop there's only one thread.
        h.state_mut().ed.doc.shapes[1].color = [0x10, 0x40, 0xd0];
        let id = h.state().stops_id(0);
        select(&h.ctx.clone(), id, 1);
        h.run_steps(6);
        assert_eq!(h.query_all_by_label("Several threads").count(), 0);
    }

    /// Esc while a color or an end of the line is dragged puts it back, and
    /// what comes after is a drag of its own.
    #[test]
    fn esc_puts_back_a_gradient_being_dragged() {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let mut h = with(TWO);
        let ctx = h.ctx.clone();
        h.state_mut().set_tool(Tool::Gradient);
        h.state_mut().ed.doc.shapes[0].params.stops = Some(to_bare());
        h.run_steps(20);
        let was = h.state().ed.doc.shapes[0].params.clone();
        let steps = h.state().ed.undo.len();
        h.state_mut().ed.stable = h.state().ed.doc.clone();
        let l = h.state().canvas_gradient(&ctx).unwrap().2;
        let stop = l.point(100.0) + l.side() * Line::BESIDE;
        let across = l.point(50.0) - l.side() * 60.0;
        for (from, to) in [(stop, l.point(60.0) + l.side() * Line::BESIDE), (l.b, l.b + l.side() * 90.0), (across, across - l.side() * 40.0)] {
            h.hover_at(from);
            h.run_steps(2);
            h.event(button(from, true));
            h.run_steps(2);
            for t in [0.5, 1.0] {
                h.hover_at(from + (to - from) * t);
                h.run_steps(2);
            }
            assert_ne!(h.state().ed.doc.shapes[0].params, was, "{from:?}");
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
            assert!(h.state().gradient_aim.is_none());
            assert_eq!(h.state().ed.doc.shapes[0].params, was, "{from:?}");
            assert_eq!(h.state().ws.tool, Tool::Gradient, "only the drag's called off");
            // Still down, it does nothing more.
            h.hover_at(to + Vec2::new(12.0, 12.0));
            h.run_steps(3);
            h.event(button(to + Vec2::new(12.0, 12.0), false));
            h.run_steps(6);
            assert_eq!(h.state().ed.doc.shapes[0].params, was, "{from:?}");
            assert_eq!(h.state().ed.undo.len(), steps);
        }
    }

    /// With Space held, a drag from the line moves the view.
    #[test]
    fn space_pans_from_the_gradients_line_too() {
        let mut h = with(TWO);
        let ctx = h.ctx.clone();
        h.state_mut().set_tool(Tool::Gradient);
        h.state_mut().ed.doc.shapes[0].params.stops = Some(to_bare());
        h.run_steps(20);
        let (was, view) = (get(&h, 0), h.state().ws.view.center);
        let l = h.state().canvas_gradient(&ctx).unwrap().2;
        h.key_down(egui::Key::Space);
        h.run_steps(2);
        press(&mut h, &[l.point(50.0), l.point(50.0) + Vec2::new(30.0, 0.0), l.point(50.0) + Vec2::new(60.0, 0.0)]);
        h.key_up(egui::Key::Space);
        h.run_steps(4);
        assert_eq!(get(&h, 0), was);
        assert!(h.state().ws.view.center != view);
    }

    /// Zoomed out too far to work the line, the tool says so. One in hand
    /// stays, however short it's turned.
    #[test]
    fn a_line_too_short_to_work_says_to_zoom_in() {
        let mut h = with(TWO);
        let ctx = h.ctx.clone();
        h.state_mut().set_tool(Tool::Gradient);
        h.state_mut().ed.doc.shapes[0].params.stops = Some(to_bare());
        h.run_steps(20);
        assert!(!h.state().gradient_line_short(&ctx));
        h.state_mut().ws.view.scale *= 0.1;
        h.run_steps(2);
        assert!(h.state().gradient_line_short(&ctx) && h.state().canvas_gradient(&ctx).is_none());
        h.state_mut().start_aim(&ctx, 0, AimBy::End(true));
        assert!(h.state().canvas_gradient(&ctx).is_some());
    }

    /// A live trace's fills are sewn as it says: there's no gradient to give
    /// one, and the tool says why.
    #[test]
    fn a_live_traces_fills_have_no_gradient_till_its_converted() {
        let mut h = with(TWO);
        let mut d = zigzag::document::Document::empty();
        let art = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20"><path fill="#ff0000" d="M0 0H20V20H0Z"/><path fill="#00aa00" d="M20 0H40V20H20Z"/></svg>"##;
        let added = d.add_svg(art, Default::default()).unwrap();
        let original = "data:image/png;base64,YQ==".into();
        d.keep_trace(&added, zigzag::document::SavedTrace { original, mask: None, settings: "v=1".into() }, None).unwrap();
        h.state_mut().set_document(d);
        h.state_mut().set_selection(&[0]);
        h.run_steps(6);
        let ctx = h.ctx.clone();
        assert!(h.state().ed.doc.traced_path(0));
        assert!(!h.state_mut().give_gradient(&ctx, 0));
        assert_eq!(h.state().ws.status, crate::app::live_trace_hint());
        assert_eq!(h.state().paint_tabs_w(&[0]), 0.0);
    }

    /// The Fill Angle tool dragged past upright, where the angle begins
    /// again: the gradient turns as far as the rows do.
    #[test]
    fn dragging_the_fill_angle_past_upright_keeps_the_gradients_side() {
        for guide in [false, true] {
            let mut h = with(TWO);
            {
                let p = &mut h.state_mut().ed.doc.shapes[0].params;
                p.stops = Some(to_bare());
                p.angle = Some(80.0);
                if guide {
                    let at = zigzag::params::LinePoint::corner;
                    p.guide = Some(vec![at(14.0, 2.0), at(16.0, 15.0), at(18.0, 28.0)]);
                }
            }
            h.run_steps(20);
            h.state_mut().set_tool(Tool::Angle);
            h.run_steps(4);
            let solid = |h: &Harness<'_, Studio>| {
                let s = &h.state().ed.doc.shapes[0];
                let (a, b) = zigzag::design::gradient_line(s).unwrap();
                if s.params.stops.as_ref().unwrap()[0].opacity == 100.0 { (a - b).norm() } else { (b - a).norm() }
            };
            let was = solid(&h);
            h.state_mut().ed.stable = h.state().ed.doc.clone();
            let rect = h.state().ws.canvas_rect;
            let b = zigzag::editor::objects::shape_bounds(&h.state().ed.doc.shapes[0]);
            let from = h.state().ws.view.to_screen(rect, b.min + zigzag::geom::P::new(30.0, 60.0));
            let to = |deg: f32| from + Vec2::angled(deg.to_radians()) * 120.0;
            press(&mut h, &[from, to(80.0), to(88.0), to(95.0), to(105.0)]);
            let angle = h.state().ed.doc.shapes[0].params.fill_angle();
            assert!((angle + 75.0).abs() <= 1.0, "{angle}");
            assert!(solid(&h).dot(was) > 0.8, "{guide}: {was:?} {:?}", solid(&h));
        }
    }
}
