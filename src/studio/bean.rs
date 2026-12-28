//! Bean stitch, in the Stitch panel's Run: how many times each stitch is
//! sewn before the next. One number for all of them, or a pattern sewn over
//! and over along the line: a bar for each of its stitches, dragged to how
//! many times it's sewn, and what it looks like sewn below them.

use crate::app::{Mixed, Setting};
use crate::icons::{self, Icon};
use crate::theme::{self, Form, Pal, pal_ui};
use crate::units;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use zigzag::{i18n::tr, tr};
use zigzag::params::{MAX_BEAN, MAX_BEAN_COUNT, Params};

/// Around what's in the box.
const PAD: f32 = 12.0;
/// The strip over the bars: a stitch's ×, and the + between two.
const STRIP: f32 = 18.0;
const BLOCK: f32 = 15.0;
const BLOCK_GAP: f32 = 2.0;
/// A bar's blocks: 1, 3, 5, 7 and 9 times, from the bottom.
const BLOCKS: u32 = MAX_BEAN_COUNT.div_ceil(2);
const BARS: f32 = BLOCKS as f32 * (BLOCK + BLOCK_GAP) - BLOCK_GAP;
const WIDEST_BAR: f32 = 40.0;
const NUMBER: f32 = 19.0;
/// The button that adds a stitch at the end.
const ADD: f32 = 24.0;
const PREVIEW: f32 = 40.0;
const CAPTION: f32 = 15.0;
const HEIGHT: f32 = PAD + STRIP + BARS + NUMBER + PAD + PREVIEW + PAD + CAPTION + PAD - 2.0;

/// The preview's cloth and thread: the same in a light and a dark window.
const LINEN: Color32 = Color32::from_rgb(235, 230, 219);
const THREAD: Color32 = Color32::from_rgb(43, 94, 168);
const STRAND: Color32 = Color32::from_rgb(169, 198, 242);
const HOLE: Color32 = Color32::from_rgb(22, 52, 95);
const POINTED: Color32 = Color32::from_rgb(217, 72, 15);

#[derive(Clone, Copy, PartialEq)]
enum Sewn {
    Off,
    Three,
    Five,
    Pattern,
}

/// What the panel remembers of it, beyond the design.
#[derive(Clone)]
struct Kept {
    /// The pattern last worked on: what Pattern brings back.
    pattern: Vec<u32>,
    /// Pattern was chosen for these objects: it stays so when what's left
    /// of the pattern is one that has a button of its own.
    chosen: Option<egui::Id>,
}

impl Default for Kept {
    fn default() -> Kept {
        Kept { pattern: vec![1, 1, 3, 1, 1, 5], chosen: None }
    }
}

/// The row, and the pattern's editor under it. `len`: the stitches'
/// length, mm; `of`: the objects it's for.
pub(crate) fn rows(fm: &mut Form, pr: &mut Params, mixed: &Mixed, len: f64, of: egui::Id) {
    let id = egui::Id::unique("bean-stitch");
    let mut kept: Kept = fm.ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut now = match pr.run_bean() {
        _ if kept.chosen == Some(of) && pr.bean.is_some() => Sewn::Pattern,
        [1] => Sewn::Off,
        [3] => Sewn::Three,
        [5] => Sewn::Five,
        _ => Sewn::Pattern,
    };
    let mut opened = false;
    fm.row(tr("Bean stitch"), |ui, _| {
        let options =
            [(Sewn::Off, tr("Off")), (Sewn::Three, "3×"), (Sewn::Five, "5×"), (Sewn::Pattern, tr("Pattern"))];
        let tips = [
            tr("Each stitch is sewn once"),
            tr("Each stitch is sewn 3 times before the next: forward, back, forward"),
            tr("Each stitch is sewn 5 times before the next"),
            tr("Choose how many times each stitch is sewn, in a pattern that repeats along the line"),
        ];
        let chosen = theme::segmented_tips_of(ui, "bean-stitch", &mut now, &options, &tips, mixed.has(Setting::Bean));
        mixed.set(Setting::Bean, chosen);
        if chosen {
            opened = now == Sewn::Pattern;
            kept.chosen = opened.then_some(of);
            pr.bean = Some(match now {
                Sewn::Off => vec![1],
                Sewn::Three => vec![3],
                Sewn::Five => vec![5],
                Sewn::Pattern => kept.pattern.clone(),
            });
        }
    });
    if now == Sewn::Pattern && (!mixed.has(Setting::Bean) || mixed.was_set() == Some(Setting::Bean)) {
        let mut pattern = pr.run_bean().to_vec();
        let left = fm.ui.max_rect().left();
        fm.wide(|ui| {
            // (Under the labels too: the whole width of the panel.)
            let (cell, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEIGHT), Sense::hover());
            let rect = Rect::from_min_max(Pos2::new(left.min(cell.left()), cell.top()), cell.max);
            if opened {
                // (In a short panel, all of it into view.)
                ui.scroll_to_rect(rect, None);
            }
            editor(ui, rect, &mut pattern, len);
        });
        if pattern != pr.run_bean() {
            kept.chosen = Some(of);
            pr.bean = Some(pattern.clone());
        }
        kept.pattern = pattern;
    }
    fm.ui.data_mut(|d| d.insert_temp(id, kept));
}

/// What sewing a stitch `n` times is.
fn times(n: u32) -> String {
    match n {
        1 => tr("Sewn once").into(),
        3 => tr("3 times: forward, back, forward").into(),
        _ => tr!("{n} times", n = n),
    }
}

/// How many times a stitch is sewn, its bar pointed at `y`.
fn count_at(bars: Rect, y: f32) -> u32 {
    let up = ((bars.bottom() - y) / (BLOCK + BLOCK_GAP)).floor().clamp(0.0, BLOCKS as f32 - 1.0);
    2 * up as u32 + 1
}

/// Where the bars go in `area`, and the button after them.
fn places(area: Rect, n: usize) -> (Vec<Rect>, Rect, f32) {
    let gap: f32 = match n {
        0..=10 => 7.0,
        11..=MAX_BEAN => 4.0,
        _ => 1.0,
    };
    // (In a narrow panel, no more than leaves the bars most of the room.)
    let gap = gap.min((area.width() - ADD) / (4.0 * n as f32));
    let w = ((area.width() - ADD - gap * (n as f32 + 1.0)) / n as f32).clamp(1.0, WIDEST_BAR);
    let all = n as f32 * (w + gap) + gap + ADD;
    let x = area.left() + ((area.width() - all) / 2.0).max(0.0);
    let bar = |k: usize| {
        Rect::from_min_size(Pos2::new(x + gap + k as f32 * (w + gap), area.top() + STRIP), Vec2::new(w, BARS))
    };
    let add = Rect::from_min_size(Pos2::new(x + all - ADD, area.top() + STRIP), Vec2::new(ADD, BARS));
    ((0..n).map(bar).collect(), add, gap)
}

fn editor(ui: &mut egui::Ui, rect: Rect, pattern: &mut Vec<u32>, len: f64) {
    let p = pal_ui(ui);
    ui.painter().rect(
        rect,
        8.0,
        if p.dark { theme::mix_rgb(p.dock, Color32::BLACK, 0.25) } else { theme::mix_rgb(p.dock, Color32::BLACK, 0.04) },
        Stroke::new(1.0, p.separator),
        egui::StrokeKind::Inside,
    );
    let area = rect.shrink(PAD);
    let area = Rect::from_min_max(Pos2::new(area.left(), rect.top() + PAD - 2.0), area.max);
    let (bars, add, gap) = places(area, pattern.len());
    let pointed = bars.iter().position(|b| {
        ui.rect_contains_pointer(Rect::from_min_max(
            Pos2::new(b.left(), b.top() - STRIP),
            Pos2::new(b.right(), b.bottom() + NUMBER),
        ))
    });
    let (one, full) = (pattern.len() == 1, pattern.len() >= MAX_BEAN);
    // (Done once they're all drawn, each where it was pointed at.)
    let (mut insert, mut remove) = (None, None);

    let mut to = Vec::new();
    for (k, bar) in bars.iter().enumerate() {
        let id = ui.scope_id().with(("bean-bar", k));
        let mut r = ui.interact(*bar, id, Sense::click_and_drag());
        let name = tr!("Stitch {n}", n = k + 1);
        // (Held down, it goes on to the bars it's dragged across.)
        if let Some(at) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() || r.clicked()) {
            let over = bars.iter().position(|b| (b.left()..=b.right()).contains(&at.x));
            to.extend(over.map(|b| (b, count_at(*bar, at.y))));
        }
        if r.clicked() {
            r.request_focus();
        }
        if r.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(id, egui::EventFilter { vertical_arrows: true, ..Default::default() })
            });
            let (up, down) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
            let n = pattern[k];
            if up {
                to.push((k, (n + 2).min(MAX_BEAN_COUNT)));
            } else if down {
                to.push((k, n.saturating_sub(2).max(1)));
            }
        }
        if let Some(at) = r.hover_pos().filter(|_| !r.dragged()) {
            r = r.on_hover_text(times(count_at(*bar, at.y)));
        }
        r.widget_info(|| egui::WidgetInfo::slider(true, f64::from(pattern[k]), &name));

        let cross = Rect::from_min_size(bar.min - Vec2::new(0.0, STRIP), Vec2::new(bar.width(), STRIP - 2.0));
        let ink = if one {
            p.tertiary.gamma_multiply(0.4)
        } else {
            let name = tr!("Remove stitch {n}", n = k + 1);
            let r = ui
                .interact(cross, ui.scope_id().with(("bean-remove", k)), Sense::click())
                .on_hover_text(tr("Remove this stitch"));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            if r.clicked() {
                remove = Some(k);
            }
            if r.hovered() || r.has_focus() { p.error } else { p.secondary }
        };
        icons::paint(ui.painter(), Rect::from_center_size(cross.center(), Vec2::splat(9.0)), Icon::Close, ink);
    }
    for (k, n) in to {
        pattern[k] = n;
    }
    for (k, (bar, &n)) in bars.iter().zip(pattern.iter()).enumerate() {
        blocks(ui, *bar, n, &p);
        ui.painter().text(
            Pos2::new(bar.center().x, bar.bottom() + NUMBER),
            egui::Align2::CENTER_BOTTOM,
            n,
            theme::semibold(12.0),
            if pointed == Some(k) { theme::mix_rgb(POINTED, p.text, 0.25) } else { p.text },
        );
        if ui.memory(|m| m.has_focus(ui.scope_id().with(("bean-bar", k)))) {
            ui.painter().rect_stroke(bar.expand(1.5), 4.0, Stroke::new(1.0, p.accent), egui::StrokeKind::Outside);
        }
    }

    // The + before each of them, where it's pointed at.
    for (k, bar) in bars.iter().enumerate().filter(|_| !full) {
        let between = Rect::from_min_max(
            Pos2::new(bar.left() - gap, bar.top() - STRIP),
            Pos2::new(bar.left(), bar.bottom()),
        );
        let name = tr!("Insert a stitch before stitch {n}", n = k + 1);
        let r = ui
            .interact(between, ui.scope_id().with(("bean-insert", k)), Sense::click())
            .on_hover_text(tr("Insert a stitch here"));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if r.clicked() {
            insert = Some(k);
        }
        if r.hovered() || r.has_focus() {
            let x = between.center().x;
            let c = Pos2::new(x, between.top() + 8.0);
            ui.painter().vline(x, c.y..=between.bottom() + 2.0, Stroke::new(2.0, p.accent));
            ui.painter().circle_filled(c, 8.0, p.accent);
            icons::paint(ui.painter(), Rect::from_center_size(c, Vec2::splat(10.0)), Icon::Plus, Color32::WHITE);
        }
    }
    add_button(ui, add, full, &p, || insert = Some(bars.len()));

    let cloth = Rect::from_min_size(
        Pos2::new(area.left(), add.bottom() + NUMBER + PAD),
        Vec2::new(area.width(), PREVIEW),
    );
    preview(ui, cloth, pattern, pointed);
    let every = format!("{} {}", units::field_text(len * pattern.len() as f64), units::current().suffix());
    ui.painter().text(
        Pos2::new(area.left(), cloth.bottom() + PAD),
        egui::Align2::LEFT_TOP,
        tr!("Repeats every {length}", length = every),
        egui::FontId::proportional(12.0),
        p.secondary,
    );

    if let Some(k) = remove {
        pattern.remove(k);
    } else if let Some(k) = insert {
        pattern.insert(k, 1);
    }
}

fn blocks(ui: &egui::Ui, bar: Rect, n: u32, p: &Pal) {
    let off = theme::mix_rgb(p.dock, p.text, if p.dark { 0.10 } else { 0.13 });
    for k in 0..BLOCKS {
        let bottom = bar.bottom() - k as f32 * (BLOCK + BLOCK_GAP);
        let r = Rect::from_min_max(Pos2::new(bar.left(), bottom - BLOCK), Pos2::new(bar.right(), bottom));
        ui.painter().rect_filled(r, 3.0, if 2 * k < n { p.accent } else { off });
    }
}

fn add_button(ui: &mut egui::Ui, r: Rect, full: bool, p: &Pal, mut add: impl FnMut()) {
    let resp = ui
        .interact(r, ui.scope_id().with("bean-add"), if full { Sense::hover() } else { Sense::click() })
        .on_hover_text(tr("Add a stitch"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !full, tr("Add a stitch")));
    let ink = if full { p.tertiary.gamma_multiply(0.4) } else { p.secondary };
    if !full && (resp.hovered() || resp.has_focus()) {
        ui.painter().rect_filled(r, 5.0, p.hover);
    }
    let edge = r.shrink(0.5);
    let line = [edge.left_top(), edge.right_top(), edge.right_bottom(), edge.left_bottom(), edge.left_top()];
    ui.painter().extend(Shape::dashed_line(&line, Stroke::new(1.0, ink), 3.0, 3.0));
    icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(11.0)), Icon::Plus, ink);
    if resp.clicked() {
        add();
    }
}

/// The pattern as it's sewn, over at least twice: the first time in full,
/// the rest fainter. A stitch sewn over again is that much thicker, a fine
/// line between each thread of it and the next.
fn preview(ui: &egui::Ui, cloth: Rect, pattern: &[u32], pointed: Option<usize>) {
    /// Points each thread is wide.
    const THICK: f32 = 2.0;
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(cloth));
    painter.rect_filled(cloth, 5.0, LINEN);
    let shown = (2 * pattern.len()).max(8);
    let line = cloth.shrink2(Vec2::new(12.0, 0.0));
    let step = line.width() / shown as f32;
    let y = cloth.center().y;
    let x = |k: usize| line.left() + k as f32 * step;
    for (k, &n) in pattern.iter().cycle().take(shown).enumerate() {
        let faint = |c: Color32| if k < pattern.len() { c } else { theme::mix_rgb(LINEN, c, 0.45) };
        let (a, b) = (x(k), x(k + 1));
        let half = (n as f32 * THICK / 2.0 - 0.3).max(1.3);
        let round = half.min(3.0);
        let end = |at: f32, way: f32| {
            (0..=8).map(move |i| {
                let t = (i as f32 / 8.0 - 0.5) * std::f32::consts::PI;
                Pos2::new(at + way * round * t.cos(), y + way * half * t.sin())
            })
        };
        painter.add(Shape::convex_polygon(end(b, 1.0).chain(end(a, -1.0)).collect(), faint(THREAD), Stroke::NONE));
        for i in 1..n {
            let y = y + (i as f32 - n as f32 / 2.0) * THICK;
            painter.hline(a..=b, y, Stroke::new(1.0, faint(STRAND)));
        }
    }
    for k in 0..=shown {
        painter.circle_filled(Pos2::new(x(k), y), 1.2, HOLE);
    }
    if let Some(k) = pointed.filter(|&k| k < pattern.len()) {
        painter.hline(x(k)..=x(k + 1), cloth.bottom() - 2.0, Stroke::new(2.0, POINTED));
    }
}

#[cfg(test)]
mod tests;
