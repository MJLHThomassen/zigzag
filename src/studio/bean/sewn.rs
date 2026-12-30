//! The strip of cloth over a Run's settings: a line sewn in its style, or in
//! the one pointed at in the Style menu.

use super::{HOLE, LINEN, POINTED, STRAND, THREAD};
use eframe::egui::{self, Pos2, Rect, Shape, Stroke, Vec2};
use zigzag::params::RunStyle;

/// How tall the strip is.
pub(super) const TALL: f32 = 60.0;

/// The strip on `cloth`: a line sewn in `style`. `pattern`: how many threads
/// each stitch of Custom's has, with one of them marked where it's pointed
/// at. Bare cloth without a style, where objects differ in it.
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
