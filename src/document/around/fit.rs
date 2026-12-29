//! How closely a shape put around a design follows it: whether what's too
//! far apart for one outline is joined by bridges, and how far the outline
//! runs past the hollows in between (the Stitch panel's Pieces and
//! Smoothness rows).
//!
//! Both only ever add to the shape: it's as far from the design as it was
//! at its outermost points, and further in the hollows.

use super::solid;
use crate::boolean::{self, PathOp};
use crate::geom::{Bounds, FillRule, P, Polyline, convex_hull, cross, point_inside};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// How closely a shape follows the design it's around. The default is
/// exactly: each piece on its own, every nook followed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fit {
    /// Pieces that are apart are joined by bridges.
    pub joined: bool,
    /// 0 (every nook followed) to 100 (straight from one outermost point
    /// to the next, like a rubber band).
    pub smooth: f64,
}

impl Fit {
    pub fn is_exact(&self) -> bool {
        !self.joined && self.smooth <= 0.0
    }
}

/// How wide a bridge is at its narrowest: this much of the narrower of the
/// two pieces it joins.
const BRIDGE: f64 = 0.5;
/// The least a bridge is wide, design units, however thin the pieces.
const THINNEST: f64 = 5.0;
/// More pieces than this are joined by plain bars: rounding each bridge
/// into its pieces takes longer.
const MANY: usize = 40;
/// How far an arc's sides may be from it (design units).
const ARC_TOL: f64 = 0.2;
/// A hollow rounded this many times wider than the design is straight.
const STRAIGHT: f64 = 40.0;

/// `rings` reaching `by` units further out all round, their corners rounded
/// and their holes filled.
pub(super) fn reaching(rings: &[Polyline], by: f64) -> Arc<Vec<Polyline>> {
    kept(rings, Made::Reaching(by), || solid(boolean::offset_round(rings, FillRule::NonZero, by)))
}

/// `rings`, each a solid piece apart from the others, as `fit` has them.
pub(super) fn fitted(rings: Arc<Vec<Polyline>>, fit: Fit) -> Arc<Vec<Polyline>> {
    // (Kept joined too: only the smoothness changes while it's dragged.)
    let whole = if fit.joined && rings.len() > 1 { kept(&rings, Made::Joined, || joined(rings.to_vec())) } else { rings };
    if fit.smooth <= 0.0 || whole.is_empty() {
        return whole;
    }
    kept(&whole, Made::Smoothed(fit.smooth), || smoothed(&whole, fit.smooth))
}

/// What's kept of an outline.
#[derive(Clone, Copy)]
enum Made {
    Reaching(f64),
    Joined,
    Smoothed(f64),
}

/// What was worked out last, by what it was worked out from: a document
/// draws all its linked shapes again after every change, most of them to
/// what matters elsewhere.
static KEPT: Mutex<Kept> = Mutex::new(Kept { all: BTreeMap::new(), points: 0, uses: 0 });
/// As many points as are kept: 32 MB of them, some hundreds of the most
/// detailed shapes there are, thousands of plain ones.
const KEEP: usize = 2_000_000;

struct Kept {
    /// Each one, and when it was last used.
    all: BTreeMap<u64, (u64, Arc<Vec<Polyline>>)>,
    points: usize,
    uses: u64,
}

impl Kept {
    fn get(&mut self, key: u64) -> Option<Arc<Vec<Polyline>>> {
        self.uses += 1;
        let (used, found) = self.all.get_mut(&key)?;
        *used = self.uses;
        Some(found.clone())
    }

    /// Kept, and those not used for longest let go once there are more than
    /// `most` points: a quarter of them, so it's seldom done.
    fn put(&mut self, key: u64, rings: Arc<Vec<Polyline>>, most: usize) {
        self.uses += 1;
        self.points += size_of(&rings);
        if let Some((_, was)) = self.all.insert(key, (self.uses, rings)) {
            self.points -= size_of(&was);
        }
        if self.points <= most {
            return;
        }
        let mut oldest: Vec<(u64, u64)> = self.all.iter().map(|(&key, &(used, _))| (used, key)).collect();
        oldest.sort_unstable();
        for (_, key) in oldest {
            if self.points <= most / 4 * 3 {
                break;
            }
            self.points -= self.all.remove(&key).map_or(0, |(_, was)| size_of(&was));
        }
    }
}

/// How many points `rings` take the room of.
fn size_of(rings: &[Polyline]) -> usize {
    8 + rings.iter().map(|r| r.len() + 2).sum::<usize>()
}

/// What's `made` of `rings`, by `make` if it isn't kept.
fn kept(rings: &[Polyline], made: Made, make: impl FnOnce() -> Vec<Polyline>) -> Arc<Vec<Polyline>> {
    let key = key_of(rings, made);
    let all = || KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = all().get(key) {
        return found;
    }
    let new = Arc::new(make());
    all().put(key, new.clone(), KEEP);
    new
}

fn key_of(rings: &[Polyline], made: Made) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::mem::discriminant(&made).hash(&mut h);
    if let Made::Reaching(v) | Made::Smoothed(v) = made {
        v.to_bits().hash(&mut h);
    }
    for r in rings {
        r.len().hash(&mut h);
        r.iter().for_each(|p| [p.x, p.y].map(f64::to_bits).hash(&mut h));
    }
    h.finish()
}

/// `rings` with each one's hollows filled out, `smooth` percent of the way
/// from as it is to a rubber band round it. What a wheel rolling round the
/// outside can't reach is filled: the smoother, the larger the wheel.
fn smoothed(rings: &[Polyline], smooth: f64) -> Vec<Polyline> {
    // (As large for every piece, so they look alike.)
    let across = across(rings);
    let wheel = 0.25 * across * (smooth / (100.0 - smooth).max(1e-9)).powf(1.5);
    let each = rings
        .iter()
        .map(|r| if wheel >= STRAIGHT * across { vec![convex_hull(r)] } else { rolled(r, wheel) })
        .map(|r| (r, FillRule::NonZero))
        .collect::<Vec<_>>();
    solid(boolean::union(&each))
}

fn across(rings: &[Polyline]) -> f64 {
    let mut b = Bounds::empty();
    rings.iter().flatten().for_each(|&p| b.add(p));
    b.min.dist(b.max)
}

/// `ring` and all that a wheel of radius `r` rolling round it can't reach.
fn rolled(ring: &Polyline, r: f64) -> Vec<Polyline> {
    match Track::round(&[std::slice::from_ref(ring)], r) {
        Some(track) => {
            let rule = FillRule::NonZero;
            solid(boolean::union(&[(vec![ring.clone()], rule), (vec![track.line()], rule)]))
        }
        None => vec![ring.clone()],
    }
}

/// Where a wheel touches what it rolls round, and the line it leaves: from
/// one point to the next along the wheel's own edge.
struct Track {
    r: f64,
    /// Each point touched, which of the things rolled round it's of, and the
    /// wheel's center as it got there from the one before.
    touched: Vec<(P, usize, P)>,
}

impl Track {
    /// A wheel of radius `r` rolled once round the outside of `of`. None
    /// for a wheel too small to matter, or if it doesn't come back round.
    fn round(of: &[&[Polyline]], r: f64) -> Option<Track> {
        if !(r.is_finite() && r >= 0.5) {
            return None;
        }
        // (Points near enough each other along a side that the wheel hardly
        // sinks in between; what it does is covered by the shape itself.)
        let step = (8.0 * ARC_TOL * r).sqrt().min(r);
        let mut points: Vec<(P, usize)> = Vec::new();
        for (k, rings) in of.iter().enumerate() {
            for ring in boolean::simplify_rings(rings, 0.1) {
                for (i, &a) in ring.iter().enumerate() {
                    let b = ring[(i + 1) % ring.len()];
                    let n = (a.dist(b) / step).ceil().clamp(1.0, 10_000.0) as usize;
                    points.extend((0..n).map(|t| (a.lerp(b, t as f64 / n as f64), k)));
                }
            }
        }
        points.retain(|(p, _)| p.x.is_finite() && p.y.is_finite());
        points.sort_by(|(a, _), (b, _)| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        points.dedup_by(|(a, _), (b, _)| a.dist(*b) < 1e-6);
        let tau = std::f64::consts::TAU;
        // From the point furthest left, the wheel against it from the left.
        let start = std::f64::consts::PI;
        let (mut at, mut angle) = (0, start);
        let mut touched = Vec::new();
        for turn in 0..points.len() * 4 {
            let p = points[at].0;
            // How far it turns about `p` until it's as it started.
            let mut least = if at == 0 && turn > 0 { (start - angle).rem_euclid(tau) } else { tau };
            let mut next = None;
            let from = points.partition_point(|(q, _)| q.x < p.x - 2.0 * r);
            for (i, &(q, _)) in points.iter().enumerate().skip(from) {
                let to = q - p;
                if to.x > 2.0 * r {
                    break;
                }
                let far = to.len();
                if i == at || far > 2.0 * r {
                    continue;
                }
                let turned = (to.y.atan2(to.x) - (far / (2.0 * r)).acos() - angle).rem_euclid(tau);
                if turned < least {
                    least = turned;
                    next = Some(i);
                }
            }
            let Some(i) = next else {
                return (touched.len() > 1).then_some(Track { r, touched });
            };
            let center = p + P::new((angle + least).cos(), (angle + least).sin()) * r;
            let (q, k) = points[i];
            touched.push((q, k, center));
            angle = (center - q).y.atan2((center - q).x);
            at = i;
        }
        None
    }

    /// The wheel's edge from where it last touched to touch `i`, both ends
    /// in it.
    fn arc(&self, i: usize) -> Polyline {
        let (to, _, center) = self.touched[i];
        let from = self.touched[(i + self.touched.len() - 1) % self.touched.len()].0;
        let (a, b) = (from - center, to - center);
        let turn = cross(a, b).atan2(a.dot(b));
        let step = (8.0 * ARC_TOL * 0.5 / self.r).sqrt().min(0.2);
        let n = (turn.abs() / step).ceil().max(1.0) as usize;
        let start = a.y.atan2(a.x);
        let mut out = vec![from];
        out.extend((1..n).map(|k| start + turn * k as f64 / n as f64).map(|t| center + P::new(t.cos(), t.sin()) * self.r));
        out.push(to);
        out
    }

    fn line(&self) -> Polyline {
        (0..self.touched.len()).flat_map(|i| self.arc(i).into_iter().skip(1)).collect()
    }

    /// The least there is between where the wheel went over from the one
    /// thing to the other and where it came back. None if it didn't.
    fn neck(&self) -> Option<f64> {
        let n = self.touched.len();
        let over: Vec<(usize, Polyline)> = (0..n)
            .filter(|&i| self.touched[i].1 != self.touched[(i + n - 1) % n].1)
            .map(|i| (self.touched[i].1, self.arc(i)))
            .collect();
        let mut least: Option<f64> = None;
        for (k, there) in &over {
            for (_, back) in over.iter().filter(|(j, _)| j < k) {
                for (p, q) in there.iter().flat_map(|p| back.iter().map(move |q| (p, q))) {
                    least = Some(least.map_or(p.dist(*q), |was| was.min(p.dist(*q))));
                }
            }
        }
        least
    }
}

/// A piece on its way to being one with the others.
struct Piece {
    ring: Polyline,
    /// Across the largest circle in it.
    width: f64,
    bounds: Bounds,
}

impl Piece {
    fn new(ring: Polyline, width: f64) -> Piece {
        let mut bounds = Bounds::empty();
        ring.iter().for_each(|&p| bounds.add(p));
        Piece { ring, width, bounds }
    }
}

/// `rings` in one: the two nearest each other joined by a bridge, and again
/// until none is left on its own.
fn joined(rings: Vec<Polyline>) -> Vec<Polyline> {
    let mut pieces: Vec<Piece> = rings
        .into_iter()
        .map(|r| {
            let width = width_of(&r);
            Piece::new(r, width)
        })
        .collect();
    if pieces.len() > MANY {
        return barred(pieces);
    }
    // The nearest points of each two, once they've been worked out.
    let mut near: Vec<Vec<Option<(P, P)>>> = vec![vec![None; pieces.len()]; pieces.len()];
    while pieces.len() > 1 {
        let mut best: Option<(f64, usize, usize)> = None;
        for i in 1..pieces.len() {
            for j in 0..i {
                let least = best.map_or(f64::INFINITY, |b| b.0);
                if apart(&pieces[i].bounds, &pieces[j].bounds) >= least {
                    continue;
                }
                let (p, q) = *near[i][j].get_or_insert_with(|| nearest(&pieces[i], &pieces[j]));
                if p.dist(q) < least {
                    best = Some((p.dist(q), i, j));
                }
            }
        }
        // (Not numbers: as they are.)
        let Some((_, i, j)) = best else { break };
        let (p, q) = near[i][j].unwrap_or_default();
        let a = pieces.remove(i);
        near.remove(i);
        near.iter_mut().for_each(|row| {
            row.remove(i);
        });
        let b = &pieces[j];
        let neck = (BRIDGE * a.width.min(b.width)).max(THINNEST);
        let whole = one(&a.ring, &b.ring, bridge(&a.ring, &b.ring, p, q, neck))
            .or_else(|| one(&a.ring, &b.ring, Some(bar(p, q, neck))));
        let Some(whole) = whole else {
            // (Can't happen but by rounding: left where it is.)
            let mut out = vec![a.ring];
            out.extend(pieces.into_iter().map(|p| p.ring));
            return out;
        };
        pieces[j] = Piece::new(whole, a.width.max(b.width));
        for k in 0..pieces.len() {
            near[j][k] = None;
            near[k][j] = None;
        }
    }
    pieces.into_iter().map(|p| p.ring).collect()
}

/// `pieces` in one, joined by plain bars: the shortest that reach them all.
fn barred(pieces: Vec<Piece>) -> Vec<Polyline> {
    // The nearest to what's joined so far of each that isn't: how far, from
    // which piece, and the points.
    let mut left: Vec<(usize, f64, usize, P, P)> =
        (1..pieces.len()).map(|k| (k, f64::INFINITY, 0, P::default(), P::default())).collect();
    let mut all: Vec<(Vec<Polyline>, FillRule)> = Vec::new();
    let mut last = 0;
    while !left.is_empty() {
        for (k, far, from, at, to) in &mut left {
            if apart(&pieces[*k].bounds, &pieces[last].bounds) < *far {
                let (p, q) = nearest(&pieces[last], &pieces[*k]);
                if p.dist(q) < *far {
                    (*far, *from, *at, *to) = (p.dist(q), last, p, q);
                }
            }
        }
        let next = (0..left.len()).min_by(|&a, &b| left[a].1.total_cmp(&left[b].1)).unwrap_or(0);
        let (k, far, from, p, q) = left.swap_remove(next);
        if far.is_finite() {
            let neck = (BRIDGE * pieces[k].width.min(pieces[from].width)).max(THINNEST);
            all.push((bar(p, q, neck), FillRule::NonZero));
        }
        last = k;
    }
    all.extend(pieces.into_iter().map(|p| (vec![p.ring], FillRule::NonZero)));
    solid(boolean::union(&all))
}

/// `a` and `b` with `between` in one ring, if that's what they come to.
fn one(a: &Polyline, b: &Polyline, between: Option<Vec<Polyline>>) -> Option<Polyline> {
    let rule = FillRule::NonZero;
    let all = solid(boolean::union(&[(vec![a.clone()], rule), (vec![b.clone()], rule), (between?, rule)]));
    <[Polyline; 1]>::try_from(all).ok().map(|[r]| r)
}

/// A bar `neck` wide from `p` to `q`, and a little into what's there.
fn bar(p: P, q: P, neck: f64) -> Vec<Polyline> {
    boolean::brush_area(&[p, q], neck)
}

/// The area between `a` and `b`, whose nearest points are `p` and `q`, that
/// joins them in one curve on either side, `neck` wide at its narrowest:
/// what a wheel can't reach, the smallest that leaves that much. None when
/// there's no such wheel (they only meet at a point, say).
fn bridge(a: &Polyline, b: &Polyline, p: P, q: P, neck: f64) -> Option<Vec<Polyline>> {
    let mid = p.lerp(q, 0.5);
    let gap = p.dist(q);
    let far = a.iter().chain(b).map(|v| (v.x - mid.x).abs().max((v.y - mid.y).abs())).fold(0.0, f64::max);
    // Only what's near it matters: more of them if the bridge turns out to
    // reach the edge of that.
    let mut half = gap + neck * 2.0;
    loop {
        let all = half >= far;
        let corner = P::new(half, half);
        let clip = |r: &Polyline| {
            let r = std::slice::from_ref(r);
            if all { r.to_vec() } else { boolean::clip_to_rect(r, FillRule::NonZero, mid - corner, mid + corner) }
        };
        let found = bridge_of(&clip(a), &clip(b), gap, neck, half);
        let inside = |rings: &Vec<Polyline>| {
            rings.iter().flatten().all(|v| (v.x - mid.x).abs().max((v.y - mid.y).abs()) < half - 1.0)
        };
        if all || found.as_ref().is_some_and(inside) {
            return found;
        }
        half *= 2.0;
    }
}

fn bridge_of(a: &[Polyline], b: &[Polyline], gap: f64, neck: f64, half: f64) -> Option<Vec<Polyline>> {
    let rule = FillRule::NonZero;
    let meets = |r: &[Polyline], other: &[Polyline]| {
        !boolean::pathfinder(&[(r.to_vec(), rule), (other.to_vec(), rule)], PathOp::Intersect).is_empty()
    };
    let roll = |wheel: f64| Track::round(&[a, b], wheel);
    // (Never over to the other: it's shut in, if it's inside what's left.)
    let wide = |track: &Option<Track>| {
        track.as_ref().is_some_and(|t| match t.neck() {
            Some(neck_now) => neck_now >= neck,
            None => {
                let line = [t.line()];
                [a, b].iter().all(|r| r.first().is_some_and(|r| point_inside(&line, FillRule::NonZero, r[0].lerp(r[r.len() / 2], 0.01))))
            }
        })
    };
    let (mut lo, mut hi) = (gap * 0.5, (gap + neck).max(half) * 4.0);
    if !wide(&roll(hi)) {
        return None;
    }
    while hi - lo > (hi * 0.02).max(0.2) {
        // (By halves of the ratio: it's most often nearer the low end.)
        let wheel = if lo > 1.0 { (lo * hi).sqrt() } else { (lo + hi) * 0.5 };
        if wide(&roll(wheel)) {
            hi = wheel;
        } else {
            lo = wheel;
        }
    }
    let both: Vec<Polyline> = a.iter().chain(b).cloned().collect();
    // Only what's between the two: their other hollows stay as they are.
    // (Nor the slivers along their edges, which would tie those to it.)
    let added = boolean::difference(&[roll(hi)?.line()], rule, &both);
    let between: Vec<Polyline> = boolean::parts(&added, FillRule::EvenOdd)
        .into_iter()
        .map(|part| boolean::offset_round(&boolean::offset(&part, FillRule::EvenOdd, -0.3), FillRule::EvenOdd, 0.8))
        .flat_map(|part| boolean::parts(&part, FillRule::EvenOdd))
        .filter(|part| meets(part, a) && meets(part, b))
        .flatten()
        .collect();
    (!between.is_empty()).then_some(between)
}

/// How wide the widest place in `ring` is: across the largest circle in it,
/// to a hundredth. (Squares over it, the most promising looked at first and
/// divided in four, as long as there can be a larger circle in one.)
fn width_of(ring: &Polyline) -> f64 {
    let mut b = Bounds::empty();
    ring.iter().for_each(|&p| b.add(p));
    let (w, h) = (b.max.x - b.min.x, b.max.y - b.min.y);
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return 0.0;
    }
    let one = std::slice::from_ref(ring);
    // The largest circle round a point that stays in it, less than 0 outside.
    let room = |p: P| {
        let near = (0..ring.len())
            .map(|i| p.dist(on_side(p, ring[i], ring[(i + 1) % ring.len()])))
            .fold(f64::INFINITY, f64::min);
        if point_inside(one, FillRule::NonZero, p) { near } else { -near }
    };
    let mut best = 0.0_f64;
    // (Most of a long thin one's squares are nowhere near: few to start.)
    let size = w.min(h).max(w.max(h) / 64.0);
    let mut look: Vec<(P, f64)> = Vec::new();
    for i in 0..(w / size).ceil() as usize {
        for j in 0..(h / size).ceil() as usize {
            look.push((b.min + P::new((i as f64 + 0.5) * size, (j as f64 + 0.5) * size), size * 0.5));
        }
    }
    while !look.is_empty() {
        let found: Vec<(P, f64, f64)> = look.iter().map(|&(p, half)| (p, half, room(p))).collect();
        best = found.iter().map(|f| f.2).fold(best, f64::max);
        look = found
            .into_iter()
            .filter(|&(_, half, room)| room + half * std::f64::consts::SQRT_2 > best * 1.01 + 0.05)
            .flat_map(|(p, half, _)| {
                let q = half * 0.5;
                [(-q, -q), (q, -q), (-q, q), (q, q)].map(|(x, y)| (p + P::new(x, y), q))
            })
            .collect();
    }
    best * 2.0
}

/// The point nearest `p` on the line from `u` to `v`.
fn on_side(p: P, u: P, v: P) -> P {
    let side = v - u;
    let long = side.dot(side);
    if long > 0.0 { u.lerp(v, ((p - u).dot(side) / long).clamp(0.0, 1.0)) } else { u }
}

/// How far apart two boxes are, 0 where they touch.
fn apart(a: &Bounds, b: &Bounds) -> f64 {
    let gap = |amin: f64, amax: f64, bmin: f64, bmax: f64| (bmin - amax).max(amin - bmax).max(0.0);
    gap(a.min.x, a.max.x, b.min.x, b.max.x).hypot(gap(a.min.y, a.max.y, b.min.y, b.max.y))
}

/// The nearest points of two pieces: the same one where they overlap.
fn nearest(a: &Piece, b: &Piece) -> (P, P) {
    for (inner, outer) in [(a, b), (b, a)] {
        if point_inside(std::slice::from_ref(&outer.ring), FillRule::NonZero, inner.ring[0]) {
            return (inner.ring[0], inner.ring[0]);
        }
    }
    let mut best = (f64::INFINITY, a.ring[0], b.ring[0]);
    // (Of two lines that don't cross, one's end is nearest the other.)
    let mut look = |from: &Piece, to: &Piece, swap: bool| {
        for &p in &from.ring {
            let dot = Bounds { min: p, max: p };
            if apart(&dot, &to.bounds) >= best.0 {
                continue;
            }
            for (i, &u) in to.ring.iter().enumerate() {
                let q = on_side(p, u, to.ring[(i + 1) % to.ring.len()]);
                let d = p.dist(q);
                if d < best.0 {
                    best = if swap { (d, q, p) } else { (d, p, q) };
                }
            }
        }
    };
    look(a, b, false);
    look(b, a, true);
    (best.1, best.2)
}

#[cfg(test)]
mod tests;
