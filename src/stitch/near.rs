//! What of a list of things (an outline's edges, a halftone's dots) is
//! nearest a point, without measuring every one of them.

use crate::geom::{Bounds, P, Polyline, cross};
use std::cell::Cell;

/// How far `p` is from box `b` (nothing, inside it).
pub(crate) fn off(b: &Bounds, p: P) -> f64 {
    P::new(
        (b.min.x - p.x).max(p.x - b.max.x).max(0.0),
        (b.min.y - p.y).max(p.y - b.max.y).max(0.0),
    )
    .len()
}

/// Whether the way from `from` to `to` can meet what's in box `b`, by how
/// far each reaches up and down and across.
pub(crate) fn passes(b: &Bounds, from: P, to: P) -> bool {
    // (How far off rounding can put a crossing of two lines that run
    // nearly the same way.)
    const SLACK: f64 = 0.01;
    from.x.min(to.x) <= b.max.x + SLACK
        && from.x.max(to.x) >= b.min.x - SLACK
        && from.y.min(to.y) <= b.max.y + SLACK
        && from.y.max(to.y) >= b.min.y - SLACK
}

/// The box of `pts`.
pub(crate) fn within<'a>(pts: impl IntoIterator<Item = &'a P>) -> Bounds {
    let mut b = Bounds::empty();
    pts.into_iter().for_each(|&p| b.add(p));
    b
}

/// The boxes a list of things are within, in the list's order, and the
/// boxes of every [`Boxes::GROUP`] of those, and so on up: a whole run of
/// the list too far away to matter is passed over at once.
///
/// What's found is just what going through the list would find, the first
/// of two as near: which one it is decides where stitches go.
pub(crate) struct Boxes {
    /// (The things' own first.)
    levels: Vec<Vec<Bounds>>,
}

impl Boxes {
    pub(crate) const GROUP: usize = 16;
    /// How much nearer a box can seem, for rounding, than what's in it.
    const SLACK: f64 = 1e-6;

    pub(crate) fn new(things: Vec<Bounds>) -> Self {
        let mut levels = vec![things];
        while levels[levels.len() - 1].len() > Self::GROUP {
            let up = levels[levels.len() - 1]
                .chunks(Self::GROUP)
                .map(|boxes| {
                    let mut b = Bounds::empty();
                    boxes.iter().for_each(|x| {
                        b.add(x.min);
                        b.add(x.max);
                    });
                    b
                })
                .collect();
            levels.push(up);
        }
        Boxes { levels }
    }

    /// Drop a sewn component without changing any other component's index.
    pub(crate) fn remove(&mut self, mut k: usize) {
        self.levels[0][k] = Bounds::empty();
        for level in 1..self.levels.len() {
            k /= Self::GROUP;
            let mut outer = Bounds::empty();
            for b in self.levels[level - 1].iter().skip(k * Self::GROUP).take(Self::GROUP) {
                if !b.is_empty() {
                    outer.add(b.min);
                    outer.add(b.max);
                }
            }
            self.levels[level][k] = outer;
        }
    }

    /// The nearest few, breaking ties by the current sewing order, not
    /// the order the boxes happen to be visited in.
    pub(crate) fn few<T>(
        &self, p: P, count: usize, measure: impl Fn(usize) -> (f64, usize, T),
    ) -> Vec<(f64, usize, T)> {
        let mut found: Vec<(f64, usize, T)> = Vec::with_capacity(count + 1);
        let mut limit = f64::INFINITY;
        let mut stack = vec![(self.levels.len() - 1, 0, 0.)];
        while let Some((level, first, distance)) = stack.pop() {
            if distance > limit { continue; }
            let before = stack.len();
            for (i, b) in self.levels[level].iter().enumerate().skip(first).take(Self::GROUP) {
                let distance = off(b, p);
                if b.is_empty() || distance > limit { continue; }
                if level > 0 {
                    stack.push((level - 1, i * Self::GROUP, distance));
                    continue;
                }
                let item = measure(i);
                let at = found.partition_point(|v| (v.0, v.1) <= (item.0, item.1));
                if at < count {
                    found.insert(at, item);
                    if found.len() >= count {
                        found.truncate(count);
                        limit = found[count - 1].0 + Self::SLACK;
                    }
                }
            }
            // Visit nearer groups first so most others are ruled out.
            stack[before..].sort_unstable_by(|a, b| b.2.total_cmp(&a.2));
        }
        found
    }

    /// The things, in order, that `may` says could matter by their boxes
    /// and by those of the runs they're in.
    pub(crate) fn each(&self, may: impl Fn(&Bounds) -> bool, mut thing: impl FnMut(usize)) {
        let top = self.levels.len() - 1;
        // (Level and place of what's still to be looked at, next one last.)
        let mut left: Vec<(usize, usize)> =
            (0..self.levels[top].len()).rev().map(|k| (top, k)).collect();
        while let Some((level, k)) = left.pop() {
            if !may(&self.levels[level][k]) {
                continue;
            }
            if level == 0 {
                thing(k);
                continue;
            }
            let from = k * Self::GROUP;
            let to = (from + Self::GROUP).min(self.levels[level - 1].len());
            left.extend((from..to).rev().map(|k| (level - 1, k)));
        }
    }

    /// The nearest of the things to `p`, by `measure`: how far one is, and
    /// what to say of it (`None`: it doesn't count). No nearer than its box.
    pub(crate) fn nearest<T>(
        &self,
        p: P,
        measure: impl Fn(usize) -> Option<(f64, T)>,
    ) -> Option<(f64, T)> {
        // Somewhere near first, which rules out most of the rest.
        let mut k = 0;
        for level in (0..self.levels.len()).rev() {
            let from = k * Self::GROUP;
            let boxes = &self.levels[level];
            let to = if level == self.levels.len() - 1 {
                boxes.len()
            } else {
                (from + Self::GROUP).min(boxes.len())
            };
            k = (from..to).min_by(|&a, &b| off(&boxes[a], p).total_cmp(&off(&boxes[b], p)))?;
        }
        let limit = Cell::new(measure(k).map_or(f64::INFINITY, |(d, _)| d));
        let mut best: Option<(f64, T)> = None;
        self.each(
            |b| off(b, p) <= limit.get() + Self::SLACK,
            |k| {
                if let Some(found) = measure(k)
                    && best.as_ref().is_none_or(|b| found.0 < b.0)
                {
                    limit.set(limit.get().min(found.0));
                    best = Some(found);
                }
            },
        );
        best
    }
}

/// A corner that turns less than this (radians: 5°) is moved out as if it
/// didn't.
const ALMOST_STRAIGHT: f64 = std::f64::consts::PI / 36.0;

/// The edges of an outline's closed rings, a few to a box. (A distorted
/// outline has thousands, and what finds a satin's columns asks of every
/// corner and every point of its skeleton.) The rings aren't kept: each
/// question is given the ones this was made of.
pub(crate) struct Edges {
    /// Runs of edges: the ring each is of, its first edge and the one after
    /// its last.
    runs: Vec<(usize, usize, usize)>,
    boxes: Boxes,
}

impl Edges {
    /// How many edges are passed over together, where they're all too far
    /// away.
    const RUN: usize = 8;

    pub(crate) fn new(rings: &[Polyline]) -> Self {
        let runs: Vec<(usize, usize, usize)> = rings
            .iter()
            .enumerate()
            .flat_map(|(k, r)| {
                let n = r.len();
                (0..n).step_by(Self::RUN).map(move |i| (k, i, (i + Self::RUN).min(n)))
            })
            .collect();
        let boxes = runs.iter().map(|&(k, from, to)| {
            let r = &rings[k];
            within((from..=to).map(|i| &r[i % r.len()]))
        });
        let boxes = Boxes::new(boxes.collect());
        Edges { runs, boxes }
    }

    /// The edges of run `k`: the ring each is of, which it is, its ends.
    fn run<'a>(
        &self,
        rings: &'a [Polyline],
        k: usize,
    ) -> impl Iterator<Item = (usize, usize, P, P)> + use<'a> {
        let (ring, from, to) = self.runs[k];
        let r = &rings[ring];
        (from..to).map(move |i| (ring, i, r[i], r[(i + 1) % r.len()]))
    }

    /// The nearest of the edges to `p`, by what `measure` says of each: how
    /// far off it is (no nearer than it is), and what to say of it.
    pub(crate) fn nearest<T>(
        &self,
        rings: &[Polyline],
        p: P,
        measure: impl Fn(usize, usize, P, P) -> Option<(f64, T)>,
    ) -> Option<(f64, T)> {
        self.boxes.nearest(p, |k| {
            let mut best: Option<(f64, T)> = None;
            for (ring, edge, a, b) in self.run(rings, k) {
                if let Some(found) = measure(ring, edge, a, b)
                    && best.as_ref().is_none_or(|b| found.0 < b.0)
                {
                    best = Some(found);
                }
            }
            best
        })
    }

    /// Whether `p`, outside the outline, would be inside it moved out by `by`
    /// as [`crate::boolean::offset`] moves it: no further than that from
    /// one of its edges, or from the lines of both edges past a corner.
    pub(crate) fn within(&self, rings: &[Polyline], p: P, by: f64) -> bool {
        // How far along its edges a corner's point can reach.
        let point = by / (crate::boolean::SHARPEST * 0.5).tan();
        let reach = by.hypot(point);
        let past_corner = |before: P, corner: P, after: P| {
            let (u, v, q) = ((corner - before).norm(), (after - corner).norm(), p - corner);
            if q.dot(u) < 0.0 || q.dot(v) > 0.0 || cross(u, v).atan2(u.dot(v)).abs() < ALMOST_STRAIGHT {
                return false;
            }
            // (Cut off square to the corner, where its point is furthest.)
            let side = if u.perp().dot(v) > 0.0 { -u.perp() } else { u.perp() };
            let out = u - v;
            cross(u, q).abs() <= by
                && cross(v, q).abs() <= by
                && q.dot(out) <= (side * by + u * point).dot(out)
        };
        let found = Cell::new(false);
        self.boxes.each(
            |b| !found.get() && off(b, p) <= reach,
            |k| {
                found.set(self.run(rings, k).any(|(ring, i, a, b)| {
                    let r = &rings[ring];
                    super::skeleton::nearest_on(a, b, p).1.dist(p) <= by
                        || past_corner(r[(i + r.len() - 1) % r.len()], a, b)
                }));
            },
        );
        found.get()
    }

    /// The first place a ray from `from` along `dir` meets the outline (not
    /// at `from` itself), within `reach`: the ring, its edge, how far along
    /// that it is, and where.
    pub(crate) fn hit(
        &self,
        rings: &[Polyline],
        from: P,
        dir: P,
        reach: f64,
    ) -> Option<(usize, usize, f64, P)> {
        let mut best: Option<(f64, (usize, usize, f64, P))> = None;
        // (Only as far as it's met so far.)
        let far = Cell::new(reach);
        self.boxes.each(
            |b| passes(b, from, from + dir * far.get()),
            |k| {
                for (ring, edge, a, b) in self.run(rings, k) {
                    let e = b - a;
                    let den = cross(dir, e);
                    if den.abs() < 1e-12 {
                        continue;
                    }
                    let w = a - from;
                    let s = cross(w, e) / den; // along the ray
                    let t = cross(w, dir) / den; // along the edge
                    if s > 1e-3
                        && s <= reach
                        && (-1e-9..=1.0 + 1e-9).contains(&t)
                        && best.is_none_or(|(bs, _)| s < bs)
                    {
                        let t = t.clamp(0.0, 1.0);
                        best = Some((s, (ring, edge, t, a.lerp(b, t))));
                        far.set(s);
                    }
                }
            },
        );
        best.map(|(_, at)| at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_few_preserves_swap_order_and_prunes_sewn_components() {
        let at: Vec<_> = (0..1024).map(|i| P::new((i % 32) as f64, (i / 32) as f64)).collect();
        let mut boxes = Boxes::new(at.iter().map(|&p| Bounds { min: p, max: p }).collect());
        let mut left: Vec<_> = (0..at.len()).collect();
        let mut rank = left.clone();
        let mut measured = 0;
        while !left.is_empty() {
            let p = at[left[0]];
            let calls = Cell::new(0);
            let near = boxes.few(p, 12, |k| {
                calls.set(calls.get() + 1);
                (p.dist(at[k]), rank[k], k)
            });
            measured += calls.get();
            let mut plain: Vec<_> = left.iter().enumerate().map(|(i, &k)| (p.dist(at[k]), i, k)).collect();
            plain.sort_by(|a, b| a.0.total_cmp(&b.0));
            plain.truncate(12);
            assert_eq!(near, plain);
            let i = left.len() / 3;
            boxes.remove(left.swap_remove(i));
            if let Some(&k) = left.get(i) { rank[k] = i; }
        }
        assert!(measured < at.len() * 100, "{measured} candidates");
    }

    #[test]
    fn the_nearest_is_the_one_going_through_them_all_finds() {
        // Places in rows, many as near as each other to where it's asked.
        let at: Vec<P> = (0..3000)
            .map(|i| P::new(f64::from(i % 60) * 4.0, f64::from(i / 60) * 4.0))
            .collect();
        let things = at.iter().map(|&p| Bounds { min: p, max: p }).collect();
        let boxes = Boxes::new(things);
        for (x, y) in [(2.0, 2.0), (118.0, 100.0), (-50.0, 90.0), (81.5, 500.0), (236.0, 196.0)] {
            let p = P::new(x, y);
            // (Every seventh doesn't count.)
            let measure = |k: usize| (k % 7 != 0).then(|| (at[k].dist(p), k));
            let mut plain: Option<(f64, usize)> = None;
            for k in 0..at.len() {
                if let Some(m) = measure(k)
                    && plain.is_none_or(|b| m.0 < b.0)
                {
                    plain = Some(m);
                }
            }
            let asked = Cell::new(0);
            let found = boxes.nearest(p, |k| {
                asked.set(asked.get() + 1);
                measure(k)
            });
            assert_eq!(found, plain);
            assert!(asked.get() < 150, "{} of {} measured", asked.get(), at.len());
        }
        assert_eq!(Boxes::new(Vec::new()).nearest(P::default(), |k| Some((0.0, k))), None);
    }
    #[test]
    fn a_ray_and_the_nearest_edge_are_as_every_edge_says() {
        // A star with a notched edge, and a hole.
        let star = |n: usize, r: f64| -> Polyline {
            (0..n)
                .map(|i| {
                    let a = i as f64 * std::f64::consts::TAU / n as f64;
                    P::new(a.cos(), a.sin()) * (r * if i % 2 == 0 { 1.0 } else { 0.8 })
                })
                .collect()
        };
        let rings = vec![star(400, 100.0), star(60, 30.0)];
        let edges = Edges::new(&rings);
        let all = || {
            rings.iter().enumerate().flat_map(|(k, r)| {
                (0..r.len()).map(move |i| (k, i, r[i], r[(i + 1) % r.len()]))
            })
        };
        for k in 0..300 {
            let turn = f64::from(k) * 0.37;
            let from = P::new(f64::from(k % 23) * 8.0 - 90.0, f64::from(k % 17) * 11.0 - 90.0);
            let dir = P::new(turn.cos(), turn.sin());
            let mut plain: Option<(f64, usize, usize)> = None;
            for (ring, edge, a, b) in all() {
                let (e, w) = (b - a, a - from);
                let den = cross(dir, e);
                let (s, t) = (cross(w, e) / den, cross(w, dir) / den);
                if s > 1e-3 && s <= 80.0 && (0.0..=1.0).contains(&t) && plain.is_none_or(|p| s < p.0) {
                    plain = Some((s, ring, edge));
                }
            }
            let hit = edges.hit(&rings, from, dir, 80.0);
            assert_eq!(hit.map(|h| (h.0, h.1)), plain.map(|p| (p.1, p.2)), "{from:?} {dir:?}");
            let away = |_, _, a: P, b: P| Some((a.lerp(b, 0.5).dist(from), a));
            let plain = all().map(|(k, i, a, b)| away(k, i, a, b).unwrap());
            let plain = plain.min_by(|a, b| a.0.total_cmp(&b.0));
            assert_eq!(edges.nearest(&rings, from, away), plain);
        }
    }
    #[test]
    fn a_point_is_within_an_outline_moved_out_as_the_moved_outline_says() {
        use crate::boolean;
        use crate::geom::{Banded, FillRule};
        // Square corners and slanting ones, points sharp and blunt, a notch
        // and a hole.
        let ring = |at: &[(f64, f64)]| at.iter().map(|&(x, y)| P::new(x, y)).collect::<Polyline>();
        let shape = [
            ring(&[(0.0, 0.0), (60.0, 0.0), (75.0, 8.0), (60.0, 16.0), (60.0, 40.0), (90.0, 43.0)]
                .into_iter()
                .chain([(60.0, 46.0), (60.0, 60.0), (32.0, 60.0), (30.0, 30.0), (28.0, 60.0), (0.0, 50.0)])
                .collect::<Vec<_>>()),
            ring(&[(10.0, 10.0), (10.0, 20.0), (22.0, 15.0)]),
        ];
        let rings = boolean::normalize(&shape, FillRule::EvenOdd);
        let (area, edges) = (Banded::new(&rings, FillRule::EvenOdd), Edges::new(&rings));
        for by in [0.7, 3.0, 6.0] {
            let moved = boolean::offset(&shape, FillRule::EvenOdd, by);
            let (grown, line) = (Banded::new(&moved, FillRule::NonZero), Edges::new(&moved));
            let (mut inside, mut asked) = (0, 0);
            for k in 0..160 * 130 {
                let p = P::new(f64::from(k % 160) * 0.77 - 14.0, f64::from(k / 160) * 0.71 - 14.0);
                // (On the moved outline itself, it's in or out by rounding.)
                let off = line.nearest(&moved, p, |_, _, a, b| {
                    Some((crate::stitch::skeleton::nearest_on(a, b, p).1.dist(p), ()))
                });
                if off.unwrap().0 < 0.02 {
                    continue;
                }
                let found = area.inside(p) || edges.within(&rings, p, by);
                assert_eq!(found, grown.inside(p), "{p:?} by {by}");
                asked += 1;
                inside += usize::from(found && !area.inside(p));
            }
            assert!(asked > 19_000 && inside > 200, "{inside} of {asked}");
        }
    }
}
