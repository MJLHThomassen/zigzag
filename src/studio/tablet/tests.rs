use crate::app::{Studio, Tool};
use eframe::egui::{Event, Key, PointerButton, Pos2, TouchDeviceId, TouchId, TouchPhase, Vec2};
use egui_kittest::{Harness, kittest::Queryable};
use zigzag::stitch::{pressure::Recording, satin::SatinBrush};

fn harness() -> Harness<'static, Studio> {
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
    h.run_steps(3);
    h.key_press(Key::B);
    h.run_steps(2);
    assert_eq!(h.state().ws.tool, Tool::Brush);
    h
}

/// One frame, with everything that came since the last.
fn frame(h: &mut Harness<'_, Studio>, events: impl IntoIterator<Item = Event>) {
    h.input_mut().events.extend(events);
    h.step();
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }
}

/// What the window library makes of a Windows pen: a touch with its force,
/// and the pointer it stands in for.
fn windows(phase: TouchPhase, pos: Pos2, force: Option<f32>) -> Vec<Event> {
    let touch = Event::Touch { device_id: TouchDeviceId(1), id: TouchId(7), phase, pos, force };
    let mut events = vec![touch, Event::PointerMoved(pos)];
    match phase {
        TouchPhase::Start => events.push(button(pos, true)),
        TouchPhase::End => events.extend([button(pos, false), Event::PointerGone]),
        _ => {}
    }
    events
}

/// A stroke to the right from `from`, `n` places, four to a frame, pressed
/// as `force` says at each (0 to 1 of the way along).
fn stroke(h: &mut Harness<'_, Studio>, from: Pos2, n: usize, force: impl Fn(f32) -> Option<f32>) -> Pos2 {
    let at = |k: usize| from + Vec2::new(5.0 * k as f32, 0.0);
    let said = |k: usize| force(k as f32 / n as f32);
    frame(h, windows(TouchPhase::Start, at(0), said(0)));
    for four in (1..=n).collect::<Vec<_>>().chunks(4) {
        frame(h, four.iter().flat_map(|&k| windows(TouchPhase::Move, at(k), said(k))));
    }
    frame(h, windows(TouchPhase::End, at(n), None));
    h.run_steps(2);
    at(n)
}

/// How hard the last line painted was pressed, where a pen said so.
fn pressed(h: &Harness<'_, Studio>) -> Option<Recording> {
    h.state().ed.doc.shapes.last().unwrap().pressure.as_ref()?.line(0).cloned()
}

/// How far the first line painted goes across and down, on the screen.
fn size(h: &Harness<'_, Studio>) -> (f64, f64) {
    let (b, px) = (h.state().art_bounds(&[0]), h.state().ws.view.scale as f64 / 10.0);
    ((b.max.x - b.min.x) * px, (b.max.y - b.min.y) * px)
}

#[test]
fn a_windows_pens_pressure_is_kept_along_the_line_and_offers_the_brush() {
    let mut h = harness();
    assert!(!h.state().ws.brush.pen && !h.state().prefs.pen_pressure);
    let c = h.state().ws.canvas_rect.center();
    stroke(&mut h, c - Vec2::new(100.0, 0.0), 40, |t| Some(0.2 + 0.7 * t));
    let r = pressed(&h).expect("a pen's");
    assert!(r.at(0.05) < 0.4 && (r.at(0.5) - 0.55).abs() < 0.1, "{} {}", r.at(0.05), r.at(0.5));
    // (It lifted with no force: the line ends as hard as it was.)
    assert!(r.at(1.0) > 0.75, "{}", r.at(1.0));
    assert!(h.state().ws.brush.pen, "the bar offers Pressure");
    assert!(h.state().prefs.pen_pressure, "and will when ZigZag next opens");
    // Chosen there, the next one sews as wide as it's pressed.
    h.state_mut().ed.set_selection(&[]);
    h.run_steps(3);
    h.get_by_label("Brush style").click();
    h.run_steps(4);
    h.get_by_label("Pressure").click();
    h.run_steps(4);
    assert_eq!(h.state().ws.brush.nib, SatinBrush::Pressure);
    stroke(&mut h, c + Vec2::new(-100.0, 80.0), 40, |t| Some(0.2 + 0.7 * t));
    assert_eq!(h.state().ed.doc.shapes.len(), 2);
    let rails = zigzag::design::satin_rails(h.state().ed.doc.shapes.last().unwrap()).remove(0).unwrap();
    let wide = |k: usize| rails.a[k].dist(rails.b[k]);
    assert!(wide(0) < 0.6 * wide(rails.a.len() - 1));
}

#[test]
fn a_mouse_and_a_finger_that_say_nothing_paint_as_ever() {
    let mut h = harness();
    let c = h.state().ws.canvas_rect.center();
    stroke(&mut h, c - Vec2::new(100.0, 0.0), 40, |_| None);
    assert!(pressed(&h).is_none());
    // (Nor does a pen without a sensor, which always says the same.)
    stroke(&mut h, c - Vec2::new(100.0, 60.0), 40, |_| Some(0.5));
    assert!(pressed(&h).is_none());
    let from = c + Vec2::new(-100.0, 60.0);
    frame(&mut h, [Event::PointerMoved(from), button(from, true)]);
    for k in 1..=20 {
        frame(&mut h, [Event::PointerMoved(from + Vec2::new(10.0 * k as f32, 0.0))]);
    }
    frame(&mut h, [button(from + Vec2::new(200.0, 0.0), false)]);
    h.run_steps(2);
    assert_eq!(h.state().ed.doc.shapes.len(), 3);
    assert!(pressed(&h).is_none());
    assert!(!h.state().ws.brush.pen && !h.state().prefs.pen_pressure);
}

#[test]
fn a_flick_reaches_where_the_pen_lifted() {
    let mut h = harness();
    let c = h.state().ws.canvas_rect.center();
    let at = |k: usize| c + Vec2::new(12.0 * k as f32, 0.0);
    frame(&mut h, windows(TouchPhase::Start, at(0), Some(0.3)));
    frame(&mut h, (1..=3).flat_map(|k| windows(TouchPhase::Move, at(k), Some(0.3 + 0.1 * k as f32))));
    // (Most of it between one frame and the next, lift and all.)
    let mut last: Vec<Event> = (4..=15).flat_map(|k| windows(TouchPhase::Move, at(k), Some(0.7))).collect();
    last.extend(windows(TouchPhase::End, at(15), None));
    frame(&mut h, last);
    h.run_steps(2);
    let (across, _) = size(&h);
    // (With half the satin's width at each end.)
    assert!((180.0..200.0).contains(&across), "{across}");
}

#[test]
fn a_stroke_begun_as_the_last_one_ended_isnt_joined_to_it() {
    let mut h = harness();
    let c = h.state().ws.canvas_rect.center();
    let at = |k: usize| c + Vec2::new(-200.0 + 8.0 * k as f32, 0.0);
    let far = c + Vec2::new(150.0, 150.0);
    frame(&mut h, windows(TouchPhase::Start, at(0), Some(0.3)));
    for k in 1..=10 {
        frame(&mut h, windows(TouchPhase::Move, at(k), Some(0.3 + 0.05 * k as f32)));
    }
    // (A slow frame: lifted, and down again elsewhere.)
    let mut both = windows(TouchPhase::End, at(10), None);
    both.extend(windows(TouchPhase::Start, far, Some(0.4)));
    both.extend(windows(TouchPhase::Move, far + Vec2::new(2.0, 0.0), Some(0.5)));
    frame(&mut h, both);
    let (across, down) = size(&h);
    assert!(across < 100.0 && down < 20.0, "it ends where it lifted: {across} by {down}");
}

/// Held still where it ends, a pen's stroke becomes a clean shape that is
/// as wide as it was pressed, and goes to Direct Selection to resize.
#[test]
fn a_square_held_with_a_pen_keeps_its_pressure_when_its_resized() {
    let mut h = harness();
    h.state_mut().ws.brush.nib = SatinBrush::Pressure;
    let c = h.state().ws.canvas_rect.center();
    let corners = [(-80.0, -80.0), (80.0, -80.0), (80.0, 80.0), (-80.0, 80.0), (-80.0, -80.0)];
    let mut pts = vec![];
    for w in corners.windows(2) {
        pts.extend((0..20).map(|k| {
            let t = k as f32 / 20.0;
            c + Vec2::new(w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t)
        }));
    }
    // (Hard on the right, light on the left.)
    let force = |p: Pos2| Some(0.5 + (p.x - c.x) / 200.0);
    frame(&mut h, windows(TouchPhase::Start, pts[0], force(pts[0])));
    for p in &pts[1..] {
        frame(&mut h, windows(TouchPhase::Move, *p, force(*p)));
    }
    let end = pts[pts.len() - 1];
    for _ in 0..60 {
        frame(&mut h, windows(TouchPhase::Move, end, Some(1.0)));
    }
    frame(&mut h, windows(TouchPhase::End, end, None));
    h.run_steps(3);
    assert_eq!(h.state().ws.tool, Tool::Direct, "the hold made a shape");
    let wide = |h: &Harness<'_, Studio>, right: bool| {
        let r = zigzag::design::satin_rails(&h.state().ed.doc.shapes[0]).remove(0).unwrap();
        // (Halfway down that side: at a corner the stitches fan.)
        let m = h.state().art_bounds(&[0]).center();
        let off = |(a, b): &(&zigzag::geom::P, &zigzag::geom::P)| ((a.y + b.y) / 2.0 - m.y).abs();
        let side = |(a, b): &(&zigzag::geom::P, &zigzag::geom::P)| ((a.x + b.x) / 2.0 > m.x) == right;
        let (a, b) = r.a.iter().zip(&r.b).filter(side).min_by(|p, q| off(p).total_cmp(&off(q))).unwrap();
        a.dist(*b)
    };
    let (right, left) = (wide(&h, true), wide(&h, false));
    assert!(left < 0.7 * right, "{left} and {right}");
    // Its box's corner dragged out: the same, larger.
    let across = size(&h).0;
    let b = h.state().art_bounds(&[0]);
    let at = |p| h.state().ws.view.to_screen(h.state().ws.canvas_rect, p);
    let corner = at(b.max);
    frame(&mut h, [Event::PointerMoved(corner)]);
    frame(&mut h, [button(corner, true)]);
    for k in 1..=10 {
        frame(&mut h, [Event::PointerMoved(corner + Vec2::splat(6.0 * k as f32))]);
    }
    frame(&mut h, [button(corner + Vec2::splat(60.0), false)]);
    h.run_steps(3);
    assert!(size(&h).0 > across + 30.0, "{} from {across}", size(&h).0);
    assert!(wide(&h, false) < 0.7 * wide(&h, true), "{} and {}", wide(&h, false), wide(&h, true));
}

/// A Mac's pen: its pressure comes from AppKit, and the window library's
/// move after it says only where.
#[cfg(target_os = "macos")]
#[test]
fn a_mac_pens_pressure_goes_with_the_move_it_came_with() {
    use super::{Said, mac};
    let mut h = harness();
    let zoom = h.ctx.zoom_factor();
    let c = h.state().ws.canvas_rect.center();
    let at = |k: usize| c + Vec2::new(-100.0 + 5.0 * k as f32, 0.0);
    let hear = |k: usize, p: f32, lifted| mac::keep(at(k) * zoom, Said { pressure: Some(p), lifted });
    // (One from another window, a save panel's say, is nobody's here.)
    mac::keep(Pos2::new(-500.0, -500.0), Said { pressure: Some(1.0), lifted: false });
    hear(0, 0.2, false);
    frame(&mut h, [Event::PointerMoved(at(0)), button(at(0), true)]);
    for k in (1..=40).step_by(4) {
        for k in k..k + 4 {
            hear(k, 0.2 + 0.7 * k as f32 / 40.0, false);
        }
        frame(&mut h, (k..k + 4).map(|k| Event::PointerMoved(at(k))));
    }
    hear(40, 0.0, true);
    frame(&mut h, [Event::PointerMoved(at(40)), button(at(40), false)]);
    h.run_steps(2);
    let r = pressed(&h).expect("a pen's");
    assert!(r.at(0.05) < 0.4 && (r.at(0.5) - 0.55).abs() < 0.1 && r.at(1.0) > 0.75);
    // A mouse after it, over the same places, is a mouse.
    frame(&mut h, [Event::PointerMoved(at(0)), button(at(0), true)]);
    for k in 1..=40 {
        frame(&mut h, [Event::PointerMoved(at(k))]);
    }
    frame(&mut h, [button(at(40), false)]);
    h.run_steps(2);
    assert_eq!(h.state().ed.doc.shapes.len(), 2);
    assert!(pressed(&h).is_none());
}

/// The brush's bar offers Pressure from the start where a pen has painted
/// before.
#[test]
fn a_pen_that_painted_before_is_remembered() {
    let mut h = harness();
    h.state_mut().prefs.pen_pressure = true;
    h.state_mut().apply_prefs();
    assert!(h.state().ws.brush.pen);
}
