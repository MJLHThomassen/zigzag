//! What pointing at a style in the Style menu shows: a needle sewing a short
//! line that way, in the order it's really sewn. Triple and Bean leave the
//! same thread in the same holes, so only this can tell them apart.

use super::{HOLE, LINEN, POINTED, THREAD};
use eframe::egui::{self, Pos2, Rect, RectAlign, Response, Sense, Shape, Stroke, Vec2};
use zigzag::params::RunStyle;

/// The cloth, in points.
const CLOTH: Vec2 = Vec2::new(280.0, 76.0);
/// Between threads side by side.
const APART: f32 = 6.0;
/// Stitches sewn a second, and how many of them it waits once it's done.
const SPEED: f64 = 3.0;
const REST: f64 = 4.0;

/// A line being sewn, on a cloth of [`CLOTH`]'s size.
#[derive(Default)]
pub(super) struct Sewing {
    /// Where the line runs, or its holes are.
    marks: Vec<[Pos2; 2]>,
    /// Every stitch, in the order they're sewn.
    pub(super) stitches: Vec<[Pos2; 2]>,
}

/// How `style` is sewn. `pattern`: Custom's.
pub(super) fn sewing(style: RunStyle, pattern: &[u32]) -> Sewing {
    let (passes, bean) = match style.sewn() {
        Some((Some(passes), bean)) => (passes, bean),
        Some((None, _)) => return redwork(),
        None => (1, pattern),
    };
    // (Enough stitches to see the pattern, few enough to wait for.)
    let count = match bean.len() {
        1 | 2 => 4,
        3 => 6,
        n => n.min(6),
    };
    let y = CLOTH.y / 2.0;
    let step = (CLOTH.x - 32.0) / count as f32;
    let x = |k: usize| 16.0 + k as f32 * step;
    let mut s = Sewing::default();
    for k in 0..=count {
        s.marks.push([Pos2::new(x(k), y - 24.0), Pos2::new(x(k), y + 24.0)]);
    }
    let mut lanes = vec![0; count];
    for pass in 0..passes {
        for k in 0..count {
            let k = if pass % 2 == 0 { k } else { count - 1 - k };
            let n = bean[k % bean.len()];
            for time in 0..n {
                let off = (lanes[k] as f32 - (passes * n - 1) as f32 / 2.0) * APART.min(44.0 / (passes * n) as f32);
                lanes[k] += 1;
                let (a, b) = (Pos2::new(x(k) + 3.0, y + off), Pos2::new(x(k + 1) - 3.0, y + off));
                s.stitches.push(if (pass + time) % 2 == 0 { [a, b] } else { [b, a] });
            }
        }
    }
    s
}

/// A stem with two branches: out along each and back over it, on to the
/// end, and home.
fn redwork() -> Sewing {
    let at = |x: f32, y: f32| Pos2::new(x, y);
    let [a, b, c, d, e, f] =
        [at(16.0, 42.0), at(90.0, 42.0), at(132.0, 14.0), at(174.0, 42.0), at(216.0, 66.0), at(264.0, 42.0)];
    let mut s = Sewing { marks: vec![[a, f], [b, c], [d, e]], stitches: Vec::new() };
    for leg in [a, b, c, b, d, e, d, f, d, b, a].windows(2) {
        let (from, way) = (leg[0], leg[1] - leg[0]);
        // (Each way on its own side of the line, to see both.)
        let side = way.normalized().rot90() * -APART / 2.0;
        let n = (way.length() / 27.0).round().max(1.0);
        s.stitches.extend((0..n as usize).map(|k| [k, k + 1].map(|k| from + way * (k as f32 / n) + side)));
    }
    s
}

/// `r`, an item of the menu, with `style` sewn beside it over `says` while
/// it's pointed at.
pub(super) fn tip(r: &Response, style: RunStyle, pattern: &[u32], says: &str) {
    let mut tip = egui::Tooltip::for_enabled(r).gap(14.0).width(CLOTH.x);
    // Beside the menu, clear of its other items.
    tip.popup = tip.popup.align(RectAlign::LEFT_START).align_alternatives(&[RectAlign::LEFT_END, RectAlign::RIGHT_START]);
    tip.show(|ui| {
        ui.set_max_width(CLOTH.x);
        let (cloth, _) = ui.allocate_exact_size(CLOTH, Sense::hover());
        // (From its first stitch each time it's pointed at.)
        let now = ui.input(|i| i.time);
        let id = egui::Id::unique("run-style-sewn");
        let started = ui.data_mut(|d| {
            let (of, started, last) = d.get_temp::<(egui::Id, f64, f64)>(id).unwrap_or((r.id, now, now));
            let started = if of == r.id && now - last < 0.5 { started } else { now };
            d.insert_temp(id, (r.id, started, now));
            started
        });
        paint(ui.painter(), cloth, &sewing(style, pattern), (now - started) * SPEED);
        ui.label(says);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    });
}

/// `s` on `cloth`, `done` stitches of it sewn.
fn paint(p: &egui::Painter, cloth: Rect, s: &Sewing, done: f64) {
    let at = |[a, b]: [Pos2; 2]| [a, b].map(|q| cloth.min + q.to_vec2());
    p.rect_filled(cloth, 5.0, LINEN);
    for &mark in &s.marks {
        p.extend(Shape::dotted_line(&at(mark), HOLE.gamma_multiply(0.45), 4.0, 0.7));
    }
    let done = done % (s.stitches.len() as f64 + REST);
    let sewn = (done as usize).min(s.stitches.len());
    for &stitch in &s.stitches[..sewn] {
        p.line_segment(at(stitch), Stroke::new(2.6, THREAD));
    }
    let needle = match s.stitches.get(sewn) {
        Some(&stitch) => {
            let [a, b] = at(stitch);
            // (It stops at each hole a moment.)
            let to = a + (b - a) * (done.fract() as f32 * 1.25).min(1.0);
            p.line_segment([a, to], Stroke::new(2.6, POINTED));
            to
        }
        None => s.stitches.last().map_or(cloth.center(), |&stitch| at(stitch)[1]),
    };
    let up = |x: f32| needle + Vec2::new(x, -13.0);
    p.add(Shape::convex_polygon(vec![needle, up(-3.0), up(3.0)], egui::Color32::from_gray(58), Stroke::NONE));
}
