use super::*;
use crate::geom::polyline_length;

fn line(p: &[(f64, f64)]) -> (Polyline, bool) {
    (p.iter().map(|&(x, y)| P::new(x, y)).collect(), false)
}

fn ring(p: &[(f64, f64)]) -> (Polyline, bool) {
    (line(p).0, true)
}

/// Sewn as a design's lines are: joined up to 1 mm, stitches of 2.5 mm.
fn sewn(lines: &[(Polyline, bool)]) -> Vec<Route> {
    routes(lines, 10.0, 25.0, None, None)
}

/// How many times the routes go over `q`, along a line that runs by `d`:
/// within the tenth of a millimetre a running stitch may be off its line,
/// and turned from it no more than a stitch past a gentle bend is.
fn passes(routes: &[Route], q: P, d: P) -> usize {
    routes
        .iter()
        .flat_map(|r| r.pts.windows(2))
        .filter(|w| {
            let (run, long) = ((w[1] - w[0]).norm(), w[0].dist(w[1]));
            let t = (q - w[0]).dot(run);
            t >= 0.0 && t < long && cross(run, q - w[0]).abs() < 1.5 && run.dot(d.norm()).abs() > 0.7
        })
        .count()
}

/// Every line is sewn twice wherever it's looked at, away from where
/// others are, and each route ends where it began.
fn all_twice(lines: &[(Polyline, bool)], routes: &[Route]) {
    let sides: Vec<(usize, P, P)> = lines
        .iter()
        .enumerate()
        .flat_map(|(k, (l, closed))| {
            let mut l = l.clone();
            if *closed {
                l.push(l[0]);
            }
            l.windows(2).map(|w| (k, w[0], w[1])).collect::<Vec<_>>()
        })
        .collect();
    let mut looked = 0;
    for (k, &(_, a, b)) in sides.iter().enumerate() {
        for t in [0.13, 0.37, 0.52, 0.71, 0.89] {
            let q = a.lerp(b, t);
            let near = |&(_, c, d): &(usize, P, P)| {
                let run = d - c;
                let t = ((q - c).dot(run) / run.dot(run)).clamp(0.0, 1.0);
                c.lerp(d, t).dist(q) < 4.0
            };
            // (But for the sides before and after it, on round a curve.)
            let next = |j: usize| sides[j].0 == sides[k].0 && (sides[j].1 == b || sides[j].2 == a);
            if sides.iter().enumerate().any(|(j, s)| j != k && !next(j) && near(s)) {
                continue;
            }
            looked += 1;
            assert_eq!(passes(routes, q, b - a), 2, "{q:?} on {a:?} {b:?}");
        }
    }
    assert!(looked > 0);
    for r in routes.iter().filter(|r| r.round) {
        assert_eq!(r.pts.first(), r.pts.last());
    }
}

/// Two stems and a bar between their middles.
fn an_h() -> [(Polyline, bool); 3] {
    [
        line(&[(0.0, 0.0), (0.0, 100.0)]),
        line(&[(60.0, 0.0), (60.0, 100.0)]),
        line(&[(0.0, 50.0), (60.0, 50.0)]),
    ]
}

#[test]
fn every_line_of_an_h_is_sewn_twice_in_one_piece() {
    let made = sewn(&an_h());
    assert_eq!(made.len(), 1);
    assert!((polyline_length(&made[0].pts) - 520.0).abs() < 1e-6);
    all_twice(&an_h(), &made);
}

/// The way back is into the holes of the way out, or the line would look
/// thicker in places.
#[test]
fn both_times_are_into_the_same_holes() {
    let made = sewn(&an_h());
    let holes: std::collections::HashSet<(i64, i64)> =
        made[0].pts.iter().map(|p| ((p.x * 1e3).round() as i64, (p.y * 1e3).round() as i64)).collect();
    // Four half stems of two stitches, and a bar of three.
    assert_eq!(holes.len(), 4 * 2 + 3 + 1);
}

#[test]
fn crossings_curves_rings_and_a_line_over_itself_are_all_sewn_twice() {
    let circle: Vec<(f64, f64)> = (0..90)
        .map(|k| (k as f64 * std::f64::consts::TAU / 90.0).sin_cos())
        .map(|(s, c)| (200.0 + 80.0 * c, 200.0 + 80.0 * s))
        .collect();
    let drawings: [Vec<(Polyline, bool)>; 5] = [
        // An X; and a line right through a ring.
        vec![line(&[(0.0, 0.0), (100.0, 100.0)]), line(&[(0.0, 100.0), (100.0, 0.0)])],
        vec![ring(&circle), line(&[(80.0, 200.0), (320.0, 205.0)])],
        // A loop that crosses itself.
        vec![line(&[(0.0, 0.0), (100.0, 80.0), (100.0, 0.0), (0.0, 80.0)])],
        // Two rings that touch, and one inside another joined to it.
        vec![
            ring(&[(0.0, 0.0), (50.0, 0.0), (50.0, 50.0), (0.0, 50.0)]),
            ring(&[(50.0, 25.0), (90.0, 0.0), (90.0, 50.0)]),
            ring(&[(10.0, 10.0), (40.0, 10.0), (40.0, 40.0), (10.0, 40.0)]),
            line(&[(0.0, 0.0), (10.0, 10.0)]),
        ],
        // Alone: a ring, and one line.
        vec![ring(&circle)],
    ];
    for lines in drawings {
        let made = sewn(&lines);
        assert_eq!(made.len(), 1, "{lines:?}");
        all_twice(&lines, &made);
    }
}

#[test]
fn lines_apart_are_joined_up_to_the_gap_and_no_further() {
    // A leaf's line that stops 0.6 mm short of the stem.
    let lines = [line(&[(0.0, 0.0), (0.0, 100.0)]), line(&[(6.0, 50.0), (80.0, 50.0)])];
    let made = sewn(&lines);
    assert_eq!(made.len(), 1);
    all_twice(&lines, &made);
    assert_eq!(passes(&made, P::new(3.0, 50.0), P::new(1.0, 0.0)), 2, "the gap, both ways");
    assert_eq!(routes(&lines, 5.0, 25.0, None, None).len(), 2, "further than 0.5 mm");
    assert_eq!(routes(&lines, 0.0, 25.0, None, None).len(), 2);
    // Touching is touching, whatever the gap: no stitch between them.
    let near = [lines[0].clone(), line(&[(0.8, 50.0), (80.0, 50.0)])];
    let made = routes(&near, 0.0, 25.0, None, None);
    assert_eq!(made.len(), 1);
    let shortest = made[0].pts.windows(2).map(|w| w[0].dist(w[1])).fold(f64::MAX, f64::min);
    assert!(shortest > 10.0, "{shortest}");
}

/// Only what has to be is joined across a gap: one stitch from a line to
/// what's near it, the shortest, not one at each end.
#[test]
fn a_gap_is_joined_once_where_its_narrowest() {
    let lines = [line(&[(0.0, 0.0), (100.0, 0.0)]), line(&[(0.0, 9.0), (100.0, 5.0)])];
    let made = sewn(&lines);
    assert_eq!(made.len(), 1);
    let long = 2.0 * (100.0 + 100.0f64.hypot(4.0) + 5.0);
    assert!((polyline_length(&made[0].pts) - long).abs() < 0.1, "{}", polyline_length(&made[0].pts));
}

/// Two squares drawn side by side share a line: it's one to look at.
#[test]
fn a_line_drawn_twice_is_sewn_as_one() {
    let square = |x: f64| ring(&[(x, 0.0), (x + 50.0, 0.0), (x + 50.0, 50.0), (x, 50.0)]);
    let made = sewn(&[square(0.0), square(50.0)]);
    assert_eq!(made.len(), 1);
    for y in [5.0, 25.0, 45.0] {
        assert_eq!(passes(&made, P::new(50.0, y), P::new(0.0, 1.0)), 2, "{y}");
    }
    assert!((polyline_length(&made[0].pts) - 2.0 * 350.0).abs() < 1.0);
    // The whole of one over another; and one that goes back over itself, as
    // Merge Run Segments makes them.
    let made = sewn(&[square(0.0), square(0.0)]);
    assert_eq!(made.len(), 1);
    assert!((polyline_length(&made[0].pts) - 400.0).abs() < 1e-6);
    let y = line(&[(0.0, 0.0), (0.0, 50.0), (-30.0, 90.0), (0.0, 50.0), (30.0, 90.0)]);
    let made = sewn(&[y]);
    assert_eq!(made.len(), 1);
    assert!((polyline_length(&made[0].pts) - 300.0).abs() < 1.0, "{}", polyline_length(&made[0].pts));
}

/// Curves in many short pieces aren't taken for lines gone over twice, and
/// neither are two lines that only cross.
#[test]
fn a_fine_curve_is_kept_whole() {
    for step in [0.2, 0.7, 2.0, 11.0] {
        let r = 60.0;
        let n = (std::f64::consts::TAU * r / step) as usize;
        let c = ring(
            &(0..n)
                .map(|k| (k as f64 * std::f64::consts::TAU / n as f64).sin_cos())
                .map(|(s, c)| (r * c, r * s))
                .collect::<Vec<_>>(),
        );
        let kept = once(std::slice::from_ref(&c));
        assert_eq!(kept.len(), 1);
        assert!((kept[0].long() - std::f64::consts::TAU * r).abs() < 2.0, "{step}");
    }
}

#[test]
fn it_begins_and_ends_at_the_start_point() {
    // A quarter along the bar.
    let at = P::new(15.0, 50.0);
    for (start, end) in [(Some(at), None), (None, Some(at)), (Some(at), Some(at))] {
        let made = routes(&an_h(), 10.0, 25.0, start, end);
        assert_eq!(made.len(), 1);
        assert!(made[0].round);
        assert!(made[0].pts[0].dist(at) < 1e-9);
        all_twice(&an_h(), &made);
    }
}

#[test]
fn with_both_points_it_goes_on_to_the_end_over_its_own_lines() {
    let (start, end) = (P::new(0.0, 0.0), P::new(60.0, 100.0));
    let made = routes(&an_h(), 10.0, 25.0, Some(start), Some(end));
    assert_eq!(made.len(), 1);
    assert!(!made[0].round);
    assert_eq!((made[0].pts[0], *made[0].pts.last().unwrap()), (start, end));
    // All of it twice (520), and up, across and up.
    assert!((polyline_length(&made[0].pts) - 680.0).abs() < 1e-6);
    // An end point on another part of the drawing: each has its own.
    let mut lines = an_h().to_vec();
    lines.push(line(&[(200.0, 0.0), (300.0, 0.0)]));
    let made = routes(&lines, 10.0, 25.0, Some(start), Some(P::new(300.0, 0.0)));
    assert_eq!(made.len(), 2);
    assert!(made.iter().all(|r| r.round));
    assert_eq!((made[0].pts[0], made[1].pts[0]), (start, P::new(300.0, 0.0)));
}

#[test]
fn dots_and_nothing_at_all_are_no_trouble() {
    assert!(sewn(&[]).is_empty());
    assert!(sewn(&[(vec![], false), (vec![P::new(1.0, 1.0)], true), (vec![P::new(1.0, 1.0); 4], true)]).is_empty());
    // A full stop, 0.03 mm long, by a stem.
    let dot = line(&[(40.0, 100.0), (40.3, 100.0)]);
    assert_eq!(sewn(&[line(&[(0.0, 0.0), (0.0, 100.0)]), dot]).len(), 2);
}

/// A small generator of its own, so the drawings are the same every time.
fn random(seed: u64) -> impl FnMut(f64) -> f64 {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    move |to| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % 100_000) as f64 / 100_000.0 * to
    }
}

/// Whatever's drawn: every line twice, each route closed, the same each
/// time, and no longer than that.
#[test]
fn random_drawings_are_sewn_exactly_twice() {
    for seed in 1..200u64 {
        let mut r = random(seed);
        let lines: Vec<(Polyline, bool)> = (0..2 + (seed % 9) as usize)
            .map(|_| {
                let n = 2 + r(4.0) as usize;
                let l = (0..n).map(|_| P::new((r(40.0)).round() * 10.0, (r(40.0)).round() * 10.0)).collect();
                (l, n > 3 && r(1.0) < 0.4)
            })
            .collect();
        let kept = once(&lines);
        let drawn: Vec<(Polyline, bool)> = kept.iter().map(|l| (l.pts.clone(), false)).collect();
        if drawn.is_empty() {
            continue;
        }
        let made = sewn(&lines);
        assert_eq!(made, sewn(&lines), "seed {seed}");
        let across: f64 = links(&kept, 10.0).iter().filter(|l| l.gap > TOUCHING).map(|l| l.gap).sum();
        let want = 2.0 * (kept.iter().map(Line::long).sum::<f64>() + across);
        let long: f64 = made.iter().map(|r| polyline_length(&r.pts)).sum();
        // (Lines that touch are brought together, by 0.1 mm at most.)
        assert!((long - want).abs() < 4.0 * lines.len() as f64, "seed {seed}: {long}, not {want}");
        for r in &made {
            assert_eq!(r.pts.first(), r.pts.last(), "seed {seed}");
        }
        for l in &kept {
            for k in 1..20 {
                let at = l.long() * k as f64 / 20.0;
                let (q, on) = (l.point(at), l.point((at + 0.5).min(l.long())));
                // (Not at a corner, where it runs two ways.)
                if q.dist(on) > 0.1 && l.pts.iter().all(|p| p.dist(q) > 1.0) {
                    assert!(passes(&made, q, on - q) >= 2, "seed {seed}: {q:?}");
                }
            }
        }
    }
}
