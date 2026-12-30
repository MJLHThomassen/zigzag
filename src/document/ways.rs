//! The ways the thread goes from one part of an object to another, drawn
//! by hand (see [`crate::params::Params::ways`]).
//!
//! The planner sews one wherever it goes between the two places it's for
//! (see [`crate::design::way_between`]). An object whose stitches were
//! edited by hand is sewn as they are, the thread carried between its
//! parts among them: there the way is written into the stitches as well,
//! in place of the ones that carried the thread, and kept beside them for
//! its points and its curves, to be reshaped again.

use super::Document;
use crate::bezier::SubPath;
use crate::design::{sewn_way, way_between, way_from};
use crate::edited::{Layer, Stitches};
use crate::geom::P;
use crate::params::MAX_WAYS;
use crate::svg::Shape;

/// How near (units) two places are the same one, among needle points kept
/// to a hundredth of a millimetre.
const SAME: f64 = 0.5;

/// A stretch of thread carried from one part of an object to another
/// inside its edited stitches: `run`'s points `from..=to`, the first and
/// the last of them its ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Carried {
    pub run: usize,
    pub from: usize,
    pub to: usize,
}

/// The stretches of thread carried between the parts of an object whose
/// stitches are `edited`: with stitching before and after them.
pub fn carried(edited: &Stitches) -> Vec<Carried> {
    let mut out = Vec::new();
    for (run, layers) in edited.layers().iter().enumerate() {
        let mut k = 0;
        while k < layers.len() {
            if layers[k] != Layer::Travel {
                k += 1;
                continue;
            }
            let end = (k..layers.len()).find(|&j| layers[j] != Layer::Travel).unwrap_or(layers.len());
            if k > 0 && end < layers.len() {
                out.push(Carried { run, from: k - 1, to: end });
            }
            k = end;
        }
    }
    out
}

/// Whether needle points `way` (its two ends among them) are the ones the
/// way drawn by hand between those ends is sewn with.
pub fn sewn_as_drawn(shape: &Shape, way: &[P]) -> bool {
    let [from, between @ .., to] = way else { return false };
    way_between(shape, *from, *to)
        .and_then(|(_, path)| sewn_way(&path))
        .map(|sewn| between_ends(*from, *to, sewn))
        .is_some_and(|sewn| sewn.len() == between.len() && sewn.iter().zip(between).all(|(a, b)| a.dist(*b) < SAME))
}

/// The needle points of a way from `from` to `to` as they're written among
/// edited stitches. One with none between its ends has its middle: nothing
/// else would say that the thread is carried there. (None for two ends in
/// one place: a point there would take the stitch at the end for its own.)
fn between_ends(from: P, to: P, points: Vec<P>) -> Vec<P> {
    if points.is_empty() && from.dist(to) >= 4.0 * SAME { vec![from.lerp(to, 0.5)] } else { points }
}

impl Document {
    /// Give object `i` the way `path` between the two places in it that it
    /// begins and ends at, in place of any it has for them.
    pub fn set_way(&mut self, i: usize, path: &SubPath) {
        let (Some(from), Some(to)) = (path.anchors.first().map(|a| a.p), path.anchors.last().map(|a| a.p)) else {
            return;
        };
        let Some(points) = sewn_way(path) else { return };
        let Some(s) = self.shapes.get_mut(i) else { return };
        let way = way_from(path, s.origin);
        if way.len() < 2 {
            return;
        }
        drop_ways(s, from, to);
        let ways = s.params.ways.get_or_insert_default();
        // (No room for more: the one drawn longest ago goes.)
        if ways.len() >= MAX_WAYS {
            ways.remove(0);
        }
        ways.push(way);
        self.carry_along(i, from, to, points);
    }

    /// Take the way drawn by hand between `from` and `to` in object `i`
    /// away: the planner decides again. (Among stitches edited by hand,
    /// which it has no say in, straight from the one to the other.)
    pub fn clear_way(&mut self, i: usize, from: P, to: P) {
        let Some(s) = self.shapes.get_mut(i) else { return };
        drop_ways(s, from, to);
        let straight = crate::design::route_path(from, &[], to);
        if let Some(points) = sewn_way(&straight) {
            self.carry_along(i, from, to, points);
        }
    }

    /// Take all the ways drawn by hand inside object `i` away.
    pub fn clear_ways(&mut self, i: usize) {
        let Some(s) = self.shapes.get(i).filter(|s| s.params.ways.is_some()) else { return };
        let at = |q: &crate::params::LinePoint| s.origin + P::new(q.x * 10.0, q.y * 10.0);
        let ends: Vec<(P, P)> =
            s.params.ways.iter().flatten().filter_map(|w| Some((at(w.first()?), at(w.last()?)))).collect();
        for (from, to) in ends {
            self.clear_way(i, from, to);
        }
        self.shapes[i].params.ways = None;
    }

    /// Carry the thread through `points` from `from` to `to`, where it's
    /// carried between those two among object `i`'s edited stitches.
    fn carry_along(&mut self, i: usize, from: P, to: P, points: Vec<P>) {
        let Some(s) = self.shapes.get(i) else { return };
        let Some(edited) = &s.stitches else { return };
        let mut runs = edited.placed(s.origin);
        let mut layers = edited.layers().to_vec();
        let same = |c: &Carried| {
            let (a, b) = (runs[c.run][c.from], runs[c.run][c.to]);
            a.dist(from) < SAME && b.dist(to) < SAME
        };
        let Some(c) = carried(edited).into_iter().find(same) else { return };
        let points = between_ends(from, to, points);
        runs[c.run].splice(c.from + 1..c.to, points.iter().copied());
        layers[c.run].splice(c.from + 1..c.to, points.iter().map(|_| Layer::Travel));
        if let Some(now) = Stitches::stepped_at_origin(&runs, &layers, edited.stops(), s.origin) {
            self.set_stitches(i, Some(now));
        }
    }
}

/// Clear or replace exactly the route the planner used. Its endpoints
/// can drift with fill spacing. Hand-edited points stay fixed, and two
/// neighboring connections among them can be closer than WAY_NEAR.
fn drop_ways(s: &mut Shape, from: P, to: P) {
    if s.stitches.is_none() {
        if let Some((k, _)) = way_between(s, from, to)
            && let Some(ways) = &mut s.params.ways
        {
            ways.remove(k);
            if ways.is_empty() {
                s.params.ways = None;
            }
        }
        return;
    }
    let origin = s.origin;
    let at = |q: &crate::params::LinePoint| origin + P::new(q.x * 10.0, q.y * 10.0);
    let Some(ways) = &mut s.params.ways else { return };
    ways.retain(|w| {
        let (Some(a), Some(b)) = (w.first().map(at), w.last().map(at)) else { return false };
        let near = |p: P, q: P| p.dist(q) < SAME;
        !(near(a, from) && near(b, to) || near(a, to) && near(b, from))
    });
    if ways.is_empty() {
        s.params.ways = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bezier::Anchor;
    use crate::design::{Design, TravelHow};
    use crate::geom::affine_apply;

    /// Two squares, 10 mm apart, in one object: one fill of two parts.
    const PARTS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
        <path id="pair" d="M10 10 h10 v10 h-10 z M30 10 h10 v10 h-10 z" fill="#0a0"/></svg>"##;

    fn pair() -> Document {
        let mut d = Document::from_svg(PARTS, "pair", None).unwrap();
        d.settings.connect_mm = 30.0;
        d
    }

    fn planned(d: &Document) -> Design {
        d.plan()
    }

    /// The gap the thread is sewn across in the open, and how.
    fn across(p: &Design) -> (P, P, TravelHow, Vec<P>) {
        let t = p
            .travels
            .iter()
            .find(|t| matches!(t.how, TravelHow::Open | TravelHow::Blend | TravelHow::Routed))
            .expect("sewn across the gap");
        let pts = &p.blocks[t.block].runs[t.run].pts;
        (pts[t.from], pts[t.to], t.how, pts[t.from..=t.to].to_vec())
    }

    fn bowed(from: P, to: P) -> SubPath {
        let mid = from.lerp(to, 0.5) + P::new(0.0, 60.0);
        let mut turn = Anchor::corner(mid);
        (turn.h_in, turn.h_out) = (mid - P::new(30.0, 0.0), mid + P::new(30.0, 0.0));
        SubPath { anchors: vec![Anchor::corner(from), turn, Anchor::corner(to)], closed: false }
    }

    fn lowest(way: &[P]) -> f64 {
        way.iter().map(|q| q.y).fold(f64::MIN, f64::max)
    }

    #[test]
    fn a_way_between_two_parts_is_sewn_as_drawn() {
        let mut d = pair();
        let (from, to, how, way) = across(&planned(&d));
        assert_eq!(how, TravelHow::Open);
        let low = lowest(&way);
        d.set_way(0, &bowed(from, to));
        let p = planned(&d);
        let (a, b, how, way) = across(&p);
        assert_eq!((a, b, how), (from, to, TravelHow::Routed), "between the same two places");
        assert!(lowest(&way) > low + 40.0, "down through its point: {way:?}");
        // Round its curve: not two straight legs.
        let mid = from.lerp(to, 0.5);
        let leg = |q: &P| (q.x - from.x) / (mid.x - from.x) * 60.0 + from.y;
        assert!(way[1..way.len() - 1].iter().filter(|q| q.x < mid.x).any(|q| q.y > leg(q) + 3.0), "{way:?}");
        assert!(p.routes.is_empty() && p.bridges.is_empty(), "not a route between objects, nor straight across");
        assert_eq!(p.trim_count(), planned(&pair()).trim_count());
        // Drawn again between the same places, it's the one it has.
        d.set_way(0, &SubPath { anchors: vec![Anchor::corner(from), Anchor::corner(to)], closed: false });
        assert_eq!(d.shapes[0].params.ways.as_ref().map(Vec::len), Some(1));
        assert!(lowest(&across(&planned(&d)).3) < low + 1.0, "straight across");
        // Taken away, the planner decides again.
        d.clear_way(0, from, to);
        assert_eq!(d.shapes[0].params.ways, None);
        assert_eq!(across(&planned(&d)).2, TravelHow::Open);
    }

    #[test]
    fn a_way_is_sewn_where_the_thread_would_be_cut() {
        let mut d = pair();
        let (from, to, ..) = across(&planned(&d));
        d.settings.connect_mm = 0.0;
        assert_eq!(planned(&d).trim_count(), 1);
        d.set_way(0, &bowed(from, to));
        let p = planned(&d);
        assert_eq!((p.trim_count(), across(&p).2), (0, TravelHow::Routed));
    }

    #[test]
    fn a_way_goes_with_its_object_and_into_the_file() {
        let mut d = pair();
        let (from, to, ..) = across(&planned(&d));
        d.set_way(0, &bowed(from, to));
        let drawn = across(&planned(&d)).3;
        // Moved, it's the same way from the object's own origin.
        let kept = d.shapes[0].params.ways.clone();
        d.transform(&[0], [1.0, 0.0, 0.0, 1.0, 35.0, -20.0]).unwrap();
        assert_eq!(d.shapes[0].params.ways, kept);
        let moved = across(&planned(&d)).3;
        assert_eq!(moved.len(), drawn.len());
        assert!(moved.iter().zip(&drawn).all(|(a, b)| a.dist(*b + P::new(35.0, -20.0)) < 1.0));
        // Turned, it turns: what's kept is where the turn puts it.
        let turn = [0.0, 1.0, -1.0, 0.0, 0.0, 0.0];
        d.transform(&[0], turn).unwrap();
        let (was, now) = (&kept.unwrap()[0][1], &d.shapes[0].params.ways.as_ref().unwrap()[0][1]);
        let there = affine_apply(turn, P::new(was.x, was.y));
        assert!((now.x - there.x).abs() < 0.02 && (now.y - there.y).abs() < 0.02, "{now:?} for {there:?}");
        // Saved and opened again.
        let back = Document::from_svg(&d.to_svg().unwrap(), "pair", None).unwrap();
        assert_eq!(back.shapes[0].params.ways, d.shapes[0].params.ways);
        // Another object made of it hasn't its ways.
        let (apart, _) = d.release_compound(&[0]).unwrap();
        assert_eq!(apart.len(), 2);
        assert!(d.shapes.iter().all(|s| s.params.ways.is_none()));
    }

    #[test]
    fn a_way_among_edited_stitches_is_written_into_them() {
        let mut d = pair();
        let p = planned(&d);
        let marked = p.shape_stitches_marked(0);
        let (runs, layers): (Vec<_>, Vec<_>) = marked.into_iter().unzip();
        let origin = d.shapes[0].origin;
        d.set_stitches(0, Stitches::marked_at_origin(&runs, &layers, origin));
        let before = d.clone();
        let edited = d.shapes[0].stitches.clone().unwrap();
        let gaps = carried(&edited);
        let long = |c: &&Carried| edited.runs()[c.run][c.from].dist(edited.runs()[c.run][c.to]) > 80.0;
        let c = *gaps.iter().find(long).expect("carried across the gap");
        let (from, to) = (edited.runs()[c.run][c.from] + origin, edited.runs()[c.run][c.to] + origin);
        d.set_way(0, &bowed(from, to));
        assert!(d.drop_stale_stitches(&before).is_empty(), "edited by hand still");
        let now = d.shapes[0].stitches.clone().unwrap();
        assert_eq!(carried(&now).len(), gaps.len());
        let c = *carried(&now).iter().find(|n| (n.run, n.from) == (c.run, c.from)).unwrap();
        let way: Vec<P> = now.placed(origin)[c.run][c.from..=c.to].to_vec();
        assert!(way[0].dist(from) < 0.1 && way[way.len() - 1].dist(to) < 0.1, "its ends stay");
        assert!(lowest(&way) > from.y.max(to.y) + 40.0, "{way:?}");
        assert!(sewn_as_drawn(&d.shapes[0], &way), "its curve is there to reshape again");
        // Every other needle point is where it was.
        let others = |s: &Stitches| -> Vec<P> {
            let gap = carried(s).into_iter().find(|n| (n.run, n.from) == (c.run, c.from)).unwrap();
            let run = &s.runs()[gap.run];
            run[..=gap.from].iter().chain(&run[gap.to..]).copied().collect()
        };
        assert_eq!(others(&now), others(&edited));
        // A point drawn right on an end: the stitch there is still sewn.
        for end in [from, to] {
            let mut onto = bowed(from, to);
            onto.anchors[1] = Anchor::corner(end);
            d.set_way(0, &onto);
            let now = d.shapes[0].stitches.clone().unwrap();
            let c = *carried(&now).iter().find(|n| (n.run, n.from) == (c.run, c.from)).unwrap();
            assert_eq!(others(&now), others(&edited));
            assert!(sewn_as_drawn(&d.shapes[0], &now.placed(origin)[c.run][c.from..=c.to]));
        }
        // Cleared: straight from the one to the other.
        d.clear_ways(0);
        assert_eq!(d.shapes[0].params.ways, None);
        let now = d.shapes[0].stitches.clone().unwrap();
        let c = *carried(&now).iter().find(|n| (n.run, n.from) == (c.run, c.from)).unwrap();
        let way: Vec<P> = now.placed(origin)[c.run][c.from..=c.to].to_vec();
        assert!(way.iter().all(|q| (from.dist(*q) + q.dist(to) - from.dist(to)).abs() < 0.2), "{way:?}");
    }
}
