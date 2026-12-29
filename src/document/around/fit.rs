//! How closely a shape put around a design follows it: whether what's too
//! far apart for one outline is joined by bridges, and how far the outline
//! runs past the hollows in between (the Stitch panel's Pieces and
//! Smoothness rows).
//!
//! Both only ever add to the shape: it's as far from the design as it was
//! at its outermost points, and further in the hollows.

use super::solid;
use crate::boolean::{self, PathOp};
use crate::design::in_parallel;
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
/// How far an arc's sides may be from it (design units).
const ARC_TOL: f64 = 0.2;
/// A hollow rounded this many times wider than the design is straight.
const STRAIGHT: f64 = 40.0;
/// A bridge's sides that curve less than this (1 over their radius, design
/// units) are straight: they're no wider if it's less.
const FLAT: f64 = 1e-6;

/// `rings` reaching `by` units further out all round, their corners rounded
/// and their holes filled.
pub(super) fn reaching(rings: &[Polyline], by: f64) -> Arc<Vec<Polyline>> {
    kept(rings, Made::Reaching(by), || solid(boolean::offset_round(rings, FillRule::NonZero, by)))
}

/// `rings`, each a solid piece apart from the others, as `fit` has them.
pub(super) fn fitted(rings: Arc<Vec<Polyline>>, fit: Fit) -> Arc<Vec<Polyline>> {
    // (Kept joined too: only the smoothness changes while it's dragged.)
    let whole = if fit.joined && rings.len() > 1 { kept(&rings, Made::Joined, || joined(&rings)) } else { rings };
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
    let one = |r: &Polyline| if wheel >= STRAIGHT * across { vec![convex_hull(r)] } else { rolled(r, wheel) };
    let each = in_parallel(rings.iter().collect(), one);
    solid(boolean::union(&each.into_iter().map(|r| (r, FillRule::NonZero)).collect::<Vec<_>>()))
}

fn across(rings: &[Polyline]) -> f64 {
    let mut b = Bounds::empty();
    rings.iter().flatten().for_each(|&p| b.add(p));
    b.min.dist(b.max)
}

/// `ring` and all that a wheel of radius `r` rolling round it can't reach.
fn rolled(ring: &Polyline, r: f64) -> Vec<Polyline> {
    // (One that only just fits a hollow can miss its way round, by rounding: a
    // hair larger then.)
    let line = simple(ring).and_then(|line| [r, r * 1.003].iter().find_map(|&r| Wheel::new(&[&line], r)?.round()));
    match line {
        Some(line) => {
            let rule = FillRule::NonZero;
            let all = solid(boolean::union(&[(vec![ring.clone()], rule), (vec![line], rule)]));
            // (Where the wheel all but touches it, what's between the two
            // can come out as a sliver of its own.)
            all.into_iter().max_by(|a, b| boolean::ring_area(a).total_cmp(&boolean::ring_area(b))).into_iter().collect()
        }
        None => vec![ring.clone()],
    }
}

/// `ring` with no more points than it needs: some of its own, so never
/// further out than it is.
fn simple(ring: &Polyline) -> Option<Polyline> {
    boolean::simplify_rings(std::slice::from_ref(ring), 0.1).pop()
}

/// A wheel, and the things it rolls round.
struct Wheel {
    r: f64,
    /// Points along their outlines, from left to right.
    points: Vec<Spot>,
}

/// A point on the outline of one of the things a wheel rolls round.
#[derive(Clone, Copy)]
struct Spot {
    p: P,
    /// Which of them it's on.
    of: usize,
    /// How far along that: 2.5 is halfway its third side.
    along: f64,
}

/// The wheel come to rest against two points.
#[derive(Clone, Copy)]
struct Rest {
    from: Spot,
    to: Spot,
    center: P,
}

impl Wheel {
    /// A wheel of radius `r` for rolling round the outlines `of`. None for
    /// one too small to matter.
    fn new(of: &[&Polyline], r: f64) -> Option<Wheel> {
        if !(r.is_finite() && r >= 0.5) {
            return None;
        }
        // (Points near enough each other along a side that the wheel hardly
        // sinks in between; what it does is covered by the shape itself.)
        let step = (8.0 * ARC_TOL * r).sqrt().min(r);
        let mut points: Vec<Spot> = Vec::new();
        for (k, ring) in of.iter().enumerate() {
            for (i, &a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                let n = (a.dist(b) / step).ceil().clamp(1.0, 10_000.0) as usize;
                let on = (0..n).map(|t| t as f64 / n as f64);
                points.extend(on.map(|t| Spot { p: a.lerp(b, t), of: k, along: i as f64 + t }));
            }
        }
        points.retain(|s| s.p.x.is_finite() && s.p.y.is_finite());
        points.sort_by(|a, b| a.p.x.total_cmp(&b.p.x).then(a.p.y.total_cmp(&b.p.y)));
        points.dedup_by(|a, b| a.p.dist(b.p) < 1e-6);
        (!points.is_empty()).then_some(Wheel { r, points })
    }

    /// Rolled from against point `at`, its center from there in direction
    /// `start`, `way` round (1: the way angles grow, -1: the other), until
    /// it touches something that's `done` or it's back where it began: each
    /// place it came to rest on the way, and whether it's done. None if it
    /// never comes back.
    fn roll(&self, at: usize, start: P, way: f64, done: impl Fn(usize) -> bool) -> Option<(Vec<Rest>, bool)> {
        let (begin, mut at, mut last, mut toward) = (at, at, usize::MAX, start);
        let (reach, most) = (2.0 * self.r, 4.0 * self.r * self.r);
        let mut rests = Vec::new();
        for turn in 0..self.points.len() * 4 {
            let p = self.points[at].p;
            // How far it turns about `p` until it's as it started, and until
            // it meets each of the others: the first it meets is next.
            let mut least = if at == begin && turn > 0 { turned(toward, start, way).unwrap_or(0.0) } else { 4.0 };
            let mut next = None;
            let from = self.points.partition_point(|s| s.p.x < p.x - reach);
            for (i, s) in self.points.iter().enumerate().skip(from) {
                let to = s.p - p;
                if to.x > reach {
                    break;
                }
                let far = to.dot(to);
                if far > most || i == at {
                    continue;
                }
                // (Against both, its center is as far to one side of the
                // line between them as this.)
                let then = to * (0.5 / self.r) - to.perp() * (way * (1.0 / far - 1.0 / most).max(0.0).sqrt());
                // (Against more than two at once, it goes on to the next;
                // not back to the one it came from.)
                let turned = match turned(toward, then, way) {
                    Some(t) => t,
                    None if i == last => continue,
                    None => 0.0,
                };
                if turned < least {
                    (least, next) = (turned, Some((i, then)));
                }
            }
            let Some((i, then)) = next else {
                return Some((rests, false));
            };
            let to = self.points[i];
            let center = p + then * self.r;
            rests.push(Rest { from: self.points[at], to, center });
            if done(to.of) {
                return Some((rests, true));
            }
            (last, at, toward) = (at, i, (center - to.p) * (1.0 / self.r));
        }
        None
    }

    /// The line its edge leaves, rolled once round the outside of all of
    /// it. None if it doesn't come back round.
    fn round(&self) -> Option<Polyline> {
        // From the point furthest left, the wheel against it from the left.
        let (rests, _) = self.roll(0, P::new(-1.0, 0.0), 1.0, |_| false)?;
        let mut out = Polyline::new();
        let mut along = rests.last().is_some_and(Rest::on_a_side);
        for r in &rests {
            let before = std::mem::replace(&mut along, r.on_a_side());
            if !along {
                // (The arc before it ends where this one starts.)
                out.extend(r.arc().into_iter().skip(usize::from(!before)));
                continue;
            }
            // Along a side it only sinks into the thing itself: that's the
            // side in one, a little inside it. (On it, the two would cross
            // each other back and forth.)
            let into = (r.from.p.lerp(r.to.p, 0.5) - r.center).norm() * ARC_TOL;
            if !(before && r.from.along.fract() > 0.0) {
                out.push(r.from.p + into);
            } else {
                out.pop();
            }
            out.push(r.to.p + into);
        }
        (rests.len() > 1).then_some(out)
    }

    /// Let fall from far off in direction `up` towards `on`, then rolled
    /// over from the one of two things it falls on to the other, the first
    /// of them on its left as it falls (`up` 90° on from the way from the
    /// first to the second) or on its right: where it comes to rest between
    /// them, from the first to the second. `Some(None)` if it never gets to
    /// the other, that one being shut in.
    fn over(&self, on: P, up: P, first_left: bool) -> Option<Option<Rest>> {
        let across = up.perp();
        let mut fell: Option<(f64, usize)> = None;
        for (i, s) in self.points.iter().enumerate() {
            let off = (s.p - on).dot(across);
            if off.abs() <= self.r {
                let at = (s.p - on).dot(up) + (self.r * self.r - off * off).max(0.0).sqrt();
                if fell.is_none_or(|(least, _)| at > least) {
                    fell = Some((at, i));
                }
            }
        }
        let (at, i) = fell?;
        let Spot { p, of, .. } = self.points[i];
        let start = (on + up * at - p) * (1.0 / self.r);
        // (Over the top from left to right is the way angles get less.)
        let way = if (of == 0) == first_left { -1.0 } else { 1.0 };
        let (rests, over) = self.roll(i, start, way, |k| k != of)?;
        let rest = rests.last().copied().filter(|_| over);
        Some(rest.map(|r| if of == 0 { r } else { Rest { from: r.to, to: r.from, ..r } }))
    }
}

/// How far it is from direction `a` round to `b`, `way` round: not an angle
/// but more for a larger one, from 0 to 4 for all the way. None if they're
/// the same.
fn turned(a: P, b: P, way: f64) -> Option<f64> {
    let (up, along) = (cross(a, b) * way, a.dot(b));
    match () {
        _ if up.abs() < 1e-9 && along > 0.0 => None,
        _ if up >= 0.0 => Some(1.0 - along),
        _ => Some(3.0 + along),
    }
}

impl Rest {
    /// Whether it's against one side of a thing at both points.
    fn on_a_side(&self) -> bool {
        let [least, most] = [f64::min, f64::max].map(|f| f(self.from.along, self.to.along));
        self.from.of == self.to.of && most <= least.floor() + 1.0
    }

    /// The wheel's edge from the one point to the other, both ends in it.
    fn arc(&self) -> Polyline {
        let (a, b) = (self.from.p - self.center, self.to.p - self.center);
        let r = a.len();
        let turn = cross(a, b).atan2(a.dot(b));
        let step = (8.0 * ARC_TOL * 0.5 / r).sqrt().min(0.2);
        let n = (turn.abs() / step).ceil().max(1.0) as usize;
        let start = a.y.atan2(a.x);
        let mut out = vec![self.from.p];
        out.extend((1..n).map(|k| start + turn * k as f64 / n as f64).map(|t| self.center + P::new(t.cos(), t.sin()) * r));
        out.push(self.to.p);
        out
    }
}

/// One of the pieces to join.
struct Piece {
    /// Its outline, with no more points than it needs, the way angles grow.
    line: Polyline,
    /// The largest circle in it: its middle, and across it.
    middle: P,
    width: f64,
    bounds: Bounds,
    /// A box round each [`RUN`] of its sides, for passing over those too
    /// far off to matter.
    runs: Vec<Bounds>,
}

/// Sides to a box.
const RUN: usize = 16;
/// How far a bridge goes into the pieces it joins (design units).
const INTO: f64 = 0.5;

impl Piece {
    fn new(ring: &Polyline) -> Piece {
        let mut line = simple(ring).unwrap_or_else(|| ring.clone());
        if (0..line.len()).map(|i| cross(line[i], line[(i + 1) % line.len()])).sum::<f64>() < 0.0 {
            line.reverse();
        }
        let runs = (0..line.len())
            .step_by(RUN)
            .map(|from| {
                let mut b = Bounds::empty();
                (from..=(from + RUN).min(line.len())).for_each(|i| b.add(line[i % line.len()]));
                b
            })
            .collect();
        let (middle, width) = widest(&line);
        Piece { middle, width, bounds: bounds_of(&line), line, runs }
    }

    /// Its outline on from `from` as far as `to`, a little inside it.
    fn within(&self, from: Spot, to: Spot) -> impl Iterator<Item = P> + '_ {
        let n = self.line.len();
        let (first, last) = (from.along.floor() as usize + 1, to.along.ceil() as usize);
        let last = if to.along < from.along { last + n } else { last };
        (first..last).map(move |i| {
            let [a, p, b] = [i + n - 1, i, i + 1].map(|i| self.line[i % n]);
            p + ((p - a).norm() + (b - p).norm()).perp().norm() * INTO
        })
    }

    fn sides(&self, run: usize) -> impl Iterator<Item = (P, P)> + '_ {
        let n = self.line.len();
        (run * RUN..((run + 1) * RUN).min(n)).map(move |i| (self.line[i], self.line[(i + 1) % n]))
    }
}

/// `rings` in one: the two nearest each other joined by a bridge, and again
/// until none is left on its own.
fn joined(rings: &[Polyline]) -> Vec<Polyline> {
    let pieces = in_parallel(rings.iter().collect(), Piece::new);
    let ties = ties(&pieces);
    let rule = FillRule::NonZero;
    let with = |bridges: Vec<Vec<Polyline>>| {
        let mut all = vec![rings.to_vec()];
        all.extend(bridges.iter().map(|b| boolean::normalize(b, rule)));
        let mut whole = solid(boolean::union_normalized(&all));
        // (Where a wheel all but touches a piece, what's between the two can
        // come out as a sliver of its own: only what has pieces in it is
        // kept.)
        whole.retain(|r| {
            let b = bounds_of(r);
            let within = |p: P| p.x > b.min.x && p.x < b.max.x && p.y > b.min.y && p.y < b.max.y;
            let inside = |p: P| point_inside(std::slice::from_ref(r), rule, p);
            pieces.iter().any(|piece| within(piece.middle) && inside(piece.middle))
        });
        whole
    };
    let bar = |t: &Tie| bar(&pieces[t.a], &pieces[t.b], t.p, t.q);
    let bridge = |t: &Tie| bridge(&pieces[t.a], &pieces[t.b], t.p, t.q).map_or_else(|| bar(t), |b| vec![b]);
    let whole = with(in_parallel(ties.iter().collect(), bridge));
    if whole.len() == 1 {
        return whole;
    }
    // (Can't happen but by rounding.)
    with(ties.iter().flat_map(|t| [bridge(t), bar(t)]).collect())
}

/// Two pieces to be joined, and their nearest points.
struct Tie {
    a: usize,
    b: usize,
    p: P,
    q: P,
}

/// The two of `pieces` nearest each other, the next two of those not joined
/// yet, and so on, until all are.
fn ties(pieces: &[Piece]) -> Vec<Tie> {
    // (Pieces in rows are as far from one as from another, but for the
    // rounding: then it's their order, so a design that's moved keeps its
    // bridges where they were.)
    let grain = |far: f64| (far * 20.0).round();
    // The nearest to what's joined so far of each that isn't.
    let mut left: Vec<(f64, Tie)> =
        (1..pieces.len()).map(|b| (f64::INFINITY, Tie { a: 0, b, p: P::default(), q: P::default() })).collect();
    let mut out = Vec::new();
    let mut last = 0;
    while !left.is_empty() {
        for (far, tie) in &mut left {
            if apart(&pieces[tie.b].bounds, &pieces[last].bounds) < *far {
                let (p, q) = nearest(&pieces[last], &pieces[tie.b]);
                if grain(p.dist(q)) < grain(*far) {
                    (*far, *tie) = (p.dist(q), Tie { a: last, p, q, ..*tie });
                }
            }
        }
        let next = (0..left.len()).min_by(|&i, &j| grain(left[i].0).total_cmp(&grain(left[j].0))).unwrap_or(0);
        let (_, tie) = left.remove(next);
        last = tie.b;
        out.push(tie);
    }
    out
}

/// How wide the bridge between `a` and `b` is at its narrowest. (Never
/// wider than the narrower of them, or it would reach out past it.)
fn neck_of(a: &Piece, b: &Piece) -> f64 {
    let narrower = a.width.min(b.width);
    (BRIDGE * narrower).max(THINNEST).min(narrower * 0.9)
}

/// A plain bar in place of a [`bridge`], no further out than what it joins.
fn bar(a: &Piece, b: &Piece, p: P, q: P) -> Vec<Polyline> {
    let bar = boolean::brush_area(&[p, q], neck_of(a, b));
    let band = convex_hull(&[&a.line[..], &b.line[..]].concat());
    boolean::pathfinder(&[(bar, FillRule::NonZero), (vec![band], FillRule::NonZero)], PathOp::Intersect)
}

/// The area between `a` and `b`, whose nearest points are `p` and `q`, that
/// joins them in one curve on either side, [`neck_of`] them wide at its
/// narrowest, and [`INTO`] each: what a wheel rolling over from the one
/// to the other can't reach, the smallest that leaves that much. None if
/// there's no such wheel: one that's shut in by the other, say.
fn bridge(a: &Piece, b: &Piece, p: P, q: P) -> Option<Polyline> {
    let (narrower, neck) = (a.width.min(b.width), neck_of(a, b));
    let (gap, on) = (p.dist(q), p.lerp(q, 0.5));
    let toward = if gap > 1e-6 { q - p } else { b.bounds.center() - a.bounds.center() }.norm();
    let up = if toward.len() > 0.5 { toward.perp() } else { P::new(0.0, 1.0) };
    let of = [&a.line, &b.line];
    // How wide it is with a wheel this large, and where that rests on either
    // side; or as wide as can be, the one being shut in by the other.
    let tried = |r: f64| -> Option<(f64, Option<[Rest; 2]>)> {
        let wheel = Wheel::new(&of, r)?;
        let (Some(one), Some(other)) = (wheel.over(on, up, true)?, wheel.over(on, -up, false)?) else {
            return Some((f64::INFINITY, None));
        };
        // (Where a wheel rests on the far side of a piece both times, the two
        // are near each other with the piece in between: it's as wide as it
        // is on the way there.)
        let out = |p: fn(&Rest) -> P| [&one, &other].map(|r| (r.center - p(r)).dot(toward)).iter().sum::<f64>();
        let past = [out(|r| r.from.p) < 0.0, out(|r| r.to.p) > 0.0];
        let on_the_way = |p: &P| {
            (!past[0] || (*p - a.middle).dot(toward) > 0.0) && (!past[1] || (*p - b.middle).dot(toward) < 0.0)
        };
        let [left, right] = [&one, &other].map(|r| r.arc().into_iter().filter(on_the_way).collect::<Vec<_>>());
        Some((between(&left, &right), Some([one, other])))
    };
    // Its curve, 1 over the wheel's radius: the width goes down with it all
    // but evenly. First what it would be between two circles that wide.
    let half = narrower * 0.5;
    // (Never so small that it gets through between them.)
    let most = 1.0 / (gap * 0.5 + ARC_TOL).max(0.5);
    let mut curve = ((2.0 * half - neck) / ((half + gap * 0.5).powi(2) - half * half + neck * neck * 0.25)).clamp(FLAT, most);
    let aim = neck * 1.02;
    let mut wide: Option<(f64, f64, Option<[Rest; 2]>)> = None;
    let mut thin: Option<(f64, f64)> = None;
    for turn in 0..40 {
        let (now, rests) = tried(1.0 / curve).unwrap_or((0.0, None));
        if curve <= FLAT && now <= 0.0 {
            return None;
        }
        if now >= neck || curve <= FLAT {
            wide = Some((curve, now, rests));
        } else {
            thin = Some((curve, now));
        }
        curve = match (&wide, thin) {
            (Some((_, now, _)), _) if *now <= neck * 1.04 => break,
            (Some((c, ..)), _) if *c >= most => break,
            (Some((c, now, _)), None) => (c * ((narrower - aim) / (narrower - now).max(1e-9)).clamp(1.5, 4.0)).min(most),
            (None, Some((c, now))) => (c * ((narrower - aim) / (narrower - now)).clamp(0.1, 0.8)).max(FLAT),
            (Some((c, ..)), Some((d, _))) if d < c * 1.01 => break,
            (Some((c, now, _)), Some((d, less))) if now.is_finite() && turn < 8 => {
                let t = ((now - aim) / (now - less)).clamp(0.1, 0.9);
                c + (d - c) * t
            }
            (Some((c, ..)), Some((d, _))) => (c * d).sqrt(),
            (None, None) => return None,
        };
    }
    let [one, other] = wide?.2?;
    // Round it: the one side, `b`'s outline from there to the other side,
    // that, and `a`'s outline back.
    let into = |p: P, center: P| p + (p - center).norm() * INTO;
    let mut out = one.arc();
    out.push(into(one.to.p, one.center));
    out.extend(b.within(one.to, other.to));
    out.push(into(other.to.p, other.center));
    out.extend(other.arc().into_iter().rev());
    out.push(into(other.from.p, other.center));
    out.extend(a.within(other.from, one.from));
    out.push(into(one.from.p, one.center));
    Some(out)
}

/// The middle of the widest place in `ring`, and how wide it is there: the
/// largest circle in it, to a hundredth. (Squares over it, the most
/// promising looked at first and divided in four, as long as there can be a
/// larger circle in one.)
fn widest(ring: &Polyline) -> (P, f64) {
    let b = bounds_of(ring);
    let (w, h) = (b.max.x - b.min.x, b.max.y - b.min.y);
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return (b.min, 0.0);
    }
    let one = std::slice::from_ref(ring);
    // The largest circle round a point that stays in it, less than 0 outside.
    let room = |p: P| {
        let near = (0..ring.len())
            .map(|i| p.dist(on_side(p, ring[i], ring[(i + 1) % ring.len()])))
            .fold(f64::INFINITY, f64::min);
        if point_inside(one, FillRule::NonZero, p) { near } else { -near }
    };
    let mut best = (b.min, 0.0);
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
        best = found.iter().fold(best, |best, f| if f.2 > best.1 { (f.0, f.2) } else { best });
        look = found
            .into_iter()
            .filter(|&(_, half, room)| room + half * std::f64::consts::SQRT_2 > best.1 * 1.01 + 0.05)
            .flat_map(|(p, half, _)| {
                let q = half * 0.5;
                [(-q, -q), (q, -q), (-q, q), (q, q)].map(|(x, y)| (p + P::new(x, y), q))
            })
            .collect();
    }
    (best.0, best.1 * 2.0)
}

fn bounds_of(ring: &[P]) -> Bounds {
    let mut b = Bounds::empty();
    ring.iter().for_each(|&p| b.add(p));
    b
}

/// The least there is between two lines: 0 where they cross, without end
/// where there's nothing of one.
fn between(one: &[P], other: &[P]) -> f64 {
    let mut least = f64::INFINITY;
    for a in one.windows(2) {
        for b in other.windows(2) {
            let across = |l: &[P], m: &[P]| cross(l[1] - l[0], m[0] - l[0]) * cross(l[1] - l[0], m[1] - l[0]) < 0.0;
            if across(a, b) && across(b, a) {
                return 0.0;
            }
            for (p, l) in [(a[0], b), (a[1], b), (b[0], a), (b[1], a)] {
                least = least.min(p.dist(on_side(p, l[0], l[1])));
            }
        }
    }
    least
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

/// The nearest points of two pieces that don't overlap.
fn nearest(a: &Piece, b: &Piece) -> (P, P) {
    let mut best = (f64::INFINITY, a.line[0], b.line[0]);
    let pairs = || (0..a.runs.len()).flat_map(|i| (0..b.runs.len()).map(move |j| (i, j)));
    let far = |(i, j): (usize, usize)| apart(&a.runs[i], &b.runs[j]);
    // (Of two lines that don't cross, one's end is nearest the other.)
    let mut look = |(i, j): (usize, usize)| {
        if far((i, j)) >= best.0 {
            return;
        }
        for (u, v) in a.sides(i) {
            for (s, t) in b.sides(j) {
                for (p, q) in [(u, on_side(u, s, t)), (on_side(s, u, v), s)] {
                    let d = p.dist(q);
                    if d < best.0 {
                        best = (d, p, q);
                    }
                }
            }
        }
    };
    // (The nearest boxes first: most others are further off than what's in
    // them.)
    if let Some(first) = pairs().min_by(|&x, &y| far(x).total_cmp(&far(y))) {
        look(first);
    }
    pairs().for_each(&mut look);
    (best.1, best.2)
}

#[cfg(test)]
mod tests;
