//! A Pattern Fill's stamp (`layout=single`), and which side of a pattern's
//! lines has needle points (`needles=`).

use zigzag::design::{self, Design};
use zigzag::document::Document;
use zigzag::geom::P;
use zigzag::params::Params;
use zigzag::stitch::motif::{Layout, Needles};

/// A 10 mm diamond: closed, and no side of it along the rows.
const DIAMOND: &str = "motif=5:0+10:5+5:10+0:5+5:0";

/// A `w`×`h` mm box at (10, 10) mm, filled with rows at 0° and `tokens`.
fn boxed(w: f64, h: f64, tokens: &str) -> Document {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
        <rect id="a_fill_a=0_nounderlay_{tokens}" x="10" y="10" width="{w}" height="{h}" fill="#c00000"/></svg>"##
    );
    let mut d = Document::from_svg(&svg, "t", None).unwrap();
    d.shapes[0].params.underlay = Some(false);
    d
}

fn points(d: &Design) -> Vec<P> {
    d.blocks.iter().flat_map(|b| &b.runs).flat_map(|r| r.pts.iter().copied()).collect()
}

/// How far `q` is from the middle, as the diamond measures it: 50 on its line.
fn out(q: P, mid: P) -> f64 {
    (q.x - mid.x).abs() + (q.y - mid.y).abs()
}

fn middle(d: &Document) -> P {
    design::stamp_middle(&d.shapes[0]).unwrap()
}

/// The needle points well inside the diamond, and those well outside it but
/// not at the rows' ends.
fn sides(d: &Document) -> (usize, usize) {
    let mid = middle(d);
    let pts = points(&d.plan());
    let inside = pts.iter().filter(|q| out(**q, mid) < 44.0).count();
    let outside = pts.iter().filter(|q| out(**q, mid) > 56.0 && (q.x - mid.x).abs() < 140.0).count();
    (inside, outside)
}

#[test]
fn a_stamp_is_one_copy_in_the_middle_that_can_be_moved() {
    let plain = boxed(40.0, 40.0, "s=0.4");
    let on_line = |d: &Document, mid: P| points(&d.plan()).iter().filter(|q| (out(**q, mid) - 50.0).abs() < 0.6).count();
    let d = boxed(40.0, 40.0, &format!("{DIAMOND}_layout=single"));
    let mid = middle(&d);
    // Two sides, on each of the 25 rows it's crossed by.
    assert!(on_line(&d, mid) >= 44 && on_line(&plain, mid) < 20, "{} {}", on_line(&d, mid), on_line(&plain, mid));
    // Nowhere else: a brick of it would be 10 mm along.
    assert!(on_line(&d, mid + P::new(100.0, 0.0)) < 20);
    let moved = boxed(40.0, 40.0, &format!("{DIAMOND}_layout=single_offset=8:-6"));
    assert!(middle(&moved).dist(mid + P::new(80.0, -60.0)) < 1e-6);
    assert!(on_line(&moved, middle(&moved)) >= 44 && on_line(&moved, mid) < 25);
    // Far out of the shape: an ordinary fill.
    let gone = boxed(40.0, 40.0, &format!("{DIAMOND}_layout=single_offset=90:0_needles=pattern"));
    assert_eq!(points(&gone.plan()).len(), points(&boxed(40.0, 40.0, "").plan()).len());
}

#[test]
fn needle_points_can_be_on_one_side_of_a_pattern() {
    let made = |n: &str| sides(&boxed(40.0, 40.0, &format!("{DIAMOND}_layout=single_needles={n}")));
    let (all, outside, inside, only) = (made("all"), made("outside"), made("inside"), made("pattern"));
    assert!(all.0 > 10 && all.1 > 100, "{all:?}");
    assert_eq!(outside.0, 0);
    assert!(outside.1 * 10 > all.1 * 9, "{outside:?} {all:?}");
    assert!(inside.0 * 10 > all.0 * 8, "{inside:?} {all:?}");
    // (Rows longer than 12 mm still need some.)
    assert!(inside.1 * 2 < all.1, "{inside:?} {all:?}");
    assert!(only.0 == 0 && only.1 * 2 < all.1, "{only:?}");
}

#[test]
fn a_smooth_side_has_no_stitch_too_long_for_a_machine() {
    for angle in [0, 30, 75] {
        for n in ["outside", "inside", "pattern"] {
            for layout in ["single", "brick", "grid"] {
                let mut d = boxed(80.0, 60.0, &format!("motif=15:0+30:15+15:30+0:15+15:0_layout={layout}_needles={n}"));
                d.shapes[0].params.angle = Some(angle as f64);
                let longest = d.plan().blocks.iter().flat_map(|b| &b.runs).flat_map(|r| r.pts.windows(2))
                    .map(|w| w[0].dist(w[1])).fold(0.0, f64::max);
                assert!(longest > 70.0 && longest <= 120.0 + 1e-6, "{angle} {n} {layout}: {longest}");
            }
        }
    }
}

#[test]
fn a_side_works_on_repeats_too() {
    let count = |n: &str| points(&boxed(60.0, 60.0, &format!("{DIAMOND}_tile=14:14_layout=grid_needles={n}")).plan()).len();
    let (all, outside, inside, only) = (count("all"), count("outside"), count("inside"), count("pattern"));
    assert!(only < inside && only < outside && inside < all && outside < all, "{all} {outside} {inside} {only}");
}

#[test]
fn a_pattern_of_open_lines_has_no_sides() {
    let open = "motif=0:0+5:5+10:0";
    for n in ["outside", "inside"] {
        let d = boxed(40.0, 40.0, &format!("{open}_needles={n}"));
        assert_eq!(d.shapes[0].params.pattern_needles(), Needles::All);
        assert_eq!(points(&d.plan()), points(&boxed(40.0, 40.0, open).plan()));
    }
}

#[test]
fn a_motif_fill_has_no_stamp() {
    let p = Params::parse(&format!("motiffill {DIAMOND} layout=single turn=30").replace("motiffill", "fill"));
    assert!(p.stamp() && p.pattern_turn() == 30.0);
    let m = Params { kind: Some(zigzag::params::Kind::Motif), ..p };
    assert!(!m.stamp() && m.pattern_turn() == 0.0);
    assert_eq!(m.pattern_layout(), Layout::default());
}

#[test]
fn a_stamp_goes_and_turns_with_its_shape_and_is_kept_in_the_file() {
    let mut d = boxed(40.0, 20.0, &format!("{DIAMOND}_layout=single_offset=10:0_needles=outside_turn=20"));
    let was = middle(&d);
    let c = P::new(-200.0, -300.0);
    // A quarter turn about the middle of the box.
    d.transform(&[0], [0.0, 1.0, -1.0, 0.0, c.x + c.y, c.y - c.x]).unwrap();
    let want = P::new(c.x - (was.y - c.y), c.y + (was.x - c.x));
    assert!(middle(&d).dist(want) < 1.0, "{:?} not {want:?}", middle(&d));
    assert_eq!(d.shapes[0].params.turn, Some(110.0));
    let back = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
    assert_eq!(back.shapes[0].params, d.shapes[0].params);
    assert!(middle(&back).dist(middle(&d)) < 0.5);
    // Only moved, its settings stay as they are.
    let p = d.shapes[0].params.clone();
    d.transform(&[0], [1.0, 0.0, 0.0, 1.0, 33.0, -7.0]).unwrap();
    assert_eq!(d.shapes[0].params, p);
}

#[test]
fn a_stamp_is_as_drawn_where_the_rows_curve() {
    for guide in ["guide=0:20+20:10:-8:0:8:0+40:20", "guide=0:20+10:4+20:20+30:36+40:20"] {
        let d = boxed(40.0, 40.0, &format!("{DIAMOND}_layout=single_offset=6:5_needles=pattern_{guide}"));
        assert!(d.shapes[0].params.guide.is_some());
        let mid = middle(&d);
        let near = points(&d.plan()).into_iter().filter(|q| (out(*q, mid) - 50.0).abs() < 2.0).count();
        assert!(near >= 30, "{guide}: {near}");
    }
}

/// Flipped, a stamp is the mirror of itself, wherever it was turned; stretched,
/// it's turned as far as it was.
#[test]
fn a_stamp_flips_with_its_shape_and_isnt_turned_by_a_stretch() {
    // A flag: its foot, the pole's top, and out to the right.
    let flag = "motif=0:10+0:0+6:2+0:4";
    let drawn = |d: &Document| -> Vec<P> {
        let m = design::shape_motif(&d.shapes[0].params).unwrap();
        let at = middle(d) - P::new(m.w, m.h) * 0.5;
        m.lines.iter().flatten().map(|q| *q + at).collect()
    };
    for turn in [0, 30, 135, -90] {
        let turned = if turn == 0 { String::new() } else { format!("_turn={turn}") };
        let made = || boxed(40.0, 20.0, &format!("{flag}_layout=single_offset=5:3{turned}"));
        let was = drawn(&made());
        for (name, m) in [
            ("across", [-1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            ("down", [1.0, 0.0, 0.0, -1.0, 0.0, 0.0]),
            ("on its side", [0.0, 1.0, 1.0, 0.0, 0.0, 0.0]),
            ("round", [-1.0, 0.0, 0.0, -1.0, 0.0, 0.0]),
        ] {
            let mut d = made();
            d.transform(&[0], m).unwrap();
            for (q, w) in drawn(&d).iter().zip(&was) {
                let want = P::new(m[0] * w.x + m[2] * w.y, m[1] * w.x + m[3] * w.y);
                assert!(q.dist(want) < 1.0, "{turn} {name}: {q:?} not {want:?}");
            }
            // Twice is as it was.
            d.transform(&[0], m).unwrap();
            assert_eq!(d.shapes[0].params, made().shapes[0].params, "{turn} {name}");
        }
        let mut d = made();
        d.transform(&[0], [2.0, 0.0, 0.0, 1.0, 0.0, 0.0]).unwrap();
        assert_eq!(d.shapes[0].params.pattern_turn(), turn as f64);
    }
}

/// A row that bends draws the stitches on its outside out: past 12 mm they're
/// sewn in two.
#[test]
fn a_smooth_side_has_no_stitch_too_long_where_the_rows_curve() {
    let diamond = "motif=0:20+20:0+40:20+20:40+0:20";
    for guide in ["0:20+8:33+40:20", "0:20+26:32+40:20", "0:20+20:10+40:20", "0:0+30:20+60:0"] {
        for n in ["outside", "inside", "pattern"] {
            for layout in ["single", "brick"] {
                let d = boxed(60.0, 60.0, &format!("{diamond}_layout={layout}_needles={n}_guide={guide}"));
                let longest = d.plan().blocks.iter().flat_map(|b| &b.runs).flat_map(|r| r.pts.windows(2))
                    .map(|w| w[0].dist(w[1])).fold(0.0, f64::max);
                assert!(longest > 70.0 && longest <= 120.0 + 1e-6, "{guide} {n} {layout}: {longest}");
            }
        }
    }
}
