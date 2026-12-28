use super::*;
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

#[test]
fn the_row_puts_padding_under_every_satin_selected() {
    for compact in [false, true] {
        let mut h = window(&["a_satin", "b_satin_pads=1"], compact);
        assert!(h.query_by_label("Show layer outlines").is_none(), "different: nothing of one's own");
        for (label, now) in [("2", 2), ("3", 3), ("1", 1)] {
            h.get_by_role_and_label(Role::Tab, label).click();
            h.run_steps(20);
            assert_eq!([pads(&h, 0), pads(&h, 1)], [now, now], "{label}");
            h.get_by_label("Show layer outlines");
        }
        let raised = stitches(&h);
        // (Undone in one step for both.)
        h.get_by_role_and_label(Role::Tab, "Off").click();
        h.run_steps(20);
        assert_eq!([pads(&h, 0), pads(&h, 1)], [0, 0]);
        assert!(stitches(&h) < raised);
        assert!(h.query_by_label("Show layer outlines").is_none(), "no picture while it's off");
        assert!(!h.state().ed.doc.to_svg().unwrap().contains("pads="));
    }
}

#[test]
fn it_says_how_big_they_are_and_when_one_does_not_fit() {
    let h = window(&["a_satin_pads=2"], false);
    assert!(h.query_all_by_label("Layers: 66 %, 44 % of its size").count() > 0);
    // 6 mm × 0.5³ is under a millimeter.
    let h = window(&["a_satin_pads=3_padstep=50"], false);
    h.get_by_label_contains("2 of 3 layers fit");
}

/// The angle is theirs alone: at 0 they lie as the satin does, and a file
/// keeps what's set.
#[test]
fn the_angle_of_the_layers_can_be_set() {
    let h = window(&["a_satin_pads=2"], false);
    assert_eq!(h.state().ed.doc.shapes[0].params.pad_angle_deg(), 45.0);
    assert!(h.query_all_by_label("Angle").count() > 0);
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
    assert!(h.state().ws.view_tools.pad_outlines);
    h.get_by_label("Show layer outlines").click();
    h.run_steps(4);
    assert!(!h.state().ws.view_tools.pad_outlines);
}
