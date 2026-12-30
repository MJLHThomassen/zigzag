//! Stitch › Add Basting Box: a rectangle of long running stitches round
//! everything that's sewn, first of all, to hold the fabric on its
//! stabilizer while the design is sewn, and to be pulled out after.
//!
//! It's an object like any other: reshaped, recolored, moved in the order
//! or deleted as one. Its element says what it is, so asking again fits the
//! box to the design as it is by then, rather than putting another round
//! the first.

use super::Document;
use crate::bezier::{Anchor, SubPath};
use crate::geom::{Bounds, P};
use crate::hoop;
use crate::params::{Kind, Params};
use crate::svg::Shape;
use anyhow::{Context, Result, anyhow, bail};
use std::collections::{HashMap, HashSet};

/// What marks the box's element.
pub(super) const BASTING: &str = "data-tl-basting";

/// How far outside the design the box goes, mm, and the least it makes do
/// with in a hoop that has no room for that: nearer, its stitches would be
/// caught under the design's.
pub const GAP_MM: f64 = 5.0;
pub const LEAST_GAP_MM: f64 = 1.0;
/// Its stitches' length, mm: long, to be easy to snip and pull out.
pub const STITCH_MM: f64 = 5.0;

/// A basting box made, or fitted again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Basting {
    pub index: usize,
    /// How far outside the design it is, mm.
    pub gap_mm: f64,
    /// There was one already, which was fitted to the design.
    pub refitted: bool,
}

/// `b` with `mm` more on every side.
fn widened(b: Bounds, mm: f64) -> Bounds {
    let by = P::new(mm * 10.0, mm * 10.0);
    Bounds { min: b.min - by, max: b.max + by }
}

fn sewn(s: &Shape) -> bool {
    s.params.kind != Some(Kind::Skip) && !s.params.hidden()
}

impl Document {
    /// The basting box there is, if there is one: the first, of more.
    pub(super) fn basting_box(&self) -> Option<usize> {
        // (Most documents have none: no need to read the XML to find out.)
        if !self.xml.contains(BASTING) {
            return None;
        }
        let doc = crate::svg::parse_xml(&self.xml).ok()?;
        let marked: HashSet<&str> = doc
            .descendants()
            .filter(|n| n.has_attribute(BASTING))
            .filter_map(|n| n.attribute("id"))
            .collect();
        self.shapes.iter().position(|s| marked.contains(s.id.as_str()))
    }

    /// What a basting box goes round: everything sewn but the box itself.
    fn basted(&self, itself: Option<usize>) -> Bounds {
        let mut all = Bounds::empty();
        for (i, s) in self.shapes.iter().enumerate() {
            if Some(i) == itself || !sewn(s) {
                continue;
            }
            if let Some(edited) = &s.stitches {
                for &p in edited.runs().iter().flatten() {
                    all.add(p + s.origin);
                }
                continue;
            }
            let b = crate::design::geometry_bounds(s);
            if !b.is_empty() {
                all.add(b.min);
                all.add(b.max);
            }
        }
        all
    }

    /// How far outside `b` a box round it goes in this hoop, mm: as far as
    /// leaves `edge_mm` clear at the hoop's edge, or in a tight hoop just
    /// far enough. None: the hoop has no room for one.
    fn basting_gap(&self, b: Bounds, edge_mm: f64) -> Option<f64> {
        let hoop = self.settings.hoop();
        let room = |gap: f64| {
            let b = widened(b, gap);
            hoop.room_over(&hoop::corners((b.min.x / 10.0, b.min.y / 10.0), (b.max.x / 10.0, b.max.y / 10.0)))
        };
        let halves = (GAP_MM * 2.0) as u32;
        (0..halves)
            .map(|k| GAP_MM - f64::from(k) / 2.0)
            .take_while(|&gap| gap >= LEAST_GAP_MM)
            .find(|&gap| room(gap) >= edge_mm - hoop::SLACK)
            .or_else(|| (room(LEAST_GAP_MM) >= -hoop::SLACK).then_some(LEAST_GAP_MM))
    }

    /// Whether there's a design here, but no room in its hoop for a
    /// basting box round it.
    pub fn too_big_to_baste(&self) -> bool {
        let b = self.basted(self.basting_box());
        !b.is_empty() && self.basting_gap(b, 0.0).is_none()
    }

    /// Stitch › Add Basting Box: a box round everything sewn, before all of
    /// it, in the first thread there is, with a stop after it to look at
    /// where the design will go. The one there is already is fitted to the
    /// design instead, its thread, settings and place in the order kept.
    /// `edge_mm` is the room to leave at the hoop's edge (the person's
    /// limit, [`crate::limits::Limits::hoop_room`]).
    pub fn add_basting_box(&mut self, edge_mm: f64) -> Result<Basting> {
        self.sync()?;
        let had = self.basting_box();
        let b = self.basted(had);
        if b.is_empty() {
            bail!("there's nothing sewn to put a basting box around");
        }
        let gap_mm = self
            .basting_gap(b, edge_mm)
            .ok_or_else(|| anyhow!("the hoop has no room for a basting box around the design: use a bigger hoop or a smaller design"))?;
        let b = widened(b, gap_mm);
        let corners = [b.min, P::new(b.max.x, b.min.y), b.max, P::new(b.min.x, b.max.y)];
        let path = vec![SubPath { anchors: corners.map(Anchor::corner).to_vec(), closed: true }];
        if let Some(index) = had {
            let uid = self.shapes[index].uid;
            self.set_path(index, &path)?;
            let index = self.placed(uid)?;
            // (Asked for, it's sewn.)
            let p = &mut self.shapes[index].params;
            p.hide = None;
            if p.kind == Some(Kind::Skip) {
                p.kind = Some(Kind::Run);
            }
            self.sync()?;
            return Ok(Basting { index: self.placed(uid)?, gap_mm, refitted: true });
        }
        let before = self.shapes.first().context("no objects")?.uid;
        // (The first thread that's sewn: one less to load.)
        let color = self.shapes.iter().find(|s| sewn(s)).context("nothing sewn")?.color;
        let paint = format!(
            "fill=\"none\" stroke=\"#000\" stroke-width=\"0.3\" stroke-linejoin=\"round\" stroke-linecap=\"round\" {BASTING}=\"1\""
        );
        let id = self.insert_shape_in(&path, Some(0), None, "basting_box", &paint, 3)?;
        let map = self.uid_map(&HashMap::new());
        self.import(&map)?;
        let at = self.sew_before(&id, before)?;
        let params = Params {
            kind: Some(Kind::Run),
            len: Some(STITCH_MM),
            stop: Some(true),
            keep: Some(true),
            ..Default::default()
        };
        Self::give_look(&mut self.shapes[at], color, params);
        let uid = self.shapes[at].uid;
        self.sync()?;
        Ok(Basting { index: self.placed(uid)?, gap_mm, refitted: false })
    }

    /// Where the object with this uid is now.
    fn placed(&self, uid: usize) -> Result<usize> {
        self.shapes.iter().position(|s| s.uid == uid).ok_or_else(|| anyhow!("the box is gone"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hoop::{Hoop, HoopShape};
    use crate::svg::Geometry;

    /// A leaf and a dot, 20 × 16 mm, about the middle of their hoop.
    const ART: &str = r##"<rect id="leaf_fill" x="40" y="42" width="20" height="16" fill="#336699"/>
      <rect id="dot_fill" x="45" y="45" width="5" height="5" fill="#aa0000"/>"##;

    fn doc(body: &str) -> Document {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100mm\" height=\"100mm\" viewBox=\"0 0 100 100\">{body}</svg>"
        );
        let mut d = Document::from_svg(&svg, "t", None).unwrap();
        d.settings.set_hoop(Hoop::rect(100.0, 100.0), None);
        d
    }

    fn names(d: &Document) -> Vec<String> {
        (0..d.shapes.len()).map(|i| d.name_of(i)).collect()
    }

    /// The corners of the box's stitches, mm: left, top, right, bottom.
    fn sides(d: &Document, i: usize) -> [f64; 4] {
        let Geometry::Stroke { lines, .. } = &d.shapes[i].geometry else { panic!("a line") };
        assert_eq!((lines.len(), lines[0].1), (1, true), "one closed line");
        let mut b = Bounds::empty();
        lines[0].0.iter().for_each(|&p| b.add(p));
        [b.min.x, b.min.y, b.max.x, b.max.y].map(|v| (v * 10.0).round() / 100.0)
    }

    fn reopened(d: &Document) -> Document {
        Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap()
    }

    #[test]
    fn a_basting_box_goes_round_the_design_and_is_sewn_before_it() {
        let mut d = doc(ART);
        let was: Vec<Params> = d.shapes.iter().map(|s| s.params.clone()).collect();
        let made = d.add_basting_box(3.0).unwrap();
        assert_eq!(made, Basting { index: 0, gap_mm: 5.0, refitted: false });
        assert_eq!(names(&d), ["basting_box", "leaf", "dot"]);
        assert_eq!(sides(&d, 0), [-15.0, -13.0, 15.0, 13.0]);
        assert_eq!(d.shapes[0].color, d.shapes[1].color, "no thread of its own to load");
        let p = &d.shapes[0].params;
        assert_eq!((p.kind, p.len, p.stop), (Some(Kind::Run), Some(5.0), Some(true)));
        assert_eq!(d.shapes[1..].iter().map(|s| s.params.clone()).collect::<Vec<_>>(), was);
        for d in [&d, &reopened(&d)] {
            assert_eq!(names(d), ["basting_box", "leaf", "dot"]);
            let plan = d.plan();
            assert_eq!(plan.sew_order[0], 0, "{:?}", plan.sew_order);
            // 112 mm round in stitches of 5: 23, and the locks at its ends.
            assert!((22..=34).contains(&plan.per_shape[0]), "{}", plan.per_shape[0]);
            // Alone in its block: the machine stops after it.
            assert!(plan.blocks.len() >= 3, "{}", plan.blocks.len());
        }
    }

    /// Whatever else shares its thread, and however the threads are
    /// grouped, the box is sewn first and on its own.
    #[test]
    fn its_first_among_objects_in_its_own_thread() {
        let mut d = doc(&format!("{ART}<rect id=\"far_fill\" x=\"62\" y=\"42\" width=\"6\" height=\"6\" fill=\"#336699\"/>"));
        let last = d.shapes.pop().unwrap();
        d.shapes.insert(0, last);
        d.sync().unwrap();
        d.settings.hat_order = true;
        d.add_basting_box(3.0).unwrap();
        let d = reopened(&d);
        assert_eq!(names(&d)[0], "basting_box");
        assert_eq!(d.plan().sew_order[0], 0);
    }

    #[test]
    fn asked_for_again_it_fits_the_design_as_it_is_now() {
        let mut d = doc(ART);
        d.add_basting_box(3.0).unwrap();
        // Made the person's own: another thread, longer stitches, later on.
        d.shapes[0].color = [1, 2, 3];
        d.shapes[0].params.len = Some(8.0);
        d.shapes[0].params.stop = None;
        let mut d = reopened(&d);
        assert_eq!(d.add_basting_box(3.0).unwrap().index, 0);
        assert_eq!(sides(&d, 0), [-15.0, -13.0, 15.0, 13.0], "not round itself");
        d.transform(&[1, 2], [2.0, 0.0, 0.0, 2.0, 50.0, 0.0]).unwrap();
        let made = d.add_basting_box(3.0).unwrap();
        assert_eq!(made, Basting { index: 0, gap_mm: 5.0, refitted: true });
        assert_eq!(names(&d), ["basting_box", "leaf", "dot"], "still the one");
        assert_eq!(sides(&d, 0), [-20.0, -21.0, 30.0, 21.0]);
        let s = &d.shapes[0];
        assert_eq!((s.color, s.params.len, s.params.stop), ([1, 2, 3], Some(8.0), None));
        // Hidden, or switched off, it's sewn again.
        d.shapes[0].params.hide = Some(true);
        d.shapes[0].params.kind = Some(Kind::Skip);
        d.add_basting_box(3.0).unwrap();
        assert_eq!((d.shapes[0].params.hide, d.shapes[0].params.kind), (None, Some(Kind::Run)));
        // Deleted, the next is a new one.
        d.delete(0).unwrap();
        assert!(!d.add_basting_box(3.0).unwrap().refitted);
    }

    /// Every hoop's shape, with a design that leaves less and less room.
    #[test]
    fn it_stays_in_the_hoop() {
        for shape in [HoopShape::Rect, HoopShape::Rounded { radius: 20.0 }, HoopShape::Round, HoopShape::Oval] {
            let mut fits = 0;
            for side in (20..=100).step_by(2) {
                let at = 50.0 - f64::from(side) / 2.0;
                let mut d = doc(&format!(
                    r##"<rect id="tile_fill" x="{at}" y="{at}" width="{side}" height="{side}" fill="#336699"/>"##
                ));
                let hoop = Hoop::new(100.0, 100.0, shape);
                d.settings.set_hoop(hoop, None);
                let before = d.to_svg().unwrap();
                let Ok(made) = d.add_basting_box(3.0) else {
                    assert!(d.too_big_to_baste());
                    assert_eq!(d.to_svg().unwrap(), before, "refused, nothing's changed");
                    continue;
                };
                assert!(!d.too_big_to_baste());
                fits += 1;
                let [l, t, r, b] = sides(&d, made.index);
                let room = hoop.room_over(&hoop::corners((l, t), (r, b)));
                assert!(room >= -0.02, "{shape:?} {side}: {room}");
                assert!(room >= 2.98 || made.gap_mm == LEAST_GAP_MM, "{shape:?} {side}: {room}, {}", made.gap_mm);
                assert!((LEAST_GAP_MM..=GAP_MM).contains(&made.gap_mm));
            }
            assert!(fits > 5 && fits < 41, "{shape:?}: {fits}");
        }
        // Off to one side, the edge it's near is what counts.
        let mut d = doc(r##"<rect id="tile_fill" x="40" y="40" width="20" height="20" fill="#336699"/>"##);
        d.transform(&[0], [1.0, 0.0, 0.0, 1.0, -340.0, 0.0]).unwrap();
        assert_eq!(d.add_basting_box(3.0).unwrap().gap_mm, 3.0);
    }

    /// What isn't sewn doesn't count; outlines, wide satins and lettering do.
    #[test]
    fn its_round_whats_sewn() {
        let mut d = doc(&format!("{ART}<rect id=\"off_fill\" x=\"5\" y=\"5\" width=\"90\" height=\"90\" fill=\"#eee\"/>"));
        d.shapes[2].params.kind = Some(Kind::Skip);
        d.shapes[0].params.hide = Some(true);
        d.shapes[0].params.kind = Some(Kind::Fill);
        let dot = d.shapes[1].color;
        d.add_basting_box(3.0).unwrap();
        // (The dot alone: 5 mm square, up and left of the middle.)
        assert_eq!(sides(&d, 0), [-10.0, -10.0, 5.0, 5.0]);
        assert_eq!(d.shapes[0].color, dot, "a thread that's sewn");
        let mut d = doc(r##"<path id="line_satin_w=4" d="M40 50H60" fill="none" stroke="#c00" stroke-width="1"/>"##);
        d.add_basting_box(3.0).unwrap();
        assert_eq!((sides(&d, 0)[1], sides(&d, 0)[3]), (-7.0, 7.0), "half of 4 mm, and 5");
        // Nothing sewn: nothing to go round.
        let mut d = doc(ART);
        d.shapes.iter_mut().for_each(|s| s.params.kind = Some(Kind::Skip));
        assert!(d.add_basting_box(3.0).is_err() && !d.too_big_to_baste());
        assert!(doc("").add_basting_box(3.0).is_err());
    }

    /// Round a design in a layer that's been moved and turned, in a file
    /// that isn't in millimetres.
    #[test]
    fn it_fits_a_design_in_a_layer_in_another_scale() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 500 500">
            <g id="layer1" transform="translate(300 200) rotate(90) scale(5)"><rect id="leaf_fill" x="0" y="0" width="20" height="10" fill="#336699"/></g></svg>"##;
        let mut d = Document::from_svg(svg, "t", None).unwrap();
        d.settings.set_hoop(Hoop::rect(100.0, 100.0), None);
        let leaf = crate::design::geometry_bounds(&d.shapes[0]);
        d.add_basting_box(3.0).unwrap();
        for _ in 0..2 {
            let want = [leaf.min.x - 50.0, leaf.min.y - 50.0, leaf.max.x + 50.0, leaf.max.y + 50.0];
            assert_eq!(sides(&d, 0), want.map(|v| (v * 10.0).round() / 100.0));
            d.add_basting_box(3.0).unwrap();
        }
    }

    /// A point of it moved, it's still the box.
    #[test]
    fn reshaped_its_still_the_box() {
        let mut d = doc(ART);
        d.add_basting_box(3.0).unwrap();
        let mut path = d.edit_path(0).unwrap();
        path[0].anchors[0].p.x -= 40.0;
        d.set_path(0, &path).unwrap();
        let made = d.add_basting_box(3.0).unwrap();
        assert!(made.refitted);
        assert_eq!(sides(&d, 0), [-15.0, -13.0, 15.0, 13.0]);
    }

    /// A design and its box copied beside themselves: the box goes round
    /// both, the copy left as it is, and stays put when asked for again.
    #[test]
    fn a_copy_of_it_is_an_object_like_the_rest() {
        let mut d = doc(ART);
        d.settings.set_hoop(Hoop::rect(200.0, 200.0), None);
        d.add_basting_box(3.0).unwrap();
        d.duplicate(&[0, 1, 2], P::new(400.0, 0.0)).unwrap();
        assert_eq!(d.shapes.len(), 6);
        for _ in 0..2 {
            assert_eq!(d.add_basting_box(3.0).unwrap().index, 0);
            let copy = (1..6).find(|&i| d.name_of(i).starts_with("basting_box")).unwrap();
            assert_eq!(sides(&d, copy), [25.0, -13.0, 55.0, 13.0]);
            let [l, t, r, b] = sides(&d, 0);
            // (Round the copied box and the line it's drawn with.)
            assert!((l + 15.0).abs() < 0.01 && (r - 60.15).abs() < 0.01, "{l} {r}");
            assert!((t + 18.15).abs() < 0.01 && (b - 18.15).abs() < 0.01, "{t} {b}");
        }
    }
}
