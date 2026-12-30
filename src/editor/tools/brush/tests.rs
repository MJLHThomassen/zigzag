use super::*;
use crate::document::Document;
use crate::editor::bars::Item;
use crate::editor::input::Mods;
use crate::editor::touch::{Kind as Touch, Phase, Touches};
use epaint::emath::Vec2;

const W: f64 = 5.0;

fn setup(nib: SatinBrush) -> (Editor, Workspace) {
    let mut ws = Workspace::default();
    ws.view.center = P::default();
    ws.view.scale = 6.0;
    (ws.brush.nib, ws.brush.width_mm) = (nib, W);
    (Editor::new(Document::empty()), ws)
}

/// Paint through `pts` (mm from the canvas's middle, and how hard the
/// pen is pressed: none for a finger), four readings to a frame.
fn paint(ed: &mut Editor, ws: &mut Workspace, pts: &[(f64, f64, Option<f64>)], alt: bool) {
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0));
    let mut touches = Touches::default();
    let mut now = 0.0;
    for (k, frame) in pts.chunks(4).enumerate() {
        for (j, &(x, y, pressure)) in frame.iter().enumerate() {
            let at = ws.view.to_screen(rect, P::new(x * 10.0, y * 10.0));
            let phase = if (k, j) == (0, 0) { Phase::Began } else { Phase::Moved };
            match pressure {
                Some(p) => touches.pen_event(phase, at, now, p as f32, None),
                None => touches.event(Touch::Finger, phase, at, now),
            }
            if k * 4 + j + 1 == pts.len() {
                // (A pen says nothing's pressed any more as it lifts.)
                match pressure {
                    Some(_) => touches.pen_event(Phase::Ended, at, now, 0.0, None),
                    None => touches.event(Touch::Finger, Phase::Ended, at, now),
                }
            }
        }
        now += 1.0 / 60.0;
        let input = touches.frame(rect, now, Mods { alt, ..Mods::default() });
        ws.brush(ed, &input, rect, &mut Overlay::default(), false);
    }
}

/// An S 80 mm across, `press` giving how hard the pen is pressed
/// so far (0 to 1) along it.
fn wave(press: impl Fn(usize, f64) -> Option<f64>) -> Vec<(f64, f64, Option<f64>)> {
    (0..=400)
        .map(|k| {
            let t = k as f64 / 400.0;
            (-40.0 + 80.0 * t, 12.0 * (std::f64::consts::TAU * t).sin(), press(k, t))
        })
        .collect()
}

/// How wide the first object sews along its line, mm: (x, width).
fn widths(d: &Document) -> Vec<(f64, f64)> {
    let r = crate::design::satin_rails(&d.shapes[0]).remove(0).unwrap();
    r.a.iter().zip(&r.b).map(|(a, b)| ((a.x + b.x) / 20.0, a.dist(*b) / 10.0)).collect()
}

fn at(widths: &[(f64, f64)], x: f64) -> f64 {
    widths.iter().min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs())).unwrap().1
}

#[test]
fn a_pen_paints_a_line_as_wide_as_its_pressed() {
    let (mut ed, mut ws) = setup(SatinBrush::Pressure);
    // Light, hard in the middle, light; trembling all the way.
    let swell = |t: f64| 0.1 + 0.9 * (std::f64::consts::PI * t).sin();
    let tremble = |k: usize| 0.07 * ((k * 7919 % 13) as f64 / 6.0 - 1.0);
    paint(&mut ed, &mut ws, &wave(|k, t| Some((swell(t) + tremble(k)).clamp(0.0, 1.0))), false);
    assert_eq!(ed.doc.shapes.len(), 1, "{}", ws.status);
    assert_eq!(ed.doc.shapes[0].params.satin_brush, Some(SatinBrush::Pressure));
    let path = ed.doc.edit_path(0).unwrap();
    assert!(path.len() == 1 && path[0].anchors.len() < 20, "still one line to edit");
    let saved = Document::from_svg(&ed.doc.to_svg().unwrap(), "t", None).unwrap();
    for d in [&ed.doc, &saved] {
        let w = widths(d);
        for x in [-30.0, -20.0, 0.0, 20.0, 30.0] {
            let want = (W * swell((x + 40.0) / 80.0)).max(1.0);
            assert!((at(&w, x) - want).abs() < 0.45, "at {x}: {} for {want}", at(&w, x));
        }
        // Never under 1 mm, nor over the brush's width, and the sides
        // don't tremble as the hand did.
        assert!(w.iter().all(|(_, w)| (0.99..=W + 0.01).contains(w)));
        let inside = &w[4..w.len() - 4];
        let steps: Vec<f64> = inside.windows(2).map(|p| p[1].1 - p[0].1).collect();
        let turns = steps.windows(2).filter(|s| s[0] * s[1] < 0.0 && s[0].abs().max(s[1].abs()) > 0.03).count();
        assert!(turns <= 2, "{turns} turns: {w:?}");
    }
}

#[test]
fn without_a_pens_pressure_the_line_is_even() {
    for (pressed, alt) in [None, Some(1.0), Some(0.33), Some(0.0)].map(|p| (p, false)).into_iter().chain([(Some(0.3), true)]) {
        let (mut ed, mut ws) = setup(SatinBrush::Pressure);
        // (One drawn straight, however it's pressed.)
        paint(&mut ed, &mut ws, &wave(|_, t| pressed.map(|p| if alt { p + 0.5 * t } else { p })), alt);
        assert!(!ws.brush.pen);
        let s = &ed.doc.shapes[0];
        assert!(s.pressure.is_none() && s.params.satin_brush.is_none(), "{pressed:?} {alt}");
        assert!(widths(&ed.doc).iter().all(|(_, w)| (w - W).abs() < 0.05));
    }
}

#[test]
fn a_flick_is_painted_to_where_the_pen_lifted() {
    for alt in [false, true] {
        let (mut ed, mut ws) = setup(SatinBrush::Pressure);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0));
        let mut touches = Touches::default();
        let n = 23u64;
        for k in 0..=n {
            let at = ws.view.to_screen(rect, P::new(-400.0 + 800.0 * k as f64 / n as f64, 0.0));
            let now = k as f64 / 240.0;
            let pressure = 1.0 - 0.8 * k as f32 / n as f32;
            touches.pen_event(if k == 0 { Phase::Began } else { Phase::Moved }, at, now, pressure, None);
            if k == n {
                touches.pen_event(Phase::Ended, at, now, 0.0, None);
            }
            // (Four readings to a frame, the last three in the one it lifts in.)
            if k % 4 == 0 || k == n {
                let input = touches.frame(rect, now, Mods { alt, ..Mods::default() });
                ws.brush(&mut ed, &input, rect, &mut Overlay::default(), false);
            }
        }
        let ends = ed.doc.shapes[0].geometry.points().map(|p| p.x).fold((0.0f64, 0.0f64), |e, x| (e.0.min(x), e.1.max(x)));
        assert!((ends.0 + 400.0).abs() < 1.0 && (ends.1 - 400.0).abs() < 1.0, "{alt}: {ends:?}");
        if !alt {
            let last = ed.doc.shapes[0].pressure.as_ref().unwrap().line(0).unwrap().at(1.0);
            assert!((last - 0.2).abs() < 0.05, "{last}");
        }
    }
}

#[test]
fn a_stroke_is_as_wide_as_the_pen_turns_out_to_have_been_pressed() {
    // (Apple's Pencil: every reading a guess, heard of a few later.)
    let (mut ed, mut ws) = setup(SatinBrush::Pressure);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0));
    let mut touches = Touches::default();
    let n = 200u64;
    let really = |k: u64| 0.3 + 0.6 * k as f32 / n as f32;
    for k in 0..=n {
        let at = ws.view.to_screen(rect, P::new(-400.0 + 4.0 * k as f64, 0.0));
        let now = k as f64 / 240.0;
        touches.pen_event(if k == 0 { Phase::Began } else { Phase::Moved }, at, now, 0.33, Some(k));
        if k >= 6 {
            touches.pen_update(k - 6, really(k - 6));
        }
        if k == n {
            (k - 5..=k).for_each(|j| touches.pen_update(j, really(j)));
            touches.pen_event(Phase::Ended, at, now, 0.0, None);
        }
        if k % 4 == 0 {
            let input = touches.frame(rect, now, Mods::default());
            ws.brush(&mut ed, &input, rect, &mut Overlay::default(), false);
        }
    }
    let w = widths(&ed.doc);
    for x in [-38.0, -20.0, 0.0, 20.0, 38.0] {
        let want = W * (0.3 + 0.6 * (x + 40.0) / 80.0);
        assert!((at(&w, x) - want).abs() < 0.15, "at {x}: {} for {want}", at(&w, x));
    }
}

#[test]
fn another_brush_keeps_the_pressure_for_later() {
    let (mut ed, mut ws) = setup(SatinBrush::Round);
    paint(&mut ed, &mut ws, &wave(|_, t| Some(0.2 + 0.8 * t)), false);
    assert_eq!(ed.doc.shapes[0].params.satin_brush, None);
    assert!(widths(&ed.doc).iter().all(|(_, w)| (w - W).abs() < 0.05));
    ed.doc.shapes[0].params.satin_brush = Some(SatinBrush::Pressure);
    let w = widths(&ed.doc);
    assert!(at(&w, -38.0) < 1.6 && at(&w, 38.0) > 4.5, "{w:?}");
}

#[test]
fn a_loop_painted_with_a_pen_has_no_step_where_it_closes() {
    let (mut ed, mut ws) = setup(SatinBrush::Pressure);
    // Light where it starts, and pressed where it comes round to it.
    let ring: Vec<_> = (0..=300)
        .map(|k| {
            let t = k as f64 / 300.0;
            let (s, c) = (std::f64::consts::TAU * t).sin_cos();
            (25.0 * c, 25.0 * s, Some(0.3 + 0.6 * t))
        })
        .collect();
    paint(&mut ed, &mut ws, &ring, false);
    assert!(ed.doc.shapes[0].params.is_border(), "it closed");
    let w = widths(&ed.doc);
    assert!((w[0].1 - w[w.len() - 1].1).abs() < 0.05, "{} {}", w[0].1, w[w.len() - 1].1);
    assert!(w.windows(2).all(|p| (p[1].1 - p[0].1).abs() < 0.8), "{w:?}");
    let (least, most) = w.iter().fold((9.0f64, 0.0f64), |(a, b), p| (a.min(p.1), b.max(p.1)));
    assert!(least < 2.2 && most > 4.0, "{least} {most}");
}

#[test]
fn pressure_is_offered_once_a_pen_has_been_used() {
    let (mut ed, mut ws) = setup(SatinBrush::Round);
    let brushes = |ws: &Workspace| -> Vec<String> {
        let bar = ws.brush_bar();
        let menu = bar.items.into_iter().find_map(|i| match i {
            Item::Menu { id: "nib", options, .. } => Some(options),
            _ => None,
        });
        menu.unwrap().into_iter().map(|o| o.name).collect()
    };
    paint(&mut ed, &mut ws, &wave(|_, _| None), false);
    assert_eq!(brushes(&ws), ["Round", "Flat", "Oval", "Tapered"]);
    ws.set_brush_option(&Change::Choose("nib", 4));
    assert_eq!(ws.brush.nib, SatinBrush::Round);
    paint(&mut ed, &mut ws, &wave(|_, t| Some(0.5 + 0.2 * t)), false);
    assert_eq!(brushes(&ws).last().map(String::as_str), Some("Pressure"));
    // (Changing a selected line's: only if it has any.)
    ws.brush.line_pressed = Some(false);
    assert_eq!(brushes(&ws).len(), 4);
    ws.brush.line_pressed = None;
    ws.set_brush_option(&Change::Choose("nib", 4));
    assert_eq!(ws.brush.nib, SatinBrush::Pressure);
}

/// Paint through `pts` with a pen, hold it still where it ends for
/// `rest` seconds pressed as hard as it goes, take it to `then` with it
/// still pressed, and lift it.
fn hold(ed: &mut Editor, ws: &mut Workspace, pts: &[(f64, f64, f64)], rest: f64, then: Option<(f64, f64)>) {
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0));
    let (mut touches, mut now) = (Touches::default(), 0.0);
    let last = pts[pts.len() - 1];
    let still = (0..(rest * 60.0).round() as usize).map(|_| vec![(last.0, last.1, 1.0)]);
    let to = then.unwrap_or((last.0, last.1));
    let drag = (1..=if then.is_some() { 8 } else { 0 }).map(|k| {
        let t = k as f64 / 8.0;
        vec![(last.0 + (to.0 - last.0) * t, last.1 + (to.1 - last.1) * t, 1.0)]
    });
    let mut began = false;
    for frame in pts.chunks(4).map(<[_]>::to_vec).chain(still).chain(drag).chain([Vec::new()]) {
        now += 1.0 / 60.0;
        for &(x, y, p) in &frame {
            let at = ws.view.to_screen(rect, P::new(x * 10.0, y * 10.0));
            let phase = if std::mem::replace(&mut began, true) { Phase::Moved } else { Phase::Began };
            touches.pen_event(phase, at, now, p as f32, None);
        }
        if frame.is_empty() {
            touches.pen_event(Phase::Ended, ws.view.to_screen(rect, P::new(to.0 * 10.0, to.1 * 10.0)), now, 0.0, None);
        }
        let input = touches.frame(rect, now, Mods::default());
        ws.brush(ed, &input, rect, &mut Overlay::default(), false);
    }
}

/// How wide the first object sews, mm, where it's furthest `towards`.
fn wide(d: &Document, towards: (f64, f64)) -> f64 {
    let r = crate::design::satin_rails(&d.shapes[0]).remove(0).unwrap();
    let far = |(a, b): &(&P, &P)| (a.x + b.x) * towards.0 + (a.y + b.y) * towards.1;
    let (a, b) = r.a.iter().zip(&r.b).max_by(|p, q| far(p).total_cmp(&far(q))).unwrap();
    a.dist(*b) / 10.0
}

/// A hand's wobble, mm.
fn wobble(k: usize) -> f64 {
    0.5 * (k as f64 * 0.21).sin()
}

#[test]
fn a_line_held_into_a_straight_one_is_as_wide_as_it_was_pressed() {
    let (mut ed, mut ws) = setup(SatinBrush::Pressure);
    // Hard, then light; and pressed hard again only to hold it.
    let pts: Vec<_> =
        (0..=200).map(|k| (-30.0 + 0.3 * k as f64, wobble(k), 1.0 - 0.7 * k as f64 / 200.0)).collect();
    hold(&mut ed, &mut ws, &pts, 1.0, None);
    assert_eq!(ed.doc.edit_path(0).unwrap()[0].anchors.len(), 2, "straight");
    let (from, to) = (wide(&ed.doc, (-1.0, 0.0)), wide(&ed.doc, (1.0, 0.0)));
    assert!(from > 4.4 && (1.2..2.2).contains(&to), "{from} to {to}");
    // Its end dragged further, it narrows over all of its new length.
    let (mut ed, mut ws) = setup(SatinBrush::Pressure);
    hold(&mut ed, &mut ws, &pts, 1.0, Some((30.0, 50.0)));
    let end = ed.doc.edit_path(0).unwrap()[0].anchors[1].p;
    assert!(end.dist(P::new(300.0, 500.0)) < 5.0, "{end:?}");
    let (from, to) = (wide(&ed.doc, (0.0, -1.0)), wide(&ed.doc, (0.0, 1.0)));
    let middle = at(&widths(&ed.doc), 0.0);
    assert!(from > 4.4 && (1.2..2.2).contains(&to) && (2.7..3.8).contains(&middle), "{from}, {middle}, {to}");
}

#[test]
fn a_line_pressed_hardest_where_it_bowed_is_widest_there_once_its_straight() {
    let (mut ed, mut ws) = setup(SatinBrush::Pressure);
    // (2.5 mm off the straight line in the middle, and only pressed there.)
    let bow = |k: usize| (std::f64::consts::PI * k as f64 / 200.0).sin();
    let pts: Vec<_> =
        (0..=200).map(|k| (-30.0 + 0.3 * k as f64, 2.5 * bow(k), 0.2 + 0.8 * bow(k).powi(4))).collect();
    hold(&mut ed, &mut ws, &pts, 1.0, None);
    assert_eq!(ed.doc.edit_path(0).unwrap()[0].anchors.len(), 2, "straight");
    let w = widths(&ed.doc);
    assert!(at(&w, 0.0) > 4.4 && at(&w, -28.0) < 1.6 && at(&w, 28.0) < 1.6, "{}, {}, {}", at(&w, -28.0), at(&w, 0.0), at(&w, 28.0));
}

#[test]
fn a_shape_held_out_of_a_stroke_is_wide_where_it_was_pressed() {
    let tau = std::f64::consts::TAU;
    let round = |a: f64| (22.0 * a.cos(), 15.0 * a.sin());
    let square = |a: f64| {
        let (c, s) = (a.cos(), a.sin());
        let r = 18.0 / c.abs().max(s.abs());
        (r * c, r * s)
    };
    // Begun anywhere, either way round.
    for (begun, way) in [(0.0, 1.0), (2.4, 1.0), (1.0, -1.0), (4.0, -1.0)] {
        for (name, outline) in [("round", &round as &dyn Fn(f64) -> (f64, f64)), ("square", &square)] {
            for then in [None, Some(1.5)] {
                let (mut ed, mut ws) = setup(SatinBrush::Pressure);
                let place = |k: usize| {
                    let (x, y) = outline(begun + way * tau * k as f64 / 400.0);
                    (x + 0.6 * wobble(k), y + 0.6 * wobble(k + 40))
                };
                // Hard on the right, light on the left.
                let pts: Vec<_> = (0..=400)
                    .map(|k| place(k))
                    .map(|(x, y)| (x, y, (0.55 + 0.025 * x).clamp(0.05, 1.0)))
                    .collect();
                let end = pts[pts.len() - 1];
                hold(&mut ed, &mut ws, &pts, 1.0, then.map(|by| (end.0 * by, end.1 * by)));
                let what = format!("{name} from {begun}, {way}, then {then:?}");
                assert_eq!(ed.doc.shapes.len(), 1, "{what}: {}", ws.status);
                assert!(ws.brush_return.is_some(), "{what}: a standard shape");
                let path = ed.doc.edit_path(0).unwrap();
                assert!(path[0].closed && path[0].anchors.len() == 4, "{what}: {}", path[0].anchors.len());
                let (right, left) = (wide(&ed.doc, (1.0, 0.02)), wide(&ed.doc, (-1.0, 0.02)));
                assert!(right > 4.0 && left < 2.2, "{what}: {right} on the right, {left} on the left");
                let b = bezier::bounds(&path);
                let across = if name == "round" { 440.0 } else { 360.0 } * then.unwrap_or(1.0);
                assert!((b.width() - across).abs() < 0.06 * across, "{what}: {}", b.width());
            }
        }
    }
}

#[test]
fn a_held_shape_painted_with_another_brush_keeps_the_pressure_for_later() {
    let (mut ed, mut ws) = setup(SatinBrush::Round);
    let pts: Vec<_> = (0..=200).map(|k| (-30.0 + 0.3 * k as f64, wobble(k), 0.3 + 0.7 * k as f64 / 200.0)).collect();
    hold(&mut ed, &mut ws, &pts, 1.0, None);
    assert_eq!(ed.doc.shapes[0].params.satin_brush, None);
    assert!((wide(&ed.doc, (-1.0, 0.0)) - W).abs() < 0.1, "even");
    assert!(ed.doc.has_pressure(&[0]) && ws.brush.pen);
    // (And a pen that says nothing of it, or a finger, has none.)
    let (mut ed, mut ws) = setup(SatinBrush::Round);
    let pts: Vec<_> = pts.iter().map(|&(x, y, _)| (x, y, 1.0)).collect();
    hold(&mut ed, &mut ws, &pts, 1.0, None);
    assert_eq!(ed.doc.edit_path(0).unwrap()[0].anchors.len(), 2);
    assert!(!ed.doc.has_pressure(&[0]) && !ws.brush.pen);
}

#[test]
fn a_stroke_held_that_isnt_a_standard_shape_keeps_its_pressure() {
    let (mut ed, mut ws) = setup(SatinBrush::Pressure);
    let pts: Vec<_> =
        wave(|_, t| Some(0.2 + 0.8 * t)).into_iter().map(|(x, y, p)| (x, y, p.unwrap())).collect();
    hold(&mut ed, &mut ws, &pts, 1.0, None);
    assert!(ws.brush_return.is_none(), "smoothed, not a standard shape");
    let w = widths(&ed.doc);
    assert!(at(&w, -39.0) < 2.0 && at(&w, 39.0) > 4.4, "{} to {}", at(&w, -39.0), at(&w, 39.0));
}

#[test]
fn lifting_a_pen_before_the_ring_fills_keeps_the_stroke() {
    let (mut ed, mut ws) = setup(SatinBrush::Pressure);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0));
    let mut touches = Touches::default();
    let to = |ws: &Workspace, k: usize| ws.view.to_screen(rect, P::new(-300.0 + 3.0 * k as f64, 10.0 * wobble(k)));
    for k in 0..=200 {
        let phase = if k == 0 { Phase::Began } else { Phase::Moved };
        touches.pen_event(phase, to(&ws, k), k as f64 / 200.0, 0.3 + 0.003 * k as f32, None);
        let input = touches.frame(rect, k as f64 / 200.0, Mods::default());
        ws.brush(&mut ed, &input, rect, &mut Overlay::default(), false);
    }
    // It rests a little, and lifts; then a slow frame, long after.
    touches.pen_event(Phase::Moved, to(&ws, 200), 1.1, 0.9, None);
    let input = touches.frame(rect, 1.1, Mods::default());
    ws.brush(&mut ed, &input, rect, &mut Overlay::default(), false);
    touches.pen_event(Phase::Ended, to(&ws, 200), 1.3, 0.0, None);
    let input = touches.frame(rect, 2.2, Mods::default());
    ws.brush(&mut ed, &input, rect, &mut Overlay::default(), false);
    assert_eq!(ed.doc.shapes.len(), 1);
    assert!(ws.brush_return.is_none(), "the line as it was painted");
}
