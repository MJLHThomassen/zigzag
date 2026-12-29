//! Cross-stitch gone over in one line for all the crosses that share
//! corners, begun and finished wherever suits what's sewn before and after.
//!
//! The arms of the crosses are a graph: its nodes are the corners where
//! crosses meet and the middles where arms cross. A line can sew each half
//! of an arm just once if an even number of them meet at every corner but
//! the two it begins and finishes at. Where that isn't so, some are sewn
//! twice to make it so (the "route inspection" way, Edmonds and Johnson
//! 1973), and the line is laid through them all as Hierholzer does.

use super::patterns;
use crate::geom::{FillRule, P, Polyline};
use std::collections::{HashMap, VecDeque};

const NONE: u32 = u32::MAX;

/// A corner of a cross: 0 top left, 1 top right, 2 bottom right, 3 bottom
/// left. The one across from it is `k ^ 2`, the one beside it `k ^ 1`, and
/// the one above or below `k ^ 3`.
type Corner = usize;

/// Half an arm of a cross, from its middle: which cross, and which corner.
type Half = (usize, Corner);

/// Crosses that share corners, as each does with another of them.
#[derive(Debug)]
pub struct Part {
    /// Where the corners are.
    pub corners: Vec<P>,
    /// The cross each corner is a corner of: `round[v][k]` has it as its `k`.
    round: Vec<[u32; 4]>,
    cells: Vec<[u32; 4]>,
    middles: Vec<P>,
    /// The halves sewn twice in a line that comes back to where it began,
    /// a bit for each corner. (No way round in them: one that was would be
    /// as good left out.)
    twice: Vec<u8>,
}

/// How a place is come to, by the fewest halves sewn again on the way.
#[derive(Clone, Copy)]
struct Way {
    /// How many more halves are sewn twice than in a line that comes back
    /// to where it began: those on the way that weren't, less those that were.
    more: i32,
    /// The half last gone along, and the corner the way began at.
    by: Option<Half>,
    from: usize,
}

/// The parts of a shape's cross-stitch: a cross in every `cell`-sized
/// square whose center is inside it.
pub fn crosses(rings: &[Polyline], rule: FillRule, cell: f64) -> Vec<Part> {
    parts(patterns::cross_runs(rings, rule, cell), |x, y| P::new(x * cell, y * cell))
}

/// [`crosses`] on cells laid out with the shape (see [`patterns::cross_grid`]).
pub fn crosses_laid_out(rings: &[Polyline], rule: FillRule, sides: [f64; 4]) -> Vec<Part> {
    let Some((flat, place)) = patterns::in_cells(rings, sides) else { return Vec::new() };
    parts(patterns::cross_runs(&flat, rule, 1.0), |x, y| place(P::new(x, y)))
}

fn parts(runs: Vec<(i64, i64, i64)>, place: impl Fn(f64, f64) -> P) -> Vec<Part> {
    // Every cross and its corners.
    let mut known: HashMap<(i64, i64), u32> = HashMap::new();
    let mut at: Vec<(i64, i64)> = Vec::new();
    let mut round: Vec<[u32; 4]> = Vec::new();
    let mut cells: Vec<([u32; 4], P)> = Vec::new();
    let mut ends: Vec<u8> = Vec::new();
    for (r, first, last) in runs {
        for c in first..=last {
            let id = cells.len() as u32;
            let corners = [(c, r), (c + 1, r), (c + 1, r + 1), (c, r + 1)].map(|q| {
                *known.entry(q).or_insert_with(|| {
                    at.push(q);
                    round.push([NONE; 4]);
                    (at.len() - 1) as u32
                })
            });
            for (k, &v) in corners.iter().enumerate() {
                round[v as usize][k] = id;
            }
            cells.push((corners, place(c as f64 + 0.5, r as f64 + 0.5)));
            // Out along a row and back, it turns round at both ends: half
            // an arm of the last cross there and half of the other, again.
            ends.push(if c == first { 0b1001 } else { 0 } | if c == last { 0b0110 } else { 0 });
        }
    }
    // Those joined at their corners, together.
    let mut is = vec![NONE; cells.len()];
    let mut own = vec![NONE; at.len()];
    let mut out = Vec::new();
    for first in 0..cells.len() {
        if is[first] != NONE {
            continue;
        }
        let mut part = Part { corners: Vec::new(), round: Vec::new(), cells: Vec::new(), middles: Vec::new(), twice: Vec::new() };
        let mut members = vec![first];
        is[first] = 0;
        let mut k = 0;
        while let Some(&c) = members.get(k) {
            let corners = cells[c].0.map(|v| {
                let v = v as usize;
                if own[v] == NONE {
                    own[v] = part.corners.len() as u32;
                    part.corners.push(place(at[v].0 as f64, at[v].1 as f64));
                    part.round.push([NONE; 4]);
                    for &d in round[v].iter().filter(|&&d| d != NONE) {
                        if is[d as usize] == NONE {
                            is[d as usize] = members.len() as u32;
                            members.push(d as usize);
                        }
                    }
                }
                own[v]
            });
            for (q, &v) in corners.iter().enumerate() {
                part.round[v as usize][q] = k as u32;
            }
            part.cells.push(corners);
            part.middles.push(cells[c].1);
            part.twice.push(ends[c]);
            k += 1;
        }
        part.no_way_round_twice();
        out.push(part);
    }
    out
}

impl Part {
    /// The corner (or, past them, the middle) at either end of a half.
    fn node(&self, (c, k): Half, corner: bool) -> usize {
        if corner { self.cells[c][k] as usize } else { self.corners.len() + c }
    }

    /// The halves that meet at a corner or a middle.
    fn halves(&self, node: usize) -> impl Iterator<Item = Half> + '_ {
        let n = self.corners.len();
        (0..4).filter_map(move |k| match node.checked_sub(n) {
            Some(c) => Some((c, k)),
            None => Some((self.round[node][k], k)).filter(|h| h.0 != NONE).map(|(c, k)| (c as usize, k)),
        })
    }

    /// Of the halves sewn twice, only those that are needed: ones that go
    /// round and come back to where they began are left at once. (A row of
    /// one cross has both its ends in it, which with the row under it, one
    /// cross too, go round.) What's left joins the same odd corners.
    fn no_way_round_twice(&mut self) {
        let nodes = self.corners.len() + self.cells.len();
        let mut odd = vec![false; nodes];
        for c in 0..self.cells.len() {
            for k in (0..4).filter(|k| self.twice[c] >> k & 1 == 1) {
                odd[self.cells[c][k] as usize] ^= true;
                odd[self.corners.len() + c] ^= true;
            }
        }
        // A tree through each lot of them, and up it from its leaves.
        let mut by: Vec<Option<Half>> = vec![None; nodes];
        let mut seen = vec![false; nodes];
        let mut order: Vec<usize> = Vec::with_capacity(nodes);
        for root in 0..self.corners.len() {
            if std::mem::replace(&mut seen[root], true) {
                continue;
            }
            let mut k = order.len();
            order.push(root);
            while let Some(&node) = order.get(k) {
                for h in self.halves(node) {
                    let to = self.node(h, node >= self.corners.len());
                    if self.twice[h.0] >> h.1 & 1 == 1 && !std::mem::replace(&mut seen[to], true) {
                        by[to] = Some(h);
                        order.push(to);
                    }
                }
                k += 1;
            }
        }
        self.twice.fill(0);
        for &node in order.iter().rev() {
            if odd[node] && let Some(h) = by[node] {
                self.twice[h.0] |= 1 << h.1;
                let to = self.node(h, node >= self.corners.len());
                odd[to] ^= true;
            }
        }
    }

    /// How far it is from one corner to the next, at the least.
    pub fn side(&self) -> f64 {
        let [a, b, _, d] = self.cells[0].map(|v| self.corners[v as usize]);
        a.dist(b).min(a.dist(d))
    }

    /// Whether corner `v` has fewer crosses round it than there can be.
    pub fn at_edge(&self, v: usize) -> bool {
        self.round[v].contains(&NONE)
    }

    /// The corner nearest `p`, and how far off it is.
    pub fn nearest(&self, p: P) -> (f64, usize) {
        (0..self.corners.len())
            .map(|v| (self.corners[v].dist(p), v))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((f64::INFINITY, 0))
    }

    /// How each corner and middle is best come to from one of `from`: a
    /// line that begins there and finishes here has the halves on the way
    /// sewn once that were sewn twice, and the others twice.
    fn ways(&self, from: &[usize]) -> Vec<Option<Way>> {
        let mut ways: Vec<Option<Way>> = vec![None; self.corners.len() + self.cells.len()];
        let mut next: VecDeque<(usize, Way)> = from.iter().map(|&v| (v, Way { more: 0, by: None, from: v })).collect();
        while let Some((node, way)) = next.pop_front() {
            if ways[node].is_some() {
                continue;
            }
            ways[node] = Some(way);
            for h in self.halves(node) {
                let to = self.node(h, node >= self.corners.len());
                if ways[to].is_some() {
                    continue;
                }
                let on = |more| Way { more: way.more + more, by: Some(h), from: way.from };
                // (Those to be sewn twice anyway first.)
                if self.twice[h.0] >> h.1 & 1 == 1 { next.push_front((to, on(-1))) } else { next.push_back((to, on(1))) }
            }
        }
        ways
    }

    /// Where a line is best begun and finished, with the least sewn twice:
    /// begun at `begin`, if that's settled, and finished at one of `to`, if
    /// there are any that takes no more than `most` (units) sewn again. Of
    /// two as good, the one that's first.
    pub fn ends(&self, begin: Option<usize>, to: &[usize], most: f64) -> (usize, usize) {
        let least = |ways: &[Option<Way>], of: &mut dyn Iterator<Item = usize>| {
            of.filter_map(|v| Some((v, ways[v]?))).min_by_key(|(_, way)| way.more)
        };
        let all = || 0..self.corners.len();
        let half = self.corners[self.cells[0][0] as usize].dist(self.middles[0]);
        if let Some(from) = begin {
            let ways = self.ways(&[from]);
            let near = least(&ways, &mut to.iter().copied()).filter(|(_, way)| f64::from(way.more) * half <= most);
            return (from, near.or_else(|| least(&ways, &mut all())).map_or(from, |end| end.0));
        }
        if !to.is_empty() {
            return least(&self.ways(to), &mut all()).map_or((to[0], to[0]), |(v, way)| (v, way.from));
        }
        // (The way furthest from it, and from there: the longest there is.)
        let end = least(&self.ways(&[0]), &mut all()).map_or(0, |end| end.0);
        (least(&self.ways(&[end]), &mut all()).map_or(end, |begin| begin.0), end)
    }

    /// Every cross sewn `times` over, in a line from corner `from` to `to`.
    pub fn line(&self, times: usize, from: usize, to: usize) -> Polyline {
        let mut twice = self.twice.clone();
        let ways = self.ways(&[from]);
        let mut node = to;
        while let Some((c, k)) = ways[node].and_then(|w| w.by) {
            twice[c] ^= 1 << k;
            node = self.node((c, k), node >= self.corners.len());
        }
        let mut line = Polyline::new();
        for _ in 1..times {
            line.extend(self.through(&self.twice, from));
            line.pop();
        }
        line.extend(self.through(&twice, from));
        line
    }

    /// The line from corner `from` that sews every half once, and those of
    /// `twice` again. It keeps on along a row, and comes back along it when
    /// it ends: so the crosses in it have one arm on top and the other in
    /// turn, as they always have.
    fn through(&self, twice: &[u8], from: usize) -> Polyline {
        let mut left: Vec<[u8; 4]> = twice.iter().map(|t| [0, 1, 2, 3].map(|k| 1 + (t >> k & 1))).collect();
        // Where the line has got to: the half it came by, and whether that
        // was to the cross's middle.
        let mut going: Vec<(u32, Corner, bool)> = vec![(NONE, 1, false)];
        let mut gone: Vec<(u32, Corner, bool)> = Vec::new();
        while let Some(&(c, k, middle)) = going.last() {
            let next = if middle {
                // Straight on over the other arm, or turning round there.
                [k ^ 2, k ^ 3, k ^ 1, k].into_iter().map(|q| (c, q)).find(|&(c, q)| left[c as usize][q] > 0)
            } else {
                let round = &self.round[if c == NONE { from } else { self.cells[c as usize][k] as usize }];
                [k ^ 1, k, k ^ 3, k ^ 2]
                    .into_iter()
                    .map(|q| (round[q], q))
                    .find(|&(c, q)| c != NONE && left[c as usize][q] > 0)
            };
            match next {
                Some((c, q)) => {
                    left[c as usize][q] -= 1;
                    going.push((c, q, !middle));
                }
                // (Nowhere on from here: the line's end, or that of a way
                // round to be put into it where it leaves it.)
                None => gone.extend(going.pop()),
            }
        }
        debug_assert!(left.iter().flatten().all(|&n| n == 0), "some of it isn't sewn");
        let mut line: Polyline = Vec::with_capacity(gone.len() / 2 + 1);
        for i in (0..gone.len()).rev() {
            let (c, k, middle) = gone[i];
            if !middle {
                line.push(self.corners[if c == NONE { from } else { self.cells[c as usize][k] as usize }]);
            } else if i == 0 || gone[i - 1].1 != k ^ 2 {
                line.push(self.middles[c as usize]);
            }
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Crosses 20 across where `rows` has an `x`.
    fn of(rows: &[&str]) -> Vec<Part> {
        let at = |(c, r): (usize, usize)| {
            let (x, y) = (c as f64 * 20.0, r as f64 * 20.0);
            vec![P::new(x, y), P::new(x + 20.0, y), P::new(x + 20.0, y + 20.0), P::new(x, y + 20.0)]
        };
        let rings: Vec<Polyline> = (rows.iter().enumerate())
            .flat_map(|(r, row)| row.chars().enumerate().filter(|x| x.1 == 'x').map(move |(c, _)| (c, r)))
            .map(at)
            .collect();
        crosses(&rings, FillRule::NonZero, 20.0)
    }

    /// Rows of crosses here and there, never the same twice.
    fn patchy(seed: u32) -> Vec<String> {
        let mut seed = seed;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            if seed >> 16 & 3 == 0 { ' ' } else { 'x' }
        };
        (0..7).map(|_| (0..9).map(|_| next()).collect()).collect()
    }

    /// How many times each half of an arm is in `line`, by where its middle
    /// is. Nothing else may be.
    fn halves(line: &[P]) -> HashMap<(i64, i64), usize> {
        let mut out = HashMap::new();
        for w in line.windows(2) {
            let (d, len) = (w[1] - w[0], w[0].dist(w[1]));
            assert!((d.x.abs() - d.y.abs()).abs() < 1e-6 && len < 28.3 && len > 14.1, "{w:?} isn't an arm");
            for t in if len > 20.0 { vec![0.25, 0.75] } else { vec![0.5] } {
                let p = w[0].lerp(w[1], t);
                *out.entry((p.x.round() as i64, p.y.round() as i64)).or_insert(0) += 1;
            }
        }
        out
    }

    #[test]
    fn a_line_sews_every_arm_from_any_corner_to_any_other() {
        for seed in 0..20 {
            let rows = patchy(seed);
            for part in of(&rows.iter().map(String::as_str).collect::<Vec<_>>()) {
                let n = part.corners.len();
                for (from, to) in [(0, 0), (0, n - 1), (n - 1, n / 2), (n / 3, n / 4)] {
                    for times in 1..=3 {
                        let line = part.line(times, from, to);
                        assert_eq!((line[0], line[line.len() - 1]), (part.corners[from], part.corners[to]));
                        let sewn = halves(&line);
                        assert_eq!(sewn.len(), part.cells.len() * 4, "{rows:?}");
                        assert!(sewn.values().all(|k| (times..=times * 2).contains(k)), "{rows:?} {sewn:?}");
                    }
                }
            }
        }
    }

    /// A cross by itself, or in a row, a column or corner to corner, takes
    /// just two halves again: none is sewn twice over.
    #[test]
    fn thin_parts_arent_sewn_twice() {
        let again = |rows: &[&str]| {
            let parts = of(rows);
            assert_eq!(parts.len(), 1);
            let (from, to) = parts[0].ends(None, &[], 0.0);
            let line = parts[0].line(1, from, to);
            halves(&line).values().sum::<usize>() - parts[0].cells.len() * 4
        };
        assert_eq!(again(&["x"]), 2);
        assert_eq!(again(&["xxxxxxxx"]), 2);
        assert_eq!(again(&["x"; 8]), 2);
        assert_eq!(again(&["x  ", " x ", "  x"]), 6, "one arm of each, to go on to the next");
        assert_eq!(again(&["xxxxxxxx"; 4]), 8, "half as many as coming back to where it began");
    }

    /// Finished where it's asked to, if that's not too much sewn again.
    #[test]
    fn a_line_ends_where_the_thread_goes_on() {
        let part = &of(&["xxxxxx"; 5])[0];
        let at = |x: f64, y: f64| part.nearest(P::new(x, y)).1;
        let (begin, below) = (at(0.0, 0.0), [at(120.0, 100.0), at(60.0, 100.0)]);
        let (from, to) = part.ends(Some(begin), &below, 1000.0);
        assert!(from == begin && below.contains(&to));
        assert_ne!(part.ends(Some(at(60.0, 0.0)), &below[1..], 0.0).1, below[1], "too much again");
        assert!(below.contains(&part.ends(None, &below, 0.0).1), "begun wherever's best for it");
        assert!(part.at_edge(begin) && !part.at_edge(at(60.0, 60.0)));
    }

    /// Those that share only a corner are one part; those that don't, two.
    #[test]
    fn crosses_that_share_a_corner_are_sewn_in_one_go() {
        assert_eq!(of(&["x ", " x"]).len(), 1);
        assert_eq!(of(&["x x", "x x"]).len(), 2);
        // Laid out with the shape and turned, they're the same.
        let sq = |x: f64, y: f64| vec![P::new(x, y), P::new(x + 20.0, y), P::new(x + 20.0, y + 20.0), P::new(x, y + 20.0)];
        let turn = |p: P| P::new(p.x * 0.8 - p.y * 0.6 + 7.0, p.x * 0.6 + p.y * 0.8 - 3.0);
        let flat = [sq(0.0, 0.0), sq(20.0, 20.0), sq(60.0, 0.0)];
        let turned: Vec<Polyline> = flat.iter().map(|r| r.iter().map(|&p| turn(p)).collect()).collect();
        let a = crosses(&flat, FillRule::NonZero, 20.0);
        let b = crosses_laid_out(&turned, FillRule::NonZero, [16.0, 12.0, -12.0, 16.0]);
        assert_eq!((a.len(), b.len()), (2, 2));
        for (p, q) in a.iter().flat_map(|part| &part.corners).zip(b.iter().flat_map(|part| &part.corners)) {
            assert!(turn(*p).dist(*q) < 1e-6);
        }
    }
}
