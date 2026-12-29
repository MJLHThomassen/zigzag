//! The rows of a shape around objects: how closely it follows them, and
//! several shapes that differ.

use super::*;
use crate::app::tests::double_click;
use crate::commands::Action;
use egui::accesskit::Role;
use egui_kittest::kittest::NodeT;
use zigzag::document::{Document, Fit};

/// Two pairs of circles 14 mm apart, each pair with a shape around it this
/// far from it (mm), following it so closely.
fn two_around(of: [(f64, Fit); 2]) -> Harness<'static, Studio> {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="130mm" viewBox="0 0 100 130">
        <circle id="a_fill" cx="30" cy="30" r="8" fill="#336699"/><circle id="b_fill" cx="60" cy="30" r="8" fill="#336699"/>
        <circle id="c_fill" cx="30" cy="95" r="8" fill="#993333"/><circle id="d_fill" cx="60" cy="95" r="8" fill="#993333"/></svg>"##;
    let mut doc = Document::from_svg(svg, "t", None).unwrap();
    for (pair, (mm, fit)) in [[0, 1], [2, 3]].into_iter().zip(of) {
        // (Each is sewn before its circles: the next two are one further on.)
        let pair = pair.map(|i| if i > 1 { i + 1 } else { i });
        let at = doc.add_shape_around(&pair, mm * 10.0, None, None).unwrap();
        doc.set_around_fit(&[at], Some(fit.joined), Some(fit.smooth)).unwrap();
    }
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    settled(&mut h);
    h
}

fn settled(h: &mut Harness<'_, Studio>) {
    for _ in 0..300 {
        h.run_steps(1);
        if h.state().plan_is_current() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(3);
    assert!(h.state().plan_is_current());
}

/// Each shape around: its distance and gap in mm, and how closely it
/// follows. And how many steps there are to undo.
type State = (Vec<(f64, Option<f64>, Fit)>, usize);

fn state(h: &Harness<'_, Studio>) -> State {
    let doc = &h.state().ed.doc;
    let mm = |units: f64| (units * 10.0).round() / 100.0;
    let all = arounds(h).into_iter().map(|i| doc.arounds(&[i])[0].clone()).map(|a| (mm(a.by), a.gap.map(mm), a.fit));
    (all.collect(), h.state().ed.undo.len())
}

fn arounds(h: &Harness<'_, Studio>) -> Vec<usize> {
    let doc = &h.state().ed.doc;
    (0..doc.shapes.len()).filter(|&i| !doc.arounds(&[i]).is_empty()).collect()
}

/// Select these of the shapes around, the first of them first.
fn select(h: &mut Harness<'_, Studio>, of: &[usize]) {
    let all = arounds(h);
    let of: Vec<usize> = of.iter().map(|&k| all[k]).collect();
    h.state_mut().set_selection(&of);
    settled(h);
}

fn slider(h: &Harness<'_, Studio>, row: &str) -> Rect {
    h.get_all_by_label(row)
        .find(|n| n.accesskit_node().role() == Role::Slider)
        .unwrap_or_else(|| panic!("no {row} slider"))
        .rect()
}

/// Drag `row`'s slider to `to`, from 0 to 1 along it.
fn slide(h: &mut Harness<'_, Studio>, row: &str, to: f32) {
    let r = slider(h, row);
    let along = |t: f32| Pos2::new(r.left() + 4.0 + (r.width() - 8.0) * t, r.center().y);
    h.hover_at(along(0.5));
    h.run_steps(30);
    h.drag_at(along(0.5));
    h.run_steps(2);
    h.hover_at(along(to));
    h.run_steps(2);
    h.drop_at(along(to));
    settled(h);
}

/// Type `text` in `row`'s field.
fn type_in(h: &mut Harness<'_, Studio>, row: &str, text: &str) {
    let beside = slider(h, row);
    let field = h
        .query_all_by_role(Role::SpinButton)
        .map(|n| n.rect())
        .find(|r| (r.center().y - beside.center().y).abs() < 4.0 && r.left() >= beside.left())
        .unwrap_or_else(|| panic!("no field in {row}"));
    press_at(h, field.center());
    h.event(egui::Event::Text(text.into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    settled(h);
}

fn click(h: &mut Harness<'_, Studio>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
    settled(h);
}

const EXACT: Fit = Fit { joined: false, smooth: 0.0 };

/// Two shapes with a Smoothness each, on the slider's steps or off them:
/// selecting both changes neither, and setting it, if only to what the first
/// one has, sets both, as one undo step.
#[test]
fn smoothness_that_differs_is_only_changed_by_setting_it() {
    let smooth = |smooth: f64| (3.0, Fit { joined: true, smooth });
    for (one, other) in [(62.5, 10.0), (33.333, 60.0), (0.0, 12.5)] {
        let mut h = two_around([smooth(one), smooth(other)]);
        let was = state(&h);
        for order in [[0, 1], [1, 0]] {
            select(&mut h, &order);
            h.run_steps(10);
            assert!(!h.state().mid_gesture());
            assert_eq!(state(&h), was, "{one} and {other} selected, {order:?}");
        }
    }
    let mut h = two_around([smooth(62.5), smooth(10.0)]);
    let was = state(&h);
    let set = |h: &mut Harness<'_, Studio>, what: &str| -> f64 {
        let (now, steps) = state(h);
        assert_eq!(steps, was.1 + 1, "{what}: one step");
        assert!(now[0] == now[1], "{what}: {now:?}");
        h.state_mut().run_action(Action::Undo);
        settled(h);
        assert_eq!(state(h), was, "{what}, undone");
        select(h, &[0, 1]);
        now[0].2.smooth
    };
    select(&mut h, &[0, 1]);
    for to in [40.0, 62.5, 10.0] {
        type_in(&mut h, "Smoothness", &to.to_string());
        assert_eq!(set(&mut h, "typed"), to);
    }
    slide(&mut h, "Smoothness", 0.9);
    let to = set(&mut h, "dragged");
    assert!((to - 90.0).abs() < 4.0, "{to}");
    let r = slider(&h, "Smoothness");
    double_click(&mut h, r.right_center() - Vec2::new(20.0, 0.0));
    settled(&mut h);
    assert_eq!(set(&mut h, "double-clicked"), 0.0);
}

/// Set for both, a row changes only what it's for: each keeps a distance of
/// its own. One undo step each.
#[test]
fn shapes_keep_their_own_distance_when_something_else_is_set() {
    let mut h = two_around([(3.0, EXACT), (6.0, EXACT)]);
    let mut steps = state(&h).1;
    let mut was = h.state().ed.doc.xml.clone();
    let mut one_step = |h: &mut Harness<'_, Studio>, what: &str| -> Vec<(Option<f64>, Fit)> {
        let (now, undo) = state(h);
        assert_eq!(undo, steps + 1, "{what}: one step");
        assert_eq!((now[0].0, now[1].0), (3.0, 6.0), "{what}");
        assert!((now[0].1, now[0].2) == (now[1].1, now[1].2), "{what}: {now:?}");
        // Back, and on again.
        let xml = h.state().ed.doc.xml.clone();
        h.state_mut().run_action(Action::Undo);
        settled(h);
        assert_eq!(h.state().ed.doc.xml, was, "{what}, undone");
        h.state_mut().run_action(Action::Redo);
        settled(h);
        assert_eq!(h.state().ed.doc.xml, xml, "{what}, redone");
        select(h, &[0, 1]);
        (steps, was) = (state(h).1, xml);
        now.into_iter().map(|a| (a.1, a.2)).collect()
    };
    select(&mut h, &[0, 1]);
    click(&mut h, "Cut out");
    assert_eq!(one_step(&mut h, "Cut out")[0], (Some(1.0), EXACT));
    slide(&mut h, "Gap", 0.2);
    let gap = one_step(&mut h, "Gap")[0].0;
    assert!(gap.is_some_and(|g| g > 1.0 && g < 2.9), "{gap:?}");
    click(&mut h, "Joined");
    assert_eq!(one_step(&mut h, "Joined")[0], (gap, Fit { joined: true, smooth: 0.0 }));
    slide(&mut h, "Smoothness", 0.6);
    let (with, fit) = one_step(&mut h, "Smoothness")[0];
    assert!(with == gap && fit.joined && (fit.smooth - 60.0).abs() < 4.0, "{with:?} {fit:?}");
}

/// Pieces is there while there are pieces to join, or once they're joined:
/// not for one outline round everything. It doesn't come or go under the
/// pointer.
#[test]
fn pieces_is_there_only_with_pieces_to_join() {
    let rows = |h: &Harness<'_, Studio>| ["Pieces", "Smoothness"].map(|row| h.query_all_by_label(row).count() > 0);
    // 14 mm between them: one outline from 7 mm out.
    let mut h = two_around([(3.0, EXACT), (9.0, EXACT)]);
    select(&mut h, &[0]);
    assert_eq!(rows(&h), [true, true], "two pieces");
    select(&mut h, &[1]);
    assert_eq!(rows(&h), [false, true], "one");
    select(&mut h, &[1, 0]);
    assert_eq!(rows(&h), [true, true], "two of one of them");
    // Dragged until they meet: gone once it's let go.
    select(&mut h, &[0]);
    let r = slider(&h, "Distance");
    let along = |t: f32| Pos2::new(r.left() + 4.0 + (r.width() - 8.0) * t, r.center().y);
    h.hover_at(along(0.5));
    h.run_steps(30);
    h.drag_at(along(0.5));
    h.run_steps(2);
    h.hover_at(along(0.95));
    h.run_steps(3);
    assert!(h.state().ws.around.is_some(), "held");
    assert_eq!((rows(&h), slider(&h, "Distance")), ([true, true], r), "nothing moves under the pointer");
    h.drop_at(along(0.95));
    settled(&mut h);
    assert!(state(&h).0[0].0 > 7.0, "{:?}", state(&h));
    assert_eq!(rows(&h), [false, true]);
    // Joined already: there to be set back.
    let i = arounds(&h)[1];
    h.state_mut().ed.doc.set_around_fit(&[i], Some(true), None).unwrap();
    select(&mut h, &[1]);
    assert_eq!(rows(&h), [true, true], "joined");
}
