//! Stitches edited by hand (see [`crate::edited`]), as the document keeps
//! them: which objects can have them, giving an object some, and letting
//! go of them when the object's outline or stitch settings change (its
//! stitches are then made again, as Wilcom's are).

use super::Document;
use crate::edited::Stitches;
use crate::params::{Kind, Params};
use crate::svg::{Geometry, Shape};
use std::sync::Arc;

/// Why an object's stitches can't be edited one by one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoStitchEdit {
    Trace,
    /// It's text: edited as text (Create Outlines makes shapes of it).
    Text,
    /// It isn't sewn (Don't Stitch).
    NotSewn,
    /// It's sewn in more than one thread (a tartan, a satin in colors):
    /// its stitches aren't one thread's to keep. (An appliqué's are: its
    /// steps are kept with the stops between them.)
    ManyThreads,
    /// Its element has no id to keep them by.
    Unnamed,
}

/// How far (units) an outline's points may be from where they were, from
/// its origin, and still be the same outline: what's lost writing it and
/// reading it back.
const SAME_OUTLINE: f64 = 0.05;

impl Document {
    /// Whether object `i`'s stitches can be edited one by one, or why not.
    pub fn stitches_editable(&self, i: usize) -> Result<(), NoStitchEdit> {
        let Some(s) = self.shapes.get(i) else {
            return Err(NoStitchEdit::NotSewn);
        };
        if self.trace_id(i).is_some() {
            return Err(NoStitchEdit::Trace);
        }
        if self.is_lettering(i) {
            return Err(NoStitchEdit::Text);
        }
        if s.id.is_empty() {
            return Err(NoStitchEdit::Unnamed);
        }
        match s.params.kind.unwrap_or(Kind::Fill) {
            Kind::Skip => Err(NoStitchEdit::NotSewn),
            Kind::Tartan => Err(NoStitchEdit::ManyThreads),
            _ if s.params.colors.as_ref().is_some_and(|c| !c.is_empty()) || s.params.fill_stops().is_some() => {
                Err(NoStitchEdit::ManyThreads)
            }
            _ => Ok(()),
        }
    }

    /// Whether object `i`'s stitches were edited by hand. (Lettering in a
    /// BX font has its font's: see [`crate::formats::bx`].)
    pub fn edited_by_hand(&self, i: usize) -> bool {
        self.shapes.get(i).is_some_and(|s| s.stitches.is_some()) && !self.is_lettering(i)
    }

    /// Give object `i` these stitches, edited by hand (or none: its
    /// stitches are made from its outline and settings again).
    pub fn set_stitches(&mut self, i: usize, stitches: Option<Arc<Stitches>>) {
        if self.trace_id(i).is_some() {
            return;
        }
        let Some(s) = self.shapes.get_mut(i) else {
            return;
        };
        if s.stitches.as_deref() == stitches.as_deref() {
            return;
        }
        s.stitches = stitches;
        self.rev = super::next_rev();
        self.plan_rev = self.rev;
    }

    /// Let go of the stitch edits of every object whose outline or stitch
    /// settings aren't what they were in `before` (the document as it was
    /// a step ago): its stitches are made again. Moving an object, turning
    /// it, its thread, its name, where it is in the order and what the
    /// thread does before and after it change none of its own stitches,
    /// and its edits stay. Returns the objects (by index) that lost theirs.
    pub fn drop_stale_stitches(&mut self, before: &Document) -> Vec<usize> {
        if !self.shapes.iter().any(|s| s.stitches.is_some()) {
            return Vec::new();
        }
        let was: std::collections::HashMap<usize, &Shape> =
            before.shapes.iter().map(|s| (s.uid, s)).collect();
        let stale: Vec<usize> = self
            .shapes
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                let (Some(now), Some(old)) = (&s.stitches, was.get(&s.uid)) else {
                    return false;
                };
                // (Lettering's are its font's letters, a BX font's: made
                // again whenever it's set, not edits to let go of.)
                if self.is_lettering(*i) {
                    return false;
                }
                // (Edits made or turned in this step are as they should be.)
                old.stitches.as_ref().is_some_and(|then| **then == **now)
                    && (sewing_settings(&s.params, &old.params) != sewing_settings(&old.params, &s.params)
                        || !same_outline(s, old)
                        || !same_guides(s, old)
                        || (s.params.satin_brush == Some(crate::stitch::satin::SatinBrush::Pressure)
                            && s.pressure != old.pressure))
            })
            .map(|(i, _)| i)
            .collect();
        for &i in &stale {
            self.set_stitches(i, None);
        }
        stale
    }
}

/// An object's settings without the ones that leave its own stitches as
/// they are: its thread, its place in the order, what the thread does
/// before and after it, whether it's hidden or locked. (And its type,
/// where it or `other` is Don't Stitch: turned off and on again, it's
/// sewn as it was.)
fn sewing_settings(p: &Params, other: &Params) -> Params {
    let mut p = p.clone();
    (p.thread, p.order, p.via, p.trim, p.join) = (None, None, None, None, None);
    (p.agent_set, p.trim_before, p.hide, p.lock, p.stop, p.keep) = (None, None, None, None, None, None);
    // Nor do the ways between its parts: one inside a run of edited
    // stitches is written among them too (see `Document::set_way`).
    p.ways = None;
    // Remembering which fill to restore never changes any needle points.
    p.resume_fill = None;
    if p.kind == Some(Kind::Skip) || other.kind == Some(Kind::Skip) {
        p.kind = None;
    }
    p
}

/// Compare the directions in element coordinates. The runtime outline and
/// the frame of a guided satin move even when the directions stay put.
fn same_guides(a: &Shape, b: &Shape) -> bool {
    match (&a.satin_guides, &b.satin_guides) {
        (None, None) => true,
        (Some(x), Some(y)) => x == y || x.text() == y.text(),
        _ => false,
    }
}

/// Whether two shapes have the same outline, each from its own origin.
fn same_outline(a: &Shape, b: &Shape) -> bool {
    let near = |x: &[crate::geom::P], y: &[crate::geom::P]| {
        x.len() == y.len()
            && x.iter()
                .zip(y)
                .all(|(p, q)| (*p - a.origin).dist(*q - b.origin) <= SAME_OUTLINE)
    };
    match (&a.geometry, &b.geometry) {
        (Geometry::Fill { rings: x, rule: r }, Geometry::Fill { rings: y, rule: s }) => {
            r == s && x.len() == y.len() && x.iter().zip(y).all(|(p, q)| near(p, q))
        }
        (Geometry::Stroke { lines: x, width: w }, Geometry::Stroke { lines: y, width: v }) => {
            (w - v).abs() <= SAME_OUTLINE
                && x.len() == y.len()
                && x.iter().zip(y).all(|((p, c), (q, d))| c == d && near(p, q))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::P;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
        <rect id="leaf" x="10" y="10" width="20" height="10" fill="#0a0"/>
        <path id="stem" d="M40 10 L40 30" fill="none" stroke="#630" stroke-width="2"/>
        </svg>"##;

    fn doc() -> Document {
        Document::from_svg(SVG, "t", None).unwrap()
    }

    fn at(d: &Document, name: &str) -> usize {
        d.shapes.iter().position(|s| s.id.starts_with(name)).unwrap()
    }

    /// Object `i`'s stitches as planned, kept with it as edited by hand
    /// (its second needle point moved a millimetre).
    fn edit(d: &mut Document, i: usize) -> Vec<Vec<P>> {
        let mut own = d.plan().shape_stitches(i);
        assert!(!own.is_empty());
        own[0][1] = own[0][1] + P::new(10.0, 0.0);
        let s = Stitches::at_origin(&own, d.shapes[i].origin);
        d.set_stitches(i, s);
        d.shapes[i].stitches.as_ref().unwrap().placed(d.shapes[i].origin)
    }

    /// A photo's needle points are edited one by one as any object's are:
    /// kept with it, sewn as they are, saved with its picture, and made
    /// again from the picture when a setting of its changes.
    #[test]
    fn a_photos_stitches_are_edited_by_hand_as_any_objects_are() {
        use base64::Engine;
        let png = vectorcraft_trace::Raster::from_fn(120, 80, |x, _| {
            let v = if x < 60 { 20 } else { 240 };
            [v, v, v, 255]
        })
        .encode_png();
        let uri: Arc<str> = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)).into();
        let mut d = Document::empty();
        let said = crate::photo::FlashOptions::default().params();
        let i = d.add_photo(uri, (60., 40.), (0., 0.), &said, [0x1d, 0x22, 0x38]).unwrap();
        assert_eq!(d.stitches_editable(i), Ok(()));
        let sewn = d.plan().shape_stitches(i);
        let kept = edit(&mut d, i);
        assert_ne!(kept, sewn);
        // (To a hundredth of a millimetre, as edited stitches are kept.)
        let same = |a: &Vec<Vec<P>>, b: &Vec<Vec<P>>| {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.dist(*q) < 0.11))
        };
        assert!(same(&d.plan().shape_stitches(i), &kept));
        // Saved and read back: still a photo, with its picture, sewn as edited.
        let svg = d.to_svg().unwrap();
        assert_eq!(svg.matches(crate::edited::ATTR).count(), 1);
        let mut again = Document::from_svg(&svg, "t", None).unwrap();
        assert_eq!(again.shapes[i].params.kind, Some(Kind::Photo));
        assert!(again.shapes[i].photo.is_some());
        assert!(same(&again.plan().shape_stitches(i), &kept));
        // Moved, the edits go with it. A setting of its changed, its
        // stitches are made from the picture again.
        let before = again.clone();
        again.transform(&[i], crate::geom::translation(P::new(50.0, 0.0))).unwrap();
        assert!(again.drop_stale_stitches(&before).is_empty());
        let moved: Vec<Vec<P>> = kept.iter().map(|r| r.iter().map(|&p| p + P::new(50.0, 0.0)).collect()).collect();
        assert!(same(&again.plan().shape_stitches(i), &moved));
        let before = again.clone();
        again.shapes[i].params.spacing = Some(3.2);
        again.sync().unwrap();
        assert_eq!(again.drop_stale_stitches(&before), vec![i]);
        let rows = again.plan().shape_stitches(i);
        let count = |runs: &Vec<Vec<P>>| runs.iter().map(Vec::len).sum::<usize>();
        assert!(count(&rows) < count(&kept) * 3 / 4, "{} of {}", count(&rows), count(&kept));
    }

    #[test]
    fn edited_stitches_are_kept_in_the_svg_and_sewn_as_they_are() {
        let mut d = doc();
        let leaf = at(&d, "leaf");
        let rev = d.rev();
        let kept = edit(&mut d, leaf);
        assert_ne!(d.rev(), rev, "a change to the document");
        assert_eq!(d.plan().shape_stitches(leaf), kept);
        // Written into its element, and read back the same.
        let svg = d.to_svg().unwrap();
        assert_eq!(svg.matches(crate::edited::ATTR).count(), 1, "{svg}");
        let again = Document::from_svg(&svg, "t", None).unwrap();
        let leaf2 = at(&again, "leaf");
        assert_eq!(again.shapes[leaf2].stitches, d.shapes[leaf].stitches);
        assert_eq!(again.plan().shape_stitches(leaf2), kept);
        // A line's are its own (an element that's only a line).
        let stem = at(&d, "stem");
        let line = edit(&mut d, stem);
        let svg = d.to_svg().unwrap();
        assert_eq!(svg.matches(crate::edited::STROKE_ATTR).count(), 1, "{svg}");
        let again = Document::from_svg(&svg, "t", None).unwrap();
        assert_eq!(again.plan().shape_stitches(at(&again, "stem")), line);
        assert_eq!(again.plan().shape_stitches(at(&again, "leaf")), kept);
        // Taken away, the attribute goes, and its stitches are made again.
        d.sync().unwrap();
        let leaf = at(&d, "leaf");
        d.set_stitches(leaf, None);
        let svg = d.to_svg().unwrap();
        assert_eq!(svg.matches(crate::edited::ATTR).count(), 0, "{svg}");
        assert!(svg.contains(crate::edited::STROKE_ATTR));
        assert_ne!(d.plan().shape_stitches(leaf), kept);
        Document::from_svg(&svg, "t", None).unwrap();
    }

    #[test]
    fn a_guided_satin_keeps_needle_edits_however_its_turned() {
        use crate::geom::{rotate_about, scale_about, translation};
        for svg in [include_str!("../../examples/satin-path.svg"), include_str!("../../examples/satin-path-letters.svg")] {
            for n in 0..Document::from_svg(svg, "satin", None).unwrap().shapes.len() {
                let mut d = Document::from_svg(svg, "satin", None).unwrap();
                if d.shapes[n].satin_guides.is_none() { continue; }
                edit(&mut d, n);
                d.sync().unwrap();
                let c = P::new(13.7, -41.3);
                for (what, m) in [
                    ("move", translation(P::new(33.3, 7.77))),
                    ("turn", rotate_about(c, 37.3)),
                    ("mirror", scale_about(c, -1.0, 1.0)),
                    ("scale", scale_about(c, 1.37, 1.37)),
                    ("turn back", rotate_about(c, -90.0)),
                ] {
                    let before = d.clone();
                    d.transform(&[n], m).unwrap();
                    assert!(d.drop_stale_stitches(&before).is_empty(), "{what} of {n}");
                }
            }
        }
    }

    #[test]
    fn a_guided_satin_keeps_needle_edits_through_a_move_and_save() {
        let svg = include_str!("../../examples/satin-path.svg");
        let mut d = Document::from_svg(svg, "satin", None).unwrap();
        let edited = edit(&mut d, 0);
        d.sync().unwrap();
        let before = d.clone();
        let delta = P::new(50.0, 0.0);
        d.transform(&[0], crate::geom::translation(delta)).unwrap();
        assert!(d.drop_stale_stitches(&before).is_empty());
        let moved = d.plan().shape_stitches(0);
        assert!(moved[0][1].dist(edited[0][1] + delta) < 0.11);

        // Opening an SVG centers its artwork. Compare every needle point
        // relative to the object's origin.
        let mut opened = Document::from_svg(&d.to_svg().unwrap(), "saved", None).unwrap();
        assert!(opened.edited_by_hand(0));
        assert_eq!(opened.shapes[0].stitches, before.shapes[0].stitches);

        // Actually changing the direction still invalidates the edits.
        let before = opened.clone();
        opened.shapes[0].satin_guides.as_mut().unwrap().reverse ^= true;
        assert_eq!(opened.drop_stale_stitches(&before), [0]);
    }

    #[test]
    fn edited_stitches_move_and_turn_with_their_object_and_are_copied_with_it() {
        let mut d = doc();
        let leaf = at(&d, "leaf");
        let kept = edit(&mut d, leaf);
        let before = d.clone();
        // Moved 5 mm: every needle point with it, and the edits stay.
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, 50.0, 0.0]).unwrap();
        let leaf = at(&d, "leaf");
        assert!(d.drop_stale_stitches(&before).is_empty());
        let moved = d.plan().shape_stitches(leaf);
        assert_eq!(moved.len(), kept.len());
        for (a, b) in moved.iter().flatten().zip(kept.iter().flatten()) {
            assert!(a.dist(*b + P::new(50.0, 0.0)) < 0.11, "{a:?} {b:?}");
        }
        // Turned a quarter about the design's middle, and twice the size.
        let before = d.clone();
        d.transform(&[leaf], [0.0, 2.0, -2.0, 0.0, 0.0, 0.0]).unwrap();
        let leaf = at(&d, "leaf");
        assert!(d.drop_stale_stitches(&before).is_empty());
        let turned = d.plan().shape_stitches(leaf);
        for (a, b) in turned.iter().flatten().zip(moved.iter().flatten()) {
            assert!(a.dist(P::new(-2.0 * b.y, 2.0 * b.x)) < 0.3, "{a:?} {b:?}");
        }
        // A copy has them too.
        let n = d.shapes.len();
        let copies = d.duplicate(&[leaf], P::new(0.0, 100.0)).unwrap();
        assert_eq!(d.shapes.len(), n + 1);
        let copy = copies[0];
        assert_eq!(
            d.shapes[copy].stitches.as_ref().map(|s| s.key()),
            d.shapes[at(&d, "leaf")].stitches.as_ref().map(|s| s.key())
        );
    }

    #[test]
    fn an_outline_or_a_stitch_setting_changed_makes_the_stitches_again() {
        let mut d = doc();
        let leaf = at(&d, "leaf");
        edit(&mut d, leaf);
        // What isn't its own stitches leaves them: thread, cuts, order.
        let before = d.clone();
        d.shapes[leaf].color = [1, 2, 3];
        d.shapes[leaf].params.trim = Some(true);
        d.shapes[leaf].params.trim_before = Some(true);
        d.shapes[leaf].params.hide = Some(true);
        assert!(d.drop_stale_stitches(&before).is_empty());
        d.shapes[leaf].params.hide = None;
        // Turned off and on again.
        let before = d.clone();
        d.shapes[leaf].params.kind = Some(Kind::Skip);
        assert!(d.drop_stale_stitches(&before).is_empty());
        let before = d.clone();
        d.shapes[leaf].params.kind = Some(Kind::Fill);
        assert!(d.drop_stale_stitches(&before).is_empty());
        assert!(d.shapes[leaf].stitches.is_some());
        // A stitch setting: made again.
        let before = d.clone();
        d.shapes[leaf].params.spacing = Some(0.6);
        assert_eq!(d.drop_stale_stitches(&before), vec![leaf]);
        assert!(d.shapes[leaf].stitches.is_none());
        // Its stitch type.
        edit(&mut d, leaf);
        let before = d.clone();
        d.shapes[leaf].params.kind = Some(Kind::Satin);
        assert_eq!(d.drop_stale_stitches(&before), vec![leaf]);
        // Its outline.
        edit(&mut d, leaf);
        let before = d.clone();
        let mut path = d.edit_path(leaf).unwrap();
        path[0].anchors[0].p = path[0].anchors[0].p + P::new(-20.0, -20.0);
        d.set_paths(&[(leaf, path)]).unwrap();
        let leaf = at(&d, "leaf");
        assert_eq!(d.drop_stale_stitches(&before), vec![leaf]);
        // Another object's changes are nothing to it.
        edit(&mut d, leaf);
        let before = d.clone();
        let stem = at(&d, "stem");
        d.shapes[stem].params.len = Some(1.5);
        assert!(d.drop_stale_stitches(&before).is_empty());
    }

    #[test]
    fn what_cant_have_its_stitches_edited_says_why() {
        let mut d = doc();
        assert_eq!(d.stitches_editable(at(&d, "leaf")), Ok(()));
        assert_eq!(d.stitches_editable(at(&d, "stem")), Ok(()));
        let leaf = at(&d, "leaf");
        d.shapes[leaf].params.kind = Some(Kind::Tartan);
        assert_eq!(d.stitches_editable(leaf), Err(NoStitchEdit::ManyThreads));
        d.shapes[leaf].params.kind = Some(Kind::Skip);
        assert_eq!(d.stitches_editable(leaf), Err(NoStitchEdit::NotSewn));
    }

    /// A fill in many parts, with holes, in one path.
    fn parts_and_holes(spacing: f64, angle: f64, shortest: f64) -> (Document, usize) {
        let mut d = String::from("M0 0h30v20h-30z");
        for (x, y) in [(4.0, 4.0), (14.0, 5.0), (22.0, 9.0), (8.0, 12.0)] {
            d += &format!("M{x} {y}v3.7h4.3v-3.7z");
        }
        for k in 0..6 {
            d += &format!("M{} 23h3.4v{}h-3.4z", k * 5, 6 + k);
        }
        d += "M45 5a8 8 0 1 0 0.01 0zM45 9a4 4 0 1 1 -0.01 0zM36 24L58 22L50 36z";
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="50mm" viewBox="0 0 70 50">
            <path id="parts" d="{d}" fill="#0a0" fill-rule="evenodd"/></svg>"##
        );
        let mut d = Document::from_svg(&svg, "t", None).unwrap();
        d.settings.min_stitch_mm = shortest;
        let i = at(&d, "parts");
        (d.shapes[i].params.spacing, d.shapes[i].params.angle) = (Some(spacing), Some(angle));
        d.sync().unwrap();
        (d, i)
    }

    /// Object `i`'s stitches as planned, kept as they are as edited by hand.
    fn keep(d: &mut Document, i: usize) -> crate::design::Design {
        let plan = d.plan();
        let (runs, layers): (Vec<_>, Vec<_>) = plan.shape_stitches_marked(i).into_iter().unzip();
        let s = Stitches::stepped_at_origin(&runs, &layers, &plan.shape_stitch_stops(i), d.shapes[i].origin);
        assert_eq!(s.as_ref().unwrap().count(), runs.iter().map(Vec::len).sum::<usize>());
        d.set_stitches(i, s);
        plan
    }

    /// Rows closer together than the shortest stitch turn in stitches of
    /// just that length. Kept to a hundredth of a millimetre, half of them
    /// are a hair shorter: they're sewn all the same, or the rows would
    /// stop short of the outline.
    #[test]
    fn a_fills_own_stitches_kept_as_edited_are_sewn_the_same() {
        for (spacing, angle, shortest) in [(0.25, 0.0, 0.3), (0.25, 17.0, 0.3), (0.25, 45.0, 0.3), (0.4, 30.0, 0.6)] {
            let what = format!("{spacing} mm at {angle}°, {shortest} mm the shortest");
            let (mut d, i) = parts_and_holes(spacing, angle, shortest);
            let auto = keep(&mut d, i);
            // (The case there is to get wrong.)
            let least = d.plan_options().min_stitch;
            let kept = d.shapes[i].stitches.as_ref().unwrap().placed(d.shapes[i].origin);
            assert!(kept.iter().flat_map(|r| r.windows(2)).any(|w| w[0].dist(w[1]) < least), "{what}");

            let edited = d.plan();
            let (was, now) = (auto.shape_stitches(i), edited.shape_stitches(i));
            let lens = |runs: &[Vec<P>]| runs.iter().map(Vec::len).collect::<Vec<_>>();
            assert_eq!(lens(&now), lens(&was), "{what}");
            for (a, b) in now.iter().flatten().zip(was.iter().flatten()) {
                assert!(a.dist(*b) < 0.3, "{what}: {a:?} {b:?}");
            }
            let cuts = |d: &crate::design::Design| {
                d.blocks.iter().flat_map(|b| &b.runs).map(|r| (r.pts.len(), r.trim_before)).collect::<Vec<_>>()
            };
            assert_eq!(cuts(&edited), cuts(&auto), "{what}");
            // None shorter than the shortest for it, nor left out of a file.
            assert!(now.iter().flat_map(|r| r.windows(2)).all(|w| w[0].dist(w[1]) >= least), "{what}");
            let file = |p: &crate::design::Design| {
                let o = crate::formats::StreamOptions::new(&d.settings.export_options(), 121.0);
                crate::formats::commands(p, &o).len()
            };
            assert_eq!(file(&edited), file(&auto), "{what}");
            // Saved and opened, and turned, too.
            let mut again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
            assert_eq!(lens(&again.plan().shape_stitches(i)), lens(&was), "{what}");
            again.transform(&[i], crate::geom::rotate_about(P::default(), 23.7)).unwrap();
            assert_eq!(lens(&again.plan().shape_stitches(i)), lens(&was), "{what}");
        }
    }

    #[test]
    fn a_needle_point_moved_changes_only_the_stitches_at_it() {
        let (mut d, i) = parts_and_holes(0.25, 17.0, 0.3);
        keep(&mut d, i);
        let was = d.plan().shape_stitches(i);
        let origin = d.shapes[i].origin;
        let kept = d.shapes[i].stitches.as_ref().unwrap().placed(origin);
        let mut sewn_with = |runs: &[Vec<P>]| {
            d.set_stitches(i, Stitches::at_origin(runs, origin));
            d.plan().shape_stitches(i)
        };
        let same = |a: &[P], b: &[P]| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.dist(*q) < 1e-6);
        // (A turn at a row's end, where stitches are the shortest there
        // are, and points further along the rows.)
        let run = &kept[0];
        let turn = (100..run.len()).find(|&k| run[k].dist(run[k - 1]) < 3.0).unwrap();
        for k in [turn - 1, turn, turn + 1, 57, run.len() / 2] {
            // Moved 0.8 mm: every other needle point is where it was. (The
            // one after it may be a hundredth of a millimetre or two off:
            // it's as far as it has to be from the one before it.)
            let mut runs = kept.clone();
            runs[0][k] = runs[0][k] + P::new(0.0, 8.0);
            let now = sewn_with(&runs);
            assert_eq!(now.len(), was.len(), "{k}");
            assert!(now[1..].iter().zip(&was[1..]).all(|(a, b)| same(a, b)), "{k}");
            assert!(same(&now[0][..k], &was[0][..k]), "{k}");
            assert!(now[0][k].dist(runs[0][k]) < 0.3, "{k}");
            assert!(now[0][k + 1].dist(was[0][k + 1]) < 0.3, "{k}");
            assert!(same(&now[0][k + 2..], &was[0][k + 2..]), "{k}");
        }
        // Moved to a tenth of a millimetre from the one before it, a stitch
        // shorter than the shortest: it's merged, and nothing else is.
        let k = run.len() / 2;
        assert!(run[k].dist(run[k - 1]) > 6.0 && run[k + 1].dist(run[k]) > 6.0);
        let mut runs = kept.clone();
        runs[0][k] = run[k - 1] + (run[k] - run[k - 1]).norm();
        let now = sewn_with(&runs);
        assert!(same(&now[0][..k], &was[0][..k]));
        assert!(same(&now[0][k..], &was[0][k + 1..]));
    }
}
