// SVG distances are in mm, plan coordinates are in tenths of a mm.
use zigzag_core::{document::Document, hoop::Hoop, params::Kind, stitch::satin};

fn doc(body: &str) -> Document {
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">{body}</svg>"#);
    let mut d = Document::from_svg(&svg, "test", None).unwrap();
    d.settings.set_hoop(Hoop::rect(100., 100.), None);
    d
}

fn reopen(d: &Document) -> Document {
    Document::from_svg(&d.to_svg().unwrap(), "test", None).unwrap()
}

#[test]
fn a_stop_after_the_last_edge_stays_after_an_intervening_object() {
    let mut d = doc(r#"
        <path id="edge1_run" d="M20 20H80V80" stroke="blue" fill="none"/>
        <path id="separate_run" d="M5 5H90" stroke="blue" fill="none"/>
        <path id="edge2_run_stop" d="M80 80H20V20" stroke="blue" fill="none"/>
        <path id="after_run" d="M5 95H90" stroke="blue" fill="none"/>"#);
    d.settings.group_colors = false;
    assert_eq!(d.plan().block_shapes, [vec![0, 1, 2], vec![3]]);
    assert!(d.make_filled_shape(&[0, 2]).is_err());
    assert_eq!(d.plan().block_shapes, [vec![0, 1, 2], vec![3]]);
}

fn center_count(d: &Document, bg: usize) -> usize {
    d.plan().shape_stitches(bg).iter().flatten()
        .filter(|p| p.x.abs() < 105. && p.y.abs() < 105.)
        .count()
}

#[test]
fn fill_conversion_keeps_an_excluded_stroke_out() {
    let mut d = doc(r#"<path id="line_run" d="M25 25H75V75H25Z" stroke="black" fill="none"/>"#);
    let bg = d.add_background(50., 30.).unwrap();
    d.set_background_linked(1, false).unwrap();
    assert_eq!(d.background_linked(1), Some(false));
    assert!(center_count(&d, bg) > 0);
    let (made, _) = d.make_filled_shape(&[1]).unwrap();
    d.follow_links().unwrap();
    let saved = reopen(&d);
    let state = |doc: &Document| (doc.background_linked(made[0]), center_count(doc, bg));
    let (now, opened) = (state(&d), state(&saved));
    assert!(now.0 == Some(false) && opened.0 == Some(false) && now.1 > 0 && opened.1 > 0,
        "link and center stitch count after conversion {now:?}, reopened {opened:?}");
}

#[test]
fn converting_excluded_edges_preserves_a_locked_background() {
    let mut d = doc(r#"
        <path id="first_run" d="M25 25H75V75" stroke="black" fill="none"/>
        <path id="second_run" d="M75 75H25V25" stroke="black" fill="none"/>"#);
    let bg = d.add_background(50., 30.).unwrap();
    d.link_to_background(&[1, 2], false).unwrap();
    d.shapes[bg].params.lock = Some(true);
    let (made, _) = d.make_filled_shape(&[1, 2]).unwrap();
    assert!(d.shapes[bg].params.locked());
    assert_eq!(d.background_linked(made[0]), Some(false));
    assert!(d.set_background_linked(made[0], true).is_err());
}

#[test]
fn removing_overlaps_still_cuts_dense_backgrounds_after_unlink() {
    let mut d = doc(r#"<rect id="block_fill" x="35" y="35" width="30" height="30" fill="red"/>"#);
    let bg = d.add_background(50., 30.).unwrap();
    d.set_background_linked(1, false).unwrap();
    assert!(d.settings.remove_overlaps);
    assert!(center_count(&d, bg) > 0);
    for kind in [Kind::Fill, Kind::Contour] {
        d.shapes[bg].params.kind = Some(kind);
        d.settings.remove_overlaps = true;
        assert_eq!(d.background_linked(1), Some(false));
        assert_eq!(center_count(&d, bg), 0);
        d.settings.remove_overlaps = false;
        assert!(center_count(&d, bg) > 0);
    }
}

#[test]
fn resizing_a_satin_keeps_peak_pressure_at_the_corner() {
    let mut d = doc(r#"<path id="ink_satin_w=4_nib=pressure" fill="none" stroke="blue"
        d="M20 20H50V50" data-zigzag-pressure="0,0.25 0.5,1 1,0.25"/>"#);
    let strength = |d: &Document, t| d.shapes[0].pressure.as_ref().unwrap().line(0).unwrap().at(t);
    assert!(strength(&d, 0.5) > 0.99);
    let mut by_points = d.clone();
    d.transform(&[0], [2., 0., 0., 1., 0., 0.]).unwrap();
    by_points.set_moved_path(0, &d.edit_path(0).unwrap()).unwrap();
    let corner = 2. / 3.;
    assert!(strength(&by_points, corner) > 0.99);
    let actual = strength(&d, corner);
    assert!((actual - strength(&by_points, corner)).abs() < 0.01, "pressure at the corner is {actual}");
    assert!(strength(&reopen(&d), corner) > 0.99);
}

#[test]
fn no_room_for_any_padding_preserves_the_normal_underlay() {
    let mut d = doc(r#"<path id="line_satin_w=1.6" d="M20 50H80" stroke="black" fill="none"/>"#);
    let before = d.plan().stitch_count();
    let rails = zigzag_core::design::satin_rails(&d.shapes[0]);
    assert!(satin::paddings(rails[0].as_ref().unwrap(), 2, 0.5).is_empty());
    d.shapes[0].params.pads = Some(2);
    d.shapes[0].params.pad_step = Some(50.);
    assert_eq!(d.plan().stitch_count(), before);
}

fn assert_horizontal_mirror_preserves_top(mut d: Document) {
    let original = d.plan().shape_stitches(0);
    let before = d.plan().bounds().min.y / 10.;
    d.transform(&[0], [-1., 0., 0., 1., 0., 0.]).unwrap();
    let after = d.plan().bounds().min.y / 10.;
    assert!((before - after).abs() < 0.1, "top went from {before} to {after} mm");
    let mut saved = reopen(&d);
    assert_eq!(saved.plan().shape_stitches(0), d.plan().shape_stitches(0));
    saved.transform(&[0], [-1., 0., 0., 1., 0., 0.]).unwrap();
    assert_eq!(saved.plan().shape_stitches(0), original);
}

#[test]
fn mixed_blanket_mirrors_open_prongs() {
    assert_horizontal_mirror_preserves_top(doc(r#"<path id="line_blanket_prongs=v_prongside=outside"
        fill="none" stroke="red" stroke-width="0.2" d="M40 25H60 M40 60H60V80H40Z"/>"#));
}

#[test]
fn reflected_standalone_closed_blanket_keeps_its_side() {
    assert_horizontal_mirror_preserves_top(doc(r#"<path id="line_blanket" fill="none"
        stroke="red" stroke-width="0.2" d="M40 40H60V60H40Z"/>"#));
}

// Use the same SVG generator as the Cross tab, with two adjacent color regions.
fn review_grid() -> String {
    let colors = vec![[255, 0, 0], [0, 0, 255]];
    let cells = (0..200).map(|k| Some(colors[(k % 20) / 10])).collect();
    zigzag_core::trace::cross::Crossed {
        cols: 20,
        rows: 10,
        cell_mm: 2.,
        times: 1,
        wanted: 2,
        colors,
        left_out: vec![],
        cells,
    }
    .svg()
}

fn replace_crosses(d: &mut Document, id: Option<&str>) -> Vec<usize> {
    let saved = zigzag_core::document::SavedTrace {
        original: "data:image/png;base64,YQ==".into(),
        mask: None,
        settings: "v=1".into(),
    };
    let added = d.add_svg(&review_grid(), Default::default()).unwrap();
    d.keep_trace_of(&added, [0., 0., 1., 1.], saved, id).unwrap()
}

#[test]
fn release_review_retracing_keeps_background_exclusion() {
    let mut d = Document::empty();
    let items = replace_crosses(&mut d, None);
    let id = d.trace_id(items[0]).unwrap().to_owned();
    d.add_background(50., 30.).unwrap();
    let src = d.trace_members(&id);
    d.link_to_background(&src, false).unwrap();
    assert!(src.iter().all(|&i| d.background_linked(i) == Some(false)));
    let new = replace_crosses(&mut d, Some(&id));
    d.follow_links().unwrap();
    let linked = new.iter().map(|&i| d.background_linked(i)).collect::<Vec<_>>();
    assert_eq!(linked, vec![Some(false); 2]);
}

#[test]
fn release_review_retracing_keeps_surround() {
    let mut d = Document::empty();
    let items = replace_crosses(&mut d, None);
    let id = d.trace_id(items[0]).unwrap().to_owned();
    let surround = d.add_shape_around(&items, 30., None, None).unwrap();
    let uid = d.shapes[surround].uid;
    assert_eq!(d.linked_to(&[surround])[0].1.len(), 2);
    let new = replace_crosses(&mut d, Some(&id));
    let i = d.shapes.iter().position(|s| s.uid == uid).unwrap();
    assert_eq!(d.linked_to(&[i]), vec![(i, new)]);
}

#[test]
fn release_review_stretched_crosses_keep_grid_when_placed() {
    let mut d = Document::empty();
    let p = zigzag_core::document::Placement {
        width_mm: Some(80.),
        ..Default::default()
    };
    let added = d.add_svg(&review_grid(), p).unwrap();
    let s = &d.shapes[added[0]];
    assert_eq!(s.params.kind, Some(Kind::Cross));
    assert!(
        (s.params.cross_cell() - 4.).abs() < 0.01,
        "cell={} mm",
        s.params.cross_cell()
    );
    let again = reopen(&d);
    assert!((again.shapes[added[0]].params.cross_cell() - 4.).abs() < 0.01);
}

#[test]
fn release_review_retracing_keeps_manual_machine_stop() {
    let mut d = Document::empty();
    d.settings.group_colors = false;
    let items = replace_crosses(&mut d, None);
    let id = d.trace_id(items[0]).unwrap().to_owned();
    d.shapes[items[1]].color = d.shapes[items[0]].color;
    d.shapes[items[0]].params.stop = Some(true);
    let before = d.plan().block_shapes;
    assert_eq!(before.len(), 2, "test needs a real same-thread machine stop");
    let items = replace_crosses(&mut d, Some(&id));
    assert_eq!(d.shapes[items[0]].color, d.shapes[items[1]].color);
    assert_eq!(
        d.plan().block_shapes,
        before,
        "reapplying the same trace removed a stop"
    );
    assert_eq!(reopen(&d).plan().block_shapes, before);
}

#[test]
fn trace_replacement_keeps_only_the_excluded_color_after_reopen() {
    let mut d = Document::empty();
    let added = replace_crosses(&mut d, None);
    let id = d.trace_id(added[0]).unwrap().to_owned();
    d.add_background(50., 30.).unwrap();
    let members = d.trace_members(&id);
    d.link_to_background(&members[0..1], false).unwrap();
    let excluded = d.shapes[members[0]].paint;
    replace_crosses(&mut d, Some(&id));
    d.follow_links().unwrap();
    let saved = reopen(&d);
    let members = saved.trace_members(&id);
    assert_eq!(members.len(), 2);
    for i in members {
        assert_eq!(saved.background_linked(i), Some(saved.shapes[i].paint != excluded));
    }
}
