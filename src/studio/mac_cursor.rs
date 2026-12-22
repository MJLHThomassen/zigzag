//! macOS: the canvas tool's cursor as the system's own pointer, instead of
//! a picture painted where the pointer was as the frame began. The painted
//! one trails behind a quick hand, and is a second pointer whenever the
//! system's arrow isn't hidden: macOS lets only the app in front hide it,
//! and puts it back after a menu, with nothing said.
//!
//! The drawing is `cursors::paint`'s, made into an image once for each
//! cursor. (egui's own `cursor_image` has no picture for a Retina screen:
//! an image as sharp as the screen comes out twice the size.)

use crate::cursors::{self, Glyph};
use eframe::egui::{self, Pos2, Rect, Vec2};
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSCursor, NSImage};
use objc2_foundation::{NSData, NSPoint, NSSize};
use std::cell::{Cell, RefCell};

/// Pixels to a point: a Retina screen's.
const SCALE: f32 = 2.0;
/// The image's side, in points, with the hotspot in the middle.
const SIDE: f32 = 64.0;
/// A brush wider than this is painted on the canvas, as elsewhere.
const WIDEST: f32 = 160.0;
/// The images kept.
const KEPT: usize = 64;

thread_local! {
    static MADE: RefCell<Vec<(Glyph, Retained<NSCursor>)>> = const { RefCell::new(Vec::new()) };
    /// The pointer is one of ours, and was asked for this frame.
    static OURS: Cell<bool> = const { Cell::new(false) };
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

/// Make `g` the system's pointer. `false`: it has to be painted.
pub fn show(ctx: &egui::Context, g: Glyph) -> bool {
    // (Tests, and a lesson's video made out of sight, have no pointer.)
    if MainThreadMarker::new().is_none() {
        return false;
    }
    let g = match g {
        // (An image for each degree is as many as can be told apart.)
        Glyph::Rotate(a) => Glyph::Rotate(a.to_degrees().round().to_radians()),
        g => g,
    };
    let Some(cursor) = made(g) else {
        return false;
    };
    // Another app is in front: the pointer isn't ours to change, and one
    // painted beside it would be a second.
    if !ctx.input(|i| i.focused) {
        return true;
    }
    ASKED.set(true);
    OURS.set(true);
    if NSCursor::currentCursor() != cursor {
        cursor.set();
        // The window sets its own after this frame, when what egui wants
        // has changed: look again.
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
    true
}

/// The frame is done: the arrow again, if nothing asked for ours in it.
pub fn settle() {
    if !ASKED.take() && OURS.take() {
        NSCursor::arrowCursor().set();
    }
}

fn made(g: Glyph) -> Option<Retained<NSCursor>> {
    MADE.with_borrow_mut(|made| {
        if let Some((_, c)) = made.iter().find(|(k, _)| *k == g) {
            return Some(c.clone());
        }
        let side = side(g)?;
        let png = image(g, side)?.encode_png().ok()?;
        let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&png))?;
        let side = f64::from(side);
        image.setSize(NSSize::new(side, side));
        let c = NSCursor::initWithImage_hotSpot(NSCursor::alloc(), &image, NSPoint::new(side / 2.0, side / 2.0));
        if made.len() >= KEPT {
            made.clear();
        }
        made.push((g, c.clone()));
        Some(c)
    })
}

/// How large an image `g` takes, if it isn't too large for a pointer.
fn side(g: Glyph) -> Option<f32> {
    let side = match g {
        Glyph::Brush(r) => (2.0 * (r + 4.0)).ceil().max(SIDE),
        _ => SIDE,
    };
    (side <= WIDEST).then_some(side)
}

/// `cursors::paint`'s drawing of `g`, `side` points each way.
fn image(g: Glyph, side: f32) -> Option<resvg::tiny_skia::Pixmap> {
    let ctx = egui::Context::default();
    let mut input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(side))),
        ..Default::default()
    };
    input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(SCALE);
    let mut out = ctx.run_ui(input, |ui| {
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("cursor")));
        cursors::paint(&p, Pos2::new(side / 2.0, side / 2.0), g);
    });
    // The letters, for what a click with the Pen does.
    let sent = out.textures_delta.set.get(&egui::TextureId::default());
    let font = sent.into_iter().flatten().find_map(|delta| match &delta.image {
        egui::ImageData::Color(image) if delta.pos.is_none() => Some(image.clone()),
        _ => None,
    });
    // (Used up: egui stops a debug build that drops them unread.)
    out.textures_delta.clear();
    let font = font?;
    let px = (side * SCALE) as usize;
    let mut pixels = vec![[0.0f32; 4]; px * px];
    for job in ctx.tessellate(out.shapes, SCALE) {
        if let egui::epaint::Primitive::Mesh(mesh) = job.primitive {
            for t in mesh.indices.chunks_exact(3) {
                triangle(&mut pixels, px, [0, 1, 2].map(|k| mesh.vertices[t[k] as usize]), &font);
            }
        }
    }
    let bytes = pixels.iter().flatten().map(|v| v.round().clamp(0.0, 255.0) as u8).collect();
    resvg::tiny_skia::Pixmap::from_vec(bytes, resvg::tiny_skia::IntSize::from_wh(px as u32, px as u32)?)
}

/// One of egui's triangles over `pixels` (its colours are premultiplied).
fn triangle(pixels: &mut [[f32; 4]], px: usize, mut v: [egui::epaint::Vertex; 3], font: &egui::ColorImage) {
    let edge = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    for v in &mut v {
        v.pos = (v.pos.to_vec2() * SCALE).to_pos2();
    }
    if edge(v[0].pos, v[1].pos, v[2].pos) < 0.0 {
        v.swap(1, 2);
    }
    let area = edge(v[0].pos, v[1].pos, v[2].pos);
    if area <= 0.0 || !area.is_finite() {
        return;
    }
    let b = Rect::from_points(&v.map(|v| v.pos));
    let at = |x: f32| (x.max(0.0) as usize).min(px);
    // A pixel on the edge two triangles share is only one's.
    let owns = |a: Pos2, b: Pos2| a.y > b.y || (a.y == b.y && a.x < b.x);
    for y in at(b.min.y)..at(b.max.y.ceil()) {
        for x in at(b.min.x)..at(b.max.x.ceil()) {
            let p = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
            let w = [(1, 2), (2, 0), (0, 1)].map(|(i, j)| (edge(v[i].pos, v[j].pos, p), owns(v[i].pos, v[j].pos)));
            if w.iter().any(|&(w, owns)| w < 0.0 || (w == 0.0 && !owns)) {
                continue;
            }
            let w = w.map(|(w, _)| w / area);
            let uv = (0..3).fold(Vec2::ZERO, |s, k| s + v[k].uv.to_vec2() * w[k]);
            let [fw, fh] = font.size;
            let texel = font.pixels[((uv.y * fh as f32) as usize).min(fh - 1) * fw + ((uv.x * fw as f32) as usize).min(fw - 1)];
            let from = |c: usize| {
                let ink: f32 = (0..3).map(|k| f32::from(v[k].color.to_array()[c]) * w[k]).sum();
                ink * f32::from(texel.to_array()[c]) / 255.0
            };
            let over = 1.0 - from(3) / 255.0;
            let into = &mut pixels[y * px + x];
            *into = [0, 1, 2, 3].map(|c| from(c) + into[c] * over);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Glyph; 12] = [
        Glyph::Pen("*"),
        Glyph::Pen("+"),
        Glyph::Pen("-"),
        Glyph::Cross(None),
        Glyph::Cross(Some(crate::icons::Icon::RotateTool)),
        Glyph::Hollow(false),
        Glyph::Hollow(true),
        Glyph::DirectAnchorSelected,
        Glyph::CornerRadius,
        Glyph::Rotate(0.7),
        Glyph::Reshape,
        Glyph::Copy,
    ];

    #[test]
    fn each_cursor_is_drawn_whole_with_its_hotspot_in_the_middle() {
        for (k, g) in ALL.into_iter().chain([Glyph::Convert, Glyph::Brush(12.0), Glyph::Brush(40.0)]).enumerate() {
            let side = side(g).unwrap();
            let image = image(g, side).unwrap();
            let px = (side * SCALE) as u32;
            assert_eq!((image.width(), image.height()), (px, px), "{g:?}");
            let inked = |x: u32, y: u32| image.pixel(x, y).unwrap().alpha() > 0;
            let ink = (0..px * px).filter(|i| inked(i % px, i / px)).count();
            assert!(ink > 60, "{g:?}: {ink}");
            // Nothing cut off at the edges.
            assert!((0..px).all(|i| !inked(i, 0) && !inked(0, i) && !inked(i, px - 1) && !inked(px - 1, i)), "{g:?}");
            // No holes left between triangles, nor pixels drawn twice: a
            // white arrow is white all through.
            if matches!(g, Glyph::Hollow(_)) {
                let c = image.pixel(px / 2 + 5, px / 2 + 12).unwrap().demultiply();
                assert!(c.alpha() == 255 && c.red() > 250, "{g:?}: {c:?}");
            }
            if let Some(dir) = std::env::var_os("ZIGZAG_CURSORS") {
                image.save_png(std::path::Path::new(&dir).join(format!("{k:02}.png"))).unwrap();
            }
        }
        assert_eq!(side(Glyph::Brush(200.0)), None);
    }

    #[test]
    fn the_white_arrow_is_about_as_tall_as_the_systems_own() {
        let image = image(Glyph::Hollow(false), SIDE).unwrap();
        let px = image.width();
        let rows: Vec<u32> = (0..px).filter(|&y| (0..px).any(|x| image.pixel(x, y).unwrap().alpha() > 230)).collect();
        let tall = (rows[rows.len() - 1] - rows[0] + 1) as f32 / SCALE;
        // The Mac's is 17 points, its white edge included.
        assert!((16.0..=18.5).contains(&tall), "{tall}");
    }
}
