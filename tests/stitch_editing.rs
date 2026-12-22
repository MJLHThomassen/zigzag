#![cfg(feature = "editor")]

use zigzag::{
    design::{Design, grouped_by_color},
    document::Document,
    editor::{Editor, hit::hit_test},
    formats::{self, Op, StreamOptions},
    geom::P,
    params::{Join, Kind},
    stitch::satin::SatinCorner,
};

fn svg(body: &str) -> Document {
    let text = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="60mm" viewBox="0 0 60 60">{body}</svg>"##
    );
    Document::from_svg(&text, "review", None).unwrap()
}

fn longest_green_stitch_mm(design: &Design) -> f64 {
    design
        .blocks
        .iter()
        .filter(|b| b.color == [0, 102, 0])
        .flat_map(|b| &b.runs)
        .flat_map(|r| r.pts.windows(2))
        .map(|p| p[1].dist(p[0]) / 10.)
        .fold(0., f64::max)
}

fn check_detach(path: &str) {
    let mut d = svg(&format!(
        r##"<path d="{path}" fill="#900" fill-rule="evenodd" stroke="#060" stroke-width="1.2"/>"##
    ));
    d.shapes[1].params.kind = Some(Kind::Satin);
    let before = longest_green_stitch_mm(&d.plan());
    d.detach_outlines(&[0]).unwrap();
    let after = longest_green_stitch_mm(&d.plan());
    let reopened = Document::from_svg(&d.to_svg().unwrap(), "reopened", None).unwrap();
    let saved = longest_green_stitch_mm(&reopened.plan());
    assert!(before > 0. && after > 0. && saved > 0.);
    assert!(
        after <= before + 0.1 && saved <= before + 0.1,
        "longest green stitch in mm before {before:.2}, detached {after:.2}, reopened {saved:.2}"
    );
}

#[test]
fn single_ring_control() {
    check_detach("M5 5H35V35H5Z");
}

#[test]
fn detaching_a_border_with_a_hole_preserves_the_two_perimeters() {
    check_detach("M5 5H35V35H5Z M12 12H28V28H12Z");
}

#[test]
fn grouping_keeps_crossing_ripple_rows_above_the_fill() {
    let mut d = svg(r##"<rect x="48" y="5" width="5" height="5" fill="#060"/>
        <rect x="15" y="12" width="8" height="6" fill="#900"/>
        <path d="M5 5H45 M5 25H45" fill="none" stroke="#060" stroke-width="0.3"/>"##);
    let i = d.make_ripple(&[2]).unwrap();
    d.shapes[i].params.ripple_lines = Some(5.);
    // The middle row at y=15 goes straight through the red rectangle.
    let order = grouped_by_color(&d.shapes);
    assert_eq!(d.plan().sew_order, order);
    let index = |i: usize| order.iter().position(|&j| j == i).unwrap();
    assert!(index(1) < index(2), "color grouping returned {order:?}");
    // The two outer rows alone leave the red fill clear.
    d.shapes[i].params.ripple_lines = Some(2.);
    assert_eq!(grouped_by_color(&d.shapes), [0, 2, 1]);
}

#[test]
fn an_interior_ripple_stitch_is_pickable() {
    let mut d = svg(
        r##"<path d="M5 5H45" fill="none" stroke="#900" stroke-width="0.3"/>
        <path d="M5 25H45" stroke="#060" stroke-width="0.3" fill="none"/>"##,
    );
    let i = d.make_ripple(&[0, 1]).unwrap();
    d.shapes[i].params.ripple_lines = Some(5.);
    let plan = d.plan();
    let run = &plan.blocks[0].runs[0];
    let point = run.pts[run.pts.len() / 2];
    assert_eq!(hit_test(&d.shapes, point, 5.), Some(i));
    assert_eq!(hit_test(&d.shapes, point + P::new(0., 25.), 5.), None);
    d.shapes[i].params.ripple_lines = Some(2.);
    assert_eq!(hit_test(&d.shapes, point, 5.), None);
    d.shapes[i].params.ripple_lines = Some(5.);
    assert_eq!(hit_test(&d.shapes, point, 5.), Some(i));
}

#[test]
fn a_crop_covering_both_objects_keeps_the_lock_before_a_jump() {
    let mut d = svg(
        r##"<path d="M5 5H45" fill="none" stroke="#060" stroke-width="0.3"/>
        <path d="M5 25H45" fill="none" stroke="#060" stroke-width="0.3"/>"##,
    );
    d.shapes[0].params.join = Some(Join::Jump);
    let plan = d.plan();
    assert_eq!(plan.blocks[0].runs.len(), 2);
    assert!(!plan.blocks[0].runs[1].trim_before);
    let sample = plan.test_region(plan.bounds());
    let opts = StreamOptions::new(
        &d.settings.export_options(),
        formats::longest_stitch_mm("pes").unwrap() * 10.,
    );
    let count = |p: &Design| {
        formats::commands(p, &opts)
            .iter()
            .filter(|c| c.op == Op::Stitch)
            .count()
    };
    assert_eq!(plan.stitch_count(), sample.stitch_count());
    assert_eq!(count(&sample), count(&plan));
    let mut imported = plan.clone();
    imported.stitch_shapes.clear();
    assert_eq!(
        count(&imported.test_region(imported.bounds())),
        count(&imported)
    );
    assert!(count(&sample) > count(&imported));
}

#[test]
fn paste_style_carries_the_satin_corner_setting() {
    let mut d = svg(
        r##"<path d="M5 5H45V25" fill="none" stroke="#060" stroke-width="2"/>
        <path d="M5 25H45V45" fill="none" stroke="#060" stroke-width="2"/>"##,
    );
    d.shapes[0].params.satin_corner = Some(SatinCorner::Mitered);
    d.shapes[0].params.edge_a = Some(15.);
    let mut ed = Editor::new(d);
    let style = ed.style_of(0).unwrap();
    ed.paste_style(&[1], &style).unwrap();
    assert_eq!(ed.doc.shapes[1].params.edge_a, Some(15.));
    assert_eq!(
        ed.doc.shapes[1].params.satin_corner,
        Some(SatinCorner::Mitered)
    );
    ed.doc.shapes[0].params.satin_corner = None;
    ed.paste_style(&[1], &ed.style_of(0).unwrap()).unwrap();
    assert_eq!(ed.doc.shapes[1].params.satin_corner, None);
}

#[test]
#[ignore = "timing probe, use an optimized build with --ignored --nocapture"]
fn satin_pick_outside_the_design() {
    use std::{hint::black_box, time::Instant};
    use zigzag::design::line_reach;
    let mut d = Document::from_svg(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="300mm" viewBox="0 0 300 300">
        <path d="M1 1 H25" fill="none" stroke="#060" stroke-width="1"/></svg>"##,
        "benchmark", None,
    ).unwrap();
    for n in [100usize, 200, 400, 800] {
        let points = (0..=n)
            .map(|i| {
                let t = i as f64 * std::f64::consts::TAU / n as f64;
                let r = if i % 2 == 0 {
                    1000.
                } else {
                    1000. + 6000. / n as f64
                };
                P::new(t.cos() * r, t.sin() * r)
            })
            .collect::<Vec<_>>();
        let s = &mut d.shapes[0];
        s.geometry = zigzag::svg::Geometry::Stroke {
            lines: vec![(points, false)],
            width: 6.,
        };
        s.params.width = Some(0.6);
        s.params.kind = Some(Kind::Satin);
        for corner in [SatinCorner::Auto, SatinCorner::Mitered] {
            s.params.satin_corner = Some(corner);
            let mut times = vec![];
            let start = Instant::now();
            black_box(hit_test(
                std::slice::from_ref(&*s),
                P::new(2000., 2000.),
                4.,
            ));
            let cold = start.elapsed().as_secs_f64() * 1000.;
            let reach = line_reach(s);
            for _ in 0..7 {
                let start = Instant::now();
                let res = hit_test(
                    black_box(std::slice::from_ref(&*s)),
                    black_box(P::new(2000., 2000.)),
                    4.,
                );
                black_box(res);
                times.push(start.elapsed().as_secs_f64() * 1000.);
            }
            times.sort_by(f64::total_cmp);
            println!(
                "{n} segments {corner:?} reach {reach:.3} cold {cold:.6} ms, min/median {:.6} {:.6} ms",
                times[0], times[3]
            );
        }
    }
}

/// A line turned round its corners in columns is one piece of thread, as
/// Auto's one column is: however long its sides (each longer here than a
/// hidden way may be) and however many corners it has.
#[test]
fn a_cornered_satin_line_is_sewn_without_a_cut() {
    let square = "M10 10 L110 10 L110 110 L10 110 Z".to_string();
    let mut stairs = vec![(5.0, 100.0)];
    let (mut x, mut y) = (5.0, 100.0);
    for _ in 0..20 {
        y -= 6.0;
        stairs.push((x, y));
        x += 6.0;
        stairs.push((x, y));
    }
    stairs.extend([(x, 106.0), (5.0, 106.0)]);
    let stairs = format!(
        "M{} Z",
        stairs.iter().map(|(x, y)| format!("{x} {y}")).collect::<Vec<_>>().join(" L")
    );
    let open = "M10 10 L110 10 L110 80 L40 80".to_string();
    for (name, d) in [("square", &square), ("stairs", &stairs), ("open", &open)] {
        for corner in ["auto", "mitre", "hand", "cap"] {
            let text = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="140mm" height="140mm" viewBox="0 0 140 140"><path id="l_satin_w=2_corner={corner}" d="{d}" fill="none" stroke="#000" stroke-width="2"/></svg>"##
            );
            let doc = Document::from_svg(&text, "corners", None).unwrap();
            let plan = doc.plan();
            assert_eq!(plan.trim_count(), 0, "{name}, {corner}");
            let longest = plan
                .blocks
                .iter()
                .flat_map(|b| &b.runs)
                .flat_map(|r| r.pts.windows(2))
                .map(|p| p[1].dist(p[0]) / 10.)
                .fold(0., f64::max);
            assert!(longest <= 7.01, "{name}, {corner}: a {longest} mm stitch");
        }
    }
}

#[test]
fn split_satin_travels_down_the_middle_before_sewing_the_border() {
    for corner in ["hand", "mitre", "cap"] {
        for width in [6, 7] {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="140mm" height="140mm" viewBox="0 0 140 140"><path id="l_satin_w={width}_corner={corner}_pos=50" d="M10 10 L110 10 L110 110 L10 110 Z" fill="none" stroke="#000" stroke-width="{width}"/></svg>"##
            );
            let plan = Document::from_svg(&svg, "square", None).unwrap().plan();
            let travel: f64 = plan.travels.iter().map(|t| {
                let run = &plan.blocks[t.block].runs[t.run];
                run.pts[t.from..=t.to].windows(2).map(|w| w[0].dist(w[1]) / 10.).sum::<f64>()
            }).sum();
            assert_eq!(plan.trim_count(), 0, "{corner} {width}");
            assert!(travel < 500., "{corner} {width}: {travel} mm along a 400 mm perimeter");
        }
    }
}
