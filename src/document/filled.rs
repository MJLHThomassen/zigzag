//! Object › Path › Make Filled Shape: loose lines and arcs, the way a CAD
//! program draws an outline, joined end to end, closed, and filled.
//!
//! Ends are paired nearest first, so a piece can be drawn either way round
//! and come anywhere in the sewing order. Every round of pieces becomes a
//! filled shape of its own, but for one inside another in its thread, which
//! is a hole in it (filled too, it would be sewn twice over).

use super::Document;
use super::build::area_of;
use super::paths::flatten_subpath;
use crate::bezier::{self, Anchor, BezPath, SubPath};
use crate::boolean::{self, PathOp};
use crate::geom::{Bounds, FillRule, P, Polyline, cross, point_inside};
use crate::params::{Kind, Params};
use crate::svg::{Geometry, Part, Shape};
use anyhow::{Result, bail};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Ends this near (units: 0.1 mm) are one point, as in Merge Run Segments.
const TOUCHING: f64 = 1.0;

/// Ends up to this far apart (units: 0.1 mm) are joined by a straight line.
/// Past it, what's been joined so far is closed on itself.
const REACH: f64 = 30.0;

/// A round smaller than this (units²: 0.1 mm²) has nothing to fill.
const LEAST_AREA: f64 = 10.0;

/// One of the lines to join: a subpath of an object.
struct Piece {
    object: usize,
    sub: usize,
    path: SubPath,
}

/// Pieces joined all the way round.
struct Round {
    path: SubPath,
    ring: Polyline,
    bounds: Bounds,
    area: f64,
    color: [u8; 3],
    pieces: Vec<usize>,
}

/// Whether `s` is a line that can be made (part of) a filled shape. Not a
/// filled shape's own outline, which has its fill already.
fn is_line(s: &Shape) -> bool {
    s.part == Part::Stroke
        && matches!(s.geometry, Geometry::Stroke { .. })
        && !s.outline
        && !s.params.hidden()
        && !s.params.locked()
        && s.stitches.is_none()
}

impl Document {
    fn fillable_line(&self, i: usize) -> bool {
        self.shapes.get(i).is_some_and(is_line) && self.lettering(i).is_none() && self.trace_id(i).is_none()
    }

    /// Whether Make Filled Shape is offered for `indices`: several lines, or
    /// one that isn't straight. (Asked for as the menus are drawn: whether
    /// they go round anything isn't worked out until it's chosen.)
    pub fn can_make_filled_shape(&self, indices: &[usize]) -> bool {
        let mut lines = indices.iter().copied().filter(|&i| self.fillable_line(i));
        let Some(first) = lines.next() else {
            return false;
        };
        lines.next().is_some()
            || matches!(&self.shapes[first].geometry, Geometry::Stroke { lines, .. }
                if lines.len() > 1 || lines.iter().any(|(l, _)| l.len() > 2))
    }

    /// Join the lines among `indices` end to end, close them and fill them:
    /// a filled shape for each round they make, in the thread of its first
    /// piece and in that one's place in the sewing order. Returns the
    /// shapes' indices, and how many lines were left as they were, being
    /// round nothing (a straight one by itself).
    pub fn make_filled_shape(&mut self, indices: &[usize]) -> Result<(Vec<usize>, usize)> {
        // (The basting box isn't one of the drawing's lines.)
        let basting = self.basting_box().filter(|_| indices.len() > 1);
        let copied = self.href_referenced_ids();
        let lines: BTreeSet<usize> = indices
            .iter()
            .copied()
            .filter(|&i| Some(i) != basting && self.fillable_line(i))
            .filter(|&i| !copied.contains(&self.shapes[i].id))
            .collect();
        if lines.is_empty() {
            bail!("select the lines round a shape; unlock or show them, and discard stitches edited by hand");
        }
        self.sync()?;
        let paths = self.all_edit_paths();
        let mut pieces = Vec::new();
        for &object in &lines {
            let path = paths.get(object).cloned().flatten().unwrap_or_default();
            pieces.extend(
                path.into_iter()
                    .enumerate()
                    .filter(|(_, sp)| sp.anchors.len() >= 2)
                    .map(|(sub, path)| Piece { object, sub, path }),
            );
        }
        let colors: Vec<[u8; 3]> = pieces.iter().map(|p| self.shapes[p.object].color).collect();
        let rounds = rounds(&pieces, &colors);
        if rounds.is_empty() {
            bail!("those lines don't go round anything");
        }

        // What each object has left once its pieces are used.
        let used: HashSet<usize> = rounds.iter().flat_map(|r| r.pieces.iter().copied()).collect();
        let mut left: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (_, p) in pieces.iter().enumerate().filter(|(k, _)| !used.contains(k)) {
            left.entry(p.object).or_default().push(p.sub);
        }
        let of_used: BTreeSet<usize> = used.iter().map(|&k| pieces[k].object).collect();
        let gone: Vec<usize> =
            of_used.iter().filter(|i| !left.contains_key(i)).map(|&i| self.shapes[i].uid).collect();
        let shorter: Vec<(usize, BezPath)> = of_used
            .iter()
            .filter_map(|&i| {
                let keep = left.get(&i)?;
                let path = paths[i].as_ref()?;
                Some((self.shapes[i].uid, keep.iter().map(|&s| path[s].clone()).collect()))
            })
            .collect();

        // The shapes go into the SVG together, and are read back once.
        // (One at a time, a drawing of 500 took seconds.)
        let paint = "fill=\"#000\" fill-rule=\"nonzero\" stroke=\"none\"";
        let (mut drawn, mut looks) = (Vec::new(), Vec::new());
        let mut stops = HashSet::new();
        let keep_links = self.has_links();
        let mut sources = Vec::new();
        let mut excluded = Vec::new();
        for (path, of) in shapes_of(rounds) {
            let members: BTreeSet<usize> = of.iter().map(|&k| pieces[k].object).collect();
            let (Some(&first), Some(&last)) = (members.first(), members.last()) else {
                continue;
            };
            // One stop among adjacent pieces can follow the resulting fill.
            // Crossing another object's stop, combining stops or duplicating
            // one on a leftover line would change the machine sequence.
            let mut stop = false;
            let mut other = false;
            for i in first..=last {
                let s = &self.shapes[i];
                if s.params.hidden() || s.params.kind == Some(Kind::Skip) {
                    continue;
                }
                if super::merge::has_stop(s) {
                    if stop || other || !members.contains(&i) || s.params.stop != Some(true)
                        || s.params.stops_before() || left.contains_key(&i) || !stops.insert(i)
                    {
                        bail!("these lines have stops that can't be kept in one fill");
                    }
                    stop = true;
                } else if !members.contains(&i) {
                    if stop {
                        bail!("these lines cross a stop in the sewing order");
                    }
                    other = true;
                }
            }
            // A fill replaces strokes, so its Background exception must
            // follow the new paint part. Any linked edge keeps a mixed
            // outline linked. Leftover strokes keep their own settings.
            if members.iter().all(|&i| self.background_linked(i) == Some(false)) {
                excluded.push(drawn.len());
            }
            if keep_links {
                sources.push(members.iter().map(|&i| self.shapes[i].id.clone()).collect::<Vec<_>>());
            }
            let s = &self.shapes[first];
            looks.push((s.uid, s.color, self.filled_params(&members, first, last)));
            drawn.push((path, first, self.name_of(first)));
        }
        let ids = self.insert_shapes_painted(&drawn, paint, 3)?;
        for (id, from) in ids.iter().zip(&sources) {
            self.pass_keys(from, id)?;
        }
        let map = self.uid_map(&HashMap::new());
        self.import(&map)?;
        let mut made = Vec::new();
        for (id, (before, color, params)) in ids.into_iter().zip(looks) {
            let i = self.sew_before(&id, before)?;
            Self::give_look(&mut self.shapes[i], color, params);
            made.push(self.shapes[i].uid);
        }
        self.sync()?;
        if !shorter.is_empty() {
            let edits: Vec<(usize, BezPath)> = shorter
                .into_iter()
                .filter_map(|(uid, path)| Some((self.shapes.iter().position(|s| s.uid == uid)?, path)))
                .collect();
            self.set_paths(&edits)?;
        }
        let gone = self.uid_indices(&gone);
        self.delete_many(&gone)?;
        if !excluded.is_empty() {
            let off = excluded.into_iter().map(|k| made[k]).collect();
            self.write_background_links(off, false)?;
        }
        let mut made = self.uid_indices(&made);
        made.sort_unstable();
        Ok((made, left.len()))
    }

    /// A fill's own settings, with none of its lines' (a running stitch's
    /// length, a satin's spacing), sewn between the same things as they were.
    fn filled_params(&self, members: &BTreeSet<usize>, first: usize, last: usize) -> Params {
        let of = |i: usize| &self.shapes[i].params;
        Params {
            kind: Some(Kind::Fill),
            keep: of(first).keep,
            trim_before: of(first).trim_before,
            trim: of(last).trim,
            join: of(last).join,
            stop: members.iter().find_map(|&i| of(i).stop.filter(|&on| on)),
            ..Params::default()
        }
    }
}

/// The rounds that `pieces` (of threads `colors`) make once they're joined
/// and closed.
fn rounds(pieces: &[Piece], colors: &[[u8; 3]]) -> Vec<Round> {
    let twins = twins(pieces);
    let mut of: HashMap<usize, Vec<usize>> = HashMap::new();
    for (k, twin) in twins.iter().enumerate() {
        of.entry(twin.unwrap_or(k)).or_default().push(k);
    }
    let mut out = Vec::new();
    for (path, chain) in chains(pieces, colors, &twins) {
        let mut ring = flatten_subpath(&path);
        if ring.len() > 1 && ring[0].dist(ring[ring.len() - 1]) < 1e-6 {
            ring.pop();
        }
        // (A figure of eight's two halves cancel out.)
        let mut area = signed_area(&ring).abs();
        if area < LEAST_AREA {
            area = area_of(&boolean::pathfinder(&[(vec![ring.clone()], FillRule::NonZero)], PathOp::Unite)).abs();
        }
        if area < LEAST_AREA {
            continue;
        }
        let mut members: Vec<usize> = chain.iter().flat_map(|k| of[k].iter().copied()).collect();
        members.sort_unstable();
        let mut bounds = Bounds::empty();
        for &p in &ring {
            bounds.add(p);
        }
        out.push(Round { path, ring, bounds, area, color: colors[members[0]], pieces: members });
    }
    out
}

/// For each piece drawn over again by a later one (CAD files are full of
/// them), the first of the two: joined to each other they'd go round
/// nothing, and leave the rest of the outline open.
fn twins(pieces: &[Piece]) -> Vec<Option<usize>> {
    let near = |a: P, b: P| a.dist(b) <= TOUCHING / 2.0;
    let same = |a: &SubPath, b: &SubPath| {
        a.closed == b.closed
            && a.anchors.len() == b.anchors.len()
            && a.anchors
                .iter()
                .zip(&b.anchors)
                .all(|(p, q)| near(p.p, q.p) && near(p.h_in, q.h_in) && near(p.h_out, q.h_out))
    };
    // By the middle of the two ends, the same whichever way it's drawn.
    let mut seen: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut out = vec![None; pieces.len()];
    for (k, piece) in pieces.iter().enumerate() {
        let (a, b) = (piece.path.anchors[0].p, piece.path.anchors[piece.path.anchors.len() - 1].p);
        let (x, y) = cell(a.lerp(b, 0.5), TOUCHING);
        let back = bezier::reversed(&piece.path);
        out[k] = around(x, y)
            .filter_map(|at| seen.get(&at))
            .flatten()
            .copied()
            .find(|&j| same(&pieces[j].path, &piece.path) || same(&pieces[j].path, &back));
        if out[k].is_none() {
            seen.entry((x, y)).or_default().push(k);
        }
    }
    out
}

fn cell(p: P, size: f64) -> (i64, i64) {
    ((p.x / size).floor() as i64, (p.y / size).floor() as i64)
}

fn around(x: i64, y: i64) -> impl Iterator<Item = (i64, i64)> {
    (-1..=1).flat_map(move |dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
}

/// The pieces joined end to end, each chain of them closed, with the pieces
/// it's made of. (Ends go by number: twice the piece's, and one more for the
/// end it finishes at.)
fn chains(pieces: &[Piece], colors: &[[u8; 3]], twins: &[Option<usize>]) -> Vec<(SubPath, Vec<usize>)> {
    let open = |k: usize| !pieces[k].path.closed && twins[k].is_none();
    let end = |e: usize| {
        let anchors = &pieces[e / 2].path.anchors;
        if e % 2 == 0 { anchors[0].p } else { anchors[anchors.len() - 1].p }
    };
    let ends: Vec<usize> = (0..pieces.len()).filter(|&k| open(k)).flat_map(|k| [2 * k, 2 * k + 1]).collect();
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for &e in &ends {
        grid.entry(cell(end(e), REACH)).or_default().push(e);
    }
    let mut pairs: Vec<(f64, bool, usize, usize)> = Vec::new();
    for &a in &ends {
        let (x, y) = cell(end(a), REACH);
        for &b in around(x, y).filter_map(|at| grid.get(&at)).flatten().filter(|&&b| b > a) {
            let gap = end(a).dist(end(b));
            // (A straight piece's own two ends are never a round.)
            if gap > REACH || (a / 2 == b / 2 && !bends(&pieces[a / 2].path)) {
                continue;
            }
            // Ends that meet come before any gap, and of those that are as
            // near as each other, the ones in one thread.
            let gap = if gap <= TOUCHING { 0.0 } else { gap };
            pairs.push((gap, colors[a / 2] != colors[b / 2], a, b));
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| (a.1, a.2, a.3).cmp(&(b.1, b.2, b.3))));
    let mut joined: HashMap<usize, usize> = HashMap::new();
    for (_, _, a, b) in pairs {
        if !joined.contains_key(&a) && !joined.contains_key(&b) {
            joined.insert(a, b);
            joined.insert(b, a);
        }
    }

    let mut out = Vec::new();
    let mut done = vec![false; pieces.len()];
    // Chains with loose ends are walked from one of them; what's left after
    // goes all the way round, and is walked from anywhere.
    let loose = ends.iter().copied().filter(|e| !joined.contains_key(e));
    for from in loose.chain(ends.iter().copied()) {
        if done[from / 2] {
            continue;
        }
        let (mut anchors, mut chain): (Vec<Anchor>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut e = from;
        while !done[e / 2] {
            let k = e / 2;
            done[k] = true;
            chain.push(k);
            let path = if e % 2 == 0 { pieces[k].path.clone() } else { bezier::reversed(&pieces[k].path) };
            run_on(&mut anchors, path.anchors);
            match joined.get(&(e ^ 1)) {
                Some(&next) => e = next,
                None => break,
            }
        }
        out.push((closed(anchors), chain));
    }
    out.extend(
        pieces
            .iter()
            .enumerate()
            .filter(|&(k, p)| p.path.closed && twins[k].is_none())
            .map(|(k, p)| (p.path.clone(), vec![k])),
    );
    out
}

/// Whether a piece could go round something by itself.
fn bends(path: &SubPath) -> bool {
    path.anchors.len() > 2 || path.anchors.iter().any(|a| a.has_handles())
}

/// `next` goes on from where `anchors` finishes: from the same point where
/// they meet, or along a straight line.
fn run_on(anchors: &mut Vec<Anchor>, mut next: Vec<Anchor>) {
    if let (Some(last), Some(first)) = (anchors.last_mut(), next.first_mut()) {
        if last.p.dist(first.p) <= TOUCHING {
            last.h_out = first.h_out + (last.p - first.p);
            next.remove(0);
        } else {
            last.h_out = last.p;
            first.h_in = first.p;
        }
    }
    anchors.append(&mut next);
}

fn closed(mut anchors: Vec<Anchor>) -> SubPath {
    let n = anchors.len();
    let (first, last) = (anchors[0], anchors[n - 1]);
    if n > 2 && first.p.dist(last.p) <= TOUCHING {
        anchors[0].h_in = last.h_in + (first.p - last.p);
        anchors.pop();
    } else {
        anchors[0].h_in = first.p;
        anchors[n - 1].h_out = last.p;
    }
    SubPath { anchors, closed: true }
}

/// The shapes `rounds` are, each with the pieces it's made of: a round
/// inside another in its thread is a hole in it, and one inside that a shape
/// again.
fn shapes_of(mut rounds: Vec<Round>) -> Vec<(BezPath, Vec<usize>)> {
    rounds.sort_by(|a, b| b.area.total_cmp(&a.area));
    // Of each round: the shape it's part of, and whether it's a hole.
    let mut place: Vec<(usize, bool)> = Vec::new();
    let mut out: Vec<(BezPath, Vec<usize>)> = Vec::new();
    for (k, r) in rounds.iter().enumerate() {
        // (Biggest first: the last that has it inside is the nearest.)
        let within = (0..k).rev().find(|&j| rounds[j].color == r.color && inside(r, &rounds[j]));
        match within.map(|j| (j, place[j])) {
            Some((j, (shape, false))) => {
                // Wound the other way, so what it's round isn't filled.
                let along = signed_area(&r.ring) * signed_area(&rounds[j].ring) > 0.0;
                out[shape].0.push(if along { bezier::reversed(&r.path) } else { r.path.clone() });
                out[shape].1.extend(&r.pieces);
                place.push((shape, true));
            }
            _ => {
                place.push((out.len(), false));
                out.push((vec![r.path.clone()], r.pieces.clone()));
            }
        }
    }
    out
}

/// Whether `a` lies inside `b`, but for a point or two on its edge.
fn inside(a: &Round, b: &Round) -> bool {
    let within = |p: P| point_inside(std::slice::from_ref(&b.ring), FillRule::NonZero, p);
    a.bounds.min.x >= b.bounds.min.x - TOUCHING
        && a.bounds.min.y >= b.bounds.min.y - TOUCHING
        && a.bounds.max.x <= b.bounds.max.x + TOUCHING
        && a.bounds.max.y <= b.bounds.max.y + TOUCHING
        && a.ring.iter().filter(|&&p| within(p)).count() * 10 >= a.ring.len() * 9
}

fn signed_area(ring: &[P]) -> f64 {
    let n = ring.len();
    (0..n).map(|i| cross(ring[i], ring[(i + 1) % n])).sum::<f64>() / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(inner: &str) -> Document {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="60mm" viewBox="0 0 80 60"><g fill="none" stroke="#c00000" stroke-width="0.3">{inner}</g></svg>"##
        );
        Document::from_svg(&svg, "t", None).unwrap()
    }

    fn all(d: &Document) -> Vec<usize> {
        (0..d.shapes.len()).collect()
    }

    /// The area object `i` fills, mm².
    fn filled(d: &Document, i: usize) -> f64 {
        let Geometry::Fill { rings, rule } = &d.shapes[i].geometry else {
            panic!("{} isn't filled", d.shapes[i].id);
        };
        area_of(&boolean::pathfinder(&[(rings.clone(), *rule)], PathOp::Unite)).abs() / 100.0
    }

    /// A bar with round ends, 40 by 6 mm between them, as CAD draws it:
    /// two lines and two arcs, each its own way round.
    const SLOT: &str = r#"<line id="top" x1="20" y1="10" x2="60" y2="10"/>
        <path id="left" d="M20 16 A3 3 0 0 1 20 10"/>
        <line id="bottom" x1="20" y1="16" x2="60" y2="16"/>
        <path id="right" d="M60 10 A3 3 0 0 1 60 16"/>"#;
    const SLOT_AREA: f64 = 240.0 + 9.0 * std::f64::consts::PI;

    #[test]
    fn lines_and_arcs_become_one_filled_shape() {
        let mut d = doc(SLOT);
        assert!(d.can_make_filled_shape(&all(&d)));
        assert_eq!(d.make_filled_shape(&all(&d)).unwrap(), (vec![0], 0));
        assert_eq!(d.shapes.len(), 1);
        assert!((filled(&d, 0) - SLOT_AREA).abs() < 0.5, "{}", filled(&d, 0));
        let s = &d.shapes[0];
        assert_eq!((s.part, s.params.kind, s.color), (Part::Fill, Some(Kind::Fill), [0xc0, 0, 0]));
        let path = d.edit_path(0).unwrap();
        assert!(path.len() == 1 && path[0].closed, "{path:?}");
        assert!(path[0].anchors.iter().any(|a| a.has_handles()), "its arcs are curves still");
        // It's sewn, as a fill and, when that's chosen, as satin across it.
        assert!(d.plan().per_shape[0] > 100);
        d.shapes[0].params.kind = Some(Kind::Satin);
        let across = d.plan();
        let widest = across.blocks[0].runs[0].pts.windows(2).map(|w| w[0].dist(w[1])).fold(0.0, f64::max);
        assert!(widest > 50.0, "satin goes from side to side: {widest}");
        // And it's the same shape when it's opened again.
        let again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        assert_eq!(again.shapes.len(), 1);
        assert!((filled(&again, 0) - SLOT_AREA).abs() < 0.5);
    }

    #[test]
    fn gaps_are_bridged_and_an_open_side_is_closed() {
        for gap in [0.05, 0.5, 2.5] {
            let mut d = doc(&SLOT.replace(r#"x1="20" y1="10""#, &format!(r#"x1="{}" y1="10""#, 20.0 + gap)));
            assert_eq!(d.make_filled_shape(&all(&d)).unwrap(), (vec![0], 0), "{gap}");
            assert!((filled(&d, 0) - SLOT_AREA).abs() < 1.0, "{gap}: {}", filled(&d, 0));
        }
        // Three sides of a square, and one line that's most of a circle.
        let mut d = doc(r#"<path id="a" d="M10 10 H30"/><path id="b" d="M30 30 V10"/><path id="c" d="M10 30 H30"/>"#);
        d.make_filled_shape(&all(&d)).unwrap();
        assert!((filled(&d, 0) - 400.0).abs() < 0.5, "{}", filled(&d, 0));
        let mut d = doc(r#"<path id="arc" d="M30 20 A10 10 0 1 1 20 10"/>"#);
        assert!(d.can_make_filled_shape(&[0]));
        d.make_filled_shape(&[0]).unwrap();
        let most = 75.0 * std::f64::consts::PI + 50.0;
        assert!((filled(&d, 0) - most).abs() < 1.0, "{}", filled(&d, 0));
    }

    #[test]
    fn each_round_is_a_shape_and_one_inside_another_a_hole() {
        let square = |x: f64, y: f64, w: f64| {
            let (r, b) = (x + w, y + w);
            format!(
                r#"<path d="M{x} {y} H{r}"/><path d="M{r} {b} V{y}"/><path d="M{r} {b} H{x}"/><path d="M{x} {y} V{b}"/>"#
            )
        };
        let mut d = doc(&(square(5.0, 5.0, 20.0) + &square(40.0, 5.0, 10.0)));
        assert_eq!(d.make_filled_shape(&all(&d)).unwrap(), (vec![0, 1], 0));
        assert_eq!((filled(&d, 0).round(), filled(&d, 1).round()), (400.0, 100.0));
        // One in another, and one in that.
        let nested = square(5.0, 5.0, 30.0) + &square(10.0, 10.0, 20.0) + &square(15.0, 15.0, 10.0);
        let mut d = doc(&nested);
        assert_eq!(d.make_filled_shape(&all(&d)).unwrap().0.len(), 2);
        let mut areas = [filled(&d, 0).round(), filled(&d, 1).round()];
        areas.sort_by(f64::total_cmp);
        assert_eq!(areas, [100.0, 500.0], "a frame, and what's in the middle of it");
        // In another thread, what's inside is a shape of its own.
        let eye = square(10.0, 10.0, 5.0).replace("<path", r##"<path stroke="#0000c0""##);
        let mut d = doc(&(square(5.0, 5.0, 20.0) + &eye));
        assert_eq!(d.make_filled_shape(&all(&d)).unwrap(), (vec![0, 1], 0));
        assert_eq!((filled(&d, 0).round(), filled(&d, 1).round()), (400.0, 25.0));
        assert_eq!(d.shapes[1].color, [0, 0, 0xc0]);
    }

    #[test]
    fn lines_drawn_twice_dont_leave_the_outline_open() {
        let twice = r#"<path id="top2" d="M60 10 H20"/><path id="right2" d="M60 10 A3 3 0 0 1 60 16"/>"#;
        let mut d = doc(&format!("{SLOT}{twice}"));
        assert_eq!(d.make_filled_shape(&all(&d)).unwrap(), (vec![0], 0));
        assert_eq!(d.shapes.len(), 1, "the second ones go too");
        assert!((filled(&d, 0) - SLOT_AREA).abs() < 0.5);
    }

    #[test]
    fn one_object_of_many_lines_is_taken_apart() {
        let mut d = doc(
            r#"<path id="drawing" d="M10 10 H20 M20 10 V20 M20 20 H10 M10 20 V10 M40 10 H50 M50 10 L45 20 M45 20 L40 10 M5 40 H70"/>"#,
        );
        let (made, left) = d.make_filled_shape(&[0]).unwrap();
        assert_eq!((made.len(), left), (2, 1));
        assert_eq!((filled(&d, made[0]).round(), filled(&d, made[1]).round()), (100.0, 50.0));
        assert_eq!(d.shapes.len(), 3, "the straight line is left");
        let line = (0..3).find(|i| !made.contains(i)).unwrap();
        assert_eq!(d.edit_path(line).unwrap().len(), 1);
    }

    #[test]
    fn what_isnt_a_line_or_goes_round_nothing_is_left_alone() {
        let extra = r##"<rect id="patch" x="2" y="30" width="20" height="20" fill="#00a000" stroke="none"/>
            <path id="stray" d="M40 40 H70"/><path id="locked" d="M5 5 H15 V9"/>"##;
        let mut d = doc(&format!("{extra}{SLOT}"));
        d.shapes[2].params.lock = Some(true);
        let before: Vec<usize> = d.shapes[..3].iter().map(|s| s.uid).collect();
        let (made, left) = d.make_filled_shape(&all(&d)).unwrap();
        assert_eq!((made, left), (vec![3], 1), "in the place of its lines");
        assert_eq!(d.shapes[..3].iter().map(|s| s.uid).collect::<Vec<_>>(), before);
        // A straight line, or two that don't go round anything: said so.
        assert!(!d.can_make_filled_shape(&[0]) && !d.can_make_filled_shape(&[1]) && !d.can_make_filled_shape(&[2]));
        let was = d.to_svg().unwrap();
        assert!(d.make_filled_shape(&[0, 2]).is_err());
        assert!(d.make_filled_shape(&[1]).unwrap_err().to_string().contains("don't go round"));
        assert_eq!(d.to_svg().unwrap(), was);
    }

    #[test]
    fn thick_lines_give_up_their_line_settings_and_keep_their_place() {
        let mut d = doc(&format!(
            r##"<rect id="cloth" x="0" y="0" width="80" height="40" fill="#ffffff" stroke="none"/>{SLOT}<circle id="dot" cx="40" cy="13" r="2" fill="#0000c0" stroke="none"/>"##
        ));
        for s in &mut d.shapes[1..5] {
            s.params.kind = Some(Kind::Satin);
            s.params.width = Some(3.0);
            s.params.spacing = Some(1.5);
        }
        d.shapes[1].params.trim_before = Some(true);
        d.shapes[2].params.stop = Some(true);
        let (made, _) = d.make_filled_shape(&all(&d)).unwrap();
        assert_eq!(made, vec![1], "over the cloth, under the dot");
        let p = &d.shapes[1].params;
        assert_eq!((p.kind, p.width, p.spacing), (Some(Kind::Fill), None, None));
        assert_eq!((p.trim_before, p.stop), (Some(true), Some(true)));
    }

    /// A drawing of 2,000 lines is done while the click is still fresh.
    #[test]
    fn shapes_put_in_together_are_as_one_at_a_time() {
        for (open, close) in [("", ""), (r#"<g id="part" transform="translate(3 2) rotate(20)">"#, "</g>")] {
            let d = doc(&format!(r#"{open}{SLOT}{close}<path id="over" d="M5 30 H70"/><path d="M5 35 H70"/>"#));
            let path = d.edit_path(0).unwrap();
            let shapes: Vec<_> = [0, 4, 2, 0, 5].map(|i| (path.clone(), i, d.name_of(i))).into();
            let paint = r##"fill="#000" stroke="none""##;
            let (mut together, mut apart) = (d.clone(), d.clone());
            let ids = together.insert_shapes_painted(&shapes, paint, 3).unwrap();
            for ((path, behind, name), id) in shapes.iter().zip(&ids) {
                assert_eq!(&apart.insert_shape_painted(path, Some(*behind), name, paint, 3).unwrap(), id);
            }
            assert_eq!(together.xml, apart.xml);
            assert_eq!(together.next_group, apart.next_group);
        }
    }

    #[test]
    fn a_big_drawing_isnt_slow() {
        let mut art = String::new();
        for k in 0..500 {
            let (x, y) = ((k % 25) as f64 * 3.0 + 1.0, (k / 25) as f64 * 2.9 + 1.0);
            let (r, b) = (x + 2.0, y + 2.0);
            art += &format!(r#"<path d="M{x} {y} H{r}"/><path d="M{r} {b} V{y}"/><path d="M{r} {b} H{x}"/><path d="M{x} {y} V{b}"/>"#);
        }
        let mut d = doc(&art);
        let t = std::time::Instant::now();
        let (made, left) = d.make_filled_shape(&all(&d)).unwrap();
        println!("500 shapes of 2,000 lines: {:?}", t.elapsed());
        assert_eq!((made.len(), left), (500, 0));
        assert!((0..500).all(|i| (filled(&d, i) - 4.0).abs() < 0.05));
    }
}
