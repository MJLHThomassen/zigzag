// Interactions between linked geometry, manual edits and stitch planning.
// SVG dimensions are in mm. Document coordinates and Shape Around arguments are in 0.1 mm.
use zigzag_core::{
    bezier::{Anchor, SubPath},
    design::{Design, PlanCache, TravelHow},
    document::{Document, TextSpec},
    edited::Stitches,
    geom::P,
    hoop::{Hoop, HoopShape},
    params::Kind,
    stitch::contour::Follow,
    svg::{shapes_bounds, Geometry},
};

fn doc(body: &str) -> Document {
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">{body}</svg>"#);
    let mut d = Document::from_svg(&svg, "test", None).unwrap();
    d.settings.set_hoop(Hoop::rect(100., 100.), None);
    d
}

fn reopen(d: &Document) -> Document {
    Document::from_svg(&d.to_svg().unwrap(), "test", None).unwrap()
}

const SMALL: &str = r#"<rect id="dot_fill" x="45" y="45" width="10" height="10" fill="blue"/>"#;

#[test]
fn rounded_hoop_keeps_the_requested_margin_after_a_radius_edit() {
    let mut d = doc(SMALL);
    d.settings.set_hoop_shape(HoopShape::Rounded { radius: 8. });
    d.add_background(50., 30.).unwrap();
    d.settings.set_hoop_shape(HoopShape::Rounded { radius: 35. });
    d.follow_links().unwrap();
    let hoop = d.settings.hoop();
    let room = hoop.room_over(&d.plan().reach_in(&hoop));
    assert!(room >= 4.9, "expected 5 mm of clearance, got {room} mm");
}

#[test]
fn background_follows_retyped_letters_before_reopening() {
    let mut d = doc("");
    let mut spec = TextSpec { text: "Ann".into(), size_mm: 10., ..Default::default() };
    d.add_lettering(&spec, (0., 0.)).unwrap();
    d.add_background(50., 30.).unwrap();
    spec.retype("Annabel");
    d.set_lettering(1, &spec).unwrap();
    d.follow_links().unwrap();
    let points = |d: &Document| d.plan().shape_stitches(d.background().unwrap())
        .iter().map(Vec::len).sum::<usize>();
    let saved = reopen(&d);
    assert_eq!(points(&d), points(&saved));
    let dst = |d: &Document| zigzag_core::formats::write_format(&d.plan(), "dst").unwrap();
    assert!(dst(&d) == dst(&saved), "reopening changed the exported stitches");
}

#[test]
fn gap_consuming_the_whole_field_cannot_leave_old_stitches_on_success() {
    let mut d = doc(r#"<rect id="square_fill" x="15" y="15" width="70" height="70" fill="red"/>"#);
    let i = d.add_background(50., 30.).unwrap();
    let before = d.to_svg().unwrap();
    assert!(d.set_around_gap(&[i], Some(200.)).is_err());
    assert_eq!(d.to_svg().unwrap(), before);
    assert!(d.set_background_margin(&[i], 500.).is_err());
    assert_eq!(d.to_svg().unwrap(), before);
    d.set_around_gap(&[i], Some(20.)).unwrap();
    assert!(!d.plan().shape_stitches(i).is_empty());
}

#[test]
fn an_empty_background_recovers_when_the_hoop_is_restored() {
    let mut d = doc(SMALL);
    let i = d.add_background(50., 30.).unwrap();
    let before = d.plan().shape_stitches(i);
    d.settings.set_hoop(Hoop::rect(20., 20.), None);
    d.follow_links().unwrap();
    assert!(d.plan().shape_stitches(i).is_empty());
    assert!(reopen(&d).plan().shape_stitches(i).is_empty());
    d.settings.set_hoop(Hoop::rect(100., 100.), None);
    d.follow_links().unwrap();
    assert!(d.plan().shape_stitches(i) == before);
}

#[test]
fn basting_box_encloses_hand_edited_needle_points() {
    let mut d = doc(r#"<path id="line_run" fill="none" stroke="red" stroke-width="0.2" d="M40 50 H60"/>"#);
    let edited = vec![vec![P::new(-100., 0.), P::new(0., -80.), P::new(100., 0.)]];
    d.set_stitches(0, Stitches::at_origin(&edited, d.shapes[0].origin));
    let made = d.add_basting_box(3.).unwrap();
    let sewn = d.plan();
    let top = |i| sewn.shape_stitches(i).iter().flatten().map(|p| p.y / 10.).fold(f64::MAX, f64::min);
    let gap = top(1) - top(0);
    assert!(gap >= made.gap_mm - 0.1, "effective clearance {gap} mm");
}

#[test]
fn echo_follows_a_moving_source_in_the_margin_even_with_a_warm_cache() {
    let mut d = doc(r#"<rect id="dot_fill" x="48" y="48" width="4" height="4" fill="blue"/>"#);
    d.transform(&[0], [1., 0., 0., 1., 420., 0.]).unwrap();
    let at = d.add_background(150., 10.).unwrap();
    let p = &mut d.shapes[at].params;
    (p.kind, p.follow, p.spacing) = (Some(Kind::Contour), Some(Follow::Echo), Some(3.));
    d.sync().unwrap();
    let mut cache = PlanCache::default();
    d.plan_cached(&mut cache);
    d.transform(&[1], [1., 0., 0., 1., 0., 220.]).unwrap();
    let warm = d.plan_cached(&mut cache).shape_stitches(at);
    let cold = d.plan().shape_stitches(at);
    let count = |runs: &[Vec<P>]| runs.iter().map(Vec::len).sum::<usize>();
    assert_eq!(count(&warm), count(&cold));
    assert!(warm == cold);
}

#[test]
fn partially_deleted_sources_leave_no_phantom_surround() {
    let mut d = doc(r#"<rect id="a_fill" width="10" height="10" x="20" y="20"/><rect id="b_fill" width="10" height="10" x="65" y="20"/>"#);
    let i = d.add_shape_around(&[0, 1], 30., None, None).unwrap();
    d.delete_many(&[2]).unwrap();
    d.follow_links().unwrap();
    let width = shapes_bounds(&d.shapes[i..=i]).width() / 10.;
    assert!((width - 16.).abs() < 0.1, "one 10 mm square left, width {width} mm");
}

#[test]
fn converting_a_line_to_fill_preserves_its_surround_link() {
    let mut d = doc(r#"<path id="line_run" fill="none" stroke="red" d="M30 30 L70 30 L70 70 L30 70 Z"/>"#);
    let i = d.add_shape_around(&[0], 30., None, None).unwrap();
    let uid = d.shapes[i].uid;
    let (made, _) = d.make_filled_shape(&[1]).unwrap();
    let idx = d.shapes.iter().position(|s| s.uid == uid).unwrap();
    assert_eq!(d.linked_to(&[idx]), vec![(idx, made)]);
}

#[test]
fn filling_an_outline_cannot_move_stitches_across_a_stop_silently() {
    let mut d = doc(r#"<path id="line1_run_stop" stroke="blue" fill="none" d="M20 20 H80 V80"/><rect id="pause_fill_stop" x="20" y="20" width="20" height="20" fill="red"/><path id="line2_run_stop" stroke="blue" fill="none" d="M80 80 H20 V20"/>"#);
    let stops = |d: &Document| d.shapes.iter().filter(|s| s.params.stop == Some(true)).count();
    assert_eq!(stops(&d), 3);
    assert!(d.make_filled_shape(&[0, 2]).is_err());
    assert_eq!(stops(&d), 3);
    d.shapes[0].params.stop = None;
    d.shapes[2].params.stop = None;
    assert!(d.make_filled_shape(&[0, 2]).is_err(), "cannot cross the red object's stop");
}

#[test]
fn background_cannot_become_an_implicit_source_of_itself() {
    let mut d = doc(SMALL);
    let bg = d.add_background(50., 30.).unwrap();
    if let Ok(new) = d.add_shape_around(&[bg], 30., None, None) {
        let bg = d.background().unwrap();
        let uses = |i, j| d.linked_to(&[i]).iter().any(|(_, to)| to.contains(&j));
        assert!(!(uses(new, bg) && uses(bg, new)), "mutual dependency");
    }
}

#[test]
fn background_follows_the_last_supported_level_of_linked_shapes() {
    let mut d = doc(r#"<rect id="a_fill" width="10" height="10" x="20" y="20"/>"#);
    let mut i = 0;
    for _ in 0..4 {
        i = d.add_shape_around(&[i], 30., None, None).unwrap();
    }
    let bg = d.add_background(50., 30.).unwrap();
    d.transform(&[5], [1., 0., 0., 1., 160., 0.]).unwrap();
    d.follow_links().unwrap();
    let hole_left = |d: &Document| {
        let Geometry::Fill { rings, .. } = &d.shapes[bg].geometry else { panic!() };
        assert_eq!(rings.len(), 2);
        rings.iter().map(|r| r.iter().map(|p| p.x / 10.).fold(f64::MAX, f64::min))
            .fold(f64::MIN, f64::max)
    };
    let (before, after) = (hole_left(&d), hole_left(&reopen(&d)));
    assert!((before - after).abs() < 0.1, "left edge went from {before} to {after} mm");
}

fn across(d: &Design) -> (P, P, TravelHow) {
    let t = d.travels.iter().find(|t| matches!(t.how, TravelHow::Open | TravelHow::Routed | TravelHow::Blend)).unwrap();
    let pts = &d.blocks[t.block].runs[t.run].pts;
    (pts[t.from], pts[t.to], t.how)
}

#[test]
fn clear_route_after_a_small_spacing_change_removes_the_route() {
    let mut d = Document::from_svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40"><path id="pair" d="M10 10 h10 v10 h-10 z M30 10 h10 v10 h-10 z" fill="blue"/></svg>"#, "pair", None).unwrap();
    d.settings.connect_mm = 30.;
    let (a, b, _) = across(&d.plan());
    d.set_way(0, &SubPath {
        anchors: vec![Anchor::corner(a), Anchor::corner(a.lerp(b, 0.5) + P::new(0., 60.)), Anchor::corner(b)],
        closed: false,
    });
    d.shapes[0].params.spacing = Some(0.30);
    let (c, e, how) = across(&d.plan());
    assert!(matches!(how, TravelHow::Routed));
    let mut simple = d.clone();
    simple.clear_way(0, c, e);
    assert!(!matches!(across(&simple.plan()).2, TravelHow::Routed));
    // Reshaping after that same drift must replace the old way too.
    d.set_way(0, &SubPath {
        anchors: vec![Anchor::corner(c), Anchor::corner(c.lerp(e, 0.5) + P::new(0., 80.)), Anchor::corner(e)],
        closed: false,
    });
    assert_eq!(d.shapes[0].params.ways.as_ref().unwrap().len(), 1);
    d.clear_way(0, c, e);
    assert!(!matches!(across(&d.plan()).2, TravelHow::Routed), "still routed after Clear");
}

#[test]
fn horizontal_mirror_preserves_the_prongs_vertical_position() {
    let mut d = doc(r#"<path id="line_blanket_prongs=v_prongside=outside" fill="none" stroke="red" stroke-width="0.2" d="M40 50 H60"/>"#);
    let before = d.plan().bounds().min.y / 10.;
    d.transform(&[0], [-1., 0., 0., 1., 0., 0.]).unwrap();
    let after = d.plan().bounds().min.y / 10.;
    assert!((before - after).abs() < 0.1, "top went from {before} to {after} mm");
}
