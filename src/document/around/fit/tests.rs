use super::*;
use crate::document::Document;
use crate::geom::winding;

fn circle(x: f64, y: f64, r: f64) -> Polyline {
    (0..96).map(|i| std::f64::consts::TAU * i as f64 / 96.0).map(|t| P::new(x + r * t.cos(), y + r * t.sin())).collect()
}

fn star(x: f64, y: f64, r: f64) -> Polyline {
    (0..10)
        .map(|k| (if k % 2 == 0 { r } else { r * 0.45 }, k as f64 * std::f64::consts::PI / 5.0))
        .map(|(r, t)| P::new(x + r * t.sin(), y - r * t.cos()))
        .collect()
}

/// `shapes`, `by` units out.
fn around(shapes: &[Polyline], by: f64) -> Vec<Polyline> {
    solid(boolean::offset_round(shapes, FillRule::NonZero, by))
}

fn area(rings: &[Polyline]) -> f64 {
    rings.iter().map(|r| boolean::ring_area(r)).sum()
}

fn fit(joined: bool, smooth: f64) -> Fit {
    Fit { joined, smooth }
}

fn fitted(rings: Vec<Polyline>, fit: Fit) -> Vec<Polyline> {
    super::fitted(Arc::new(rings), fit).to_vec()
}

fn bar(x: f64, y: f64, w: f64, h: f64) -> Polyline {
    vec![P::new(x, y), P::new(x + w, y), P::new(x + w, y + h), P::new(x, y + h)]
}

/// How far `now` reaches past the outermost sides of `was`.
fn past(now: &[Polyline], was: &[Polyline]) -> f64 {
    let (now, was) = (bounds_of(&now.concat()), bounds_of(&was.concat()));
    let sides = [was.min.x - now.min.x, was.min.y - now.min.y, now.max.x - was.max.x, now.max.y - was.max.y];
    sides.into_iter().fold(0.0, f64::max)
}

fn row() -> Vec<Polyline> {
    vec![circle(-340.0, 20.0, 120.0), star(0.0, 0.0, 130.0), circle(330.0, -30.0, 80.0)]
}

/// All of `was` is still in `now`.
fn covers(now: &[Polyline], was: &[Polyline]) -> bool {
    area(&boolean::difference(was, FillRule::NonZero, now)) < 1.0 + area(was) * 1e-4
}

/// The least it's across between x `from` and `to`.
fn waist(rings: &[Polyline], from: f64, to: f64) -> f64 {
    (0..=100)
        .map(|i| from + (to - from) * i as f64 / 100.0)
        .map(|x| (-600..600).filter(|&y| winding(rings, P::new(x, y as f64 * 0.2)) != 0).count() as f64 * 0.2)
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn joined_is_one_piece_and_only_ever_adds() {
    let sets = [
        ("row", row()),
        ("triangle", vec![circle(-190.0, 140.0, 110.0), circle(190.0, 140.0, 110.0), star(0.0, -200.0, 130.0)]),
        ("five", vec![star(-40.0, 20.0, 170.0), circle(-330.0, -160.0, 30.0), circle(-300.0, 180.0, 70.0), circle(270.0, -190.0, 80.0), circle(320.0, 140.0, 40.0)]),
        ("far", vec![circle(0.0, 0.0, 20.0), circle(900.0, 0.0, 20.0)]),
        ("bars", vec![bar(0.0, 0.0, 400.0, 10.0), bar(0.0, 100.0, 400.0, 10.0)]),
        ("grid", (0..100).map(|i| circle((i % 10) as f64 * 100.0, (i / 10) as f64 * 100.0, 15.0)).collect()),
    ];
    for (name, shapes) in sets {
        for by in [1.0, 30.0] {
            let was = around(&shapes, by);
            assert!(was.len() > 1, "{name}: apart");
            for smooth in [0.0, 50.0, 100.0] {
                let now = fitted(was.clone(), fit(true, smooth));
                assert_eq!(now.len(), 1, "{name} at {by}, {smooth}%");
                assert!(covers(&now, &was), "{name} at {by}, {smooth}%");
            }
        }
    }
}

#[test]
fn a_bridge_is_half_as_wide_as_the_narrower_piece() {
    // 200 and 100 across.
    let was = vec![circle(0.0, 0.0, 100.0), circle(250.0, 0.0, 50.0)];
    let now = fitted(was.clone(), fit(true, 0.0));
    let across = waist(&now, 100.0, 200.0);
    assert!((across - 50.0).abs() < 3.0, "{across}");
    // Nothing added on the far sides.
    let added = boolean::difference(&now, FillRule::NonZero, &was);
    let added = boolean::offset(&added, FillRule::EvenOdd, -0.3);
    assert!(added.iter().flatten().all(|p| p.x > -5.0 && p.x < 260.0), "{:?}", added.iter().flatten().map(|p| p.x).fold((0.0f64, 0.0f64), |a, x| (a.0.min(x), a.1.max(x))));
}

/// However many pieces there are, and however thin: no bridge sticks out
/// past what it joins.
#[test]
fn joined_reaches_no_further_than_the_pieces_do() {
    let squares = |n: usize| (0..n).map(|i| bar(i as f64 * 200.0, 0.0, 100.0, 100.0)).collect::<Vec<_>>();
    let sets = [
        ("two", squares(2)),
        ("forty", squares(40)),
        ("forty-one", squares(41)),
        ("sixty", squares(60)),
        ("thin bars end to end", vec![bar(0.0, 0.0, 300.0, 1.0), bar(500.0, 0.0, 300.0, 1.0)]),
        ("thin bars at a corner", vec![bar(0.0, 0.0, 300.0, 1.0), bar(400.0, 50.0, 1.0, 300.0)]),
    ];
    for (name, shapes) in sets {
        for by in [1.0, 10.0, 30.0] {
            let was = around(&shapes, by);
            for smooth in [0.0, 60.0, 100.0] {
                let out = past(&fitted(was.clone(), fit(true, smooth)), &was);
                assert!(out < 0.05, "{name} at {by}, {smooth}%: {out} past them");
            }
            // All the way: the rubber band round the pieces themselves.
            let (now, band) = (area(&fitted(was.clone(), fit(true, 100.0))), boolean::ring_area(&convex_hull(&was.concat())));
            assert!((now - band).abs() < 1.0 + band * 1e-4, "{name} at {by}: {now} for {band}");
        }
    }
}

/// Many pieces are joined as few are: with one more of them, the rest look
/// as they did.
#[test]
fn one_more_piece_changes_nothing_about_the_others() {
    let stars = |n: usize| -> Vec<Polyline> {
        (0..n).map(|i| star((i % 10) as f64 * 210.0, (i / 10) as f64 * 210.0, 80.0)).collect()
    };
    for smooth in [0.0, 60.0] {
        let [less, more] = [40, 41].map(|n| fitted(around(&stars(n), 10.0), fit(true, smooth)));
        // (The last is on its own below the others.)
        let gone = boolean::difference(&less, FillRule::NonZero, &more);
        let gone = boolean::offset(&gone, FillRule::EvenOdd, -0.5);
        let above = |rings: &[Polyline]| boolean::clip_to_rect(rings, FillRule::NonZero, P::new(-100.0, -100.0), P::new(2100.0, 600.0));
        let new = boolean::difference(&above(&more), FillRule::NonZero, &less);
        let new = boolean::offset(&new, FillRule::EvenOdd, -0.5);
        let all = area(&less);
        assert!(area(&gone) + area(&new) < all * 0.01, "{smooth}%: {} gone, {} new, of {all}", area(&gone), area(&new));
    }
}

/// With no hollow to fill it's the same outline, point for point: nothing
/// where the wheel rolled along it, which a path fitted to it would follow.
#[test]
fn smoothing_adds_nothing_where_there_is_no_hollow() {
    for (name, shape) in [("circle", circle(125.0, 21.0, 60.0)), ("bar", bar(3.0, 7.0, 290.0, 41.0)), ("dot", circle(0.3, 0.7, 2.0))] {
        for by in [1.0, 30.0] {
            let was = around(std::slice::from_ref(&shape), by);
            for smooth in [3.0, 30.0, 60.0, 95.0] {
                let now = fitted(was.clone(), fit(false, smooth));
                assert_eq!((now.len(), now[0].len()), (1, was[0].len()), "{name} at {by}, {smooth}%");
            }
        }
    }
}

/// What's drawn again after every change is kept, for more shapes than a
/// design has, and not without end.
#[test]
fn every_shape_of_a_design_is_kept_but_not_everything() {
    let shapes: Vec<Arc<Vec<Polyline>>> = (0..80).map(|i| Arc::new(around(&row(), 20.0 + i as f64 * 0.01))).collect();
    let draw = || shapes.iter().map(|s| super::fitted(s.clone(), fit(true, 60.0))).collect::<Vec<_>>();
    let (first, again) = (draw(), draw());
    assert!(first.iter().zip(&again).all(|(a, b)| Arc::ptr_eq(a, b)), "none of them made twice");

    let ring = Arc::new(vec![circle(0.0, 0.0, 10.0)]);
    let one = size_of(&ring);
    let mut kept = Kept { all: BTreeMap::new(), points: 0, uses: 0 };
    for key in 0..1000 {
        kept.put(key, ring.clone(), one * 100);
        assert!(kept.get(0).is_some(), "used all along: kept");
        assert!(kept.points <= one * 100 && kept.points == kept.all.len() * one, "{}", kept.points);
    }
    assert!(kept.get(999).is_some() && kept.get(500).is_none(), "the oldest went");
    // The same again takes no more room.
    let (points, all) = (kept.points, kept.all.len());
    kept.put(999, ring.clone(), one * 100);
    assert_eq!((kept.points, kept.all.len()), (points, all));
}

/// The panel asks before offering to join them.
#[test]
fn only_a_shape_in_pieces_has_any_to_join() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="80mm" viewBox="0 0 80 80">
      <circle id="a_fill" cx="20" cy="40" r="6" fill="#336699"/><circle id="b_fill" cx="50" cy="40" r="6" fill="#aa0000"/></svg>"##;
    let mut d = Document::from_svg(svg, "t", None).unwrap();
    // 18 mm between them.
    let at = d.add_shape_around(&[0, 1], 30.0, None, None).unwrap();
    let joins = |d: &Document| d.arounds(&[at])[0].joins();
    assert!(joins(&d), "two pieces");
    d.set_around_fit(&[at], None, Some(100.0)).unwrap();
    assert!(joins(&d), "however smooth each is");
    d.set_around(&[at], 100.0).unwrap();
    assert!(!joins(&d), "one outline round both");
    d.set_around_fit(&[at], Some(true), None).unwrap();
    assert!(joins(&d), "joined: it can be set back");
    d.set_around_fit(&[at], Some(false), None).unwrap();
    // A wide gap takes the edge out with it.
    d.set_around(&[at], 30.0).unwrap();
    d.set_around_gap(&[at], Some(95.0)).unwrap();
    assert!(!joins(&d), "{:?}", d.arounds(&[at]));
}

#[test]
fn a_piece_is_as_wide_as_the_largest_circle_in_it() {
    let bar = |w: f64, h: f64| bar(0.0, 0.0, w, h);
    for (ring, want) in [(circle(50.0, 9.0, 40.0), 80.0), (bar(400.0, 10.0), 10.0), (bar(3.0, 9000.0), 3.0), (bar(0.0, 5.0), 0.0)] {
        let got = widest(&ring).1;
        assert!((got - want).abs() < 0.3 + want * 0.02, "{got} for {want}");
    }
}

#[test]
fn smoother_fills_more_up_to_a_rubber_band() {
    let was = around(&row(), 30.0);
    let mut last = 0.0;
    for smooth in [0.0, 10.0, 25.0, 40.0, 60.0, 75.0, 90.0, 95.0, 97.0, 99.0, 100.0] {
        let now = fitted(was.clone(), fit(true, smooth));
        assert_eq!(now.len(), 1, "{smooth}%");
        assert!(area(&now) >= last - 5.0, "{smooth}%: {} was {last}", area(&now));
        last = area(&now);
        // As far out as ever at the ends, and no further.
        let x = |f: fn(f64, f64) -> f64, from: f64, r: &[Polyline]| r.iter().flatten().map(|p| p.x).fold(from, f);
        assert!((x(f64::min, f64::MAX, &now) + 490.0).abs() < 0.5, "{smooth}%");
        assert!((x(f64::max, f64::MIN, &now) - 440.0).abs() < 0.5, "{smooth}%");
    }
    let hull = boolean::ring_area(&convex_hull(&was.concat()));
    assert!((last - hull).abs() < 1.0, "{last} for {hull}");
}

#[test]
fn separate_pieces_are_smoothed_on_their_own() {
    let was = around(&row(), 30.0);
    let now = fitted(was.clone(), fit(false, 60.0));
    assert_eq!(now.len(), 3);
    assert!(covers(&now, &was) && area(&now) > area(&was) + 100.0, "the star's nooks are filled");
    assert_eq!(fitted(was.clone(), Fit::default()), was, "exactly as it was");
}

#[test]
fn it_stays_with_the_shape_saved_followed_and_unlinked() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="80mm" viewBox="0 0 80 80">
      <circle id="a_fill" cx="20" cy="40" r="6" fill="#336699"/><circle id="b_fill" cx="50" cy="40" r="6" fill="#aa0000"/></svg>"##;
    let mut d = Document::from_svg(svg, "t", None).unwrap();
    let subs = |d: &Document, i: usize| match &d.shapes[i].geometry {
        crate::svg::Geometry::Fill { rings, .. } => rings.len(),
        _ => 0,
    };
    let at = d.add_shape_around(&[0, 1], 30.0, None, None).unwrap();
    assert!(!d.xml.contains("separate") && !d.xml.contains("joined"), "written as it always was");
    assert_eq!((subs(&d, at), d.arounds(&[at])[0].fit), (2, Fit::default()));
    assert_eq!(d.set_around_fit(&[at], Some(true), None).unwrap(), 1);
    assert_eq!(subs(&d, at), 1);
    d.set_around_fit(&[at], None, Some(60.0)).unwrap();
    assert!(d.xml.contains(";shape;joined;60\""), "{}", d.xml);
    // A distance, a gap and a new place keep it.
    d.set_around(&[at], 40.0).unwrap();
    d.set_around_gap(&[at], Some(10.0)).unwrap();
    assert_eq!(d.arounds(&[at])[0].fit, fit(true, 60.0));
    assert_eq!(subs(&d, at), 3, "one edge, a hole round each");
    let xml = d.to_svg().unwrap();
    let mut again = Document::from_svg(&xml, "t", None).unwrap();
    let at = (0..again.shapes.len()).find(|&i| !again.arounds(&[i]).is_empty()).unwrap();
    assert_eq!((again.arounds(&[at])[0].fit, subs(&again, at)), (fit(true, 60.0), 3));
    // What the panel shows while it's dragged is what's written.
    let shown = again.arounds(&[at])[0].drawn(40.0, None, fit(true, 20.0));
    again.set_around_gap(&[at], None).unwrap();
    again.set_around_fit(&[at], None, Some(20.0)).unwrap();
    let a = &again.arounds(&[at])[0];
    assert!(super::super::same_path(&crate::bezier::to_svg_d(&a.path(a.by)), &shown));
    assert!(again.set_around_fit(&[at], None, Some(f64::NAN)).is_err());
    assert_eq!(again.unlink(&[at]).unwrap(), 1);
    assert_eq!(subs(&again, at), 1, "joined still, as a shape of its own");
}

#[test]
fn a_link_that_makes_no_sense_is_as_it_always_was() {
    use super::super::Link;
    for (text, want) in [
        ("k1;30;-", Fit::default()),
        ("k1;30;-;shape", Fit::default()),
        ("k1;30;-;;joined;40", fit(true, 40.0)),
        ("k1;30;-;applique;separate;1e99", fit(false, 100.0)),
        ("k1;30;-;shape;joined;NaN", fit(true, 0.0)),
        ("k1;30;-;shape;what", Fit::default()),
    ] {
        let link = Link::read(text).unwrap();
        assert_eq!(link.fit, want, "{text}");
        assert_eq!(Link::read(&link.text()).unwrap(), link, "{text}");
    }
}

#[test]
#[ignore = "how long it takes: run with --release or --profile trial --nocapture"]
fn how_long_joining_takes() {
    for n in [2usize, 5, 20, 50, 100, 300] {
        let shapes: Vec<Polyline> =
            (0..n).map(|i| star((i % 20) as f64 * 210.0, (i / 20) as f64 * 190.0 + (i * 7 % 5) as f64, 80.0 + (i * 13 % 9) as f64)).collect();
        let was = around(&shapes, 10.0);
        let t = std::time::Instant::now();
        let r = fitted(was.clone(), fit(true, 0.0));
        let join = t.elapsed();
        let t = std::time::Instant::now();
        let r2 = fitted(was.clone(), fit(true, 60.0));
        println!("{n} pieces ({}): joined in {join:?} ({}), smoothed in {:?} ({})", was.len(), r.len(), t.elapsed(), r2.len());
    }
}
