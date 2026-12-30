//! Stitches made at one size, sewn at another as closely as they were.
//!
//! A letter in a BX font is needle points, not a shape: made bigger or
//! smaller, its satin opens up or crowds. Here its columns are found in
//! the points themselves. A satin (or a zigzag underlay) goes back and
//! forth between two edges; more or fewer stitches are laid between the
//! same two edges, at the slants they had, and a running stitch keeps its
//! stitch length. The order, the ends and the ways between are as they
//! were. What isn't read as either (a fill's rows) is only stretched.

use super::satin;
use crate::geom::{P, Polyline, cross};

/// A turn sharper than this (its cosine) is a stitch coming back.
const BACK: f64 = -0.3;
/// A turn wider than this (its cosine) is a corner of a running stitch.
const CORNER: f64 = 0.5;
/// The least a column is: this many stitches across, one after another.
const LEAST: usize = 4;
/// A stitch across has at most this many needle points along it (a wide
/// satin's split, or a texture). More make a fill's row.
const SPLITS: usize = 2;
/// A needle point along a stitch across isn't kept this near (units) to
/// another where the column is narrower than it was.
const PIECE: f64 = 5.0;
/// Closer than this (units), stitches back and forth are a tie: they stay
/// as many as they are.
const TIE: f64 = 0.5;
/// Rows further apart than this (units) aren't a fill's, and a stitch
/// shorter than this isn't one.
const ROWS: f64 = 10.0;
/// And a fill has at least this many, each further on than the last (an
/// underlay goes up and down a column a few times).
const LEAST_ROWS: usize = 6;
/// A stitch from one corner to the next up to this long (units) isn't
/// broken in two.
const WHOLE: f64 = 50.0;
/// A column ends where its spacing changes by this much: an underlay's
/// zigzag and the satin over it, or one column and the next.
const CHANGE: f64 = 2.5;

/// Stitches laid again.
#[derive(Clone, Debug, PartialEq)]
pub struct Respaced {
    pub pts: Polyline,
    /// Some of it couldn't be read, and is only stretched.
    pub stretched: bool,
}

/// The run of needle points `now`, which is the run `was` at another size
/// (point for point), with its stitches as far apart as they were in `was`.
pub fn respaced(was: &[P], now: &[P]) -> Respaced {
    let n = was.len();
    if n < 3 || now.len() != n {
        return Respaced { pts: now.to_vec(), stretched: false };
    }
    let mut out = Out { pts: vec![now[0]], stretched: false };
    // Where it comes back on itself, and its ends.
    let ends: Vec<usize> = std::iter::once(0)
        .chain((1..n - 1).filter(|&i| turn(was, i) < BACK))
        .chain([n - 1])
        .collect();
    let line: Vec<bool> = ends.windows(2).map(|w| across(&was[w[0]..=w[1]])).collect();
    let step = |j: usize| was[ends[j + 2]] - was[ends[j]];
    let middle = |j: usize| was[ends[j]].lerp(was[ends[j + 1]], 0.5);
    let (mut j, mut from) = (0, 0);
    while j < line.len() {
        let to = column(&line, &step, &middle, j);
        if to - j < LEAST {
            j += 1;
            continue;
        }
        run(was, now, from, ends[j], &mut out);
        satin_column(was, now, &ends[j..=to], &mut out);
        (from, j) = (ends[to], to);
    }
    run(was, now, from, n - 1, &mut out);
    Respaced { pts: out.pts, stretched: out.stretched }
}

struct Out {
    pts: Polyline,
    stretched: bool,
}

/// Whether the needle points from one turn back to the next are a stitch
/// across a column: straight, longer than next to nothing, and not in as
/// many pieces as a fill's row.
fn across(pts: &[P]) -> bool {
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let long = a.dist(b);
    let inner = &pts[1..pts.len() - 1];
    long >= 3.0 && inner.len() <= SPLITS && inner.iter().all(|&p| cross(b - a, p - a).abs() / long <= 1.5)
}

/// The turn at point `i`: the cosine of the angle from the stitch into it
/// to the one out of it (1 straight on, -1 straight back).
fn turn(pts: &[P], i: usize) -> f64 {
    let (u, v) = (pts[i] - pts[i - 1], pts[i + 1] - pts[i]);
    let l = u.len() * v.len();
    if l < 1e-9 { 1.0 } else { u.dot(v) / l }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// The column from line `j` on: the line after its last.
fn column(line: &[bool], step: &dyn Fn(usize) -> P, middle: &dyn Fn(usize) -> P, j: usize) -> usize {
    if !line[j] {
        return j;
    }
    let mut to = j + 1;
    while to < line.len() && line[to] {
        // It turns back over itself, an underlay done and its satin begun:
        // both its corners there are this column's end. (By the middles of
        // several stitches: in a tight bend, the inner edge goes back.)
        if to >= j + LEAST && to + LEAST <= line.len() {
            let (last, next) = (middle(to - 1) - middle(to - LEAST), middle(to + LEAST - 2) - middle(to - 1));
            if next.len().min(last.len()) > 1.0 && next.dot(last) < BACK * next.len() * last.len() {
                break;
            }
        }
        // Its spacing changes. (Both edges together: round a bend, one
        // hardly moves.)
        if to >= j + 3 {
            let next = (step(to - 1).len() + step(to - 2).len()) / 2.0;
            let pace = median((j.max(to.saturating_sub(8))..to - 2).map(|i| step(i).len()).collect());
            if next > pace * CHANGE + 3.0 || next * CHANGE + 3.0 < pace {
                break;
            }
        }
        to += 1;
    }
    to
}

/// A column whose stitches go across between `at`, one edge and the other
/// by turns.
fn satin_column(was: &[P], now: &[P], at: &[usize], out: &mut Out) {
    let m = at.len() - 1;
    let (p, q): (Vec<P>, Vec<P>) = at.iter().map(|&i| (was[i], now[i])).unzip();
    let apart = median((0..m - 1).map(|i| p[i].dist(p[i + 2])).collect());
    if apart < TIE {
        out.pts.extend(&now[at[0] + 1..=at[m]]);
        return;
    }
    // How many stitches each of the old ones is now: as many times as the
    // column grew along itself there.
    let along = |v: &[P], i: usize| {
        let (a, b) = (i.saturating_sub(2), (i + 3).min(m));
        let mut sum = 0.0;
        for k in a..b.max(a + 2) - 1 {
            if k + 2 <= m {
                let across = v[k + 1] - v[k];
                sum += cross(v[k + 2] - v[k], across).abs() / across.len().max(1e-9);
            }
        }
        sum
    };
    let whole = |v: &[P]| (0..m - 1).map(|i| v[i].dist(v[i + 2])).sum::<f64>();
    let grown = whole(&q) / whole(&p).max(1e-9);
    let mut far = vec![0.0];
    for i in 0..m {
        let (a, b) = (along(&p, i), along(&q, i));
        let grew = if a > TIE { b / a } else { grown };
        far.push(far[i] + grew.clamp(0.05, 20.0));
    }
    // (As many as leave it on the edge it ended on.)
    let least = if m % 2 == 0 { 2 } else { 1 };
    let count = {
        let half = ((far[m] - least as f64) / 2.0).round().max(0.0) as usize;
        least + 2 * half
    };
    let mut sewn = vec![q[0]];
    let (mut i, mut last) = (0, 0.0);
    for k in 1..=count {
        let d = far[m] * k as f64 / count as f64;
        while i + 1 < m && far[i + 1] < d {
            i += 1;
        }
        // (The corners at both ends are where they were: they square it.)
        let t = match k {
            1 if count > 2 => 1.0,
            _ if k + 1 == count && count > 3 => (m - 1) as f64,
            _ => i as f64 + ((d - far[i]) / (far[i + 1] - far[i])).min(1.0),
        };
        let to = if k == count { q[m] } else { edge(&q, k % 2, t) };
        // The needle points along it, where the stitch nearest it that goes
        // the same way had them: a texture is made of them.
        let like = nearest((last + t - 1.0) / 2.0, (k - 1) % 2, m - 1);
        let (a, b) = (at[like], at[like + 1]);
        let (start, dir) = (was[a], was[b] - was[a]);
        let (from, long) = (sewn[sewn.len() - 1], sewn[sewn.len() - 1].dist(to));
        let narrower = long < dir.len() * 0.98;
        let mut before = 0.0;
        for p in &was[a + 1..b] {
            let part = (*p - start).dot(dir) / dir.dot(dir).max(1e-9);
            if !narrower || (part - before) * long >= PIECE && (1.0 - part) * long >= PIECE {
                sewn.push(from.lerp(to, part));
                before = part;
            }
        }
        sewn.push(to);
        last = t;
    }
    // Stitches too long to lie flat are split, as ZigZag's own are, if the
    // font hasn't any as long.
    let longest = (at[0]..at[m]).map(|i| was[i].dist(was[i + 1])).fold(0.0, f64::max);
    out.pts.extend(&satin::split_top(&sewn, longest.max(satin::AUTO_MAX_WIDTH), 0.0)[1..]);
}

/// The even (`odd` 0) or odd number nearest `t`, up to `most`.
fn nearest(t: f64, odd: usize, most: usize) -> usize {
    let i = odd + 2 * ((t - odd as f64) / 2.0).round().max(0.0) as usize;
    if i > most { most - (most + odd) % 2 } else { i }
}

/// The edge of a column that its even (`odd` 0) or odd points are on, `t`
/// points along it.
fn edge(q: &[P], odd: usize, t: f64) -> P {
    let last = q.len() - 1 - (q.len() - 1 - odd) % 2;
    let t = t.clamp(odd as f64, last as f64);
    let i = odd + 2 * ((t - odd as f64) / 2.0) as usize;
    if i + 2 > last { q[last] } else { q[i].lerp(q[i + 2], (t - i as f64) / 2.0) }
}

/// Whether points `a` to `b` have rows laid beside each other, back and
/// forth: a fill. Each has more needle points along it than a stitch
/// across a column, or a step from it to the next.
fn rows(was: &[P], a: usize, b: usize) -> bool {
    // (The last row, how far on it was from the one before, and how many.)
    let (mut from, mut last, mut on, mut many) = (a, None::<(P, P)>, 0.0, 0);
    for i in a + 1..=b {
        if i < b && turn(was, i) > CORNER {
            continue;
        }
        let (start, dir) = (was[from], was[i] - was[from]);
        let row = i - from > SPLITS + 1 || i == b || turn(was, i) > BACK;
        from = i;
        // (A step to the next.)
        if dir.len() < ROWS {
            continue;
        }
        let was_on = std::mem::take(&mut on);
        if let Some((p, d)) = last
            && d.dot(dir) < -0.9 * d.len() * dir.len()
        {
            on = cross(d, start + dir * 0.5 - p) / d.len();
        }
        // (Each goes the other way from the last: on is on the other side.)
        let beside = row && on.abs() > TIE && on.abs() < ROWS && on * was_on <= 0.0;
        many = if beside { many + 1 } else { 1 };
        if many >= LEAST_ROWS {
            return true;
        }
        last = Some((start, dir));
    }
    false
}

/// A running stitch from point `a` to `b`, its corners kept.
fn run(was: &[P], now: &[P], a: usize, b: usize, out: &mut Out) {
    if rows(was, a, b) {
        out.pts.extend(&now[a + 1..=b]);
        out.stretched = true;
        return;
    }
    let mut from = a;
    for i in a + 1..=b {
        if i < b && turn(was, i) > CORNER {
            continue;
        }
        let long = |v: &[P]| v[from..=i].windows(2).map(|w| w[0].dist(w[1])).sum::<f64>();
        let (n, grew) = (i - from, long(now) / long(was).max(1e-9));
        // (One stitch between two corners is left whole, if not long: the
        // turn at a column's end.)
        let count = if n == 1 && long(now) <= WHOLE { 1 } else { ((n as f64 * grew).round() as usize).clamp(1, n * 20) };
        for k in 1..count {
            let t = n as f64 * k as f64 / count as f64;
            let j = (t as usize).min(n - 1);
            out.pts.push(now[from + j].lerp(now[from + j + 1], t - j as f64));
        }
        out.pts.push(now[i]);
        from = i;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> P {
        P::new(x, y)
    }

    /// A column `wide` across and `n` stitches long, down from `y`, each
    /// `apart` / 2 below the last.
    fn bar(wide: f64, n: usize, apart: f64, y: f64) -> Polyline {
        (0..=n).map(|i| p(if i % 2 == 0 { 0.0 } else { wide }, y + i as f64 * apart / 2.0)).collect()
    }

    fn sized(was: &[P], x: f64, y: f64) -> Respaced {
        respaced(was, &was.iter().map(|q| p(q.x * x, q.y * y)).collect::<Vec<_>>())
    }

    /// How far apart its stitches are along each edge: the least and most.
    fn apart(pts: &[P]) -> (f64, f64) {
        pts.windows(3).map(|w| w[0].dist(w[2])).fold((f64::MAX, 0.0), |(a, b), d| (a.min(d), b.max(d)))
    }

    #[test]
    fn a_satin_keeps_its_spacing_bigger_and_smaller() {
        let was = bar(30.0, 100, 4.0, 0.0);
        for (k, stitches) in [(2.0, 200), (1.5, 150), (0.5, 50)] {
            let now = sized(&was, k, k);
            assert!(!now.stretched);
            assert_eq!(now.pts.len(), stitches + 1, "{k}");
            // It begins and ends where it did, on the same two edges.
            assert_eq!((now.pts[0], now.pts[stitches]), (was[0] * k, was[100] * k));
            assert!(now.pts.iter().enumerate().all(|(i, q)| (q.x - if i % 2 == 0 { 0.0 } else { 30.0 * k }).abs() < 1e-9));
            // (An edge's first and last are where they were, not in step.)
            let (least, most) = apart(&now.pts[2..stitches - 1]);
            assert!(least > 3.9 && most < 4.1, "{k}: {least} to {most}");
        }
    }

    #[test]
    fn at_its_own_size_its_stitches_are_the_same() {
        // With a texture, a tie and a running stitch.
        let mut was = vec![p(0.0, -40.0), p(5.0, -40.0), p(0.0, -40.0), p(5.0, -40.0), p(0.0, -40.0), p(0.0, -20.0)];
        for (i, q) in bar(30.0, 60, 4.0, 0.0).into_iter().enumerate() {
            if i % 3 == 1 {
                let last = was[was.len() - 1];
                was.push(last.lerp(q, 0.4));
            }
            was.push(q);
        }
        let now = respaced(&was, &was);
        assert!(!now.stretched);
        assert_eq!(now.pts.len(), was.len());
        assert!(now.pts.iter().zip(&was).all(|(a, b)| a.dist(*b) < 1e-9));
        // And bigger, the texture's needle points are as many a stitch.
        let big = sized(&was, 2.0, 2.0);
        let inner = big.pts.iter().filter(|q| q.y >= 0.0 && q.x > 1.0 && q.x < 59.0).count();
        assert!((38..=42).contains(&inner), "{inner}");
    }

    #[test]
    fn an_underlay_and_the_satin_over_it_keep_a_spacing_each() {
        let mut was = bar(30.0, 20, 20.0, 0.0);
        let mut over = bar(30.0, 100, 4.0, 0.0);
        over.reverse();
        was.extend(&over);
        let now = sized(&was, 2.0, 2.0);
        assert!(!now.stretched);
        // (20 and 100 stitches, twice over, and the one between them.)
        assert!((now.pts.len() as i32 - 242).abs() <= 4, "{}", now.pts.len());
    }

    #[test]
    fn a_tight_bend_is_one_column() {
        // Its inner edge goes back a little as the outer one goes round.
        let was: Polyline = (0..=60)
            .map(|i| {
                let (sin, cos) = (i as f64 * std::f64::consts::PI / 60.0).sin_cos();
                p(cos, sin) * if i % 2 == 0 { 30.0 } else { -12.0 }
            })
            .collect();
        let now = sized(&was, 1.5, 1.5);
        assert!(now.pts.len().abs_diff(91) <= 2, "{}", now.pts.len());
        let outer = |pts: &[P]| {
            let far = pts.iter().map(|q| q.len()).fold(0.0, f64::max);
            let on: Polyline = pts.iter().copied().filter(|q| q.len() > far * 0.9).collect();
            on.windows(2).map(|w| w[0].dist(w[1])).fold(0.0, f64::max)
        };
        assert!(outer(&now.pts) < outer(&was) * 1.15, "{} from {}", outer(&now.pts), outer(&was));
    }

    #[test]
    fn stretched_one_way_only_what_grows_along_gets_stitches() {
        let was = bar(30.0, 100, 4.0, 0.0);
        // (Square to the stitches, which slant a little more or less.)
        assert!(sized(&was, 1.0, 2.0).pts.len().abs_diff(201) <= 2);
        assert!(sized(&was, 2.0, 1.0).pts.len().abs_diff(101) <= 2);
    }

    #[test]
    fn a_satin_made_too_wide_is_split() {
        let was = bar(50.0, 100, 4.0, 0.0);
        let now = sized(&was, 2.0, 2.0);
        let longest = now.pts.windows(2).map(|w| w[0].dist(w[1])).fold(0.0, f64::max);
        assert!(longest <= satin::AUTO_MAX_WIDTH + 1e-9, "{longest}");
        assert_eq!(now.pts.len(), 401);
    }

    #[test]
    fn a_running_stitch_keeps_its_length_and_corners() {
        let was: Polyline = (0..=10).map(|i| p(i as f64 * 20.0, 0.0)).chain((1..=5).map(|i| p(200.0, i as f64 * 20.0))).collect();
        let now = sized(&was, 2.0, 2.0);
        assert_eq!(now.pts.len(), 31);
        assert!(now.pts.contains(&p(400.0, 0.0)));
        assert!(now.pts.windows(2).all(|w| (w[0].dist(w[1]) - 20.0).abs() < 1e-9));
    }

    #[test]
    fn a_fills_rows_are_only_stretched() {
        let was: Polyline = (0..40)
            .flat_map(|r| (0..=5).map(move |i| p(if r % 2 == 0 { i as f64 } else { 5.0 - i as f64 } * 25.0, r as f64 * 4.0)))
            .collect();
        let now = sized(&was, 2.0, 2.0);
        assert!(now.stretched);
        assert_eq!(now.pts.len(), was.len());
        // And rows that turn straight into the next.
        let was: Polyline = was.chunks(6).enumerate().flat_map(|(r, row)| row[usize::from(r > 0)..].to_vec()).collect();
        assert!(sized(&was, 2.0, 2.0).stretched);
    }

    #[test]
    fn points_too_few_or_all_in_one_place_come_through() {
        assert_eq!(respaced(&[], &[]).pts, vec![]);
        assert_eq!(respaced(&[p(1.0, 1.0)], &[p(2.0, 2.0)]).pts, vec![p(2.0, 2.0)]);
        let same = vec![p(3.0, 3.0); 9];
        assert!(sized(&same, 2.0, 2.0).pts.iter().all(|q| *q == p(6.0, 6.0)));
        let line = vec![p(0.0, 0.0), p(20.0, 0.0), p(0.0, 0.0), p(20.0, 0.0), p(0.0, 0.0), p(20.0, 0.0)];
        assert!(sized(&line, 0.01, 0.01).pts.iter().all(|q| q.x.is_finite()));
    }
}
