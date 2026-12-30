//! The strip of cloth over a Run's settings: a line sewn in its style. While
//! the Style menu is open, a needle sews the style pointed at there, in the
//! order it's really sewn: Triple and Bean leave the same thread in the same
//! holes, so only this can tell them apart.

use super::{HOLE, LINEN, POINTED, STRAND, THREAD};
use eframe::egui::{self, Pos2, Rect, Shape, Stroke, Vec2};
use zigzag::params::RunStyle;

/// How tall the strip is.
pub(super) const TALL: f32 = 60.0;
/// Between threads side by side.
const APART: f32 = 6.0;
/// Stitches sewn a second, and how many of them it waits once it's done.
const SPEED: f64 = 3.0;
const REST: f64 = 4.0;

/// A line being sewn, on a strip of cloth from 0, 0.
#[derive(Default)]
pub(super) struct Sewing {
    /// Where the line runs, or its holes are.
    marks: Vec<[Pos2; 2]>,
    /// Every stitch, in the order they're sewn.
    pub(super) stitches: Vec<[Pos2; 2]>,
}

/// How `style` is sewn on a strip `wide` across. `pattern`: Custom's.
pub(super) fn sewing(style: RunStyle, pattern: &[u32], wide: f32) -> Sewing {
    let (passes, bean) = match style.sewn() {
        Some((Some(passes), bean)) => (passes, bean),
        Some((None, _)) => return redwork(wide),
        None => (1, pattern),
    };
    // (Enough stitches to see the pattern, few enough to wait for.)
    let count = match bean.len() {
        1 | 2 => 4,
        3 => 6,
        n => n.min(6),
    };
    let y = TALL / 2.0;
    let step = (wide - 32.0) / count as f32;
    let x = |k: usize| 16.0 + k as f32 * step;
    let mut s = Sewing::default();
    for k in 0..=count {
        s.marks.push([Pos2::new(x(k), y - 22.0), Pos2::new(x(k), y + 22.0)]);
    }
    let mut lanes = vec![0; count];
    for pass in 0..passes {
        for k in 0..count {
            let k = if pass % 2 == 0 { k } else { count - 1 - k };
            let n = bean[k % bean.len()];
            for time in 0..n {
                let off = (lanes[k] as f32 - (passes * n - 1) as f32 / 2.0) * APART.min(40.0 / (passes * n) as f32);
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
fn redwork(wide: f32) -> Sewing {
    let at = |x: f32, y: f32| Pos2::new(16.0 + x * (wide - 32.0), y);
    let [a, b, c, d, e, f] =
        [at(0.0, 32.0), at(0.3, 32.0), at(0.46, 9.0), at(0.62, 32.0), at(0.78, 52.0), at(1.0, 32.0)];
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

/// The strip on `cloth` while `style` is pointed at: from its first stitch
/// each time another one is. Beside the `menu`, where that covers it: in a
/// short window it opens upward.
pub(super) fn pointed(ui: &egui::Ui, cloth: Rect, menu: Rect, style: RunStyle, pattern: &[u32]) {
    let now = ui.input(|i| i.time);
    let id = egui::Id::unique("run-style-sewn");
    let started = ui.data_mut(|d| {
        let (of, started, last) = d.get_temp::<(RunStyle, f64, f64)>(id).unwrap_or((style, now, now));
        let started = if of == style && now - last < 0.5 { started } else { now };
        d.insert_temp(id, (style, started, now));
        started
    });
    let (p, cloth) = if menu.expand(8.0).intersects(cloth) {
        let layer = egui::LayerId::new(egui::Order::Tooltip, id);
        // (Over where the words about the style come up.)
        let top = (menu.top() - cloth.height() + 6.0).max(ui.ctx().content_rect().top() + 4.0);
        let beside = Rect::from_min_size(Pos2::new(menu.left() - 20.0 - cloth.width(), top), cloth.size());
        let p = ui.ctx().layer_painter(layer);
        let edge = Stroke::new(1.0, crate::theme::pal_ui(ui).control_border);
        p.rect_stroke(beside, 5.0, edge, egui::StrokeKind::Outside);
        (p, beside)
    } else {
        (ui.painter().with_clip_rect(ui.clip_rect().intersect(cloth)), cloth)
    };
    sew(&p, cloth, &sewing(style, pattern, cloth.width()), (now - started) * SPEED);
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}

/// `s` on `cloth`, `done` stitches of it sewn.
fn sew(p: &egui::Painter, cloth: Rect, s: &Sewing, done: f64) {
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

/// The strip on `cloth` otherwise: a line sewn in `style`, done. `pattern`:
/// Custom's, with one of its stitches marked where it's pointed at. Bare
/// cloth without a style, where objects differ in it.
pub(super) fn still(ui: &egui::Ui, cloth: Rect, style: Option<RunStyle>, pattern: &[u32], mark: Option<usize>) {
    let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(cloth));
    p.rect_filled(cloth, 5.0, LINEN);
    let Some(style) = style else { return };
    let (passes, bean) = match style.sewn() {
        Some((passes, bean)) => (passes.unwrap_or(2), bean),
        None => (1, pattern),
    };
    // (About as long as they look on the canvas, and the pattern whole.)
    let count = ((cloth.width() - 28.0) / 17.0).round().clamp(4.0, 40.0) as usize;
    let count = count.max(bean.len());
    let at = |k: usize| {
        let t = k as f32 / count as f32;
        Pos2::new(
            cloth.left() + 14.0 + t * (cloth.width() - 28.0),
            cloth.center().y - 9.0 * (t * 2.0 * std::f32::consts::TAU).sin(),
        )
    };
    let mut holes: Vec<Pos2> = (0..=count).map(at).collect();
    for (k, &n) in bean.iter().cycle().take(count).enumerate() {
        thread(&p, at(k), at(k + 1), n * passes);
    }
    if style == RunStyle::Redwork {
        for (k, up) in [(count / 4, -1.0), (count * 5 / 8, 1.0)] {
            let tip = at(k) + Vec2::new(16.0, 13.0 * up);
            thread(&p, at(k), tip, passes);
            holes.push(tip);
        }
    }
    for hole in holes {
        p.circle_filled(hole, 1.2, HOLE);
    }
    if let Some(k) = mark.filter(|&k| k < bean.len()) {
        p.hline(at(k).x..=at(k + 1).x, cloth.bottom() - 3.0, Stroke::new(2.0, POINTED));
    }
}

/// A stitch from `a` to `b` sewn `n` times: that much thicker, with a fine
/// line between each thread of it and the next.
fn thread(p: &egui::Painter, a: Pos2, b: Pos2, n: u32) {
    /// Points each thread is wide.
    const THICK: f32 = 2.0;
    let n = n.min(9);
    let along = (b - a).normalized();
    let side = along.rot90();
    let half = (n as f32 * THICK / 2.0 - 0.3).max(1.3);
    let round = half.min(3.0);
    let end = |at: Pos2, way: f32| {
        (0..=8).map(move |i| {
            let t = (i as f32 / 8.0 - 0.5) * std::f32::consts::PI;
            at + along * way * round * t.cos() + side * way * half * t.sin()
        })
    };
    p.add(Shape::convex_polygon(end(b, 1.0).chain(end(a, -1.0)).collect(), THREAD, Stroke::NONE));
    for i in 1..n {
        let off = side * (i as f32 - n as f32 / 2.0) * THICK;
        p.line_segment([a + off, b + off], Stroke::new(1.0, STRAND));
    }
}
