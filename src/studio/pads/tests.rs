use super::*;
use crate::commands::Action;
use crate::app::Studio;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use zigzag::document::Document;

/// The window with ovals selected, 6 mm wide and 9 mm tall, their ids saying
/// how they're sewn.
fn window(ids: &[&str], compact: bool) -> Harness<'static, Studio> {
    let ovals: String = ids
        .iter()
        .enumerate()
        .map(|(k, id)| format!(r##"<ellipse id="{id}" fill="#222" cx="{}" cy="12" rx="3" ry="4.5"/>"##, 8 + 10 * k))
        .collect();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">{ovals}</svg>"#
    );
    use crate::dock::{ALL, PanelId};
    let mut s = Studio::with_file(None, None);
    s.prefs.compact = compact;
    for p in ALL {
        s.dock.hidden[p.index()] = p != PanelId::Stitch;
        s.dock.tab_of[p.index()] = None;
    }
    let mut h = Harness::builder()
        .with_size(Vec2::new(968.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    h.state_mut().set_document(Document::from_svg(&svg, "eyes", None).unwrap());
    h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(700.0);
    let all: Vec<usize> = (0..ids.len()).collect();
    h.state_mut().set_selection(&all);
    h.run_steps(20);
    h
}

fn pads(h: &Harness<'_, Studio>, i: usize) -> u8 {
    h.state().ed.doc.shapes[i].params.satin_pads()
}

fn stitches(h: &Harness<'_, Studio>) -> usize {
    h.state().ed.design.blocks.iter().flat_map(|b| &b.runs).map(|r| r.pts.len()).sum()
}

fn open(h: &mut Harness<'_, Studio>) {
    h.state_mut().run_action(Action::Layers3d);
    h.run_steps(20);
    assert!(h.state().previewing());
}

fn press(h: &mut Harness<'_, Studio>, button: &str) {
    h.get_by_role_and_label(Role::Button, button).click();
    h.run_steps(20);
    assert!(!h.state().previewing());
}

fn choose(h: &mut Harness<'_, Studio>, layers: &str) {
    h.get_by_role_and_label(Role::Tab, layers).click();
    h.run_steps(20);
}

/// Nothing of it is in the Stitch panel, on or off: the Stitch menu opens
/// its window, which shows two layers on the canvas straight away.
#[test]
fn the_window_puts_layers_under_every_satin_selected() {
    for compact in [false, true] {
        let mut h = window(&["a_satin", "b_satin"], compact);
        let flat = stitches(&h);
        assert_eq!(h.state().action_checked(Action::Layers3d), Some(false));
        open(&mut h);
        assert_eq!([pads(&h, 0), pads(&h, 1)], [2, 2]);
        assert!(stitches(&h) > flat, "previewed");
        for (label, now) in [("3", 3), ("Off", 0), ("1", 1)] {
            choose(&mut h, label);
            assert_eq!([pads(&h, 0), pads(&h, 1)], [now, now], "{label}");
        }
        press(&mut h, "OK");
        assert_eq!([pads(&h, 0), pads(&h, 1)], [1, 1]);
        assert_eq!(h.state().sel_indices(), [0, 1]);
        assert_eq!(h.state().action_checked(Action::Layers3d), Some(true));
        for label in ["3D layers", "3D Layers", "Step", "Show layer outlines"] {
            assert!(h.query_by_label(label).is_none(), "{label} is in the panel");
        }
        // One step to undo, and to do again.
        h.state_mut().run_action(Action::Undo);
        h.run_steps(20);
        assert_eq!(([pads(&h, 0), pads(&h, 1)], stitches(&h)), ([0, 0], flat));
        h.state_mut().run_action(Action::Redo);
        h.run_steps(20);
        assert_eq!([pads(&h, 0), pads(&h, 1)], [1, 1]);
        // And off again, from the same window.
        open(&mut h);
        choose(&mut h, "Off");
        press(&mut h, "OK");
        assert_eq!(([pads(&h, 0), pads(&h, 1)], stitches(&h)), ([0, 0], flat));
        assert!(!h.state().ed.doc.to_svg().unwrap().contains("pads="));
    }
}

#[test]
fn cancel_puts_the_satin_back() {
    let mut h = window(&["a_satin", "b_satin_pads=3"], false);
    let (was, sewn) = (h.state().ed.doc.to_svg().unwrap(), stitches(&h));
    open(&mut h);
    choose(&mut h, "1");
    press(&mut h, "Cancel");
    assert_eq!((h.state().ed.doc.to_svg().unwrap(), stitches(&h)), (was.clone(), sewn));
    open(&mut h);
    h.key_press(Key::Escape);
    h.run_steps(20);
    assert!(!h.state().previewing());
    assert_eq!(h.state().ed.doc.to_svg().unwrap(), was);
    assert!(!h.state().action_enabled(Action::Undo), "nothing was changed");
}

/// Looked at and left as it was, it isn't a change.
#[test]
fn ok_without_a_change_is_no_undo_step() {
    let mut h = window(&["a_satin_pads=2"], false);
    open(&mut h);
    press(&mut h, "OK");
    assert_eq!(pads(&h, 0), 2);
    assert!(!h.state().action_enabled(Action::Undo));
}

/// With some that have it and some that don't, the window gives it to the
/// rest and leaves how many the others have, until a number is chosen.
#[test]
fn a_mixed_selection_keeps_its_own() {
    let mut h = window(&["a_satin", "b_satin_pads=1_padstep=80"], false);
    open(&mut h);
    assert_eq!([pads(&h, 0), pads(&h, 1)], [2, 1]);
    choose(&mut h, "3");
    press(&mut h, "OK");
    assert_eq!([pads(&h, 0), pads(&h, 1)], [3, 3]);
    let step = |h: &Harness<'_, Studio>, i: usize| h.state().ed.doc.shapes[i].params.pad_step_pct();
    assert_eq!([step(&h, 0), step(&h, 1)], [66.0, 80.0], "only what was changed is shared");
}

/// A satin so wide it's sewn as a fill gets no layers, and the menu item
/// can't be chosen; nor when that note about it is ignored. Nor for what
/// isn't a satin.
#[test]
fn a_satin_sewn_as_a_fill_takes_no_layers() {
    let nose = r##"<path id="nose_satin_pads=2" fill="#222" d="M12 13H28C31 14 30 19 28 21L23 26C21 27.5 19 27.5 17 26L12 21C10 19 9 14 12 13Z"/>"##;
    for id in ["nose_satin_pads=2", "nose_satin", "nose_fill"] {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">{}</svg>"#,
            nose.replace("nose_satin_pads=2", id)
        );
        let mut h = window(&["a_satin"], false);
        h.state_mut().set_document(Document::from_svg(&svg, "nose", None).unwrap());
        h.state_mut().set_selection(&[0]);
        h.run_steps(20);
        assert!(!h.state().action_enabled(Action::Layers3d), "{id}");
        let issues = h.state().ed.issues.clone();
        h.state_mut().ignore_issues(&issues);
        h.run_steps(20);
        assert!(h.state().ed.issues.is_empty());
        assert!(!h.state().action_enabled(Action::Layers3d), "{id}, ignored");
    }
}

#[test]
fn it_says_when_one_does_not_fit() {
    let mut h = window(&["a_satin_pads=2"], false);
    open(&mut h);
    assert!(h.query_by_label_contains("layers fit").is_none());
    // 6 mm × 0.5³ is under a millimeter.
    let mut h = window(&["a_satin_pads=3_padstep=50"], false);
    open(&mut h);
    h.get_by_label_contains("2 of 3 layers fit");
}

/// The angle is theirs alone: at 0 they lie as the satin does, and a file
/// keeps what's set.
#[test]
fn the_angle_of_the_layers_can_be_set() {
    let h = window(&["a_satin_pads=2"], false);
    assert_eq!(h.state().ed.doc.shapes[0].params.pad_angle_deg(), 45.0);
    let points = |id: &str| -> Vec<zigzag::geom::P> {
        window(&[id], false).state().ed.design.blocks.iter().flat_map(|b| &b.runs).flat_map(|r| r.pts.clone()).collect()
    };
    let (crossed, straight) = (points("a_satin_pads=2"), points("a_satin_pads=2_padangle=0"));
    assert_ne!(crossed, straight);
    // The satin itself, sewn last, is the same.
    assert_eq!(crossed[crossed.len() - 40..], straight[straight.len() - 40..]);
    let h = window(&["a_satin_pads=2_padangle=30"], false);
    assert_eq!(h.state().ed.doc.shapes[0].params.pad_angle_deg(), 30.0);
    assert!(h.state().ed.doc.to_svg().unwrap().contains("padangle=30"));
}

#[test]
fn the_outlines_on_the_canvas_are_the_layers_sewn() {
    let mut h = window(&["a_satin_pads=2"], false);
    let info = h.state().ws.satin_info(&h.state().ed, 0);
    assert_eq!((info.pads.len(), info.pads_fit), (2, 3));
    assert!(info.pad_rows.is_empty());
    assert!(h.state().ws.view_tools.pad_outlines);
    open(&mut h);
    // In the window, with how their stitches lie: one's to one side, the
    // other's to the other.
    let info = h.state().ws.satin_info(&h.state().ed, 0);
    let slants = |way: f64| {
        let to_it = |(a, b): &&(zigzag::geom::P, zigzag::geom::P)| (b.y - a.y) * (b.x - a.x).signum() * way > 1.0;
        info.pad_rows.iter().filter(to_it).count()
    };
    assert!(slants(1.0) > 3 && slants(-1.0) > 3);
    h.get_by_label("Show layer outlines").click();
    h.run_steps(4);
    assert!(!h.state().ws.view_tools.pad_outlines);
    press(&mut h, "OK");
    assert!(h.state().ws.satin_info(&h.state().ed, 0).pad_rows.is_empty());
}

/// Dragged off the satin by its picture, it changes nothing under it.
#[test]
fn the_window_can_be_moved_out_of_the_way() {
    let mut h = window(&["a_satin_pads=2"], false);
    open(&mut h);
    let at = |h: &Harness<'_, Studio>| h.get_by_role(Role::Image).rect();
    let was = h.state().ed.doc.shapes[0].params.clone();
    let (home, by) = (at(&h), Vec2::new(-90.0, 200.0));
    h.hover_at(home.center());
    h.run_steps(1);
    h.drag_at(home.center());
    h.run_steps(1);
    for k in 1..=4 {
        h.hover_at(home.center() + by * (k as f32 / 4.0));
        h.run_steps(1);
    }
    h.drop_at(home.center() + by);
    h.run_steps(4);
    assert!((at(&h).min - home.min - by).length() < 2.0, "{home:?} -> {:?}", at(&h));
    assert!(h.state().previewing());
    assert_eq!(h.state().ed.doc.shapes[0].params, was);
}

#[test]
fn cancel_preserves_the_entire_selection() {
    let mut h = window(&["a_satin", "b_fill"], false);
    let before = h.state().sel_indices();
    assert_eq!(before.len(), 2);
    open(&mut h);
    press(&mut h, "Cancel");
    assert_eq!(h.state().sel_indices(), before);
}
