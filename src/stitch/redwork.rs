//! Redwork: a drawing of lines sewn in one piece of thread, every line
//! exactly twice, as it's embroidered by hand and as Ink/Stitch's Redwork
//! does it. Going over every line twice, an even number of passes comes
//! together everywhere, so there's always a way round that begins and ends
//! in one place without a cut: out along the lines, and back over them.
//!
//! The lines are only read: what's sewn follows them as they're edited.

use super::stroke::RUN_TOLERANCE;
use crate::geom::{P, Polyline, cross, stitch_along};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

/// Lines this near (units: 0.1 mm) touch, as in Merge Run Segments: there's
/// no stitch between them.
const TOUCHING: f64 = 1.0;
/// A line this far along another (units) is the same line drawn twice.
const DOUBLED: f64 = 5.0;
/// A point set for the start or the end this near a line's own end or a
/// place lines meet is there (units: the shortest stitch).
const KEEP: f64 = 3.0;

/// A connected part of the drawing, stitched.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub pts: Polyline,
    /// It ends where it begins, so it can begin anywhere along itself.
    pub round: bool,
}

/// The ways round `lines` (closed or not) in stitches of `len`: one for
/// each part of the drawing that's in one piece once lines no more than
/// `gap` apart are joined, by the shortest stitches that will. One begins
/// and ends at `start` (or `end`, where there's no start), the point of the
/// lines nearest it; with both, it goes on over its own lines to the end.
pub fn routes(lines: &[(Polyline, bool)], gap: f64, len: f64, start: Option<P>, end: Option<P>) -> Vec<Route> {
    let lines = once(lines);
    let links = links(&lines, gap.max(0.0));
    let mut net = Net::new(&lines, &links);
    let [start, end] = [start, end].map(|p| net.nearest(&lines, p?));
    let graph = net.graph(&lines, [start, end], len);
    graph.tours(start, end)
}

/// A line, its first point again at the end where it's closed, and how far
/// along it each of its points is.
#[derive(Clone, Debug)]
struct Line {
    pts: Polyline,
    at: Vec<f64>,
    closed: bool,
}

impl Line {
    fn new(pts: &[P], closed: bool) -> Option<Line> {
        let mut own: Polyline = Vec::with_capacity(pts.len() + 1);
        for &p in pts {
            if own.last().is_none_or(|q| q.dist(p) > 1e-9) {
                own.push(p);
            }
        }
        let closed = (closed && own.len() > 2) || (own.len() > 3 && own[0].dist(own[own.len() - 1]) < 1e-6);
        if closed {
            if own[0].dist(own[own.len() - 1]) < 1e-6 {
                own.pop();
            }
            own.push(own[0]);
        }
        if own.len() < 2 {
            return None;
        }
        let mut at = vec![0.0];
        for w in own.windows(2) {
            at.push(at[at.len() - 1] + w[0].dist(w[1]));
        }
        Some(Line { pts: own, at, closed })
    }

    fn long(&self) -> f64 {
        self.at[self.at.len() - 1]
    }

    fn point(&self, along: f64) -> P {
        let k = self.at.partition_point(|&a| a < along).clamp(1, self.pts.len() - 1);
        let seg = self.at[k] - self.at[k - 1];
        let t = if seg > 0.0 { ((along - self.at[k - 1]) / seg).clamp(0.0, 1.0) } else { 0.0 };
        self.pts[k - 1].lerp(self.pts[k], t)
    }

    /// The part from one place to another (on past its first point, where
    /// it's closed and `to` isn't after `from`).
    fn part(&self, from: f64, to: f64) -> Polyline {
        if !self.closed || to > from {
            return self.stretch(from, to);
        }
        let mut out = self.stretch(from, self.long());
        out.extend(self.stretch(0.0, to).into_iter().skip(1));
        out
    }

    fn stretch(&self, from: f64, to: f64) -> Polyline {
        let mut out = vec![self.point(from)];
        out.extend(
            self.at
                .iter()
                .zip(&self.pts)
                .filter(|(at, _)| **at > from + 1e-9 && **at < to - 1e-9)
                .map(|(_, &p)| p),
        );
        out.push(self.point(to));
        out
    }
}

/// A side of a line, with the box it's in.
struct Side {
    line: usize,
    k: usize,
    lo: P,
    hi: P,
}

/// Every two sides within `reach` of each other's box, each two once (the
/// one that's drawn first, first).
fn beside(lines: &[Line], reach: f64, mut visit: impl FnMut(&Side, &Side)) {
    let mut sides: Vec<Side> = Vec::new();
    for (line, l) in lines.iter().enumerate() {
        for (k, w) in l.pts.windows(2).enumerate() {
            sides.push(Side {
                line,
                k,
                lo: P::new(w[0].x.min(w[1].x), w[0].y.min(w[1].y)),
                hi: P::new(w[0].x.max(w[1].x), w[0].y.max(w[1].y)),
            });
        }
    }
    sides.sort_by(|a, b| a.lo.x.total_cmp(&b.lo.x).then((a.line, a.k).cmp(&(b.line, b.k))));
    let mut open: Vec<usize> = Vec::new();
    for (n, s) in sides.iter().enumerate() {
        open.retain(|&m| sides[m].hi.x + reach >= s.lo.x);
        for o in open.iter().map(|&m| &sides[m]) {
            if s.lo.y <= o.hi.y + reach && o.lo.y <= s.hi.y + reach {
                if (o.line, o.k) < (s.line, s.k) { visit(o, s) } else { visit(s, o) }
            }
        }
        open.push(n);
    }
}

/// `lines` without what's drawn over an earlier part of them: the side two
/// squares share, a line already merged to go back over itself. It's one
/// line to look at, and is sewn as one.
fn once(lines: &[(Polyline, bool)]) -> Vec<Line> {
    let lines: Vec<Line> = lines.iter().filter_map(|(l, closed)| Line::new(l, *closed)).collect();
    let mut over: Vec<Vec<(f64, f64)>> = vec![Vec::new(); lines.len()];
    beside(&lines, TOUCHING, |first, s| {
        let (c, d) = (lines[first.line].pts[first.k], lines[first.line].pts[first.k + 1]);
        let (a, b) = (lines[s.line].pts[s.k], lines[s.line].pts[s.k + 1]);
        let (long, along) = (c.dist(d), (d - c).norm());
        let run = b - a;
        if cross(run.norm(), along).abs() > 0.25 {
            return;
        }
        // Which of it (0 to 1) is straight across from the other, and
        // touching: where each lies between two values, as it goes from
        // `v0` by `dv`.
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        let mut within = |v0: f64, dv: f64, lo: f64, hi: f64| {
            if dv.abs() < 1e-12 {
                if v0 < lo || v0 > hi {
                    t1 = -1.0;
                }
            } else {
                let (u, v) = ((lo - v0) / dv, (hi - v0) / dv);
                (t0, t1) = (t0.max(u.min(v)), t1.min(u.max(v)));
            }
        };
        within((a - c).dot(along), run.dot(along), 0.0, long);
        within(cross(along, a - c), cross(along, run), -TOUCHING, TOUCHING);
        let at = &lines[s.line].at;
        let side = at[s.k + 1] - at[s.k];
        if (t1 - t0) * side > 1e-9 {
            over[s.line].push((at[s.k] + t0 * side, at[s.k] + t1 * side));
        }
    });
    let mut out = Vec::new();
    for (l, mut over) in lines.into_iter().zip(over) {
        over.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut runs: Vec<(f64, f64)> = Vec::new();
        for (from, to) in over {
            match runs.last_mut() {
                Some(last) if from <= last.1 + KEEP => last.1 = last.1.max(to),
                _ => runs.push((from, to)),
            }
        }
        let long = l.long();
        runs.retain(|r| r.1 - r.0 >= DOUBLED.min(long * 0.9));
        if runs.is_empty() {
            out.push(l);
            continue;
        }
        let mut left: Vec<(f64, f64)> = Vec::new();
        let mut from = 0.0;
        for (a, b) in runs {
            left.push((from, a));
            from = b;
        }
        left.push((from, long));
        // (A closed line's last part goes on into its first.)
        if l.closed && left.len() > 1 && left[0].1 > KEEP && long - from > KEEP {
            let (_, to) = left.remove(0);
            left.pop();
            out.extend(Line::new(&l.part(from, to), false));
        }
        for (a, b) in left {
            if b - a > KEEP {
                out.extend(Line::new(&l.part(a, b), false));
            }
        }
    }
    out
}

/// Where two lines are joined: how far along each, and the gap between.
#[derive(Clone, Copy, Debug)]
struct Link {
    a: (usize, f64),
    b: (usize, f64),
    gap: f64,
    /// How many of the two places aren't a line's own end: a line joined
    /// at its end isn't cut in two there.
    inside: u8,
}

impl Link {
    /// The better to join by first: touching, then the nearer; at their
    /// ends; and then as they're drawn, so it's always the same one.
    fn order(&self, o: &Link) -> Ordering {
        let gap = |l: &Link| if l.gap <= TOUCHING { 0.0 } else { l.gap };
        gap(self)
            .total_cmp(&gap(o))
            .then(self.inside.cmp(&o.inside))
            .then((self.a.0, self.b.0).cmp(&(o.a.0, o.b.0)))
            .then(self.a.1.total_cmp(&o.a.1))
            .then(self.b.1.total_cmp(&o.b.1))
    }
}

/// The fewest links, and the shortest, that join all the lines no more than
/// `gap` apart (Kruskal's spanning tree).
fn links(lines: &[Line], gap: f64) -> Vec<Link> {
    let reach = gap.max(TOUCHING);
    let mut best: BTreeMap<(usize, usize), Link> = BTreeMap::new();
    beside(lines, reach, |s, o| {
        if s.line == o.line {
            return;
        }
        let (l, m) = (&lines[s.line], &lines[o.line]);
        let (a, b) = (l.pts[s.k], l.pts[s.k + 1]);
        let (c, d) = (m.pts[o.k], m.pts[o.k + 1]);
        let (sa, sb) = (l.at[s.k + 1] - l.at[s.k], m.at[o.k + 1] - m.at[o.k]);
        let mut offer = |t: f64, u: f64| {
            let gap = a.lerp(b, t).dist(c.lerp(d, u));
            if gap > reach {
                return;
            }
            let place = |l: &Line, along: f64| {
                if l.closed {
                    (along, 1)
                } else if along <= TOUCHING {
                    (0.0, 0)
                } else if along >= l.long() - TOUCHING {
                    (l.long(), 0)
                } else {
                    (along, 1)
                }
            };
            let (on_a, in_a) = place(l, l.at[s.k] + t * sa);
            let (on_b, in_b) = place(m, m.at[o.k] + u * sb);
            let link = Link { a: (s.line, on_a), b: (o.line, on_b), gap, inside: in_a + in_b };
            let kept = best.entry((s.line, o.line)).or_insert(link);
            if link.order(kept).is_lt() {
                *kept = link;
            }
        };
        let (r, q) = (b - a, d - c);
        let den = cross(r, q);
        if den.abs() > 1e-12 {
            let (t, u) = (cross(c - a, q) / den, cross(c - a, r) / den);
            if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                offer(t, u);
            }
        }
        let onto = |p: P, a: P, b: P| {
            let d = b - a;
            ((p - a).dot(d) / d.dot(d).max(1e-18)).clamp(0.0, 1.0)
        };
        offer(0.0, onto(a, c, d));
        offer(1.0, onto(b, c, d));
        offer(onto(c, a, b), 0.0);
        offer(onto(d, a, b), 1.0);
    });
    let mut found: Vec<Link> = best.into_values().collect();
    found.sort_by(Link::order);
    let mut of: Vec<usize> = (0..lines.len()).collect();
    found.retain(|l| {
        let (a, b) = (root(&mut of, l.a.0), root(&mut of, l.b.0));
        of[b] = a;
        a != b
    });
    found
}

fn root(of: &mut [usize], mut x: usize) -> usize {
    while of[x] != x {
        of[x] = of[of[x]];
        x = of[x];
    }
    x
}

/// The places lines are cut at, where they're joined and where they end.
struct Net {
    /// Each line's, in no order: how far along it, and which place.
    cuts: Vec<Vec<(f64, usize)>>,
    at: Vec<P>,
    /// Places that are one.
    same: Vec<usize>,
    /// Stitches from one line to another.
    across: Vec<(usize, usize)>,
}

impl Net {
    fn new(lines: &[Line], links: &[Link]) -> Net {
        let mut net = Net { cuts: vec![Vec::new(); lines.len()], at: Vec::new(), same: Vec::new(), across: Vec::new() };
        for link in links {
            let (a, b) = (net.place(lines, link.a, TOUCHING), net.place(lines, link.b, TOUCHING));
            if link.gap > TOUCHING {
                net.across.push((a, b));
                continue;
            }
            // (Where one ends on the side of another, on that one's line.)
            let end = |(l, along): (usize, f64)| !lines[l].closed && (along == 0.0 || along == lines[l].long());
            let (kept, moved) = if end(link.a) && !end(link.b) { (b, a) } else { (a, b) };
            let (kept, moved) = (root(&mut net.same, kept), root(&mut net.same, moved));
            net.same[moved] = kept;
        }
        for (k, l) in lines.iter().enumerate() {
            if !l.closed {
                net.place(lines, (k, 0.0), 0.0);
                net.place(lines, (k, l.long()), 0.0);
            } else if net.cuts[k].is_empty() {
                net.place(lines, (k, 0.0), 0.0);
            }
        }
        net
    }

    /// The place `along` a line: one it has within `near` of there, or new.
    fn place(&mut self, lines: &[Line], (line, along): (usize, f64), near: f64) -> usize {
        let l = &lines[line];
        let apart = |at: f64| {
            let d = (at - along).abs();
            if l.closed { d.min(l.long() - d) } else { d }
        };
        let known = self.cuts[line]
            .iter()
            .map(|&(at, node)| (apart(at), node))
            .filter(|(d, _)| *d <= near)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, node)) = known {
            return node;
        }
        let node = self.at.len();
        self.at.push(l.point(along));
        self.same.push(node);
        self.cuts[line].push((along, node));
        node
    }

    /// The place on the lines nearest `p`.
    fn nearest(&mut self, lines: &[Line], p: P) -> Option<usize> {
        let mut best: Option<(f64, (usize, f64))> = None;
        for (k, l) in lines.iter().enumerate() {
            for (w, at) in l.pts.windows(2).zip(&l.at) {
                let run = w[1] - w[0];
                let t = ((p - w[0]).dot(run) / run.dot(run).max(1e-18)).clamp(0.0, 1.0);
                let d = w[0].lerp(w[1], t).dist(p);
                if best.is_none_or(|b| d < b.0 - 1e-9) {
                    best = Some((d, (k, at + t * w[0].dist(w[1]))));
                }
            }
        }
        best.map(|(_, on)| self.place(lines, on, KEEP))
    }

    /// The lines between places, those that only follow one another made
    /// one and stitched as one, so they aren't cut into short stitches.
    /// (`marks`, the start and the end, stay places of their own.)
    fn graph(mut self, lines: &[Line], marks: [Option<usize>; 2], len: f64) -> Graph {
        let n = self.at.len();
        let of: Vec<usize> = (0..n).map(|v| root(&mut self.same, v)).collect();
        let mut parts: Vec<(usize, usize, Polyline)> = Vec::new();
        for (l, cuts) in lines.iter().zip(&mut self.cuts) {
            cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
            let m = cuts.len();
            for k in 0..if l.closed { m } else { m - 1 } {
                let ((from, a), (to, b)) = (cuts[k], cuts[(k + 1) % m]);
                let (a, b) = (of[a], of[b]);
                let mut pts = l.part(from, to);
                let last = pts.len() - 1;
                (pts[0], pts[last]) = (self.at[a], self.at[b]);
                if a != b || crate::geom::polyline_length(&pts) > TOUCHING {
                    parts.push((a, b, pts));
                }
            }
        }
        for &(a, b) in &self.across {
            let (a, b) = (of[a], of[b]);
            parts.push((a, b, vec![self.at[a], self.at[b]]));
        }
        let mut at_place: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (k, (a, b, _)) in parts.iter().enumerate() {
            at_place[*a].push(k);
            at_place[*b].push(k);
        }
        let marked = |v: usize| marks.iter().flatten().any(|&m| of[m] == v);
        let through = |v: usize| at_place[v].len() == 2 && at_place[v][0] != at_place[v][1] && !marked(v);
        let mut taken = vec![false; parts.len()];
        let mut edges: Vec<Edge> = Vec::new();
        // (Those that go round without coming to a place that stops them
        // are left for last, and begin at the first of theirs.)
        for stop in [true, false] {
            for v in 0..n {
                if stop && through(v) {
                    continue;
                }
                for &first in &at_place[v] {
                    if taken[first] {
                        continue;
                    }
                    let (mut here, mut k) = (v, first);
                    let mut pts: Polyline = vec![self.at[v]];
                    loop {
                        taken[k] = true;
                        let (a, b, part) = &parts[k];
                        if *a == here {
                            pts.extend(part.iter().skip(1));
                            here = *b;
                        } else {
                            pts.extend(part.iter().rev().skip(1));
                            here = *a;
                        }
                        if here == v || !through(here) {
                            break;
                        }
                        let [i, j] = at_place[here][..] else { break };
                        k = if i == k { j } else { i };
                    }
                    let long = crate::geom::polyline_length(&pts);
                    let mut sewn = stitch_along(&pts, len, RUN_TOLERANCE);
                    if sewn.len() < 2 {
                        sewn = vec![self.at[v], self.at[here]];
                    }
                    edges.push(Edge { a: v, b: here, pts: sewn, long });
                }
            }
        }
        Graph::new(edges, self.at, of)
    }
}

/// A line from one place to another, stitched.
struct Edge {
    a: usize,
    b: usize,
    pts: Polyline,
    long: f64,
}

struct Graph {
    edges: Vec<Edge>,
    at: Vec<P>,
    of: Vec<usize>,
    /// The edges at each place, and whether they go from it.
    from: Vec<Vec<(usize, bool)>>,
}

impl Graph {
    fn new(edges: Vec<Edge>, at: Vec<P>, of: Vec<usize>) -> Graph {
        let mut from: Vec<Vec<(usize, bool)>> = vec![Vec::new(); at.len()];
        for (k, e) in edges.iter().enumerate() {
            from[e.a].push((k, true));
            if e.b != e.a {
                from[e.b].push((k, false));
            }
        }
        Graph { edges, at, of, from }
    }

    fn to(&self, (k, on): (usize, bool)) -> usize {
        if on { self.edges[k].b } else { self.edges[k].a }
    }

    /// Sew an edge onto the end of `out`, from one end or the other: into
    /// the same holes both ways.
    fn sew(&self, out: &mut Polyline, (k, on): (usize, bool)) {
        let pts = &self.edges[k].pts;
        if on { out.extend(pts.iter().skip(1)) } else { out.extend(pts.iter().rev().skip(1)) }
    }

    fn tours(&self, start: Option<usize>, end: Option<usize>) -> Vec<Route> {
        let [start, end] = [start, end].map(|v| v.map(|v| self.of[v]));
        let mut seen = vec![false; self.at.len()];
        let mut sewn = vec![false; self.edges.len()];
        let mut out = Vec::new();
        // The part with the start point first, then the end's, and the rest
        // each from the end of a line that's furthest left, if it has one.
        for v in start.into_iter().chain(end) {
            if !seen[v] && !self.from[v].is_empty() {
                out.push(self.tour(v, &mut seen, &mut sewn));
            }
        }
        for v in 0..self.at.len() {
            if seen[v] || self.from[v].is_empty() {
                continue;
            }
            let mut part = vec![v];
            let mut known = std::collections::HashSet::from([v]);
            let mut next = 0;
            while next < part.len() {
                for &e in &self.from[part[next]] {
                    let u = self.to(e);
                    if known.insert(u) {
                        part.push(u);
                    }
                }
                next += 1;
            }
            let begin = part
                .iter()
                .copied()
                .min_by(|&a, &b| {
                    let key = |v: usize| (self.from[v].len() > 1, self.at[v]);
                    let ((ma, pa), (mb, pb)) = (key(a), key(b));
                    ma.cmp(&mb).then(pa.x.total_cmp(&pb.x)).then(pa.y.total_cmp(&pb.y)).then(a.cmp(&b))
                })
                .unwrap_or(v);
            out.push(self.tour(begin, &mut seen, &mut sewn));
        }
        // From the start point on to the end point, over what's sewn.
        if let (Some(a), Some(b)) = (start, end)
            && a != b
            && let Some(way) = self.way(a, b)
        {
            for e in way {
                self.sew(&mut out[0].pts, e);
            }
            out[0].round = false;
        }
        out
    }

    /// Out along every line that can be come to from `begin`, and back over
    /// it (Tarry's walk round a maze): on straight ahead where lines part,
    /// the others on the way back.
    fn tour(&self, begin: usize, seen: &mut [bool], sewn: &mut [bool]) -> Route {
        let mut pts = vec![self.at[begin]];
        seen[begin] = true;
        let mut walk: Vec<(usize, Option<(usize, bool)>)> = vec![(begin, None)];
        while let Some(&(here, came)) = walk.last() {
            let heading = match pts[..] {
                [.., a, b] => (b - a).norm(),
                _ => P::new(0.0, 0.0),
            };
            let ahead = |&(k, on): &(usize, bool)| {
                let p = &self.edges[k].pts;
                let (a, b) = if on { (p[0], p[1]) } else { (p[p.len() - 1], p[p.len() - 2]) };
                heading.dot((b - a).norm())
            };
            let next = self.from[here]
                .iter()
                .copied()
                .filter(|&(k, _)| !sewn[k])
                .min_by(|a, b| ahead(b).total_cmp(&ahead(a)).then(a.cmp(b)));
            let Some(e) = next else {
                walk.pop();
                if let Some((k, on)) = came {
                    self.sew(&mut pts, (k, !on));
                }
                continue;
            };
            sewn[e.0] = true;
            self.sew(&mut pts, e);
            let there = self.to(e);
            if there == here {
                // Round it again.
                self.sew(&mut pts, e);
            } else if std::mem::replace(&mut seen[there], true) {
                self.sew(&mut pts, (e.0, !e.1));
            } else {
                walk.push((there, Some(e)));
            }
        }
        Route { pts, round: true }
    }

    /// The shortest way along the lines from one place to another.
    fn way(&self, from: usize, to: usize) -> Option<Vec<(usize, bool)>> {
        let mut came: HashMap<usize, Option<(usize, bool)>> = HashMap::new();
        let mut heap = BinaryHeap::from([std::cmp::Reverse((0u64, from, None))]);
        while let Some(std::cmp::Reverse((far, v, by))) = heap.pop() {
            if came.contains_key(&v) {
                continue;
            }
            came.insert(v, by);
            if v == to {
                break;
            }
            for &e in &self.from[v] {
                let u = self.to(e);
                if !came.contains_key(&u) {
                    heap.push(std::cmp::Reverse(((f64::from_bits(far) + self.edges[e.0].long).to_bits(), u, Some(e))));
                }
            }
        }
        let mut way = Vec::new();
        let mut v = to;
        while let Some((k, on)) = *came.get(&v)? {
            way.push((k, on));
            v = self.to((k, !on));
        }
        way.reverse();
        Some(way)
    }
}

#[cfg(test)]
mod tests;
