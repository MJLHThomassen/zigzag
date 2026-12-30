//! Shapes put around a design: Stitch › Appliqué › Add Appliqué Around (a
//! piece of fabric under it, PE-Design's Applique Wizard, output Add) and
//! Object › Add Shape Around (a band around it to quilt, a patch's edge).
//!
//! A shape put around a design now is *linked* to it ([`LINK`]): it names
//! the objects it's around by a key each keeps ([`KEY`]), and every time the
//! document is read it's drawn again from where they are now, so it follows
//! them when they're moved, reshaped or resized. Its distance, and the gap
//! it leaves around them when they're cut out of it, are kept with it. A
//! shape whose points are moved by hand is unlinked: it's the path it is.
//!
//! Pieces put around a design before shapes were linked keep the design's
//! outline as it was then ([`AROUND`]), as rounded corners are (`paths.rs`)
//! and Distort & Transform's effects (`effects.rs`): for as long as the
//! path data is still what the two draw, the distance can be changed, out
//! or in, and comes out as if it had been that from the start.

use super::effects::{EFFECT, frame_scale, frame_text, nums, same_path};
use super::paths::RESULT_TOL;
use super::{Document, xml_escape};
use crate::bezier::{self, BezPath};
use crate::boolean::{self, PathOp};
use crate::geom::{Affine, FillRule, IDENTITY, P, Polyline, affine_inv, affine_mul};
use crate::params::{Kind, Params};
use crate::svg;
use anyhow::{Context, Result, anyhow, bail};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

mod fit;
pub use fit::Fit;

/// Where a piece put around a design keeps its distance:
/// `distance;frame;outline`.
///
/// - The distance, in the frame's units.
/// - The frame, as an effect's (see `effects::EFFECT`): the matrix from
///   the element's coordinates to the design's as it was when the distance
///   was set, so that it's as far on every side, whatever transforms the
///   element is under.
/// - The outline: the design's, as path data in the element's own
///   coordinates.
pub(super) const AROUND: &str = "data-tl-around";

struct Kept {
    by: f64,
    frame: Affine,
    outline: String,
}

impl Kept {
    fn text(&self) -> String {
        format!("{};{};{}", self.by, frame_text(self.frame), self.outline)
    }

    fn read(text: &str) -> Option<Kept> {
        let mut parts = text.splitn(3, ';');
        let (by, frame, outline) = (parts.next()?, parts.next()?, parts.next()?);
        let by = by.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)?;
        let frame = match nums(frame)?[..] {
            [] => IDENTITY,
            [a, b, c, d] => [a, b, c, d, 0.0, 0.0],
            _ => return None,
        };
        affine_inv(frame)?;
        (!outline.trim().is_empty()).then(|| Kept { by, frame, outline: outline.to_string() })
    }

    /// The piece, in the element's coordinates.
    fn path(&self) -> Option<BezPath> {
        let back = affine_inv(self.frame)?;
        let framed = bezier::transform(&bezier::from_svg_d(&self.outline), self.frame);
        let path = bezier::transform(&grown(&framed, self.by), back);
        (!path.is_empty()).then_some(path)
    }
}

/// The distance kept with element `id`, if it has one that still draws its
/// path.
fn kept_in(by_id: &HashMap<&str, roxmltree::Node>, id: &str) -> Option<Kept> {
    let n = *by_id.get(id)?;
    if n.tag_name().name() != "path" {
        return None;
    }
    let kept = Kept::read(n.attribute(AROUND)?)?;
    same_path(n.attribute("d")?, &kept.path()?).then_some(kept)
}

/// Whether an object is sewn: an outline that isn't doesn't count as part
/// of a design.
fn sewn(s: &svg::Shape) -> bool {
    s.params.kind != Some(Kind::Skip) && !s.params.hidden()
}

/// The elements with each key ([`KEY`]): one, unless what had it is in
/// pieces now.
fn keyed<'a>(doc: &'a roxmltree::Document) -> HashMap<&'a str, Vec<&'a str>> {
    let mut out: HashMap<&str, Vec<&str>> = HashMap::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let (Some(keys), Some(id)) = (n.attribute(KEY), n.attribute("id")) {
            keys.split_whitespace().for_each(|k| out.entry(k).or_default().push(id));
        }
    }
    out
}

/// Each of `rings` filled, in one: no holes in a piece of fabric.
fn solid(rings: Vec<Polyline>) -> Vec<Polyline> {
    let each: Vec<(Vec<Polyline>, FillRule)> = rings
        .into_iter()
        .filter(|r| r.len() >= 3)
        .map(|r| (vec![r], FillRule::NonZero))
        .collect();
    boolean::union(&each)
}

/// The outline of a piece reaching `by` units past `outline` all round, its
/// corners rounded and its holes filled.
pub fn grown(outline: &BezPath, by: f64) -> BezPath {
    around_path(outline, by, None, Fit::default())
}

/// A piece put around a design, whose distance can be changed.
#[derive(Clone, Debug)]
pub struct Around {
    pub index: usize,
    /// How far past the design it reaches (design units).
    pub by: f64,
    /// The design's outline (design units), for [`grown`].
    pub outline: BezPath,
    /// A linked shape's gap around the design, cut out of it (design
    /// units); None: filled, the design's area and all.
    pub gap: Option<f64>,
    /// Whether it follows the design ([`LINK`]), rather than keeping the
    /// outline it had when it was put there ([`AROUND`]).
    pub linked: bool,
    /// A drawn shape used as one ([`Document::use_as_shape_around`]): its
    /// own outline, which it keeps, the design cut out of it (design
    /// units). It has no distance.
    pub edge: Option<BezPath>,
    /// Made by Add Appliqué Around: sewn as an appliqué, its Stitch panel
    /// shows the appliqué's rows (always filled) rather than a shape's. A
    /// shape put around by the other commands and sewn as an appliqué is
    /// a shape around all the same. (One saved before that was written:
    /// an appliqué that's filled, as Add Appliqué Around made them.)
    pub applique: bool,
    /// A Background: its edge margin (design units). Its `edge` is the
    /// hoop that far in.
    pub background: Option<f64>,
    /// How closely a linked shape follows the design.
    pub fit: Fit,
}

/// How far a shape `by` units past its design, with `gap` round it, reaches:
/// past the gap at least.
fn reach(by: f64, gap: Option<f64>) -> f64 {
    gap.map_or(by, |g| by.max(g + BAND))
}

impl Around {
    /// Its outline `by` units past the design, as it would be (design
    /// units).
    pub fn path(&self, by: f64) -> BezPath {
        self.drawn(by, self.gap, self.fit)
    }

    /// Whether it can follow the design more loosely ([`Fit`]): it's linked
    /// to it, and its outline is the design's.
    pub fn fits(&self) -> bool {
        self.linked && self.edge.is_none() && self.background.is_none()
    }

    /// Whether there's anything for joining its pieces to do: it's joined,
    /// or the design's parts are too far apart for one outline.
    pub fn joins(&self) -> bool {
        let apart = || fit::reaching(&rings_of(&self.outline), reach(self.by, self.gap)).len() > 1;
        self.fits() && (self.fit.joined || apart())
    }

    /// Its outline `by` units past the design (a drawn one: its own) with
    /// `gap` round the design cut out of it, following it as `fit` says, as
    /// it would be (design units).
    pub fn drawn(&self, by: f64, gap: Option<f64>, fit: Fit) -> BezPath {
        match (&self.edge, gap) {
            (Some(edge), _) => cut_from(edge, &self.outline, gap),
            _ if self.linked => around_path(&self.outline, reach(by, gap), gap, fit),
            _ => grown(&self.outline, by),
        }
    }
}

/// Where a shape linked to a design keeps what it's around:
/// `keys;distance;gap`, the keys of the objects it's around ([`KEY`]),
/// space apart, then its distance and the gap cut out around them in
/// design units, the gap `-` when it's filled. Then what made it
/// ([`Link::applique`]), and how closely it follows them where that isn't
/// exactly ([`Fit`]): `;joined` or `;separate`, and its smoothness.
pub(super) const LINK: &str = "data-tl-link";
/// A drawn shape's gap round its objects where none is said (design units).
const DRAWN_GAP: f64 = 10.0;

/// What a shape linked to an object knows it by: a name of its own, which
/// stays when the object is renamed, given a stitch type or moved. What an
/// object is made into has its name too: every piece of one erased in two or
/// broken into columns, and one made of several has all of theirs, space
/// apart.
pub(super) const KEY: &str = "data-tl-key";

/// The most a linked shape reaches past its design, or leaves around it,
/// design units (a metre).
const MOST: f64 = 10_000.0;
/// The most shapes around shapes there can be in a chain, each drawn
/// again once the one it follows has been.
pub(super) const DEEPEST: usize = 4;
/// The least there is between a gap and the edge of the shape around it
/// (design units: 0.1 mm).
pub const BAND: f64 = 1.0;

/// What a linked shape is around, and how far.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub keys: Vec<String>,
    /// Design units. (A drawn one has none: 0.)
    pub by: f64,
    /// Design units; None: filled.
    pub gap: Option<f64>,
    /// A drawn shape used as one: its own outline, as path data in the
    /// element's coordinates (`keys;edge;gap;outline`). It keeps it, and
    /// only the design's cut out of it follows the design.
    pub edge: Option<String>,
    /// Made by Add Appliqué Around (`keys;distance;gap;applique`), or by
    /// Add Shape Around (`;shape`). None: said neither, as before there
    /// was a choice (see [`Around::applique`]).
    pub applique: Option<bool>,
    /// A Background (Object › Add Background): the hoop's sewing field
    /// this far in from its edge (design units) is its outline, with every
    /// other object cut out of it by default. Keys after the star name
    /// individual exceptions, e.g. `* k2:fill;hoop;30;50`.
    pub background: Option<f64>,
    /// How closely it follows them
    /// (`keys;distance;gap;shape;joined;60`).
    pub fit: Fit,
}

/// The exceptions to following every sewn layer, resolved once on import.
/// Use uids so reordering the Layers list leaves the links alone.
#[derive(Clone, Debug, Default)]
pub(super) struct BackgroundLinks {
    off: HashSet<usize>,
    basting: Option<usize>,
}

impl BackgroundLinks {
    fn linked(&self, s: &svg::Shape) -> Option<bool> {
        (!s.background && Some(s.uid) != self.basting && sewn(s)).then(|| !self.off.contains(&s.uid))
    }
}

/// A Background follows new objects too.
const EVERYTHING: &str = "*";
/// A Background's edge margin and gap where none is said (design units).
pub const BACKGROUND_MARGIN: f64 = 50.0;
pub const BACKGROUND_GAP: f64 = 30.0;
/// A Background worked out: its outline (design units), and what its Echo
/// rows go round ([`svg::Shape::echo_holes`]). `key` is what it was made of.
#[derive(Debug)]
pub(super) struct Made {
    key: u64,
    path: BezPath,
    pub(super) holes: Arc<Vec<Polyline>>,
}
/// What the linked shapes were last drawn from: a Background's hoop, and
/// each object.
pub(super) type LinksFrom = (Option<crate::hoop::Hoop>, Vec<Look>);
/// What can be changed of an object in place, without its being read in
/// again, that where it's sewn depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Look {
    uid: usize,
    sewn: bool,
    /// The stitch type of a line sewn as what's between its rails.
    between: Option<Kind>,
    /// How wide a line is sewn (its bits).
    width: Option<u64>,
    rails: Option<(usize, usize)>,
    /// How far past its outline its edge is sewn.
    edge: f64,
}
/// Why a Background isn't moved or shaped by hand.
pub(super) const BACKGROUND_HELD: &str = "a Background follows the hoop: set its edge margin and gap instead, or unlink it first";

impl Link {
    fn text(&self) -> String {
        let n = |v: f64| format!("{}", (v * 1000.0).round() / 1000.0);
        let gap = self.gap.map_or("-".to_string(), n);
        if let Some(margin) = self.background {
            return format!("{};hoop;{gap};{}", self.keys.join(" "), n(margin));
        }
        match &self.edge {
            Some(edge) => format!("{};edge;{gap};{edge}", self.keys.join(" ")),
            None => {
                let made = match self.applique {
                    Some(true) => ";applique",
                    Some(false) => ";shape",
                    None => "",
                };
                let fit = match self.fit {
                    f if f.is_exact() => String::new(),
                    f => format!(
                        "{};{};{}",
                        if made.is_empty() { ";" } else { "" },
                        if f.joined { "joined" } else { "separate" },
                        n(f.smooth)
                    ),
                };
                format!("{};{};{gap}{made}{fit}", self.keys.join(" "), n(self.by))
            }
        }
    }

    fn read(text: &str) -> Option<Link> {
        let mut parts = text.splitn(4, ';');
        let (keys, by, gap) = (parts.next()?, parts.next()?, parts.next()?);
        let keys: Vec<String> = keys.split_whitespace().map(str::to_string).collect();
        if keys.is_empty() {
            return None;
        }
        let size = |v: &str| v.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0 && *v <= MOST);
        let gap_of = |g: &str, most: f64| match g.trim() {
            "-" => Some(None),
            // (None at all: cut right along the design.)
            g => g.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0 && *v < most).map(Some),
        };
        if by.trim() == "hoop" {
            let margin = parts.next()?.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0 && *v <= MOST)?;
            // (Always cut out: filled, it would be the whole hoop.)
            let gap = gap_of(gap, MOST)?.or(Some(BACKGROUND_GAP));
            return Some(Link { keys, by: 0.0, gap, edge: None, applique: None, background: Some(margin), fit: Fit::default() });
        }
        if by.trim() == "edge" {
            let edge = parts.next().map(str::trim).filter(|e| !e.is_empty())?;
            return Some(Link { keys, by: 0.0, gap: gap_of(gap, MOST)?, edge: Some(edge.to_string()), applique: None, background: None, fit: Fit::default() });
        }
        let by = size(by)?;
        let mut more = parts.next().unwrap_or("").split(';').map(str::trim);
        let applique = match more.next() {
            Some("applique") => Some(true),
            Some("shape") => Some(false),
            _ => None,
        };
        let fit = Fit {
            joined: more.next() == Some("joined"),
            smooth: more.next().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 100.0),
        };
        Some(Link { keys, by, gap: gap_of(gap, by)?, edge: None, applique, background: None, fit })
    }
}

/// The values of attribute `name` in `xml`, and where each one is.
fn values_of<'a>(xml: &'a str, name: &str) -> Vec<(std::ops::Range<usize>, &'a str)> {
    let mut out = Vec::new();
    let needle = format!(" {name}=\"");
    let mut from = 0;
    while let Some(at) = xml[from..].find(&needle) {
        let start = from + at + needle.len();
        let Some(len) = xml[start..].find('"') else {
            break;
        };
        out.push((start..start + len, &xml[start..start + len]));
        from = start + len;
    }
    out
}

/// The highest number among the keys in `doc` (`k7`: 7), those only a link
/// still names counted too: an object deleted leaves its key in the link of
/// the shape that was around it, and given to another object, that shape
/// would go and sit around that one.
fn last_key(doc: &roxmltree::Document) -> u64 {
    doc.descendants()
        .flat_map(|n| {
            let named = n.attribute(LINK).and_then(|t| t.split(';').next()).unwrap_or("");
            let own = n.attribute(KEY).unwrap_or("");
            own.split_whitespace().chain(named.split_whitespace())
        })
        .filter_map(|k| k.split(':').next()?.strip_prefix('k')?.parse::<u64>().ok())
        .max()
        .unwrap_or(0)
}

/// `el`, a text's element written new, with the key `was` it had: retyped,
/// it's the object the shape around it follows still.
pub(super) fn keep_key(el: String, was: Option<&str>) -> String {
    match was {
        // (Its letters are escaped: only its own tag begins so.)
        Some(k) => el.replacen("<text ", &format!("<text {KEY}=\"{}\" ", xml_escape(k)), 1),
        None => el,
    }
}

/// The keys `n` has, as an attribute (and the space before it) for each
/// element made to replace it: what's around it is around those then.
pub(super) fn keys_of(n: roxmltree::Node) -> String {
    n.attribute(KEY).map_or_else(String::new, |k| format!(" {KEY}=\"{}\"", xml_escape(k)))
}

/// Pasted copies (`pieces`, each an element's XML) into a document whose
/// XML is `here`: the objects among them that a shape was put around get
/// keys of their own, and a copied shape follows the copies of its
/// objects. One copied without any of them isn't linked: it would
/// follow the originals, on top of the shape it's a copy of.
pub(super) fn rekey(here: &str, pieces: &mut [String]) {
    if !pieces.iter().any(|x| x.contains(KEY) || x.contains(LINK)) {
        return;
    }
    let mut next = svg::parse_xml(here).map_or(0, |doc| last_key(&doc));
    let mut new: HashMap<String, String> = HashMap::new();
    for x in pieces.iter() {
        for k in values_of(x, KEY).into_iter().flat_map(|(_, keys)| keys.split_whitespace()) {
            if !new.contains_key(k) {
                next += 1;
                new.insert(k.to_string(), format!("k{next}"));
            }
        }
    }
    for x in pieces.iter_mut() {
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for (r, keys) in values_of(x, KEY) {
            let keys: Vec<&str> = keys.split_whitespace().map(|k| new[k].as_str()).collect();
            writes.push((r, keys.join(" ")));
        }
        for (r, v) in values_of(x, LINK) {
            // A copy of the Background is an ordinary shape, even if
            // some of its excluded objects were copied along with it.
            let link = Link::read(v).filter(|l| l.background.is_none()).map(|mut l| {
                l.keys = l.keys.iter().filter_map(|k| new.get(k).cloned()).collect();
                l
            });
            match link.filter(|l| !l.keys.is_empty()) {
                Some(l) => writes.push((r, l.text())),
                // (The attribute, its name and the space before it.)
                None => writes.push((r.start - LINK.len() - 3..r.end + 1, String::new())),
            }
        }
        if !writes.is_empty() {
            *x = super::apply_edits(x, writes);
        }
    }
}

/// The shape reaching `by` units past `outline` all round, its corners
/// rounded, with `gap` units round `outline` cut out of it (None: filled,
/// no holes). `fit`: how closely it follows it, its outer edge alone.
pub fn around_path(outline: &BezPath, by: f64, gap: Option<f64>, fit: Fit) -> BezPath {
    let rings = rings_of(outline);
    let out = fit::fitted(fit::reaching(&rings, by), fit);
    let rings = match gap {
        Some(gap) if gap > 0.0 && gap < by => boolean::difference(&out, FillRule::NonZero, &fit::reaching(&rings, gap)),
        Some(gap) if gap < by => boolean::difference(&out, FillRule::NonZero, &solid(rings)),
        // (Nothing left between the gap and the edge.)
        Some(_) => return Vec::new(),
        None => return bezier::from_rings(&out, RESULT_TOL),
    };
    bezier::from_rings(&rings, RESULT_TOL)
}

/// `outline` grown by `gap` (none: as it is), solid.
fn cut_out_round(outline: &BezPath, gap: Option<f64>) -> Vec<Polyline> {
    let rings = rings_of(outline);
    match gap {
        Some(gap) if gap > 0.0 => solid(boolean::offset_round(&rings, FillRule::NonZero, gap)),
        _ => solid(rings),
    }
}

/// A drawn shape's own outline (`edge`), with `gap` units round `outline`
/// cut out of it (None: as it is).
pub fn cut_from(edge: &BezPath, outline: &BezPath, gap: Option<f64>) -> BezPath {
    if gap.is_none() {
        return edge.clone();
    }
    cut_holes(edge, &cut_out_round(outline, gap))
}

fn cut_holes(edge: &BezPath, inner: &[Polyline]) -> BezPath {
    let out = boolean::difference(&rings_of(edge), FillRule::NonZero, inner);
    bezier::from_rings(&out, RESULT_TOL)
}

/// A drawn outline as path data, for a drawn shape's edge: its own holes
/// kept, but not those round `objects`, which are the ones cut out round its
/// design. `bite`: what the design has cut out of it by now, put back (a
/// hole that reaches the edge is a notch in the outline, not a ring of its
/// own). `objects` and `bite` are in design units, `d` in the element's own,
/// which `m` takes there.
///
/// It's worked out in design units, where a tolerance is the same whatever
/// the file's units, and a curve that isn't changed is written as it was.
pub(super) fn edge_text(d: &str, m: Affine, objects: &[Polyline], bite: &[Polyline]) -> String {
    let own = bezier::from_svg_d(d);
    let subs: Vec<(BezPath, Polyline)> = own
        .into_iter()
        .filter_map(|sub| {
            let sub = vec![sub];
            let ring = rings_of(&bezier::transform(&sub, m)).pop()?;
            Some((sub, ring))
        })
        .collect();
    let inside = |r: &Polyline, j: usize| {
        let others: Vec<Polyline> =
            subs.iter().enumerate().filter(|&(k, _)| k != j).map(|(_, (_, o))| o.clone()).collect();
        r.first().is_some_and(|&p| crate::geom::point_inside(&others, FillRule::EvenOdd, p))
    };
    let area = |rings: &[Polyline], rule: FillRule| -> f64 {
        boolean::parts(rings, rule).iter().map(|part| super::build::area_of(part)).sum()
    };
    // (Much of the hole is the objects': it was cut round them.)
    let overlaps = |r: &Polyline| {
        if objects.is_empty() {
            return false;
        }
        let whole = boolean::ring_area(r).abs();
        let left = area(&boolean::difference(std::slice::from_ref(r), FillRule::NonZero, objects), FillRule::EvenOdd);
        whole - left > (whole * 0.01).max(1.0)
    };
    // (A hole with something it goes around in it is the design's.)
    let (kept, rings): (Vec<BezPath>, Vec<Polyline>) = subs
        .iter()
        .enumerate()
        .filter(|&(j, (_, r))| !(inside(r, j) && overlaps(r)))
        .map(|(_, (sub, r))| (sub.clone(), r.clone()))
        .unzip();
    let drawn = boolean::union(&[(rings.clone(), FillRule::EvenOdd)]);
    let edge = if bite.is_empty() {
        drawn
    } else {
        // (Not where the shape no longer is: a piece of its own.)
        boolean::parts(&boolean::union(&[(drawn.clone(), FillRule::EvenOdd), (bite.to_vec(), FillRule::EvenOdd)]), FillRule::EvenOdd)
            .into_iter()
            .filter(|part| !super::build::op(part, &drawn, PathOp::Intersect).is_empty())
            .flatten()
            .collect()
    };
    // (Read back, an edge's area is what any of its rings goes round.)
    let as_drawn = (area(&edge, FillRule::EvenOdd) - area(&rings, FillRule::NonZero)).abs() < 1.0;
    match affine_inv(m) {
        Some(back) if !as_drawn => {
            bezier::to_svg_d_to(&bezier::transform(&bezier::from_rings(&edge, RESULT_TOL), back), 3)
        }
        _ => bezier::to_svg_d_to(&kept.into_iter().flatten().collect(), 3),
    }
}

/// A drawn shape's link (its [`LINK`]'s text) with `d`, its path data now,
/// as its edge, what's cut out of it round `objects` (its design, in design
/// units) put back: `m` takes the element's coordinates there. None for a
/// shape that isn't drawn.
pub(super) fn drawn_again(text: &str, d: &str, m: Affine, objects: &[Polyline]) -> Option<String> {
    let mut link = Link::read(text)?;
    let was = bezier::transform(&bezier::from_svg_d(link.edge.as_ref()?), m);
    // (A little more than was cut out, so that no sliver's left between.)
    let bite = match link.gap {
        Some(gap) if !objects.is_empty() => {
            let cut = solid(boolean::offset_round(objects, FillRule::NonZero, gap + RESULT_TOL * 2.0));
            let edge = boolean::normalize(&rings_of(&was), FillRule::NonZero);
            super::build::op(&edge, &cut, PathOp::Intersect)
        }
        _ => Vec::new(),
    };
    link.edge = Some(edge_text(d, m, objects, &bite));
    Some(link.text())
}

fn rings_of(outline: &BezPath) -> Vec<Polyline> {
    svg::flatten_bez(outline)
        .into_iter()
        .map(|(ring, _)| ring)
        .filter(|r| r.len() >= 3)
        .collect()
}

impl Document {
    /// Stitch › Appliqué › Add Appliqué Around: one appliqué piece under
    /// all of `indices`, reaching `d` units past them, sewn just before the
    /// first of them, whatever order they're sewn in, and in the group
    /// they're part of. The objects stay as they are; the piece follows
    /// them. Returns the new appliqué's index.
    pub fn add_applique_around(&mut self, indices: &[usize], d: f64) -> Result<usize> {
        self.add_shape_around(indices, d, None, Some(Kind::Applique))
    }

    /// Object › Add Shape Around: one shape around all of `indices`,
    /// reaching `d` units past them, linked to them so that it follows
    /// them. With a `gap`, they're cut out of it with that much room round
    /// them, and it's sewn just after the last of them; filled, it's sewn
    /// just before the first, under them. Sewn as `kind` (None: a fill).
    /// Returns the new shape's index.
    pub fn add_shape_around(
        &mut self,
        indices: &[usize],
        d: f64,
        gap: Option<f64>,
        kind: Option<Kind>,
    ) -> Result<usize> {
        if !(d.is_finite() && d > 0.0 && d <= MOST) {
            bail!("the distance must be more than 0");
        }
        if gap.is_some_and(|g| !(g.is_finite() && g >= 0.0 && g + BAND <= d + 1e-9)) {
            bail!("the gap can't be less than 0, and the distance must be at least 0.1 mm more than it");
        }
        let what = if kind == Some(Kind::Applique) { "an appliqué" } else { "a shape" };
        // (Around a shape that's around something, it follows that one;
        // but not past the deepest chain that's drawn again.)
        let indices = self.but_background(indices)?;
        if self.chain_depth(&indices) >= DEEPEST {
            bail!("too many shapes around shapes: unlink one of them first");
        }
        let indices: Vec<usize> = indices.iter().copied().filter(|&i| i < self.shapes.len()).collect();
        // (And their own outlines, which reach past them, where they're sewn.)
        let uids: HashSet<usize> = self
            .with_outlines(&indices)
            .into_iter()
            .filter_map(|i| self.shapes.get(i).filter(|&s| indices.contains(&i) || sewn(s)))
            .map(|s| s.uid)
            .collect();
        self.sync()?;
        let idx: Vec<usize> =
            (0..self.shapes.len()).filter(|&i| uids.contains(&self.shapes[i].uid)).collect();
        let (Some(&first), Some(&last)) = (idx.first(), idx.last()) else {
            bail!("select the design to put {what} around");
        };
        let keys = self.give_keys(&idx)?;
        let idx: Vec<usize> =
            (0..self.shapes.len()).filter(|&i| uids.contains(&self.shapes[i].uid)).collect();
        let outline = self.outline_of(&idx);
        let path = around_path(&outline, d, gap, Fit::default());
        if path.is_empty() {
            bail!("nothing to put {what} around");
        }
        let link = Link { keys, by: d, gap, edge: None, applique: Some(kind == Some(Kind::Applique)), background: None, fit: Fit::default() };
        let color = self.shapes[first].color;
        let name = match kind {
            Some(Kind::Applique) => format!("{}_patch", self.name_of(first)),
            _ => format!("around_{}", self.name_of(first)),
        };
        let before = self.shapes[first].uid;
        let after = self.shapes[last].uid;
        let within = self.group_around(&idx)?;
        let paint = format!(
            "fill=\"#000\" fill-rule=\"evenodd\" stroke=\"none\" {LINK}=\"{}\"",
            xml_escape(&link.text())
        );
        let id = self.insert_shape_in(&path, Some(first), within.as_deref(), &name, &paint, 3)?;
        let map = self.uid_map(&HashMap::new());
        self.import(&map)?;
        let at = if gap.is_some() { self.sew_after(&id, after)? } else { self.sew_before(&id, before)? };
        let params = Params { kind, ..Default::default() };
        Self::give_look(&mut self.shapes[at], color, params);
        let uid = self.shapes[at].uid;
        self.sync()?;
        self.shapes
            .iter()
            .position(|s| s.uid == uid)
            .ok_or_else(|| anyhow!("the result has no area"))
    }

    /// The one of `indices` that Object › Use as Shape Around would make
    /// the shape around the others: a filled shape (not lettering nor in a
    /// live trace) that surrounds all of them, the largest if more than one
    /// does. None if none does, or there's nothing else.
    pub fn edge_for(&self, indices: &[usize]) -> Option<usize> {
        let picked: Vec<usize> = indices.iter().copied().filter(|&i| i < self.shapes.len()).collect();
        if picked.len() < 2 || picked.iter().any(|&i| self.shapes[i].background) {
            return None;
        }
        // A candidate must contain the whole selection except its own
        // other parts. Measure once, before collecting any polygons.
        let mut all = crate::geom::Bounds::empty();
        let mut seen = HashSet::new();
        let mut repeated = HashSet::new();
        let bounds: Vec<_> = picked.iter().map(|&i| {
            let s = &self.shapes[i];
            if !seen.insert(s.id.as_str()) {
                repeated.insert(s.id.as_str());
            }
            let b = svg::shapes_bounds(std::slice::from_ref(s));
            if !b.is_empty() {
                all.add(b.min);
                all.add(b.max);
            }
            b
        }).collect();
        let mut best: Option<(usize, f64)> = None;
        for (&e, b) in picked.iter().zip(&bounds) {
            let s = &self.shapes[e];
            if s.part != svg::Part::Fill || s.id.is_empty() || !matches!(s.geometry, svg::Geometry::Fill { .. }) {
                continue;
            }
            let within = |o: &crate::geom::Bounds| {
                o.min.x >= b.min.x - 1.0 && o.min.y >= b.min.y - 1.0 && o.max.x <= b.max.x + 1.0 && o.max.y <= b.max.y + 1.0
            };
            if !within(&all) && !(repeated.contains(s.id.as_str()) && picked.iter().zip(&bounds)
                .all(|(&i, o)| self.shapes[i].id == s.id || within(o))) {
                continue;
            }
            if self.is_lettering(e) || self.trace_id(e).is_some() {
                continue;
            }
            let others: Vec<usize> = picked.iter().copied().filter(|&i| self.shapes[i].id != s.id).collect();
            if others.is_empty() {
                continue;
            }
            // (Its holes filled: it goes round what's in them too.)
            let outer = solid(self.area(e).0);
            let theirs: Vec<(Vec<Polyline>, FillRule)> = others.iter().map(|&i| self.area(i)).collect();
            let theirs = boolean::union(&theirs);
            let all: f64 = theirs.iter().map(|r| boolean::ring_area(r)).sum();
            let out: f64 = boolean::difference(&theirs, FillRule::NonZero, &outer).iter().map(|r| boolean::ring_area(r)).sum();
            if all <= 0.0 || out > (all * 0.001).max(1.0) {
                continue;
            }
            let size: f64 = outer.iter().map(|r| boolean::ring_area(r)).sum();
            if best.is_none_or(|(_, was)| size > was) {
                best = Some((e, size));
            }
        }
        best.map(|(e, _)| e)
    }

    /// Object › Use as Shape Around: of `indices`, the shape that surrounds
    /// the others ([`Document::edge_for`]) is made the shape around them. It
    /// keeps its own outline, look and place in the sewing order, and is
    /// linked to them ([`LINK`], with its outline as its edge): with a
    /// `gap`, they're cut out of it with that much room round them, and the
    /// cut-out follows them. Moved or reshaped itself, it keeps the link.
    /// Returns its index.
    pub fn use_as_shape_around(&mut self, indices: &[usize], gap: f64) -> Result<usize> {
        if !(gap.is_finite() && (0.0..=MOST).contains(&gap)) {
            bail!("the gap can't be less than 0");
        }
        // (Always cut out: filled, it would go around nothing.)
        let gap = Some(gap);
        let e = self
            .edge_for(indices)
            .ok_or_else(|| anyhow!("select a shape and the objects inside it: the one that surrounds the others goes around them"))?;
        let (edge_uid, edge_id) = (self.shapes[e].uid, self.shapes[e].id.clone());
        let others: Vec<usize> =
            indices.iter().copied().filter(|&i| i < self.shapes.len() && self.shapes[i].id != edge_id).collect();
        // (Not around something that's around it, however far down.)
        let mut now = others.clone();
        for _ in 0..=DEEPEST {
            let next: Vec<usize> = self.linked_to(&now).into_iter().flat_map(|(_, src)| src).collect();
            if next.iter().any(|&i| self.shapes[i].id == edge_id) {
                bail!("{} already goes around it", self.name_of(others[0]));
            }
            if next.is_empty() {
                break;
            }
            now = next;
        }
        if self.chain_depth(&others) >= DEEPEST {
            bail!("too many shapes around shapes: unlink one of them first");
        }
        let uids: HashSet<usize> = self
            .with_outlines(&others)
            .into_iter()
            .filter_map(|i| self.shapes.get(i).filter(|&s| others.contains(&i) || sewn(s)))
            .map(|s| s.uid)
            .collect();
        // A path, as it is: a basic shape becomes one.
        let at = self.uid_indices(&[edge_uid]).first().copied().ok_or_else(|| anyhow!("the shape went away"))?;
        let path = self.edit_path(at)?;
        self.set_path(at, &path)?;
        self.sync()?;
        // (Its element can be another now: a rect's a path.)
        let edge_id = self
            .uid_indices(&[edge_uid])
            .first()
            .map(|&i| self.shapes[i].id.clone())
            .ok_or_else(|| anyhow!("the shape went away"))?;
        let idx: Vec<usize> = (0..self.shapes.len()).filter(|&i| uids.contains(&self.shapes[i].uid)).collect();
        if idx.is_empty() {
            bail!("select the objects for it to go around too");
        }
        let keys = self.give_keys(&idx)?;
        // (What's around them already, cut out by hand, is the hole this
        // makes: it moves with them.)
        let (objects, m) = {
            let at = self.uid_indices(&[edge_uid]).first().copied().ok_or_else(|| anyhow!("the shape went away"))?;
            let tree = self.parsed()?;
            let (_, m) = self.usvg_path(&tree, at)?;
            affine_inv(m).ok_or_else(|| anyhow!("the shape is squashed flat"))?;
            (rings_of(&self.outline_of(&idx)), m)
        };
        let write = {
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            let n = *by_id.get(edge_id.as_str()).ok_or_else(|| anyhow!("element {edge_id} not found"))?;
            let d = n.attribute("d").ok_or_else(|| anyhow!("{edge_id} has no path data"))?;
            // (Around something already: from the outline it was drawn with,
            // not what's left of it round that.)
            let was = n.attribute(LINK).and_then(Link::read).and_then(|l| l.edge);
            let edge = edge_text(was.as_deref().unwrap_or(d), m, &objects, &[]);
            let link = Link { keys, by: 0.0, gap, edge: Some(edge), applique: None, background: None, fit: Fit::default() };
            match n.attributes().find(|a| a.name() == LINK) {
                Some(a) => (a.range_value(), xml_escape(&link.text())),
                None => {
                    let start = n.range().start + 1;
                    let at = start
                        + self.xml[start..].find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(0);
                    (at..at, format!(" {LINK}=\"{}\"", xml_escape(&link.text())))
                }
            }
        };
        let map = self.uid_map(&HashMap::new());
        self.xml = super::apply_edits(&self.xml, vec![write]);
        self.import(&map)?;
        self.sync()?;
        self.uid_indices(&[edge_uid]).first().copied().ok_or_else(|| anyhow!("the result has no area"))
    }

    /// Object › Add Background: one shape filling the hoop's sewing field
    /// `margin` units in from its edge, with every object on the hoop cut
    /// out of it with `gap` units of room round it. It's linked to them
    /// all ([`Link::background`]): whatever's added, moved or changed, and
    /// the hoop too, it's drawn again. Sewn first, as a Meander, and in
    /// the thread of the first object. One a design: there's an error if
    /// there's one already. Returns its index.
    pub fn add_background(&mut self, margin: f64, gap: f64) -> Result<usize> {
        if !(margin.is_finite() && (0.0..=MOST).contains(&margin)) {
            bail!("the edge margin can't be less than 0");
        }
        if !(gap.is_finite() && (0.0..=MOST).contains(&gap)) {
            bail!("the gap can't be less than 0");
        }
        if self.shapes.iter().any(|s| s.background) {
            bail!("there's a Background already: select it in Layers");
        }
        self.sync()?;
        let sources = self.on_background(&self.background_defaults());
        let made = self.background_made(&sources, margin, Some(gap))
            .ok_or_else(|| anyhow!("the edge margin leaves nothing of the hoop"))?;
        if made.path.is_empty() {
            bail!("there's no room left on the hoop for a background");
        }
        let link = Link {
            keys: vec![EVERYTHING.to_string()],
            by: 0.0,
            gap: Some(gap),
            edge: None,
            applique: None,
            background: Some(margin),
            fit: Fit::default(),
        };
        // (A basting box stays first: it holds the fabric for all the rest.)
        let basting = self.basting_box();
        let first = (0..self.shapes.len()).find(|&i| Some(i) != basting).map(|i| &self.shapes[i]);
        let color = first.or(self.shapes.first()).map_or([0x8a, 0x86, 0x7c], |s| s.color);
        let first = first.map(|s| s.uid);
        let paint = format!(
            "fill=\"#000\" fill-rule=\"evenodd\" stroke=\"none\" {LINK}=\"{}\"",
            xml_escape(&link.text())
        );
        let id = self.insert_shape_in(&made.path, None, None, "Background", &paint, 3)?;
        self.bg_made = Some(made);
        let map = self.uid_map(&HashMap::new());
        self.import(&map)?;
        let at = match first {
            Some(first) => self.sew_before(&id, first)?,
            None => self.shapes.iter().position(|s| s.id == id).ok_or_else(|| anyhow!("the result has no area"))?,
        };
        let params = Params { kind: Some(Kind::Meander), ..Default::default() };
        Self::give_look(&mut self.shapes[at], color, params);
        let uid = self.shapes[at].uid;
        self.sync()?;
        self.shapes.iter().position(|s| s.uid == uid).ok_or_else(|| anyhow!("the result has no area"))
    }

    /// The hoop's sewing field `margin` units in from its edge (design
    /// units), as a Background's outline. None if nothing's left.
    pub fn hoop_edge(&self, margin: f64) -> Option<BezPath> {
        let hoop = self.settings.hoop().inset(margin / 10.0)?;
        let ring: Polyline = hoop.outline(16).into_iter().map(|(x, y)| P::new(x * 10.0, y * 10.0)).collect();
        Some(bezier::from_rings(&[ring], RESULT_TOL))
    }

    /// Have the Backgrounds among `indices` come `margin` units in from the
    /// hoop's edge. Returns how many there were.
    pub fn set_background_margin(&mut self, indices: &[usize], margin: f64) -> Result<usize> {
        if !(margin.is_finite() && (0.0..=MOST).contains(&margin)) {
            bail!("the edge margin can't be less than 0");
        }
        self.edit_links(indices, |link| {
            if link.background.is_some() {
                link.background = Some(margin);
            }
        })
    }

    /// A basting box would take the whole field with it.
    fn background_defaults(&self) -> BackgroundLinks {
        BackgroundLinks {
            basting: self.basting_box().map(|i| self.shapes[i].uid),
            ..Default::default()
        }
    }

    fn on_background(&self, links: &BackgroundLinks) -> Vec<usize> {
        self.shapes.iter().enumerate()
            .filter(|(_, s)| links.linked(s) == Some(true))
            .map(|(i, _)| i)
            .collect()
    }

    /// Whether a sewn layer cuts a hole in the Background. None for
    /// layers that cannot participate, or a design with no Background.
    pub fn background_linked(&self, i: usize) -> Option<bool> {
        self.bg_links.as_ref()?.linked(self.shapes.get(i)?)
    }

    /// Whether it's been left out of what the Background goes round.
    pub(super) fn off_background(&self, i: usize) -> bool {
        self.bg_links.as_ref().zip(self.shapes.get(i)).is_some_and(|(links, s)| links.off.contains(&s.uid))
    }

    /// Change one layer's cutout, keeping the hoop and all the other
    /// cutouts live. An outline and its fill can share an SVG element.
    pub fn set_background_linked(&mut self, i: usize, on: bool) -> Result<()> {
        self.background_linked(i).ok_or_else(|| anyhow!("select a sewn object with a Background"))?;
        self.link_to_background(&[i], on)
    }

    /// [`Document::set_background_linked`] for the layers `of`, all at once:
    /// those of them the Background can go round.
    pub fn link_to_background(&mut self, of: &[usize], on: bool) -> Result<()> {
        let uids: HashSet<usize> = of
            .iter()
            .filter(|&&i| self.background_linked(i) == Some(!on))
            .map(|&i| self.shapes[i].uid)
            .collect();
        if uids.is_empty() {
            return Ok(());
        }
        if self.background().is_some_and(|bg| self.shapes[bg].params.locked()) {
            bail!("the Background is locked");
        }
        self.write_background_links(uids, on)
    }

    /// Like following a moved object, a change of paint part must keep
    /// existing exceptions even when the Background itself is locked.
    pub(super) fn write_background_links(&mut self, uids: HashSet<usize>, on: bool) -> Result<()> {
        self.sync()?;
        let bg = self.background().ok_or_else(|| anyhow!("there's no Background"))?;
        // Rebuild the short exception list from the surviving parts. If
        // a split left two pieces sharing a key, give the remaining one
        // its own. Keep hidden and temporarily unsewn parts.
        let mut links = self.bg_links.clone().ok_or_else(|| anyhow!("there's no Background"))?;
        if on {
            links.off.retain(|id| !uids.contains(id));
        } else {
            links.off.extend(uids);
        }
        let mut ids = HashMap::new();
        let mut indices = Vec::new();
        let mut parts = Vec::new();
        for (j, s) in self.shapes.iter().enumerate() {
            if !links.off.contains(&s.uid) {
                continue;
            }
            let slot = *ids.entry(&s.id).or_insert_with(|| {
                indices.push(j);
                indices.len() - 1
            });
            parts.push((slot, s.part));
        }
        let mut writes = Vec::new();
        let keys = self.prepare_keys(&indices, &mut writes)?;
        let mut except = vec![EVERYTHING.to_string()];
        for (slot, part) in parts {
            let key = keys.get(slot).ok_or_else(|| anyhow!("object has no key"))?;
            let paint = match part { svg::Part::Fill => "fill", svg::Part::Stroke => "stroke" };
            except.push(format!("{key}:{paint}"));
        }
        // Only the Background changes geometry. Compute its path once
        // and write it, the exceptions and any new keys in one import.
        let id = &self.shapes[bg].id;
        let doc = svg::parse_xml(&self.xml).context("parsing document")?;
        let node = doc.descendants().find(|n| n.attribute("id") == Some(id.as_str()))
            .filter(|n| n.attribute(EFFECT).is_none()).context("the Background can't be edited")?;
        let attr = node.attribute_node(LINK).context("the Background has no link")?;
        let mut link = Link::read(attr.value()).context("invalid Background link")?;
        let margin = link.background.context("missing Background margin")?;
        link.keys = except;
        let made = self.background_made(&self.on_background(&links), margin, link.gap)
            .filter(|m| !m.path.is_empty()).context("there's no room left on the hoop for a background")?;
        let tree = self.parsed()?;
        let transform = tree.node_by_id(id).context("missing Background path")?.abs_transform();
        let back = affine_inv(self.to_design(transform)).context("invalid Background transform")?;
        let path = bezier::transform(&made.path, back);
        let d = node.attribute_node("d").context("missing Background path")?;
        if !same_path(d.value(), &path) {
            writes.push((d.range_value(), bezier::to_svg_d_to(&path, 3)));
        }
        writes.push((attr.range_value(), xml_escape(&link.text())));
        let map = self.uid_map(&HashMap::new());
        self.xml = super::apply_edits(&self.xml, writes);
        self.bg_made = Some(made);
        self.import_xml(&map)?;
        self.links_from = Some(self.links_from_now());
        Ok(())
    }

    /// Have the Background come `by` units further in from the hoop's edge.
    pub(super) fn inset_background(&mut self, by: f64) -> Result<()> {
        let Some(at) = self.background() else { return Ok(()) };
        let margin = self.arounds(&[at]).first().and_then(|a| a.background).unwrap_or(BACKGROUND_MARGIN);
        self.set_background_margin(&[at], margin + by)?;
        Ok(())
    }

    /// The Background, if the design has one.
    pub fn background(&self) -> Option<usize> {
        self.shapes.iter().position(|s| s.background)
    }

    /// Resolve the saved exceptions, including any pieces produced
    /// by splitting an object. Never read the SVG for a Layers row.
    fn resolve_background(&self, link: &Link, doc: &roxmltree::Document) -> BackgroundLinks {
        let mut links = self.background_defaults();
        if link.keys.len() <= 1 {
            return links;
        }
        let keyed = keyed(doc);
        let mut off = HashSet::new();
        for key in &link.keys {
            let Some((k, paint)) = key.split_once(':') else { continue };
            let part = match paint {
                "fill" => svg::Part::Fill,
                "stroke" => svg::Part::Stroke,
                _ => continue,
            };
            if let Some(ids) = keyed.get(k) {
                off.extend(ids.iter().map(|&id| (id, part)));
            }
        }
        links.off.extend(self.shapes.iter()
            .filter(|s| off.contains(&(s.id.as_str(), s.part))).map(|s| s.uid));
        links
    }

    pub(super) fn read_background(&mut self) -> Option<BackgroundLinks> {
        if !self.xml.contains(";hoop;") {
            return None;
        }
        let doc = svg::parse_xml(&self.xml).ok()?;
        let by_id = super::elements_by_id(&doc);
        let mut found = None;
        for s in &mut self.shapes {
            if s.linked && let Some(link) = by_id.get(s.id.as_str())
                .and_then(|n| Link::read(n.attribute(LINK)?)).filter(|l| l.background.is_some())
            {
                s.background = true;
                s.echo_holes = self.bg_made.as_ref().map(|made| made.holes.clone());
                found.get_or_insert(link);
            }
        }
        Some(self.resolve_background(&found?, &doc))
    }

    /// Those of `indices` that are moved and shaped by hand: a Background
    /// isn't, it's where the hoop is. An error if there's nothing else.
    pub(super) fn but_background(&self, indices: &[usize]) -> Result<Vec<usize>> {
        let rest: Vec<usize> =
            indices.iter().copied().filter(|&i| !self.shapes.get(i).is_some_and(|s| s.background)).collect();
        anyhow::ensure!(indices.is_empty() || !rest.is_empty(), BACKGROUND_HELD);
        Ok(rest)
    }

    /// The Background round `sources`: worked out again only if what it's
    /// drawn from isn't what it last was, as it's asked for each time the
    /// design is read in, after every change. None: the margin leaves
    /// nothing of the hoop.
    fn background_made(&self, sources: &[usize], margin: f64, gap: Option<f64>) -> Option<Arc<Made>> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let hoop = self.settings.hoop();
        [hoop.w, hoop.h, margin, gap.unwrap_or(-1.0)].map(f64::to_bits).hash(&mut h);
        std::mem::discriminant(&hoop.shape).hash(&mut h);
        if let crate::hoop::HoopShape::Rounded { radius } = hoop.shape {
            radius.to_bits().hash(&mut h);
        }
        for &i in sources {
            let s = &self.shapes[i];
            crate::design::geometry_key(&s.geometry).hash(&mut h);
            s.params.hash_canonical(&mut h);
        }
        let key = h.finish();
        if let Some(made) = self.bg_made.as_ref().filter(|made| made.key == key) {
            return Some(made.clone());
        }
        let edge = self.hoop_edge(margin)?;
        let outline = self.outline_of(sources);
        // (Its Echo goes round each object, also one so near the edge that
        // what's cut out for it reaches it.)
        let holes = Arc::new(cut_out_round(&outline, gap));
        let path = if gap.is_some() { cut_holes(&edge, &holes) } else { edge };
        Some(Arc::new(Made { key, path, holes }))
    }

    /// Whether the linked shapes are drawn for another hoop, or round other
    /// objects, than there are now: one deleted, say, hidden, or a satin
    /// line or an appliqué's cover of another width. (What's moved or reshaped is followed as it's
    /// read in.) Asked every frame.
    pub fn links_behind(&self) -> bool {
        self.shapes.iter().any(|s| s.linked)
            && !self.links_from.as_ref().is_some_and(|(hoop, of)| {
                *hoop == self.background_hoop() && self.looks().eq(of.iter().copied())
            })
    }

    /// What they're drawn from now.
    pub(super) fn links_from_now(&self) -> LinksFrom {
        (self.background_hoop(), self.looks().collect())
    }

    fn background_hoop(&self) -> Option<crate::hoop::Hoop> {
        self.background().map(|_| self.settings.hoop())
    }

    fn looks(&self) -> impl Iterator<Item = Look> + '_ {
        self.shapes.iter().map(|s| {
            let line = matches!(s.geometry, svg::Geometry::Stroke { .. });
            let between = s.params.kind.filter(|k| line && matches!(k, Kind::Satin | Kind::Ripple));
            Look {
                uid: s.uid,
                sewn: sewn(s),
                between,
                width: s.params.width.filter(|_| line).map(f64::to_bits),
                rails: s.params.satin_rails().filter(|_| between.is_some()),
                edge: crate::design::edge_reach(s),
            }
        })
    }

    /// Draw the linked shapes again if they're [behind](Self::links_behind).
    /// Whether they were.
    pub fn follow_links(&mut self) -> Result<bool> {
        if !self.links_behind() {
            return Ok(false);
        }
        // (What's been set since is written first, or it would be lost.)
        let rev = self.rev;
        self.sync()?;
        if self.rev == rev {
            self.refresh_all_links()?;
        }
        Ok(true)
    }

    /// The linked shapes that reach a set distance past the objects they're
    /// around, whatever size those are: each with how far (design units)
    /// and those objects.
    pub(super) fn surrounds(&self) -> Vec<(usize, f64, Vec<usize>)> {
        if !self.shapes.iter().any(|s| s.linked && !s.background) {
            return Vec::new();
        }
        let Ok(doc) = svg::parse_xml(&self.xml) else {
            return Vec::new();
        };
        let by_id = super::elements_by_id(&doc);
        let keyed = keyed(&doc);
        self.shapes
            .iter()
            .enumerate()
            .filter(|(_, s)| s.linked && !s.background)
            .filter_map(|(i, s)| {
                let n = by_id.get(s.id.as_str())?;
                let link = Link::read(n.attribute(LINK)?).filter(|l| l.edge.is_none() && n.attribute(EFFECT).is_none())?;
                let of = self.sources(&link, &keyed).into_iter().filter(|&k| self.shapes[k].id != s.id).collect::<Vec<_>>();
                (!of.is_empty()).then(|| (i, reach(link.by, link.gap), of))
            })
            .collect()
    }

    /// The rings of what shape `i` is linked to (design units).
    pub(super) fn linked_rings(&self, i: usize) -> Vec<Polyline> {
        let src = self.linked_to(&[i]).into_iter().next().map(|(_, s)| s).unwrap_or_default();
        if src.is_empty() {
            return Vec::new();
        }
        rings_of(&self.outline_of(&src))
    }

    /// The outline of all of `idx`, solid (design units).
    fn outline_of(&self, idx: &[usize]) -> BezPath {
        // (A satin column or a ripple is what's between its rails: its rungs
        // can reach past them, and its ends are open. An appliqué's cover and a satin
        // border are sewn across the edge, so it's as far as they go.)
        let parts: Vec<(Vec<Polyline>, FillRule)> = idx
            .iter()
            .map(|&i| {
                let s = &self.shapes[i];
                if let Some(rings) = super::cut::column_outline(s).or_else(|| crate::design::ripple_area(s)) {
                    return (rings, FillRule::NonZero);
                }
                let (rings, rule) = self.area(i);
                match crate::design::edge_reach(s) {
                    past if past > 0.0 => (boolean::offset_round(&rings, rule, past), FillRule::NonZero),
                    _ => (rings, rule),
                }
            })
            .collect();
        bezier::from_rings(&solid(boolean::union(&parts)), RESULT_TOL)
    }

    /// The keys of the elements of `idx` ([`KEY`]), each given one that
    /// hasn't one yet.
    fn give_keys(&mut self, idx: &[usize]) -> Result<Vec<String>> {
        let mut writes = Vec::new();
        let keys = self.prepare_keys(idx, &mut writes)?;
        if !writes.is_empty() {
            let map = self.uid_map(&HashMap::new());
            self.xml = super::apply_edits(&self.xml, writes);
            self.import(&map)?;
        }
        Ok(keys)
    }

    /// Collect key edits without reimporting until the matching link is ready.
    fn prepare_keys(&self, idx: &[usize], writes: &mut Vec<(std::ops::Range<usize>, String)>) -> Result<Vec<String>> {
        if idx.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<String> = {
            let mut seen = HashSet::new();
            idx.iter()
                .map(|&i| self.shapes[i].id.clone())
                .filter(|id| !id.is_empty() && seen.insert(id.clone()))
                .collect()
        };
        let mut keys = Vec::new();
        {
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            let keyed = keyed(&doc);
            let mut next = last_key(&doc);
            for id in &ids {
                let n = *by_id.get(id.as_str()).ok_or_else(|| anyhow!("element {id} not found"))?;
                // (One of its own: a key it shares, as a piece of something
                // in pieces, would bring the other pieces along.)
                let had = n.attribute(KEY).unwrap_or("");
                match had.split_whitespace().find(|k| keyed.get(k).is_some_and(|with| with.len() == 1)) {
                    Some(k) => keys.push(k.to_string()),
                    None => {
                        next = next.checked_add(1).ok_or_else(|| anyhow!("no more link keys available"))?;
                        let key = format!("k{next}");
                        writes.push(self.key_write(n, &format!("{had} {key}")));
                        keys.push(key);
                    }
                }
            }
        }
        Ok(keys)
    }

    /// What to write for element `n` to have `keys` ([`KEY`]).
    pub(super) fn key_write(&self, n: roxmltree::Node, keys: &str) -> (std::ops::Range<usize>, String) {
        let keys = xml_escape(keys.trim());
        if let Some(a) = n.attributes().find(|a| a.name() == KEY) {
            return (a.range_value(), keys);
        }
        // (Just after the tag's name.)
        let start = n.range().start + 1;
        let at = start
            + self.xml[start..]
                .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
                .unwrap_or(0);
        (at..at, format!(" {KEY}=\"{keys}\""))
    }

    /// Have element `to` stand for the elements `from`, and those alone: a
    /// shape around any of them is around it, once they're gone. (In the
    /// file, which is to be read again after.)
    pub(super) fn pass_keys(&mut self, from: &[String], to: &str) -> Result<()> {
        if !self.xml.contains(KEY) {
            return Ok(());
        }
        let write = {
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            let n = *by_id.get(to).ok_or_else(|| anyhow!("element {to} not found"))?;
            let mut keys: Vec<&str> = Vec::new();
            for n in from.iter().filter_map(|id| by_id.get(id.as_str())) {
                for k in n.attribute(KEY).unwrap_or("").split_whitespace() {
                    if !keys.contains(&k) {
                        keys.push(k);
                    }
                }
            }
            (!keys.is_empty() || n.attribute(KEY).is_some()).then(|| self.key_write(n, &keys.join(" ")))
        };
        if let Some(write) = write {
            self.xml = super::apply_edits(&self.xml, vec![write]);
        }
        Ok(())
    }

    /// Whether any shape in it follows a design it was put around.
    pub fn has_links(&self) -> bool {
        self.xml.contains(LINK)
    }

    /// The ids of the elements linked to a design ([`LINK`]).
    pub fn linked_ids(&self) -> HashSet<String> {
        if !self.xml.contains(LINK) {
            return HashSet::new();
        }
        let Ok(doc) = svg::parse_xml(&self.xml) else {
            return HashSet::new();
        };
        doc.descendants()
            .filter(|n| n.attribute(LINK).is_some_and(|t| Link::read(t).is_some()))
            .filter_map(|n| n.attribute("id").map(str::to_string))
            .collect()
    }

    /// For each linked shape among `indices`, the objects it's around (by
    /// index), none when they're all gone.
    pub fn linked_to(&self, indices: &[usize]) -> Vec<(usize, Vec<usize>)> {
        if indices.is_empty() || !self.xml.contains(LINK) {
            return Vec::new();
        }
        let Ok(doc) = svg::parse_xml(&self.xml) else {
            return Vec::new();
        };
        let by_id = super::elements_by_id(&doc);
        let keyed = keyed(&doc);
        indices
            .iter()
            .filter_map(|&i| {
                let id = self.shapes.get(i)?.id.as_str();
                let link = Link::read(by_id.get(id)?.attribute(LINK)?)?;
                Some((i, self.sources(&link, &keyed)))
            })
            .collect()
    }

    /// Whether shape `i` is a drawn shape used as a shape around: it
    /// keeps its own edge (see `use_as_shape_around`).
    pub fn drawn_around(&self, i: usize) -> bool {
        let Some(s) = self.shapes.get(i) else { return false };
        if s.id.is_empty() || !self.xml.contains(LINK) {
            return false;
        }
        let Ok(doc) = svg::parse_xml(&self.xml) else { return false };
        let by_id = super::elements_by_id(&doc);
        by_id
            .get(s.id.as_str())
            .and_then(|e| Link::read(e.attribute(LINK)?))
            .is_some_and(|l| l.edge.is_some())
    }

    /// The objects (by index) a link is around: the parts of the elements
    /// with its keys, an element's outline only where it's sewn.
    fn sources(&self, link: &Link, keyed: &HashMap<&str, Vec<&str>>) -> Vec<usize> {
        if link.background.is_some() {
            return self.bg_links.as_ref().map(|l| self.on_background(l)).unwrap_or_default();
        }
        let ids: HashSet<&str> =
            link.keys.iter().filter_map(|k| keyed.get(k.as_str())).flatten().copied().collect();
        (0..self.shapes.len())
            .filter(|&i| {
                let s = &self.shapes[i];
                ids.contains(s.id.as_str()) && (s.part == svg::Part::Fill || sewn(s))
            })
            .collect()
    }

    /// How many linked shapes deep the objects at `indices` go: 0 when
    /// none of them follows anything, 1 when one follows its design, 2
    /// when one follows a shape that follows its own, and so on.
    fn chain_depth(&self, indices: &[usize]) -> usize {
        if !self.has_links() {
            return 0;
        }
        let mut depth = 0;
        let mut now: Vec<usize> = indices.to_vec();
        while !now.is_empty() && depth <= DEEPEST {
            let next: Vec<usize> = self.linked_to(&now).into_iter().flat_map(|(_, src)| src).collect();
            if self.linked_to(&now).is_empty() {
                break;
            }
            depth += 1;
            now = next;
        }
        depth
    }

    /// Draw every linked shape again from the design it's around, where
    /// that isn't where it is now. Whether any was.
    pub(super) fn refresh_links(&mut self) -> Result<bool> {
        if !self.xml.contains(LINK) {
            return Ok(false);
        }
        let tree = self.parsed()?;
        let doc = svg::parse_xml(&self.xml).context("parsing document")?;
        let keyed = keyed(&doc);
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for n in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "path") {
            // (One with an effect is drawn from the path it's kept, not
            // this one: as it is, until the effect's taken off.)
            let (Some(text), None, Some(id), Some(d)) =
                (n.attribute(LINK), n.attribute(EFFECT), n.attribute("id"), n.attribute("d"))
            else {
                continue;
            };
            let Some(link) = Link::read(text) else {
                continue;
            };
            let Some(index) = self.shapes.iter().position(|s| s.id == id) else {
                continue;
            };
            let sources: Vec<usize> = self
                .sources(&link, &keyed)
                .into_iter()
                .filter(|&i| self.shapes[i].id != id)
                .collect();
            // (Its design gone, it stays as it last was. A Background with
            // nothing on the hoop is all of it.)
            if sources.is_empty() && link.background.is_none() {
                continue;
            }
            let Ok((_, m)) = self.usvg_path(&tree, index) else {
                continue;
            };
            let Some(back) = affine_inv(m) else {
                continue;
            };
            let path = match (&link.edge, link.background) {
                (_, Some(margin)) => {
                    self.bg_made = self.background_made(&sources, margin, link.gap);
                    self.bg_made.as_ref().map(|made| made.path.clone()).unwrap_or_default()
                }
                (Some(edge), _) => {
                    let edge = bezier::transform(&bezier::from_svg_d(edge), m);
                    cut_from(&edge, &self.outline_of(&sources), link.gap)
                }
                (None, _) => around_path(&self.outline_of(&sources), link.by, link.gap, link.fit),
            };
            if path.is_empty() {
                // A smaller hoop or a larger design can leave no area.
                // Keep the element and its link for the next edit, but
                // never plan stitches from its previous, now invalid path.
                for s in self.shapes.iter_mut().filter(|s| s.id == id) {
                    match &mut s.geometry {
                        svg::Geometry::Fill { rings, .. } => rings.clear(),
                        svg::Geometry::Stroke { lines, .. } => lines.clear(),
                    }
                }
                continue;
            }
            let path = bezier::transform(&path, back);
            // An area suppressed for lack of room can come back with
            // exactly the same path the element kept for it.
            if same_path(d, &path) && self.shapes[index].geometry.points().next().is_some() {
                continue;
            }
            if let Some(a) = n.attributes().find(|a| a.name() == "d") {
                writes.push((a.range_value(), xml_escape(&bezier::to_svg_d_to(&path, 3))));
            }
        }
        if writes.is_empty() {
            return Ok(false);
        }
        self.xml = super::apply_edits(&self.xml, writes);
        Ok(true)
    }

    /// Have the linked shapes among `indices` cut out the design they're
    /// around with `gap` units of room (None: filled). Returns how many
    /// there were.
    pub fn set_around_gap(&mut self, indices: &[usize], gap: Option<f64>) -> Result<usize> {
        if gap.is_some_and(|g| !(g.is_finite() && g >= 0.0 && g <= MOST)) {
            bail!("the gap can't be less than 0");
        }
        self.edit_links(indices, |link| {
            // (A drawn one stays cut out: filled, it would go around
            // nothing. One filled already, from before, is cut out again.)
            if (link.edge.is_some() || link.background.is_some()) && gap.is_none() {
                link.gap = link.gap.or(Some(if link.background.is_some() { BACKGROUND_GAP } else { DRAWN_GAP }));
                return;
            }
            // (Never as far as the edge: something's left between them.)
            // (A gap past the edge takes the edge out with it: see BAND.)
            link.gap = gap.map(|g| g.min(MOST - BAND));
            if link.edge.is_none() && link.background.is_none() {
                link.by = link.by.max(link.gap.map_or(0.0, |g| g + BAND));
            }
        })
    }

    /// [`Document::set_around`] and [`Document::set_around_gap`] in one, for
    /// linked shapes: one after the other, a distance less than the gap there
    /// was before would be held to that one.
    pub fn set_around_and_gap(&mut self, indices: &[usize], d: f64, gap: Option<f64>) -> Result<usize> {
        if d.is_nan() || d <= 0.0 {
            bail!("the distance must be more than 0");
        }
        if gap.is_some_and(|g| !(g.is_finite() && g >= 0.0 && g <= MOST)) {
            bail!("the gap can't be less than 0");
        }
        self.edit_links(indices, |link| {
            // (A drawn one has no distance, and stays cut out: filled, it
            // would go around nothing.)
            if link.edge.is_some() || link.background.is_some() {
                link.gap = gap.map(|g| g.min(MOST - BAND)).or(link.gap).or(Some(DRAWN_GAP));
                return;
            }
            link.gap = gap.map(|g| g.min(MOST - BAND));
            link.by = d.min(MOST).max(link.gap.map_or(0.0, |g| g + BAND));
        })
    }

    /// Have the linked shapes among `indices` follow the design they're
    /// around with their pieces `joined` or not, and as `smooth` as that
    /// (percent), each only where it's given ([`Fit`]). Not a drawn one or a
    /// Background, which have edges of their own. Returns how many linked
    /// ones there were.
    pub fn set_around_fit(&mut self, indices: &[usize], joined: Option<bool>, smooth: Option<f64>) -> Result<usize> {
        if smooth.is_some_and(|s| !(0.0..=100.0).contains(&s)) {
            bail!("the smoothness must be from 0 to 100");
        }
        self.edit_links(indices, |link| {
            if link.edge.is_none() && link.background.is_none() {
                link.fit.joined = joined.unwrap_or(link.fit.joined);
                link.fit.smooth = smooth.unwrap_or(link.fit.smooth);
            }
        })
    }

    /// Object › Unlink Shape: the linked shapes among `indices` stay where
    /// they are, as ordinary shapes. Returns how many there were.
    pub fn unlink(&mut self, indices: &[usize]) -> Result<usize> {
        let uids: Vec<usize> =
            indices.iter().filter_map(|&i| self.shapes.get(i)).map(|s| s.uid).collect();
        self.sync()?;
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        let mut done = HashSet::new();
        {
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            for i in self.uid_indices(&uids) {
                let id = self.shapes[i].id.as_str();
                let Some(n) = by_id.get(id) else {
                    continue;
                };
                if let Some(a) = n.attributes().find(|a| a.name() == LINK)
                    && done.insert(id.to_string())
                {
                    let r = a.range();
                    let space = self.xml[..r.start].ends_with(|c: char| c.is_ascii_whitespace());
                    writes.push((r.start - usize::from(space)..r.end, String::new()));
                    // (A drawn one is the shape it was drawn as again: its
                    // own holes, not the ones round its design.)
                    if let Some(edge) = Link::read(a.value()).and_then(|l| l.edge)
                        && let Some(d) = n.attributes().find(|a| a.name() == "d")
                    {
                        writes.push((d.range_value(), xml_escape(&edge)));
                    }
                }
            }
        }
        if writes.is_empty() {
            return Ok(0);
        }
        let map = self.uid_map(&HashMap::new());
        self.xml = super::apply_edits(&self.xml, writes);
        self.import(&map)?;
        Ok(done.len())
    }

    /// Have the linked shapes among `indices` go around the objects `of` no
    /// longer; those stay as they are. Whether they all go around, or
    /// follow, something still: a shape around with nothing left to go
    /// around is an ordinary shape ([`Document::unlink`]), and a Background
    /// fills all of the hoop.
    pub fn unlink_from(&mut self, indices: &[usize], of: &[usize]) -> Result<bool> {
        let uids_of = |d: &Self, idx: &[usize]| -> Vec<usize> {
            idx.iter().filter_map(|&i| d.shapes.get(i)).map(|s| s.uid).collect()
        };
        let (shapes, gone) = (uids_of(self, indices), uids_of(self, of));
        self.sync()?;
        let mut linked = true;
        for uid in shapes {
            let Some(&at) = self.uid_indices(&[uid]).first() else { continue };
            if !self.shapes[at].background {
                linked &= self.unlink_shape_from(uid, &gone)?;
                continue;
            }
            self.link_to_background(&self.uid_indices(&gone), false)?;
        }
        Ok(linked)
    }

    /// [`Document::unlink_from`] for a shape around that's no Background, all
    /// by uid.
    fn unlink_shape_from(&mut self, uid: usize, gone: &[usize]) -> Result<bool> {
        let at = |d: &Self| d.uid_indices(&[uid]).first().copied().ok_or_else(|| anyhow!("the shape went away"));
        let ids: HashSet<String> = self.uid_indices(gone).into_iter().map(|i| self.shapes[i].id.clone()).collect();
        // (A key can be several objects', pieces of one there was: the
        // others are named by keys of their own from here on.)
        let (mut keys, rest, still) = {
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            let keyed = keyed(&doc);
            let link = by_id.get(self.shapes[at(self)?].id.as_str()).and_then(|n| Link::read(n.attribute(LINK)?));
            let Some(link) = link else { return Ok(true) };
            let of = |k: &String| keyed.get(k.as_str()).map_or(&[][..], Vec::as_slice);
            let (cut, keep): (Vec<String>, Vec<String>) =
                link.keys.into_iter().partition(|k| of(k).iter().any(|id| ids.contains(*id)));
            if cut.is_empty() {
                return Ok(true);
            }
            let rest: HashSet<String> =
                cut.iter().flat_map(of).filter(|id| !ids.contains(**id)).map(|id| id.to_string()).collect();
            let still = !rest.is_empty() || keep.iter().any(|k| !of(k).is_empty());
            (keep, rest, still)
        };
        if !still {
            let at = at(self)?;
            self.unlink(&[at])?;
            return Ok(false);
        }
        let rest: Vec<usize> = (0..self.shapes.len()).filter(|&i| rest.contains(&self.shapes[i].id)).collect();
        for k in self.give_keys(&rest)? {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        let at = at(self)?;
        if self.edit_links(&[at], |link| link.keys.clone_from(&keys))? == 0 {
            bail!("the shape can't be edited");
        }
        Ok(true)
    }

    /// Change the links of the linked shapes among `indices` with `f`, and
    /// draw them again. Returns how many there were.
    fn edit_links(&mut self, indices: &[usize], f: impl Fn(&mut Link)) -> Result<usize> {
        let uids: Vec<usize> =
            indices.iter().filter_map(|&i| self.shapes.get(i)).map(|s| s.uid).collect();
        self.sync()?;
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        let mut done = HashSet::new();
        {
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            for i in self.uid_indices(&uids) {
                let id = self.shapes[i].id.as_str();
                // (While an effect is on it, it isn't redrawn: see
                // refresh_links.)
                let Some(a) = by_id
                    .get(id)
                    .filter(|n| n.attribute(EFFECT).is_none())
                    .and_then(|n| n.attributes().find(|a| a.name() == LINK))
                else {
                    continue;
                };
                let Some(mut link) = Link::read(a.value()) else {
                    continue;
                };
                if !done.insert(id.to_string()) {
                    continue;
                }
                f(&mut link);
                if let Some(margin) = link.background {
                    let links = self.resolve_background(&link, &doc);
                    let made = self.background_made(&self.on_background(&links), margin, link.gap);
                    if made.as_ref().is_none_or(|m| m.path.is_empty()) {
                        bail!("there's no room left on the hoop for a background");
                    }
                    self.bg_made = made;
                }
                writes.push((a.range_value(), xml_escape(&link.text())));
            }
        }
        if writes.is_empty() {
            return Ok(0);
        }
        let map = self.uid_map(&HashMap::new());
        self.xml = super::apply_edits(&self.xml, writes);
        self.import(&map)?;
        Ok(done.len())
    }

    /// The innermost group with all of `idx` in it and something else
    /// besides: where what goes with them belongs, among the others there.
    /// None: the top of the file. (Not a live trace nor the letters of a
    /// text, whose objects are their own.)
    pub(super) fn group_around(&self, idx: &[usize]) -> Result<Option<String>> {
        let doc = svg::parse_xml(&self.xml).context("parsing document")?;
        let by_id = super::elements_by_id(&doc);
        let nodes: Vec<_> = self.shapes.iter().map(|s| by_id.get(s.id.as_str()).copied()).collect();
        Ok(self.group_around_in(&nodes, idx))
    }

    /// [`Document::group_around`] in a file that's been read already:
    /// `nodes` are the objects' elements in it.
    pub(super) fn group_around_in(&self, nodes: &[Option<roxmltree::Node>], idx: &[usize]) -> Option<String> {
        let picked: HashSet<_> = idx.iter().filter_map(|&i| nodes[i]).collect();
        let first = idx.first().and_then(|&i| nodes[i])?;
        let root = first.document().root_element();
        let up: Vec<roxmltree::Node> = first
            .ancestors()
            .skip(1)
            .take_while(|a| a.is_element() && *a != root)
            .collect();
        // (In a <symbol>, say: not a place to draw in.)
        if up.iter().any(|a| a.tag_name().name() != "g") {
            return None;
        }
        let inside = |a: roxmltree::Node, g: roxmltree::Node| {
            a.range().start >= g.range().start && a.range().end <= g.range().end
        };
        let traced = |g: &roxmltree::Node| {
            g.ancestors().any(|a| a.attribute("id").is_some_and(|id| self.traces.contains(id)))
        };
        up.into_iter()
            .find(|g| {
                picked.iter().all(|n| inside(*n, *g))
                    && nodes.iter().flatten().any(|n| inside(*n, *g) && !picked.contains(n))
                    && !traced(g)
                    && g.attribute("id").is_some_and(|id| !super::lettering::has_type_tokens(id))
            })
            .and_then(|g| g.attribute("id"))
            .map(str::to_string)
    }

    /// The pieces among `indices` that still know the design they were put
    /// around, one for each element: linked ones, and ones that kept the
    /// design's outline as it was.
    pub fn arounds(&self, indices: &[usize]) -> Vec<Around> {
        // (Most documents have none: no need to read the XML to find out.)
        if indices.is_empty() || !(self.xml.contains(AROUND) || self.xml.contains(LINK)) {
            return Vec::new();
        }
        let (Ok(tree), Ok(doc)) = (self.parsed(), svg::parse_xml(&self.xml)) else {
            return Vec::new();
        };
        let by_id = super::elements_by_id(&doc);
        let keyed = keyed(&doc);
        let mut seen = HashSet::new();
        indices
            .iter()
            .filter_map(|&index| {
                let id = self.shapes.get(index)?.id.as_str();
                if !seen.insert(id) {
                    return None;
                }
                let n = *by_id.get(id)?;
                if let Some(link) = n.attribute(LINK).and_then(Link::read) {
                    // (With an effect on it, it's what the effect makes.)
                    if n.attribute(EFFECT).is_some() {
                        return None;
                    }
                    let sources: Vec<usize> =
                        self.sources(&link, &keyed).into_iter().filter(|&i| self.shapes[i].id != id).collect();
                    if sources.is_empty() && link.background.is_none() {
                        return None;
                    }
                    let edge = match (&link.edge, link.background) {
                        (_, Some(margin)) => Some(self.hoop_edge(margin)?),
                        (Some(e), _) => {
                            let (_, m) = self.usvg_path(&tree, index).ok()?;
                            Some(bezier::transform(&bezier::from_svg_d(e), m))
                        }
                        (None, _) => None,
                    };
                    let sewn_as = self.shapes[index].params.kind == Some(Kind::Applique);
                    return Some(Around {
                        index,
                        by: link.by,
                        outline: self.outline_of(&sources),
                        gap: link.gap,
                        linked: true,
                        edge,
                        applique: link.edge.is_none()
                            && link.background.is_none()
                            && link.applique.unwrap_or(sewn_as && link.gap.is_none()),
                        background: link.background,
                        fit: link.fit,
                    });
                }
                let kept = kept_in(&by_id, id)?;
                let (_, m) = self.usvg_path(&tree, index).ok()?;
                Some(Around {
                    index,
                    by: kept.by * frame_scale(kept.frame, m),
                    outline: bezier::transform(&bezier::from_svg_d(&kept.outline), m),
                    gap: None,
                    linked: false,
                    edge: None,
                    applique: self.shapes[index].params.kind == Some(Kind::Applique),
                    background: None,
                    fit: Fit::default(),
                })
            })
            .collect()
    }

    /// Have the pieces among `indices` that were put around a design reach
    /// `d` units past it. Returns how many there were.
    pub fn set_around(&mut self, indices: &[usize], d: f64) -> Result<usize> {
        if d.is_nan() || d <= 0.0 {
            bail!("the distance must be more than 0");
        }
        // Linked ones: drawn again from their design at the new distance,
        // a gap they leave always less.
        let linked = self.edit_links(indices, |link| {
            // (Never less than its gap and a little: see BAND. A drawn one
            // has no distance.)
            if link.edge.is_none() && link.background.is_none() {
                link.by = d.min(MOST).max(link.gap.map_or(0.0, |g| g + BAND));
            }
        })?;
        let uids: Vec<usize> =
            indices.iter().filter_map(|&i| self.shapes.get(i)).map(|s| s.uid).collect();
        self.sync()?;
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        let mut done = HashSet::new();
        {
            let tree = self.parsed()?;
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            for i in self.uid_indices(&uids) {
                let id = self.shapes[i].id.as_str();
                if done.contains(id) {
                    continue;
                }
                let Some(kept) = kept_in(&by_id, id) else {
                    continue;
                };
                let (_, m) = self.usvg_path(&tree, i)?;
                affine_inv(m).ok_or_else(|| anyhow!("the object is squashed flat"))?;
                let now = Kept { by: d, frame: [m[0], m[1], m[2], m[3], 0.0, 0.0], ..kept };
                let path = now.path().ok_or_else(|| anyhow!("nothing left of {id}"))?;
                for (name, value) in [("d", bezier::to_svg_d(&path)), (AROUND, now.text())] {
                    if let Some(a) = by_id[id].attributes().find(|a| a.name() == name) {
                        writes.push((a.range_value(), xml_escape(&value)));
                    }
                }
                done.insert(id.to_string());
            }
        }
        if writes.is_empty() {
            return Ok(linked);
        }
        let map = self.uid_map(&HashMap::new());
        self.xml = super::apply_edits(&self.xml, writes);
        self.import(&map)?;
        Ok(linked + done.len())
    }

    /// The matrix from `group`'s children's coordinates to the root
    /// element's (an identity, for the root's own).
    pub(super) fn within_transform(group: roxmltree::Node) -> Affine {
        let root = group.document().root_element();
        group
            .ancestors()
            .take_while(|a| a.is_element() && *a != root)
            .filter_map(|a| a.attribute("transform").map(super::edit::parse_transform))
            .fold(IDENTITY, |m, t| affine_mul(t, m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean::PathOp;
    use crate::document::TextSpec;
    use crate::geom::Bounds;
    use crate::svg::Geometry;

    const ART: &str = r##"<rect id="leaf_fill" x="22" y="22" width="20" height="16" fill="#336699"/>
      <rect id="dot_fill" x="30" y="25" width="5" height="5" fill="#aa0000"/>"##;

    fn doc(body: &str) -> Document {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"80mm\" height=\"80mm\" viewBox=\"0 0 80 80\">{body}</svg>"
        );
        Document::from_svg(&svg, "t", None).unwrap()
    }

    fn named(d: &Document, name: &str) -> usize {
        (0..d.shapes.len()).find(|&i| d.name_of(i) == name).unwrap_or_else(|| {
            panic!("no {name} among {:?}", names(d))
        })
    }

    /// In the order they're sewn.
    fn names(d: &Document) -> Vec<String> {
        (0..d.shapes.len()).map(|i| d.name_of(i)).collect()
    }

    fn rings(d: &Document, name: &str) -> Vec<Polyline> {
        match &d.shapes[named(d, name)].geometry {
            Geometry::Fill { rings, .. } => rings.clone(),
            _ => panic!("{name} is a filled shape"),
        }
    }

    fn bounds(d: &Document, name: &str) -> Bounds {
        let mut b = Bounds::empty();
        rings(d, name).iter().flatten().for_each(|&p| b.add(p));
        b
    }

    /// How far `piece` reaches past `name` on each side, mm.
    fn past(d: &Document, piece: &str, name: &str) -> [f64; 4] {
        let (p, n) = (bounds(d, piece), bounds(d, name));
        [n.min.x - p.min.x, n.min.y - p.min.y, p.max.x - n.max.x, p.max.y - n.max.y].map(|v| v / 10.0)
    }

    fn all_near(v: [f64; 4], mm: f64) -> bool {
        v.iter().all(|x| (x - mm).abs() < 0.08)
    }

    fn path_data(d: &Document, name: &str) -> String {
        let id = d.shapes[named(d, name)].id.clone();
        let doc = svg::parse_xml(&d.xml).unwrap();
        let n = doc.descendants().find(|n| n.attribute("id") == Some(id.as_str())).unwrap();
        n.attribute("d").unwrap().to_string()
    }

    fn distance(d: &Document, name: &str) -> Option<f64> {
        d.arounds(&[named(d, name)]).first().map(|a| a.by / 10.0)
    }

    #[test]
    fn an_applique_added_around_a_design_is_one_solid_piece_sewn_before_it() {
        let mut d = doc(ART);
        let leaf = named(&d, "leaf");
        let was = d.shapes[leaf].params.clone();
        let made = d.add_applique_around(&[leaf], 30.0).unwrap();
        assert_eq!(names(&d), ["leaf_patch", "leaf", "dot"]);
        assert_eq!(d.shapes[named(&d, "leaf")].params, was, "the design stays as it was");
        let s = &d.shapes[made];
        assert_eq!((s.params.kind, s.params.step), (Some(Kind::Applique), None));
        assert_eq!(rings(&d, "leaf_patch").len(), 1, "one outline, no holes");
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        assert!(!d.xml.contains(" o="), "already in the file's order: nothing said of it");
        let plan = d.plan();
        assert!(plan.per_shape[made] > 0);
        let at = |name: &str| plan.sew_order.iter().position(|&k| k == named(&d, name)).unwrap();
        assert!(at("leaf_patch") < at("leaf"));
        // Nothing selected, or no distance: nothing made.
        assert!(d.add_applique_around(&[], 30.0).is_err());
        assert!(d.add_applique_around(&[1], 0.0).is_err());
        assert!(d.add_applique_around(&[1], f64::NAN).is_err());
        assert_eq!(d.shapes.len(), 3);
    }

    #[test]
    fn its_distance_goes_out_and_in_and_comes_back_as_it_was() {
        let mut d = doc(ART);
        d.add_applique_around(&[0, 1], 30.0).unwrap();
        let three = path_data(&d, "leaf_patch");
        assert_eq!(distance(&d, "leaf_patch"), Some(3.0));
        for mm in [12.0, 0.5, 7.3, 3.0] {
            let i = named(&d, "leaf_patch");
            assert_eq!(d.set_around(&[i, i + 1], mm * 10.0).unwrap(), 1, "the piece alone");
            assert_eq!(distance(&d, "leaf_patch"), Some(mm));
            assert!(all_near(past(&d, "leaf_patch", "leaf"), mm), "{mm}: {:?}", past(&d, "leaf_patch", "leaf"));
        }
        assert_eq!(path_data(&d, "leaf_patch"), three, "as if it had been 3 mm all along");
        // Through a save.
        let mut d = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), Some(3.0));
        assert_eq!(distance(&d, "leaf"), None);
        let i = named(&d, "leaf_patch");
        d.set_around(&[i], 50.0).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 5.0));
    }

    /// The distance is from the edge of all of the design: every side of a
    /// shape whose corners turn evenly, and the outline it has of its own.
    #[test]
    fn its_as_far_from_even_corners_and_from_the_designs_own_outline() {
        for n in 5..=12 {
            let points: String = (0..n)
                .map(|k| std::f64::consts::TAU * k as f64 / n as f64)
                .map(|a| format!("{:.3},{:.3} ", 25.0 + 12.0 * a.cos(), 25.0 + 12.0 * a.sin()))
                .collect();
            let mut d = doc(&format!(r##"<polygon id="many_fill" points="{points}" fill="#c00"/>"##));
            d.add_applique_around(&[0], 30.0).unwrap();
            assert!(all_near(past(&d, "many_patch", "many"), 3.0), "{n}: {:?}", past(&d, "many_patch", "many"));
        }
        // An outline 4 mm wide, half of it past the shape.
        let art = |more: &str| format!(r##"<rect id="tile_fill" x="15" y="15" width="20" height="20" fill="#c00" stroke="#00c" stroke-width="4" {more}/>"##);
        for (more, reach) in [("", 5.0), (r#"display="inline""#, 5.0)] {
            let mut d = doc(&art(more));
            assert_eq!(d.shapes.len(), 2);
            d.add_applique_around(&[0], 30.0).unwrap();
            assert!(all_near(past(&d, "tile_patch", "tile"), reach), "{:?}", past(&d, "tile_patch", "tile"));
            assert_eq!(names(&d)[0], "tile_patch", "under both");
        }
        // One that isn't sewn doesn't count.
        let mut d = doc(&art(""));
        d.shapes[1].params.kind = Some(Kind::Skip);
        d.add_applique_around(&[0], 30.0).unwrap();
        assert!(all_near(past(&d, "tile_patch", "tile"), 3.0), "{:?}", past(&d, "tile_patch", "tile"));
    }

    /// A hole the design leaves is filled at any distance.
    #[test]
    fn a_ring_and_two_apart_are_solid_pieces_at_any_distance() {
        let mut d = doc(
            r##"<path id="ring_fill" d="M10 10H40V40H10ZM20 20V30H30V20Z" fill-rule="evenodd" fill="#c00"/>
            <rect id="far_fill" x="50" y="10" width="10" height="10" fill="#06c"/>"##,
        );
        d.add_applique_around(&[0, 1], 10.0).unwrap();
        for (mm, pieces) in [(1.0, 2), (4.0, 2), (6.0, 1), (2.0, 2)] {
            d.set_around(&[named(&d, "ring_patch")], mm * 10.0).unwrap();
            assert_eq!(rings(&d, "ring_patch").len(), pieces, "{mm} mm");
        }
    }

    #[test]
    fn moved_turned_and_sized_it_keeps_its_distance() {
        let mut d = doc(ART);
        d.add_applique_around(&[0], 30.0).unwrap();
        let both = [named(&d, "leaf_patch"), named(&d, "leaf")];
        d.transform(&both, [1.0, 0.0, 0.0, 1.0, 55.0, -20.0]).unwrap();
        d.transform(&both, [0.0, 1.0, -1.0, 0.0, 0.0, 0.0]).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), Some(3.0));
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        // Twice the size, or pulled wide: still 3 mm on every side.
        d.transform(&both, [2.0, 0.0, 0.0, 2.0, 0.0, 0.0]).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), Some(3.0));
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        d.transform(&both, [1.5, 0.0, 0.0, 1.0, 0.0, 0.0]).unwrap();
        d.set_around(&both, 40.0).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 4.0), "{:?}", past(&d, "leaf_patch", "leaf"));
    }

    #[test]
    fn a_piece_shaped_by_hand_is_the_path_it_is() {
        let mut d = doc(ART);
        let i = d.add_applique_around(&[0], 30.0).unwrap();
        // An effect on it: no distance while it has one.
        let e = crate::distort::Kind::Roughen.default_effect();
        d.set_effect(&[i], &e, crate::document::Across::Each).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), None);
        assert_eq!(d.set_around(&[i], 50.0).unwrap(), 0);
        d.remove_effect(&[i]).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), Some(3.0), "its own outline again");
        // A point moved: it's not the design's any more.
        let mut path = d.edit_path(i).unwrap();
        path[0].anchors[0].p.x += 20.0;
        d.set_path(i, &path).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), None);
        assert!(!d.xml.contains(LINK));
        assert_eq!(d.set_around(&[i], 50.0).unwrap(), 0);
    }

    /// Put in another order than its file's, a design has its piece just
    /// before it all the same, not last, over it.
    #[test]
    fn in_a_design_put_in_order_by_hand_the_piece_goes_under_it() {
        let mut d = doc(&format!("{ART}<rect id=\"back_fill\" x=\"5\" y=\"5\" width=\"70\" height=\"70\" fill=\"#eee\"/>"));
        let last = d.shapes.pop().unwrap();
        d.shapes.insert(0, last);
        d.sync().unwrap();
        assert_eq!(names(&d), ["back", "leaf", "dot"]);
        d.add_applique_around(&[1, 2], 30.0).unwrap();
        let order = ["back", "leaf_patch", "leaf", "dot"];
        assert_eq!(names(&d), order);
        let again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        assert_eq!(names(&again), order);
        let plan = again.plan();
        let at = |i: usize| plan.sew_order.iter().position(|&k| k == i).unwrap();
        assert!(at(0) < at(1) && at(1) < at(2) && at(1) < at(3), "{:?}", plan.sew_order);
    }

    /// A design in one layer with its background: the piece goes between
    /// them, not under both.
    #[test]
    fn in_a_layer_the_piece_goes_between_its_background_and_the_design() {
        let art = r##"<g id="layer1" transform="translate(5 3) rotate(90 20 20) scale(0.5)" stroke="none">
            <rect id="back_fill" x="0" y="0" width="60" height="60" fill="#eee"/>
            <g id="flower"><rect id="leaf_fill" x="20" y="20" width="20" height="16" fill="#336699"/>
              <rect id="dot_fill" x="26" y="25" width="5" height="5" fill="#aa0000"/></g></g>"##;
        let mut d = doc(art);
        let groups = |d: &Document, name: &str| d.shapes[named(d, name)].groups.clone();
        // (The element it's in, layers too: those aren't an object's groups.)
        let parent = |d: &Document, name: &str| {
            let doc = svg::parse_xml(&d.xml).unwrap();
            let id = d.shapes[named(d, name)].id.as_str();
            let n = doc.descendants().find(|n| n.attribute("id") == Some(id)).unwrap();
            let up = n.ancestors().skip(1).filter_map(|a| a.attribute("id"));
            up.map(str::to_string).find(|g| !g.starts_with("tl-drawing"))
        };
        // The whole flower: beside its group. Part of it: in it.
        for (picked, within, beside) in [(vec![1, 2], "layer1", "back"), (vec![1], "flower", "leaf")] {
            let mut d2 = d.clone();
            d2.add_applique_around(&picked, 30.0).unwrap();
            let want = ["back", "leaf_patch", "leaf", "dot"];
            assert_eq!(names(&d2), want);
            assert_eq!(parent(&d2, "leaf_patch").as_deref(), Some(within));
            assert_eq!(groups(&d2, "leaf_patch"), groups(&d2, beside));
            assert!(all_near(past(&d2, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d2, "leaf_patch", "leaf"));
            assert_eq!(distance(&d2, "leaf_patch"), Some(3.0));
            let again = Document::from_svg(&d2.to_svg().unwrap(), "t", None).unwrap();
            assert_eq!(names(&again), want, "in the file's own order too");
        }
        // Everything there is: outside the layer.
        d.add_applique_around(&[0, 1, 2], 30.0).unwrap();
        assert_eq!(names(&d), ["back_patch", "back", "leaf", "dot"]);
        assert_eq!(parent(&d, "back_patch"), None);
    }

    /// A shape linked to a design follows it: moved, resized or reshaped
    /// alone, the design has its shape around it again, as far all round.
    #[test]
    fn a_linked_shape_follows_its_design_moved_alone() {
        let mut d = doc(ART);
        d.add_applique_around(&[0], 30.0).unwrap();
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, 120.0, 40.0]).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.5, 0.0, 0.0, 0.5, 0.0, 0.0]).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        // A point of the design moved by hand.
        let leaf = named(&d, "leaf");
        let mut path = d.edit_path(leaf).unwrap();
        for a in &mut path[0].anchors {
            a.p.x += 40.0;
        }
        d.set_path(leaf, &path).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        // Moved alone, it goes back round the design: it's drawn from it.
        let patch = named(&d, "leaf_patch");
        d.transform(&[patch], [1.0, 0.0, 0.0, 1.0, -200.0, 0.0]).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        // Through a save, and the design renamed by a new stitch type.
        let mut d = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        let leaf = named(&d, "leaf");
        d.shapes[leaf].params.kind = Some(Kind::Satin);
        d.sync().unwrap();
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, 0.0, 90.0]).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
    }

    /// A shape around a design with the design cut out: a band with a gap
    /// round it, sewn after it.
    #[test]
    fn a_shape_around_with_the_design_cut_out_is_a_band_sewn_after_it() {
        let mut d = doc(ART);
        let made = d.add_shape_around(&[0], 50.0, Some(20.0), None).unwrap();
        assert_eq!(names(&d), ["leaf", "around_leaf", "dot"]);
        assert_ne!(d.shapes[made].params.kind, Some(Kind::Applique), "an ordinary fill");
        assert_eq!(rings(&d, "around_leaf").len(), 2, "an outline and a hole");
        assert!(all_near(past(&d, "around_leaf", "leaf"), 5.0), "{:?}", past(&d, "around_leaf", "leaf"));
        let a = &d.arounds(&[named(&d, "around_leaf")])[0];
        assert_eq!((a.by, a.gap, a.linked), (50.0, Some(20.0), true));
        // The hole is 2 mm out from the leaf.
        let hole = &rings(&d, "around_leaf")[1];
        let mut b = Bounds::empty();
        hole.iter().for_each(|&p| b.add(p));
        let n = bounds(&d, "leaf");
        assert!(((n.min.x - b.min.x) / 10.0 - 2.0).abs() < 0.08, "{:?} {:?}", b, n);
        // Filled, then cut out again; a gap past the edge takes it out.
        let i = named(&d, "around_leaf");
        assert_eq!(d.set_around_gap(&[i], None).unwrap(), 1);
        assert_eq!(rings(&d, "around_leaf").len(), 1);
        d.set_around_gap(&[i], Some(80.0)).unwrap();
        let a = &d.arounds(&[named(&d, "around_leaf")])[0];
        assert_eq!((a.by, a.gap), (81.0, Some(80.0)));
        assert_eq!(rings(&d, "around_leaf").len(), 2);
        // The distance down to it: it stays 0.1 mm past it.
        d.set_around(&[i], 10.0).unwrap();
        let a = &d.arounds(&[named(&d, "around_leaf")])[0];
        assert_eq!((a.by, a.gap), (81.0, Some(80.0)));
        d.set_around_gap(&[i], Some(20.0)).unwrap();
        d.set_around(&[i], 50.0).unwrap();
        // A gap less than 0.1 mm from the distance, or below 0: nothing made.
        assert!(d.add_shape_around(&[2], 30.0, Some(29.5), None).is_err());
        assert!(d.add_shape_around(&[2], 30.0, Some(-1.0), None).is_err());
        assert!(d.add_shape_around(&[2], f64::INFINITY, None, None).is_err());
        // Around a shape that's around something: it follows that one.
        d.add_shape_around(&[named(&d, "around_leaf")], 30.0, None, Some(Kind::Applique)).unwrap();
        let s = named(&d, "around_leaf");
        let outer = named(&d, "around_leaf_patch");
        assert_eq!(d.linked_to(&[outer]), [(outer, vec![s])]);
    }

    #[test]
    fn unlinked_or_with_its_design_gone_it_stays_as_it_was() {
        let mut d = doc(ART);
        d.add_shape_around(&[0, 1], 30.0, Some(10.0), None).unwrap();
        let was = bounds(&d, "around_leaf");
        // Its design deleted: it stays where it was.
        let mut gone = d.clone();
        gone.delete_many(&[named(&gone, "leaf"), named(&gone, "dot")]).unwrap();
        let b = bounds(&gone, "around_leaf");
        assert!((b.min.x - was.min.x).abs() < 0.1 && (b.max.y - was.max.y).abs() < 0.1);
        assert!(gone.arounds(&[named(&gone, "around_leaf")]).is_empty());
        assert_eq!(gone.linked_to(&[named(&gone, "around_leaf")]), [(named(&gone, "around_leaf"), vec![])]);
        // Unlinked, the design moves without it.
        let i = named(&d, "around_leaf");
        assert_eq!(d.linked_to(&[i]), [(i, vec![named(&d, "leaf"), named(&d, "dot")])]);
        assert_eq!(d.unlink(&[i]).unwrap(), 1);
        assert!(d.linked_ids().is_empty());
        let both = [named(&d, "leaf"), named(&d, "dot")];
        d.transform(&both, [1.0, 0.0, 0.0, 1.0, 100.0, 0.0]).unwrap();
        let b = bounds(&d, "around_leaf");
        assert!((b.min.x - was.min.x).abs() < 0.1, "stayed where it was");
        assert_eq!(rings(&d, "around_leaf").len(), 2, "with its hole");
    }

    #[test]
    fn copied_with_its_design_it_follows_the_copy_and_alone_it_isnt_linked() {
        let mut d = doc(ART);
        let shape = d.add_shape_around(&[0], 30.0, Some(10.0), None).unwrap();
        let leaf = named(&d, "leaf");
        let copies = d.duplicate(&[leaf, shape], P::new(300.0, 0.0)).unwrap();
        assert_eq!(copies.len(), 2);
        assert_eq!(d.linked_ids().len(), 2);
        let (copy_leaf, copy_shape) = (copies[0].min(copies[1]), copies[0].max(copies[1]));
        let (copy_leaf, copy_shape) = if d.linked_to(&[copy_leaf]).is_empty() {
            (copy_leaf, copy_shape)
        } else {
            (copy_shape, copy_leaf)
        };
        assert_eq!(d.linked_to(&[copy_shape]), [(copy_shape, vec![copy_leaf])]);
        let shape = named(&d, "around_leaf");
        assert_eq!(d.linked_to(&[shape]), [(shape, vec![named(&d, "leaf")])]);
        // The shape alone: a copy that stays where it's put.
        let n = d.linked_ids().len();
        let alone = d.duplicate(&[shape], P::new(0.0, 300.0)).unwrap();
        assert_eq!(d.linked_ids().len(), n);
        assert!(d.linked_to(&alone).is_empty());
    }

    /// An appliqué around a shape that's around the design: moved, the
    /// design takes both with it, each as far from the one inside it.
    #[test]
    fn a_chain_of_shapes_around_shapes_follows_the_design() {
        let mut d = doc(ART);
        let shape = d.add_shape_around(&[0], 30.0, None, None).unwrap();
        d.add_shape_around(&[shape], 20.0, None, Some(Kind::Applique)).unwrap();
        let x = |d: &Document, name: &str| bounds(d, name).min.x;
        let was = (x(&d, "leaf"), x(&d, "around_leaf"), x(&d, "around_leaf_patch"));
        assert!((was.0 - was.1 - 30.0).abs() < 0.5 && (was.1 - was.2 - 20.0).abs() < 0.5, "{was:?}");
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, 100.0, 0.0]).unwrap();
        let now = (x(&d, "leaf"), x(&d, "around_leaf"), x(&d, "around_leaf_patch"));
        assert!((now.0 - was.0 - 100.0).abs() < 0.5, "{now:?}");
        assert!((now.1 - was.1 - 100.0).abs() < 0.5 && (now.2 - was.2 - 100.0).abs() < 0.5, "{now:?} {was:?}");
        // Too deep a chain: refused.
        let mut last = named(&d, "around_leaf_patch");
        for _ in 0..DEEPEST - 2 {
            last = d.add_shape_around(&[last], 10.0, None, None).unwrap();
        }
        assert!(d.add_shape_around(&[last], 10.0, None, None).is_err());
    }

    /// An object that's gone leaves its key in the link of the shape that was
    /// around it: the next object to get one gets another, or that shape
    /// would go to it.
    #[test]
    fn a_shape_whose_design_is_gone_doesnt_go_to_the_next_one() {
        let mut d = doc(ART);
        d.add_shape_around(&[0], 30.0, None, None).unwrap();
        let was = bounds(&d, "around_leaf");
        d.delete_many(&[named(&d, "leaf")]).unwrap();
        let mut pasted = d.clone();
        d.add_shape_around(&[named(&d, "dot")], 20.0, None, None).unwrap();
        let stayed = |d: &Document| {
            let b = bounds(d, "around_leaf");
            (b.min.x - was.min.x).abs() < 0.1 && (b.max.x - was.max.x).abs() < 0.1
        };
        assert!(stayed(&d), "{:?} {was:?}", bounds(&d, "around_leaf"));
        let i = named(&d, "around_leaf");
        assert_eq!(d.linked_to(&[i]), [(i, vec![])]);
        // Nor to an object pasted from another document, with a key there.
        let mut other = doc(r##"<rect id="star_fill" x="5" y="5" width="6" height="6" fill="#00aa00"/>"##);
        other.add_shape_around(&[0], 20.0, None, None).unwrap();
        let star = other.copy(&[named(&other, "star")]).unwrap();
        pasted.paste(&star, P::new(0.0, 0.0)).unwrap();
        assert!(stayed(&pasted), "{:?} {was:?}", bounds(&pasted, "around_leaf"));
    }

    /// Lettering retyped, resized or bent has its shape around it still, as
    /// it's typed and in a file that's read whole each time.
    #[test]
    fn a_shape_around_lettering_follows_it_retyped() {
        for style in ["", "<style>.z{fill:#000}</style>"] {
            let mut d = doc(style);
            let spec = TextSpec { text: "Ann".into(), size_mm: 10.0, ..Default::default() };
            let text = d.add_lettering(&spec, (40.0, 40.0)).unwrap();
            d.add_applique_around(&[text], 30.0).unwrap();
            let snug = |d: &Document, what: &str| {
                let p = past(d, "text_Ann_patch", "text_Ann");
                assert!(p.iter().all(|v| (v - 3.0).abs() < 0.3), "{what}: {p:?}");
                assert_eq!(distance(d, "text_Ann_patch"), Some(3.0), "{what}");
            };
            snug(&d, "as added");
            for (text, arc_mm) in [("Annabel", 0.0), ("A <text & more", 0.0), ("Annabel", 40.0), ("Bo", 0.0)] {
                let i = named(&d, "text_Ann");
                let mut spec = d.lettering(i).unwrap();
                (spec.text, spec.arc_mm) = (text.into(), arc_mm);
                d.set_lettering(i, &spec).unwrap();
                snug(&d, text);
            }
            let i = named(&d, "text_Ann");
            d.transform(&[i], [1.5, 0.0, 0.0, 1.5, 0.0, 0.0]).unwrap();
            snug(&d, "resized");
        }
    }

    /// The bounds of all but `piece`, which it's `mm` past on every side.
    fn snug(d: &Document, piece: &str, mm: f64, what: &str) {
        let mut n = Bounds::empty();
        for i in (0..d.shapes.len()).filter(|&i| d.name_of(i) != piece) {
            let rings = super::super::cut::column_outline(&d.shapes[i]).unwrap_or_else(|| d.area(i).0);
            rings.iter().flatten().for_each(|&p| n.add(p));
        }
        let p = bounds(d, piece);
        let past = [n.min.x - p.min.x, n.min.y - p.min.y, p.max.x - n.max.x, p.max.y - n.max.y].map(|v| v / 10.0);
        assert!(past.iter().all(|v| (v - mm).abs() < 0.2), "{what}: {past:?}");
    }

    /// After an edit to what `piece` is around: as far past what there is
    /// now as it was, still when one end of that's moved away, and in a
    /// file saved and opened.
    fn still_around(d: &Document, piece: &str, mm: f64, what: &str) {
        assert_eq!(distance(d, piece), Some(mm), "{what}");
        snug(d, piece, mm, what);
        let i = named(d, piece);
        let around = d.linked_to(&[i]).remove(0).1;
        assert_eq!(around.len(), d.shapes.len() - 1, "{what}: {around:?} of {:?}", names(d));
        for &j in &around {
            let mut moved = d.clone();
            moved.transform(&[j], [1.0, 0.0, 0.0, 1.0, 150.0, 40.0]).unwrap();
            snug(&moved, piece, mm, &format!("{what}, {} moved", d.name_of(j)));
        }
        let again = Document::from_svg(&d.clone().to_svg().unwrap(), "t", None).unwrap();
        snug(&again, piece, mm, &format!("{what}, opened again"));
        assert_eq!(again.linked_to(&[named(&again, piece)])[0].1.len(), around.len(), "{what}, opened again");
    }

    fn band(x: f64) -> Polyline {
        vec![P::new(x - 5.0, -900.0), P::new(x + 5.0, -900.0), P::new(x + 5.0, 900.0), P::new(x - 5.0, 900.0)]
    }

    const LEAF: &str = r##"<rect id="leaf_fill" x="22" y="22" width="30" height="8" fill="#336699"/>"##;

    /// Erased in two, a shape's pieces have what was around it around them
    /// both; a line's and a satin column's too, and the Knife's.
    #[test]
    fn a_shape_around_one_erased_in_two_is_around_both() {
        let line = r##"<path id="leaf_run" d="M20 40H60" fill="none" stroke="#336699" stroke-width="0.4"/>"##;
        let column = r##"<path id="leaf_satin_rails=1/2" d="M20 20H60M20 26H60M30 17V29M50 17V29" fill="none" stroke="#336699" stroke-width="0.2"/>"##;
        for (what, body) in [("a fill", LEAF), ("a line", line), ("a column", column)] {
            let mut d = doc(body);
            d.add_shape_around(&[0], 30.0, None, None).unwrap();
            snug(&d, "around_leaf", 3.0, what);
            let leaf = named(&d, "leaf");
            let mid = d.shapes.iter().find_map(|s| match &s.geometry {
                Geometry::Stroke { lines, .. } => Some((lines[0].0[0].x + lines[0].0.last().unwrap().x) / 2.0),
                _ => None,
            });
            let x = mid.unwrap_or_else(|| bounds(&d, "leaf").center().x);
            let band = band(x);
            let under = |p: P| (p.x - x).abs() <= 5.0;
            let mut cut = d.clone();
            let out = d.erase(&[leaf], &[band], &under, 5.0).unwrap();
            // (A running stitch with a gap in it is one object still.)
            let n = if what == "a line" { 1 } else { 2 };
            assert_eq!((out.objects.len(), d.shapes.len()), (n, n + 1), "{what}: {:?}", names(&d));
            still_around(&d, "around_leaf", 3.0, what);
            if what == "a fill" {
                cut.knife(&[leaf], &[P::new(x, -900.0), P::new(x, 900.0)]).unwrap();
                still_around(&cut, "around_leaf", 3.0, "the Knife");
            }
        }
    }

    /// Broken into columns, its outline an object of its own by then: around
    /// all of it, and no further out for the columns' rungs.
    #[test]
    fn a_shape_around_a_satin_broken_into_columns_is_around_them() {
        let bent = r##"<path id="leaf_satin" d="M10 10H60V19H19V60H10Z" fill="#336699"/>"##;
        let plain = LEAF.replace("leaf_fill", "leaf_satin");
        let outlined = plain.replace("/>", " stroke=\"#aa0000\" stroke-width=\"1\"/>");
        for (what, body) in [("bent", bent), ("plain", &plain), ("outlined", &outlined)] {
            let mut d = doc(body);
            d.add_shape_around(&[0], 30.0, None, None).unwrap();
            let was = bounds(&d, "around_leaf");
            let made = d.break_into_columns(&[named(&d, "leaf")]).unwrap();
            assert!(!made.is_empty());
            let now = bounds(&d, "around_leaf");
            let off = (now.min - was.min).len().max((now.max - was.max).len());
            assert!(off < 1.5, "{what}: {was:?} {now:?}");
            still_around(&d, "around_leaf", 3.0, what);
        }
    }

    /// A ripple is one solid object: what's around it is around the area
    /// its rows are sewn over, not round each of its two lines, whatever
    /// the lines are like. A plain line again, it's round the lines.
    #[test]
    fn a_shape_around_a_ripple_is_around_the_whole_of_it() {
        for (what, lines) in [
            ("apart", "M20 20H60M20 50H60"),
            ("drawn opposite ways", "M20 20H60M60 50H20"),
            ("curved", "M20 25C30 10 50 10 60 25M20 50C30 60 50 40 60 50"),
            ("crossing", "M20 20L60 50M20 50L60 20"),
            ("one bent far more", "M20 20H60M20 50L35 50L40 25L45 50L60 50"),
        ] {
            let body = format!(r##"<path id="leaf_ripple" d="{lines}" fill="none" stroke="#336699" stroke-width="0.3"/>"##);
            for applique in [false, true] {
                let mut d = doc(&body);
                let at = if applique { d.add_applique_around(&[0], 30.0) } else { d.add_shape_around(&[0], 30.0, None, None) }.unwrap();
                let uid = d.shapes[at].uid;
                let rings = |d: &Document| match &d.shapes.iter().find(|s| s.uid == uid).unwrap().geometry {
                    Geometry::Fill { rings, .. } => rings.clone(),
                    _ => panic!("{what}: not a fill"),
                };
                let around = rings(&d);
                assert_eq!(around.len(), 1, "{what}: one solid piece");
                let ripple = d.shapes.iter().find(|s| s.params.kind == Some(Kind::Ripple)).unwrap();
                let rows = crate::design::ripple_path(ripple, &crate::params::FABRICS[0]).unwrap();
                for &p in rows.iter() {
                    assert!(crate::geom::point_inside(&around, FillRule::NonZero, p), "{what}: {p:?} is outside");
                    let near = around[0].iter().zip(around[0].iter().cycle().skip(1)).map(|(&a, &b)| {
                        let t = ((p - a).dot(b - a) / (b - a).dot(b - a).max(1e-9)).clamp(0.0, 1.0);
                        p.dist(a.lerp(b, t))
                    });
                    let near = near.fold(f64::MAX, f64::min);
                    assert!(near > 29.0, "{what}: {near} from the edge");
                }

                let i = d.shapes.iter().position(|s| s.params.kind == Some(Kind::Ripple)).unwrap();
                d.shapes[i].params.kind = Some(Kind::Run);
                assert!(d.links_behind() && d.follow_links().unwrap(), "{what}");
                if what == "apart" {
                    assert_eq!(rings(&d).len(), 2, "round each line");
                }
            }
        }
    }

    /// Cut out for a ripple, the hole is the whole of it.
    #[test]
    fn a_ripple_is_cut_out_whole() {
        let mut d = doc(r##"<path id="leaf_ripple" d="M20 20H60M20 50H60" fill="none" stroke="#336699" stroke-width="0.3"/>"##);
        let at = d.add_shape_around(&[0], 60.0, Some(20.0), None).unwrap();
        let Geometry::Fill { rings, rule } = &d.shapes[at].geometry else { panic!() };
        assert_eq!(rings.len(), 2);
        assert!(!crate::geom::point_inside(rings, *rule, P::new(400.0, 350.0)));
    }

    /// Lettering made outlines, whole or a shape for each letter.
    #[test]
    fn a_shape_around_lettering_is_around_its_outlines() {
        let mut d = doc("");
        let spec = TextSpec { text: "Ann".into(), size_mm: 10.0, ..Default::default() };
        let text = d.add_lettering(&spec, (40.0, 40.0)).unwrap();
        d.add_applique_around(&[text], 30.0).unwrap();
        let mut whole = d.clone();
        whole.expand_lettering(named(&d, "text_Ann")).unwrap();
        assert_eq!(whole.shapes.len(), 2);
        still_around(&whole, "text_Ann_patch", 3.0, "whole");
        d.separate_letters(named(&d, "text_Ann")).unwrap();
        assert_eq!(d.shapes.len(), 4);
        still_around(&d, "text_Ann_patch", 3.0, "by letter");
    }

    /// United, shapes have what was around any one of them around what
    /// they've become; and in two again, around both parts of that. A shape
    /// taken away from another leaves what was around it where it was.
    #[test]
    fn a_shape_around_one_united_with_another_is_around_the_result() {
        let two = format!(r##"{LEAF}<rect id="dot_fill" x="48" y="20" width="12" height="14" fill="#aa0000"/>"##);
        let mut d = doc(&two);
        d.add_shape_around(&[named(&d, "leaf")], 30.0, None, None).unwrap();
        d.add_shape_around(&[named(&d, "dot")], 20.0, None, None).unwrap();
        let minus = d.clone();
        let of = |d: &Document| [named(d, "leaf"), named(d, "dot")];
        d.pathfinder(&of(&d), PathOp::Unite).unwrap();
        let one = d.linked_to(&[named(&d, "around_leaf"), named(&d, "around_dot")]);
        assert_eq!(one[0].1, one[1].1, "both around the one");
        for (piece, other, mm) in [("around_leaf", "around_dot", 3.0), ("around_dot", "around_leaf", 2.0)] {
            let mut d = d.clone();
            d.delete_many(&[named(&d, other)]).unwrap();
            still_around(&d, piece, mm, "united");
            let i = (0..2).find(|&i| d.name_of(i) != piece).unwrap();
            let x = bounds(&d, &d.name_of(i)).center().x;
            d.erase(&[i], &[band(x)], &|_| false, 5.0).unwrap();
            assert_eq!(d.shapes.len(), 3);
            still_around(&d, piece, mm, "united, then in two");
        }
        for (op, left, gone, mm) in [
            (PathOp::MinusFront, "around_leaf", "around_dot", 3.0),
            (PathOp::MinusBack, "around_dot", "around_leaf", 2.0),
        ] {
            let mut d = minus.clone();
            let was = bounds(&d, gone);
            d.pathfinder(&of(&d), op).unwrap();
            assert!(d.linked_to(&[named(&d, gone)])[0].1.is_empty(), "{op:?}");
            assert!((bounds(&d, gone).min - was.min).len() < 0.1, "{op:?}");
            d.delete_many(&[named(&d, gone)]).unwrap();
            still_around(&d, left, mm, &format!("{op:?}"));
        }
    }

    /// United with what's around it, a design is one plain shape, that
    /// follows nothing.
    #[test]
    fn a_design_united_with_the_shape_around_it_follows_nothing() {
        let mut d = doc(LEAF);
        d.add_shape_around(&[0], 30.0, None, None).unwrap();
        let was = bounds(&d, "around_leaf");
        let i = d.pathfinder(&[0, 1], PathOp::Unite).unwrap();
        assert_eq!((d.shapes.len(), d.has_links()), (1, false));
        let name = d.name_of(i);
        assert!((bounds(&d, &name).min - was.min).len() < 0.1);
        d.transform(&[i], [1.0, 0.0, 0.0, 1.0, 50.0, 0.0]).unwrap();
        assert!((bounds(&d, &name).max.x - was.max.x - 50.0).abs() < 0.1);
    }

    /// A shape put around one piece alone follows that one, not the others
    /// it was in one with; copied with its shape, a piece has the copy
    /// around it.
    #[test]
    fn a_shape_around_one_piece_leaves_the_others() {
        let mut d = doc(LEAF);
        d.add_shape_around(&[0], 30.0, None, None).unwrap();
        let x = bounds(&d, "leaf").center().x;
        let left = d.erase(&[named(&d, "leaf")], &[band(x)], &|_| false, 5.0).unwrap().objects[0];
        let id = d.shapes[left].id.clone();
        let made = d.add_shape_around(&[left], 10.0, None, None).unwrap();
        let at = |d: &Document| d.shapes.iter().position(|s| s.id == id).unwrap();
        assert_eq!(d.linked_to(&[made])[0].1, [at(&d)]);
        assert_eq!(d.linked_to(&[named(&d, "around_leaf")])[0].1.len(), 2, "the first around both still");
        let copied = d.copy(&[made, at(&d)]).unwrap();
        let mut other = doc("");
        other.paste(&copied, P::new(0.0, 0.0)).unwrap();
        let i = (0..2).find(|&i| !other.linked_to(&[i]).is_empty()).unwrap();
        assert_eq!(other.linked_to(&[i])[0].1, [1 - i]);
    }

    /// A linked shape in two parts made an object of each: each is its part,
    /// not all of it over again.
    #[test]
    fn a_linked_shape_taken_apart_is_its_parts() {
        let mut d = doc(r##"<rect id="leaf_fill" x="10" y="10" width="10" height="8" fill="#336699"/>
          <rect id="dot_fill" x="60" y="60" width="5" height="5" fill="#aa0000"/>"##);
        let i = d.add_shape_around(&[0, 1], 20.0, None, None).unwrap();
        let whole = bounds(&d, &d.name_of(i));
        let (parts, _) = d.release_compound(&[i]).unwrap();
        assert_eq!((parts.len(), d.has_links()), (2, false));
        for i in parts {
            assert!(bounds(&d, &d.name_of(i)).width() < whole.width() / 2.0);
        }
    }

    /// The distance and the gap set together, both less than the gap there
    /// was: each is what was asked for.
    #[test]
    fn a_distance_and_a_gap_set_together_are_both_as_asked() {
        let mut d = doc(ART);
        d.add_shape_around(&[0], 100.0, Some(80.0), None).unwrap();
        let sizes = |d: &Document| {
            let a = &d.arounds(&[named(d, "around_leaf")])[0];
            (a.by, a.gap)
        };
        let i = named(&d, "around_leaf");
        assert_eq!(d.set_around_and_gap(&[i], 30.0, Some(10.0)).unwrap(), 1);
        assert_eq!(sizes(&d), (30.0, Some(10.0)));
        // (A gap past it still takes it out.)
        d.set_around_and_gap(&[named(&d, "around_leaf")], 30.0, Some(50.0)).unwrap();
        assert_eq!(sizes(&d), (51.0, Some(50.0)));
        d.set_around_and_gap(&[named(&d, "around_leaf")], 20.0, None).unwrap();
        assert_eq!(sizes(&d), (20.0, None));
    }

    /// No gap at all: cut right along the design, and so when it's opened
    /// again; and 0.1 mm past it is as close as its edge can come.
    #[test]
    fn with_no_gap_its_cut_along_the_design_and_reopened_so() {
        let mut d = doc(ART);
        assert!(d.add_shape_around(&[0], 0.5, Some(0.0), None).is_err());
        d.add_shape_around(&[0], 1.0, Some(0.0), None).unwrap();
        assert_eq!(rings(&d, "around_leaf").len(), 2, "an outline and a hole");
        let again = Document::from_svg(&d.xml, "t", None).unwrap();
        let a = &again.arounds(&[named(&again, "around_leaf")])[0];
        assert_eq!((a.by, a.gap, a.linked), (1.0, Some(0.0), true));
        assert!(all_near(past(&again, "around_leaf", "leaf"), 0.1), "{:?}", past(&again, "around_leaf", "leaf"));
    }

    /// A quilt block: a square drawn with a dot on it, the square made the
    /// shape around the dot. It keeps its own edge, the dot's cut out of it
    /// following the dot, and moved or reshaped itself it stays linked.
    #[test]
    fn a_drawn_shape_used_as_a_shape_around_keeps_its_edge_and_follows_the_design() {
        let mut d = doc(r##"<rect id="block_fill" x="5" y="5" width="60" height="60" fill="#336699"/>
          <rect id="dot_fill" x="30" y="30" width="10" height="10" fill="#aa0000"/>
          <rect id="far_fill" x="70" y="70" width="5" height="5" fill="#00aa00"/>"##);
        let (block, dot, far) = (named(&d, "block"), named(&d, "dot"), named(&d, "far"));
        assert_eq!(d.edge_for(&[dot, block]), Some(block));
        assert_eq!(d.edge_for(&[dot]), None, "nothing else");
        assert_eq!(d.edge_for(&[block, dot, far]), None, "far isn't inside it");
        let at = d.use_as_shape_around(&[dot, block], 10.0).unwrap();
        assert_eq!(names(&d), ["block", "dot", "far"], "no new object, nothing moved");
        assert_eq!(at, named(&d, "block"));
        assert_eq!(d.linked_to(&[at]), [(at, vec![named(&d, "dot")])]);
        // (The planner knows it: its rows follow only what it's linked to.)
        assert!(d.shapes[at].linked && !d.shapes[named(&d, "dot")].linked);
        // It stays cut out: filled, it would go around nothing.
        d.set_around_gap(&[at], None).unwrap();
        assert_eq!(rings(&d, "block").len(), 2);
        assert_eq!(d.arounds(&[named(&d, "block")])[0].gap, Some(10.0));
        let hole = |d: &Document| {
            let r = rings(d, "block");
            assert_eq!(r.len(), 2, "its edge and the dot's hole");
            let mut b = Bounds::empty();
            r.iter().min_by(|a, b| boolean::ring_area(a).abs().total_cmp(&boolean::ring_area(b).abs())).unwrap().iter().for_each(|&p| b.add(p));
            b
        };
        let edge = bounds(&d, "block");
        assert!((edge.min.x + 350.0).abs() < 0.5 && (edge.max.x - 250.0).abs() < 0.5, "{edge:?}");
        let h = hole(&d);
        assert!((h.min.x + 110.0).abs() < 0.5 && (h.max.x - 10.0).abs() < 0.5, "1 mm round the dot: {h:?}");
        let a = &d.arounds(&[at])[0];
        assert!(a.edge.is_some() && a.gap == Some(10.0));
        // The dot moved: the hole goes with it, the edge stays.
        let dot = named(&d, "dot");
        d.transform(&[dot], [1.0, 0.0, 0.0, 1.0, 100.0, 50.0]).unwrap();
        assert!((hole(&d).min.x + 10.0).abs() < 0.5 && (bounds(&d, "block").min.x + 350.0).abs() < 0.5);
        // The block moved: its edge goes, the hole stays round the dot.
        let block = named(&d, "block");
        d.transform(&[block], [1.0, 0.0, 0.0, 1.0, -20.0, 0.0]).unwrap();
        assert!((bounds(&d, "block").min.x + 370.0).abs() < 0.5 && (hole(&d).min.x + 10.0).abs() < 0.5);
        // Reshaped by hand: still linked, the hole cut again.
        let block = named(&d, "block");
        let mut path = d.edit_path(block).unwrap();
        path.truncate(1);
        let bigger = bezier::transform(&path, [1.0, 0.0, 0.0, 1.1, 0.0, 0.0]);
        d.set_path(block, &bigger).unwrap();
        assert_eq!(d.linked_ids().len(), 1, "still linked");
        assert!((hole(&d).min.x + 10.0).abs() < 0.5);
        assert!(bounds(&d, "block").max.y > 260.0, "{:?}", bounds(&d, "block"));
        // Saved and opened again, the same.
        let again = Document::from_svg(&d.xml, "t", None).unwrap();
        assert_eq!(rings(&again, "block").len(), 2);
        // No distance to set, and it stays cut out.
        let block = named(&d, "block");
        assert_eq!(d.set_around(&[block], 50.0).unwrap(), 1);
        assert!((bounds(&d, "block").min.x + 370.0).abs() < 0.5, "the edge is its own");
        d.set_around_gap(&[block], None).unwrap();
        assert_eq!(rings(&d, "block").len(), 2);
        d.set_around_gap(&[block], Some(0.0)).unwrap();
        assert_eq!(rings(&d, "block").len(), 2);
        // The dot pushed half off it: cut where they meet.
        let dot = named(&d, "dot");
        d.transform(&[dot], [1.0, 0.0, 0.0, 1.0, 0.0, 300.0]).unwrap();
        assert!(!rings(&d, "block").is_empty());
        // Unlinked, it's the block it was drawn as, reshaped, and the dot
        // isn't cut out of it.
        let block = named(&d, "block");
        d.unlink(&[block]).unwrap();
        assert!(d.linked_ids().is_empty());
        assert!(!d.shapes[named(&d, "block")].linked);
        assert_eq!(rings(&d, "block").len(), 1);
        assert!(bounds(&d, "block").max.y > 260.0, "as reshaped");
    }

    #[test]
    fn a_drawn_shape_with_a_hole_of_its_own_keeps_it() {
        // A block with a 10 mm hole near a corner, and a dot to go around.
        let mut d = doc(r##"<path id="block_fill" fill-rule="evenodd" fill="#336699"
            d="M5 5 H65 V65 H5 Z M50 50 H60 V60 H50 Z"/>
          <rect id="dot_fill" x="20" y="20" width="10" height="10" fill="#aa0000"/>"##);
        let (block, dot) = (named(&d, "block"), named(&d, "dot"));
        let at = d.use_as_shape_around(&[block, dot], 10.0).unwrap();
        assert_eq!(at, named(&d, "block"));
        assert_eq!(rings(&d, "block").len(), 3, "its edge, its own hole and the dot's");
        let again = Document::from_svg(&d.xml, "t", None).unwrap();
        assert_eq!(rings(&again, "block").len(), 3, "saved");
        // Reshaped by hand, with every ring as it's shown: still its own
        // hole, the dot's cut again once.
        let block = named(&d, "block");
        let path = d.edit_path(block).unwrap();
        let wider = bezier::transform(&path, [1.05, 0.0, 0.0, 1.0, 0.0, 0.0]);
        d.set_path(block, &wider).unwrap();
        assert_eq!(d.linked_ids().len(), 1, "still linked");
        assert_eq!(rings(&d, "block").len(), 3);
        // The dot moved: its hole goes, the block's own stays.
        let dot = named(&d, "dot");
        d.transform(&[dot], [1.0, 0.0, 0.0, 1.0, 0.0, 100.0]).unwrap();
        assert_eq!(rings(&d, "block").len(), 3);
        // Unlinked: its own hole, not the dot's.
        let block = named(&d, "block");
        d.unlink(&[block]).unwrap();
        assert_eq!(rings(&d, "block").len(), 2);
    }

    /// Its design over its edge, and a corner of it moved by hand: what was
    /// cut out of the edge isn't part of how it's drawn.
    #[test]
    fn a_bite_out_of_a_drawn_shapes_edge_isnt_kept_when_its_reshaped() {
        for unit in [1.0, 10.0] {
            // (In mm, and in a file drawn ten times the size.)
            let body = format!(
                r##"<g transform="scale({})"><rect id="block_fill" x="{}" y="{}" width="{}" height="{}" fill="#336699"/>
                <rect id="dot_fill" x="{}" y="{}" width="{}" height="{}" fill="#aa0000"/></g>"##,
                1.0 / unit, 10.0 * unit, 10.0 * unit, 40.0 * unit, 40.0 * unit, 25.0 * unit, 25.0 * unit, 10.0 * unit, 10.0 * unit,
            );
            let mut d = doc(&body);
            let all = [named(&d, "block"), named(&d, "dot")];
            d.use_as_shape_around(&all, 10.0).unwrap();
            let by = |d: &mut Document, x: f64| {
                let dot = named(d, "dot");
                d.transform(&[dot], [1.0, 0.0, 0.0, 1.0, x, 0.0]).unwrap();
            };
            // The dot half over the right edge: a notch in it.
            by(&mut d, 200.0);
            let notched = d.edit_path(named(&d, "block")).unwrap();
            assert_eq!((notched.len(), rings(&d, "block").len()), (1, 1), "one outline");
            assert!(notched[0].anchors.len() > 4);
            // Its bottom left corner pulled 5 mm out.
            let b = bounds(&d, "block");
            let mut path = notched.clone();
            let corner = path[0].anchors.iter_mut().find(|a| a.p.dist(P::new(b.min.x, b.max.y)) < 1.0).unwrap();
            *corner = crate::bezier::Anchor::corner(corner.p + P::new(-50.0, 50.0));
            let block = named(&d, "block");
            d.set_path(block, &path).unwrap();
            assert_eq!(d.linked_ids().len(), 1);
            // The dot back in the middle: the edge is whole.
            by(&mut d, -200.0);
            let r = rings(&d, "block");
            assert_eq!(r.len(), 2, "the edge and the dot's hole");
            let outer = r.iter().max_by(|a, b| boolean::ring_area(a).abs().total_cmp(&boolean::ring_area(b).abs())).unwrap();
            // (40 × 40 mm, and two triangles 5 mm high on its left and its
            // bottom.)
            let area = boolean::ring_area(outer).abs() / 100.0;
            assert!((area - 1800.0).abs() < 4.0, "{unit}: {area}");
            assert!((bounds(&d, "block").max.x - b.max.x).abs() < 0.5);
        }
    }

    /// The edge of a drawn shape is as it was drawn, whatever the file's
    /// units: a circle's a circle.
    #[test]
    fn a_drawn_circle_used_as_a_shape_around_stays_round() {
        let mut d = doc(r##"<circle id="block_fill" cx="40" cy="40" r="30" fill="#336699"/>
          <rect id="dot_fill" x="35" y="35" width="10" height="10" fill="#aa0000"/>"##);
        let round = |d: &Document| {
            let r = rings(d, "block");
            let outer = r.iter().max_by(|a, b| boolean::ring_area(a).abs().total_cmp(&boolean::ring_area(b).abs())).unwrap();
            let mut b = Bounds::empty();
            outer.iter().for_each(|&p| b.add(p));
            let (lo, hi) = outer.iter().map(|p| p.dist(b.center()) / 10.0).fold((f64::MAX, 0.0f64), |(lo, hi), r| (lo.min(r), hi.max(r)));
            assert!(lo > 29.9 && hi < 30.1, "{lo} to {hi} mm");
        };
        let all = [named(&d, "block"), named(&d, "dot")];
        d.use_as_shape_around(&all, 10.0).unwrap();
        round(&d);
        // Written again by hand, as it is.
        for _ in 0..5 {
            let block = named(&d, "block");
            let path = d.edit_path(block).unwrap();
            d.set_path(block, &path).unwrap();
        }
        assert_eq!(rings(&d, "block").len(), 2);
        round(&d);
    }

    /// Used around something else, it's from its own outline, not from what
    /// was left of it round the first.
    #[test]
    fn a_drawn_shape_used_again_goes_round_the_other_object_only() {
        let mut d = doc(r##"<rect id="block_fill" x="5" y="5" width="60" height="60" fill="#336699"/>
          <rect id="dot_fill" x="15" y="15" width="10" height="10" fill="#aa0000"/>
          <rect id="far_fill" x="45" y="45" width="10" height="10" fill="#00aa00"/>"##);
        for name in ["dot", "far"] {
            let both = [named(&d, "block"), named(&d, name)];
            d.use_as_shape_around(&both, 10.0).unwrap();
            assert_eq!(rings(&d, "block").len(), 2, "round {name}");
        }
        assert_eq!(d.linked_to(&[named(&d, "block")])[0].1, [named(&d, "far")]);
    }

    #[test]
    fn a_hole_cut_round_the_objects_by_hand_goes_with_them() {
        // The dot already cut out of the block (as Minus Front leaves it).
        let mut d = doc(r##"<path id="block_fill" fill-rule="evenodd" fill="#336699"
            d="M5 5 H65 V65 H5 Z M20 20 H30 V30 H20 Z"/>
          <rect id="dot_fill" x="20" y="20" width="10" height="10" fill="#aa0000"/>"##);
        let (block, dot) = (named(&d, "block"), named(&d, "dot"));
        d.use_as_shape_around(&[block, dot], 10.0).unwrap();
        assert_eq!(rings(&d, "block").len(), 2, "one hole, round the dot");
        let dot = named(&d, "dot");
        d.transform(&[dot], [1.0, 0.0, 0.0, 1.0, 200.0, 200.0]).unwrap();
        assert_eq!(rings(&d, "block").len(), 2, "nothing left where it was");
    }

    /// The objects a drawn shape goes around erased in two, united with
    /// another or outlined: it goes around what they've become, its own
    /// edge as drawn, and stays cut out.
    #[test]
    fn a_drawn_shape_around_stays_linked_when_its_objects_are_edited() {
        let line = r##"<path id="leaf_run" d="M22 40H52" fill="none" stroke="#336699" stroke-width="2"/>"##;
        let block = r##"<rect id="block_fill" x="5" y="5" width="60" height="60" fill="#226622"/>"##;
        let dot = r##"<rect id="dot_fill" x="40" y="20" width="10" height="14" fill="#aa0000"/>"##;
        let drawn = |body: &str| {
            let mut d = doc(&format!("{block}{body}"));
            let all: Vec<usize> = (0..d.shapes.len()).collect();
            d.use_as_shape_around(&all, 10.0).unwrap();
            let edge = bounds(&d, "block");
            (d, edge)
        };
        let check = |d: &Document, edge: Bounds, n: usize, what: &str| {
            let block = named(d, "block");
            let around = d.linked_to(&[block]).remove(0).1;
            assert_eq!(around.len(), n, "{what}: {:?}", names(d));
            assert_eq!(around.len(), d.shapes.len() - 1, "{what}: around all the rest");
            assert!(d.shapes[block].linked, "{what}");
            assert!(rings(d, "block").len() >= 2, "{what}: still cut out");
            let now = bounds(d, "block");
            assert!((now.min - edge.min).len() < 0.5 && (now.max - edge.max).len() < 0.5, "{what}: {now:?}");
            let again = Document::from_svg(&d.xml, "t", None).unwrap();
            assert_eq!(again.linked_to(&[named(&again, "block")])[0].1.len(), n, "{what}, opened again");
        };
        // Erased in two.
        let (mut d, edge) = drawn(LEAF);
        let x = bounds(&d, "leaf").center().x;
        let out = d.erase(&[named(&d, "leaf")], &[band(x)], &|_| false, 5.0).unwrap();
        assert_eq!(out.objects.len(), 2);
        check(&d, edge, 2, "erased in two");
        // United with another.
        let (mut d, edge) = drawn(&format!("{LEAF}{dot}"));
        d.pathfinder(&[named(&d, "leaf"), named(&d, "dot")], PathOp::Unite).unwrap();
        check(&d, edge, 1, "united");
        // A line outlined.
        let (mut d, edge) = drawn(line);
        let made = d.outline_stroke(&[named(&d, "leaf")]).unwrap();
        assert_eq!(made.len(), 1);
        assert!(!matches!(d.shapes[made[0]].geometry, Geometry::Stroke { .. }));
        check(&d, edge, 1, "outlined");
        // Distance and gap set together, gap none: it has no distance, and
        // stays cut out.
        let block = named(&d, "block");
        d.set_around_and_gap(&[block], 50.0, None).unwrap();
        assert_eq!(d.arounds(&[named(&d, "block")])[0].gap, Some(10.0));
        check(&d, edge, 1, "gap none");
        let block = named(&d, "block");
        d.set_around_and_gap(&[block], 50.0, Some(20.0)).unwrap();
        assert_eq!(d.arounds(&[named(&d, "block")])[0].gap, Some(20.0));
        check(&d, edge, 1, "gap 2 mm");
    }

    /// Only a shape Add Appliqué Around made is an appliqué's around: one
    /// Add Shape Around made is a shape around whatever it's sewn as. Saved and opened again, the same; one saved
    /// before that was written is an appliqué's if it's a filled appliqué.
    #[test]
    fn only_add_applique_around_makes_an_appliques_around() {
        use crate::params::Kind;
        let applique = |d: &Document, name: &str| d.arounds(&[named(d, name)])[0].applique;
        let sew = |d: &mut Document, name: &str, kind: Option<Kind>| {
            let i = named(d, name);
            d.shapes[i].params.kind = kind;
        };
        let mut d = doc(LEAF);
        d.add_applique_around(&[0], 30.0).unwrap();
        assert!(applique(&d, "leaf_patch"));
        sew(&mut d, "leaf_patch", Some(Kind::Fill));
        assert!(applique(&d, "leaf_patch"), "sewn as a fill, made so");
        sew(&mut d, "leaf_patch", Some(Kind::Applique));
        let again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        assert!(applique(&again, "leaf_patch"), "opened again");
        d.set_around_and_gap(&[named(&d, "leaf_patch")], 40.0, None).unwrap();
        assert!(applique(&d, "leaf_patch"), "moved out");
        for gap in [None, Some(10.0)] {
            let mut d = doc(LEAF);
            d.add_shape_around(&[0], 30.0, gap, None).unwrap();
            sew(&mut d, "around_leaf", Some(Kind::Applique));
            assert!(!applique(&d, "around_leaf"), "{gap:?}");
            let again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
            assert!(!applique(&again, "around_leaf"), "{gap:?}, opened again");
            assert_eq!(again.arounds(&[named(&again, "around_leaf")])[0].gap, gap);
        }
        // Saved before: a filled appliqué is one, a cut-out one isn't.
        for (gap, was) in [("-", true), ("10", false)] {
            let mut d = doc(LEAF);
            d.add_shape_around(&[0], 30.0, None, Some(Kind::Applique)).unwrap();
            let svg = d.to_svg().unwrap().replace(";-;applique\"", &format!(";{gap}\""));
            assert!(!svg.contains(";applique"));
            let old = Document::from_svg(&svg, "t", None).unwrap();
            assert_eq!(applique(&old, "leaf_patch"), was, "{gap}");
        }
    }


    #[test]
    fn background_links_follow_only_the_chosen_layers_through_edits_and_reopen() {
        let mut d = doc(ART);
        d.settings.set_hoop(crate::hoop::Hoop::rect(100.0, 100.0), None);
        d.transform(&[0], [1.0, 0.0, 0.0, 1.0, -250.0, 0.0]).unwrap();
        assert_eq!(d.background_linked(0), None);
        let bg = d.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
        let leaf = named(&d, "leaf");
        let dot = named(&d, "dot");
        assert!(d.xml.contains("*;hoop;"));
        assert_eq!(d.background_linked(bg), None);
        assert_eq!(d.linked_to(&[bg]), [(bg, vec![leaf, dot])]);
        assert_eq!(rings(&d, "Background").len(), 3);
        d.set_background_linked(leaf, false).unwrap();
        assert_eq!(d.linked_to(&[bg]), [(bg, vec![dot])]);
        assert_eq!(rings(&d, "Background").len(), 2);
        assert_eq!(d.shapes[bg].echo_holes.as_ref().unwrap().len(), 1);
        let path = rings(&d, "Background");
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, 30.0, 0.0]).unwrap();
        assert_eq!(rings(&d, "Background"), path);
        d.rename(leaf, "renamed").unwrap();
        d.set_background_margin(&[bg], 70.0).unwrap();
        d.set_around_gap(&[bg], Some(15.0)).unwrap();
        let mut d = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        let leaf = named(&d, "renamed");
        let dot = named(&d, "dot");
        assert_eq!(d.background_linked(leaf), Some(false));
        assert_eq!(d.background_linked(dot), Some(true));
        assert_eq!(rings(&d, "Background").len(), 2);
        d.shapes[leaf].params.hide = Some(true);
        d.set_background_linked(dot, false).unwrap();
        d.shapes[leaf].params.hide = None;
        d.sync().unwrap();
        assert_eq!(d.linked_to(&[bg]), [(bg, vec![])]);
        assert_eq!(rings(&d, "Background").len(), 1);
        let copy = d.duplicate(&[leaf], P::new(50.0, 0.0)).unwrap()[0];
        assert_eq!(d.background_linked(copy), Some(true), "new layers follow by default");
        let leaf = named(&d, "renamed");
        d.set_background_linked(leaf, true).unwrap();
        assert_eq!(d.background_linked(leaf), Some(true));
        assert_eq!(d.background_linked(named(&d, "dot")), Some(false));
        d.unlink(&[bg]).unwrap();
        assert_eq!(d.background_linked(leaf), None);
    }

    #[test]
    fn background_links_end_with_the_background_and_a_new_one_starts_fresh() {
        let mut d = doc(ART);
        let bg = d.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
        d.set_background_linked(named(&d, "leaf"), false).unwrap();
        d.delete(bg).unwrap();
        assert_eq!(d.background_linked(named(&d, "leaf")), None);
        assert_eq!(d.background_linked(named(&d, "dot")), None);
        let bg = d.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
        assert_eq!(d.linked_to(&[bg]), [(bg, vec![1, 2])]);
        d.shapes[bg].params.lock = Some(true);
        assert!(d.set_background_linked(1, false).is_err());
        assert_eq!(d.background_linked(1), Some(true));
    }

    #[test]
    fn background_links_keep_a_fill_and_its_outline_independent() {
        let mut d = doc(r##"<rect id="tile_fill_stroke.run" x="22" y="22" width="20" height="16"
            fill="#336699" stroke="#220000" stroke-width="0.8"/>"##);
        let bg = d.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
        assert_eq!(d.shapes.len(), 3);
        let outline = d.shapes.iter().position(|s| s.part == svg::Part::Stroke).unwrap();
        let fill = (1..3).find(|&i| i != outline).unwrap();
        assert_eq!(d.shapes[fill].id, d.shapes[outline].id);
        d.set_background_linked(outline, false).unwrap();
        assert_eq!(d.linked_to(&[bg]), [(bg, vec![fill])]);
        d.set_background_linked(fill, false).unwrap();
        d.set_background_linked(outline, true).unwrap();
        assert_eq!(d.linked_to(&[bg]), [(bg, vec![outline])]);
        d.set_background_linked(fill, true).unwrap();
        assert!(d.xml.contains("*;hoop;"));
    }

    #[test]
    fn background_links_reconnect_one_piece_of_a_split_layer() {
        let mut d = doc(LEAF);
        let bg = d.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
        let leaf = named(&d, "leaf");
        d.set_background_linked(leaf, false).unwrap();
        let x = bounds(&d, "leaf").center().x;
        d.knife(&[leaf], &[P::new(x, -900.0), P::new(x, 900.0)]).unwrap();
        assert_eq!(d.shapes.len(), 3);
        assert_eq!(d.linked_to(&[bg]), [(bg, vec![])]);
        d.set_background_linked(1, true).unwrap();
        assert_eq!(d.linked_to(&[bg]), [(bg, vec![1])]);
        d.add_basting_box(3.0).unwrap();
        assert_eq!(d.background_linked(0), None);
        assert!(d.set_background_linked(0, false).is_err());
    }

    /// One object unlinked: a shape around it and others goes around
    /// the others; with none left it's an ordinary shape. Other shapes
    /// around the object keep it, and a Background closes over it.
    #[test]
    fn an_object_is_unlinked_from_what_goes_around_it() {
        let mut d = doc(ART);
        d.settings.set_hoop(crate::hoop::Hoop::rect(100.0, 100.0), None);
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, -250.0, 0.0]).unwrap();
        let both = [named(&d, "leaf"), named(&d, "dot")];
        d.add_shape_around(&both, 30.0, None, None).unwrap();
        let piece = d.shapes.iter().position(|s| s.linked).unwrap();
        let (uid, name) = (d.shapes[piece].uid, names(&d)[piece].clone());
        let wide = bounds(&d, &name).width();
        // Nothing it's around: nothing's changed.
        assert!(d.unlink_from(&[piece], &[piece]).unwrap());
        assert_eq!(d.linked_to(&[named(&d, &name)])[0].1.len(), 2);
        let (piece, leaf) = (named(&d, &name), named(&d, "leaf"));
        assert!(d.unlink_from(&[piece], &[leaf]).unwrap());
        let at = |d: &Document| d.shapes.iter().position(|s| s.uid == uid).unwrap();
        assert_eq!(d.linked_to(&[at(&d)]), [(at(&d), vec![named(&d, "dot")])]);
        assert!(bounds(&d, &name).width() < wide / 2.0, "round the dot alone");
        assert!(names(&d).contains(&"leaf".to_string()));
        // It follows the dot still, and once opened again.
        let from = bounds(&d, &name).min.x;
        let dot = named(&d, "dot");
        d.transform(&[dot], [1.0, 0.0, 0.0, 1.0, 40.0, 0.0]).unwrap();
        assert!((bounds(&d, &name).min.x - from - 40.0).abs() < 0.5);
        let again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        let there = named(&again, &name);
        assert_eq!(again.linked_to(&[there]), [(there, vec![named(&again, "dot")])]);
        // A Background goes round what's left, the piece among it.
        let bg = d.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
        let uid_bg = d.shapes[bg].uid;
        let leaf = named(&d, "leaf");
        assert!(d.unlink_from(&[bg], &[leaf]).unwrap());
        assert_eq!(d.background_linked(named(&d, "leaf")), Some(false));
        assert_eq!(d.background_linked(named(&d, "dot")), Some(true));
        assert_eq!(d.linked_to(&[at(&d)]).len(), 1, "the piece's own link is as it was");
        // The last one: an ordinary shape, where it is.
        let (piece, dot) = (at(&d), named(&d, "dot"));
        let was = bounds(&d, &name);
        assert!(!d.unlink_from(&[piece], &[dot]).unwrap());
        assert!(d.linked_to(&[at(&d)]).is_empty() && !d.shapes[at(&d)].linked);
        assert!((bounds(&d, &name).min.x - was.min.x).abs() < 0.5);
        assert!(d.shapes.iter().any(|s| s.uid == uid_bg && s.background));
    }

    /// A piece of an object cut in two, unlinked: the other piece isn't,
    /// though they'd one key between them.
    #[test]
    fn one_piece_of_two_is_unlinked_alone() {
        let mut d = doc(LEAF);
        let leaf = named(&d, "leaf");
        d.add_shape_around(&[leaf], 30.0, None, None).unwrap();
        let uid = d.shapes.iter().find(|s| s.linked).unwrap().uid;
        let at = |d: &Document| d.shapes.iter().position(|s| s.uid == uid).unwrap();
        let x = bounds(&d, "leaf").center().x;
        d.knife(&[named(&d, "leaf")], &[P::new(x, -900.0), P::new(x, 900.0)]).unwrap();
        let src = d.linked_to(&[at(&d)])[0].1.clone();
        assert_eq!(src.len(), 2);
        let (gone, stays) = (d.shapes[src[0]].uid, d.shapes[src[1]].uid);
        assert!(d.unlink_from(&[at(&d)], &[src[0]]).unwrap());
        let left: Vec<usize> = d.linked_to(&[at(&d)])[0].1.iter().map(|&i| d.shapes[i].uid).collect();
        assert_eq!(left, [stays]);
        assert!(d.shapes.iter().any(|s| s.uid == gone));
    }

    /// An object deleted, hidden or not sewn leaves no hole in a Background;
    /// with the Background gone there's nothing to draw again.
    #[test]
    fn a_background_closes_over_what_isnt_sewn() {
        use crate::hoop::Hoop;
        let mut d = doc(ART);
        d.settings.set_hoop(Hoop::rect(100.0, 100.0), None);
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, -250.0, 0.0]).unwrap();
        d.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
        assert!(!d.follow_links().unwrap(), "as it was drawn");
        let holes = |d: &Document| rings(d, "Background").len() - 1;
        assert_eq!(holes(&d), 2);
        let leaf = named(&d, "leaf");
        for hidden in [Some(true), None] {
            d.shapes[leaf].params.hide = hidden;
            assert!(d.links_behind() && d.follow_links().unwrap());
            assert_eq!(holes(&d), if hidden.is_some() { 1 } else { 2 });
            assert!(!d.follow_links().unwrap(), "once");
        }
        d.shapes[leaf].params.kind = Some(Kind::Skip);
        assert!(d.follow_links().unwrap());
        assert_eq!(holes(&d), 1, "not sewn");
        d.delete(named(&d, "dot")).unwrap();
        assert!(d.follow_links().unwrap());
        assert_eq!(holes(&d), 0, "all of the hoop");
        // The Background deleted, and another hoop: nothing to do.
        d.delete(named(&d, "Background")).unwrap();
        d.settings.set_hoop(Hoop::rect(200.0, 100.0), None);
        assert!(!d.links_behind() && !d.follow_links().unwrap());
    }

    /// A satin line made wider, or an outline hidden, is followed by what's
    /// around it: at once when asked, and by the plan where it's saved
    /// first.
    #[test]
    fn whats_around_follows_a_width_and_a_hidden_outline() {
        use crate::hoop::Hoop;
        let line = r##"<path id="line_satin" d="M25 50H75" stroke="#000" stroke-width="2" fill="none"/>"##;
        let sq = r##"<path id="sq" d="M40 40h20v20h-20z" fill="#d00" stroke="#00d" stroke-width="6"/>"##;
        for background in [true, false] {
            for (art, wider) in [(line, true), (sq, false)] {
                let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">{art}</svg>"#);
                let mut d = Document::from_svg(&svg, "test", None).unwrap();
                d.settings.set_hoop(Hoop::rect(100.0, 100.0), None);
                let all: Vec<usize> = (0..d.shapes.len()).collect();
                let at = if background { d.add_background(50.0, 30.0) } else { d.add_shape_around(&all, 30.0, None, None) }.unwrap();
                let uid = d.shapes[at].uid;
                let points = |d: &Document| -> Vec<P> {
                    let s = d.shapes.iter().find(|s| s.uid == uid).unwrap();
                    s.geometry.points().copied().collect()
                };
                let was = points(&d);
                assert!(!d.links_behind(), "as it was drawn");
                let line = d.shapes.iter_mut().find(|s| matches!(s.geometry, Geometry::Stroke { .. })).unwrap();
                if wider {
                    line.params.width = Some(12.0);
                } else {
                    line.params.hide = Some(true);
                }
                let (mut saved, rev) = (d.clone(), d.plan_rev());
                assert!(d.links_behind() && d.follow_links().unwrap());
                assert_ne!(points(&d), was);
                assert!(!d.follow_links().unwrap(), "once");
                saved.sync().unwrap();
                assert_eq!(points(&saved), points(&d));
                assert_ne!(saved.plan_rev(), rev);
                // (Nothing it's drawn from has changed.)
                let rev = d.plan_rev();
                d.shapes[0].color = [1, 2, 3];
                d.sync().unwrap();
                assert!(!d.links_behind() && d.plan_rev() == rev);
            }
        }
    }

    /// A saved design's Background goes with it where it's placed, smaller
    /// or larger too, as an ordinary shape. Where there's one already, that
    /// one goes round what's placed.
    /// The room left round an appliqué is from its cover, and round a satin
    /// border from that, however wide they're made and wherever on the edge.
    #[test]
    fn the_gap_is_from_an_appliques_cover_and_a_satin_border() {
        use crate::params::AppliqueCover;
        for kind in [Kind::Applique, Kind::Satin] {
            for background in [false, true] {
                let mut d = doc(r##"<path id="sq" d="M35 35h30v30h-30z" fill="#d00"/>"##);
                d.shapes[0].params.kind = Some(kind);
                d.shapes[0].params.border = (kind == Kind::Satin).then_some(true);
                d.shapes[0].params.width = Some(3.0);
                let uid = d.shapes[0].uid;
                let i = if background { d.add_background(BACKGROUND_MARGIN, 10.0) } else { d.add_shape_around(&[0], 60.0, Some(10.0), None) }.unwrap();
                assert!(d.shapes[i].linked);
                // How far out of the square's edge the hole round it is, mm.
                let hole = |d: &Document| {
                    let s = d.shapes.iter().find(|s| s.linked).unwrap();
                    let svg::Geometry::Fill { rings, .. } = &s.geometry else { panic!() };
                    let wide = |r: &Polyline| {
                        let mut b = Bounds::empty();
                        r.iter().for_each(|&p| b.add(p));
                        b.width()
                    };
                    (rings.iter().map(wide).fold(f64::MAX, f64::min) - 300.0) / 20.0
                };
                let near = |d: &Document, mm: f64, what: &str| {
                    assert!((hole(d) - mm).abs() < 0.05, "{kind:?} {what}: {} not {mm}", hole(d));
                };
                near(&d, 2.5, "3 mm wide");
                let set = |d: &mut Document, f: &dyn Fn(&mut Params)| {
                    f(&mut d.shapes.iter_mut().find(|s| s.uid == uid).unwrap().params);
                    assert!(d.follow_links().unwrap());
                    d.sync().unwrap();
                };
                set(&mut d, &|p| p.width = Some(5.0));
                near(&d, 3.5, "5 mm wide");
                set(&mut d, &|p| p.satin_position = Some(60.0));
                near(&d, 3.0, "moved in");
                let again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
                near(&again, 3.0, "opened again");
                if kind == Kind::Applique {
                    set(&mut d, &|p| p.applique_cover = Some(AppliqueCover::E));
                    near(&d, 1.0, "in E stitch, which points in");
                }
            }
        }
    }

    #[test]
    fn a_placed_design_brings_its_background_or_leaves_yours() {
        use crate::document::Placement;
        use crate::hoop::Hoop;
        let mut a = doc(LEAF);
        a.settings.set_hoop(Hoop::rect(100.0, 100.0), None);
        a.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
        let saved = a.to_svg().unwrap();
        for place in [Placement { center_mm: Some((20., 0.)), ..Default::default() }, Placement { width_mm: Some(45.), ..Default::default() }] {
            let mut d = Document::empty();
            d.add_svg(&saved, place).unwrap();
            assert!(d.background().is_none());
            let (ground, leaf) = (rings(&d, "Background"), bounds(&d, "leaf"));
            assert_eq!(ground.len(), 2);
            let mut hole = Bounds::empty();
            ground.iter().min_by(|a, b| boolean::ring_area(a).abs().total_cmp(&boolean::ring_area(b).abs())).unwrap().iter().for_each(|&p| hole.add(p));
            assert!(hole.center().dist(leaf.center()) < 1.0, "{hole:?} {leaf:?}");
            assert!((hole.width() / leaf.width() - 1.0 - 60.0 / bounds(&a, "leaf").width()).abs() < 0.02);
        }
        let mut d = doc(ART);
        d.settings.set_hoop(Hoop::rect(100.0, 100.0), None);
        d.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
        let had = d.shapes.len();
        let new = d.add_svg(&saved, Placement::default()).unwrap();
        assert_eq!((new.len(), d.shapes.len()), (1, had + 1), "the leaf alone");
        let bg = d.background().unwrap();
        assert!(new.iter().all(|&i| d.background_linked(i) == Some(true)));
        assert!(d.plan().shape_stitches(bg).iter().any(|r| r.len() > 1));
    }

    /// A basting box holds the fabric for all of it: the Background is sewn
    /// after it and fills what's in it, whichever was added first.
    #[test]
    fn a_background_and_a_basting_box_keep_out_of_each_others_way() {
        use crate::hoop::Hoop;
        for basted_first in [true, false] {
            let mut d = doc(LEAF);
            d.settings.set_hoop(Hoop::rect(100.0, 100.0), None);
            if basted_first {
                d.add_basting_box(3.0).unwrap();
            }
            d.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
            d.add_basting_box(3.0).unwrap();
            assert_eq!(names(&d), ["basting_box", "Background", "leaf"], "{basted_first}");
            assert_eq!(rings(&d, "Background").len(), 2, "round the leaf alone");
            let Geometry::Stroke { lines, .. } = &d.shapes[0].geometry else { panic!("a line") };
            let mut b = Bounds::empty();
            lines[0].0.iter().for_each(|&p| b.add(p));
            let bg = bounds(&d, "Background");
            assert!([bg.min.x - b.min.x, b.max.y - bg.max.y].iter().all(|by| (9.0..=21.0).contains(by)), "just outside it: {b:?} {bg:?}");
        }
    }

    /// Object › Add Background: the hoop's field 5 mm in, everything on it
    /// cut out with 3 mm round it, sewn first; drawn again when an object
    /// moves or the hoop changes; one a design.
    #[test]
    fn a_background_fills_the_hoop_round_the_design_and_follows_it() {
        use crate::hoop::Hoop;
        let mut d = doc(LEAF);
        d.settings.set_hoop(Hoop::rect(100.0, 100.0), None);
        let at = d.add_background(BACKGROUND_MARGIN, BACKGROUND_GAP).unwrap();
        assert_eq!(at, 0, "sewn first");
        assert!(d.shapes[at].background && !d.shapes[named(&d, "leaf")].background);
        assert_eq!(d.shapes[at].params.kind, Some(Kind::Meander));
        assert_eq!(d.background(), Some(at));
        let b = bounds(&d, "Background");
        assert!((b.min.x + 450.0).abs() < 0.5 && (b.max.y - 450.0).abs() < 0.5, "5 mm in: {b:?}");
        let r = rings(&d, "Background");
        assert_eq!(r.len(), 2, "the hoop and the hole round the leaf");
        let hole = |d: &Document| {
            let r = rings(d, "Background");
            let mut b = Bounds::empty();
            r.iter().min_by(|a, b| boolean::ring_area(a).abs().total_cmp(&boolean::ring_area(b).abs())).unwrap().iter().for_each(|&p| b.add(p));
            b
        };
        let leaf = bounds(&d, "leaf");
        let h = hole(&d);
        assert!((h.min.x - (leaf.min.x - 30.0)).abs() < 0.5 && (h.max.y - (leaf.max.y + 30.0)).abs() < 0.5, "{h:?} {leaf:?}");
        assert!(d.add_background(10.0, 10.0).is_err(), "one a design");
        // The leaf moved: the hole goes with it.
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, -100.0, 50.0]).unwrap();
        assert!((hole(&d).min.x - (bounds(&d, "leaf").min.x - 30.0)).abs() < 0.5);
        // Another object: cut out too.
        let at = named(&d, "Background");
        let (margin, gap) = (d.arounds(&[at])[0].background, d.arounds(&[at])[0].gap);
        assert_eq!((margin, gap), (Some(50.0), Some(30.0)));
        // The hoop changed: drawn again in it, once asked.
        // (What was set just before, on any object, stays.)
        let (at, leaf) = (named(&d, "Background"), named(&d, "leaf"));
        d.shapes[at].params.kind = Some(Kind::Contour);
        d.shapes[leaf].params.kind = Some(Kind::Contour);
        d.shapes[leaf].color = [1, 2, 3];
        d.settings.set_hoop(Hoop::rect(200.0, 100.0), None);
        assert!(d.follow_links().unwrap());
        assert_eq!(d.shapes[named(&d, "Background")].params.kind, Some(Kind::Contour));
        let leaf = &d.shapes[named(&d, "leaf")];
        assert_eq!((leaf.params.kind, leaf.color), (Some(Kind::Contour), [1, 2, 3]));
        assert!(!d.follow_links().unwrap(), "once");
        let b = bounds(&d, "Background");
        assert!((b.min.x + 950.0).abs() < 0.5, "{b:?}");
        // Its margin and gap set.
        let at = named(&d, "Background");
        d.set_background_margin(&[at], 100.0).unwrap();
        assert!((bounds(&d, "Background").min.x + 900.0).abs() < 0.5);
        let at = named(&d, "Background");
        d.set_around_gap(&[at], None).unwrap();
        assert_eq!(rings(&d, "Background").len(), 2, "always cut out");
        let at = named(&d, "Background");
        assert_eq!(d.set_around(&[at], 500.0).unwrap(), 1);
        assert!((bounds(&d, "Background").min.x + 900.0).abs() < 0.5, "no distance");
        // Saved and opened again: the same.
        let again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        let at = named(&again, "Background");
        assert!(again.shapes[at].background);
        assert_eq!(rings(&again, "Background").len(), 2);
        // (Its Echo knows what it goes round: the leaf, grown by the gap.)
        let holes = again.shapes[at].echo_holes.clone().expect("told");
        let mut hb = Bounds::empty();
        holes.iter().flatten().for_each(|&p| hb.add(p));
        let leaf = bounds(&again, "leaf");
        assert!((hb.min.x - (leaf.min.x - 30.0)).abs() < 0.5 && (hb.max.y - (leaf.max.y + 30.0)).abs() < 0.5, "{hb:?} {leaf:?}");
        // ...where it was: the leaf (off the middle) and the Background.
        let near = |a: Bounds, b: Bounds| a.min.dist(b.min) < 0.5 && a.max.dist(b.max) < 0.5;
        for name in ["leaf", "Background"] {
            assert!(near(bounds(&again, name), bounds(&d, name)), "{name}: {:?} {:?}", bounds(&again, name), bounds(&d, name));
        }
        // And once more, saved from what was opened.
        let third = Document::from_svg(&again.to_svg().unwrap(), "t", None).unwrap();
        for name in ["leaf", "Background"] {
            assert!(near(bounds(&third, name), bounds(&d, name)), "{name}");
        }
    }

}
