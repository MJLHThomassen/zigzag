//! Object › Path › Make Redwork: lines in one thread become one object
//! that's sewn as redwork (see [`crate::stitch::redwork`]). Each stays the
//! line it was, one of the object's own: only the way they're sewn is new.

use super::Document;
use super::merge::{Form, Joined, Pairs, merge_stroke_width, merged_run_params};
use crate::bezier::BezPath;
use crate::params::Kind;
use crate::stitch::satin::rails_from_subpaths;
use crate::svg::{Geometry, Part};
use anyhow::{Result, anyhow, bail};
use std::collections::BTreeMap;

impl Document {
    /// Whether object `i` is lines that could be sewn as redwork: in
    /// running stitch, or a satin along a line (not between two).
    fn redwork_form(&self, i: usize) -> Option<Form> {
        let s = self.shapes.get(i)?;
        if s.params.hidden() || s.params.locked() || s.stitches.is_some() {
            return None;
        }
        match (&s.part, &s.geometry, s.params.kind) {
            (Part::Stroke, Geometry::Stroke { .. }, Some(Kind::Run)) => Some(Form::Stroke),
            (Part::Stroke, Geometry::Stroke { lines, .. }, Some(Kind::Satin)) => {
                let column = s.can_pair_rails() && rails_from_subpaths(lines, s.params.satin_rails()).is_some();
                (!column).then_some(Form::Stroke)
            }
            (Part::Fill, _, Some(Kind::Run)) => Some(Form::Fill),
            _ => None,
        }
    }

    /// Whether Make Redwork is offered for `indices`: lines, or one that
    /// isn't redwork already. (Asked for as the menus are drawn: which of
    /// many satins are columns isn't worked out until it's chosen.)
    pub fn can_make_redwork(&self, indices: &[usize]) -> bool {
        if let &[only] = indices {
            return self.redwork_form(only).is_some() && !self.shapes[only].params.is_redwork();
        }
        indices.iter().filter_map(|&i| self.shapes.get(i)).any(|s| {
            !s.params.hidden()
                && !s.params.locked()
                && s.stitches.is_none()
                && match s.params.kind {
                    Some(Kind::Run) => true,
                    Some(Kind::Satin) => s.part == Part::Stroke,
                    _ => false,
                }
        })
    }

    /// Sew the lines among `indices` as redwork: those of a thread as one
    /// object, but for any that a stop, or something sewn between that it
    /// lies on, keeps from being sewn with the first. An outline, text or
    /// a filled shape's edge is sewn as redwork by itself. The basting box
    /// isn't one of the drawing's lines, and is left as it is among others:
    /// it's to be pulled out again. Returns the objects' indices, and how
    /// many lines they were.
    pub fn make_redwork(&mut self, indices: &[usize]) -> Result<(Vec<usize>, usize)> {
        let basting = self.basting_box().filter(|_| indices.len() > 1);
        let mut lines: Vec<usize> =
            indices.iter().copied().filter(|&i| Some(i) != basting && self.redwork_form(i).is_some()).collect();
        lines.sort_unstable();
        lines.dedup();
        if lines.is_empty() {
            bail!("select lines sewn in running stitch or satin; unlock or show them, and discard stitches edited by hand");
        }
        let referenced = self.href_referenced_ids();
        let (joining, mut alone): (Vec<usize>, Vec<usize>) = lines.iter().partition(|&&i| {
            let s = &self.shapes[i];
            self.redwork_form(i) == Some(Form::Stroke)
                && !s.outline
                && self.trace_id(i).is_none()
                && !referenced.contains(s.id.as_str())
        });
        let mut threads: BTreeMap<[u8; 3], Vec<usize>> = BTreeMap::new();
        for i in joining {
            threads.entry(self.shapes[i].color).or_default().push(i);
        }
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for members in threads.values().filter(|m| m.len() > 1) {
            let pairs = Pairs::new(self, members, Form::Stroke);
            let mut left: Vec<usize> = (0..members.len()).collect();
            while let Some(&first) = left.first() {
                let (group, rest) = left.iter().partition(|&&m| m == first || pairs.in_the_way(first, m).is_none());
                left = rest;
                let group: Vec<usize> = group;
                groups.push(group.into_iter().map(|m| members[m]).collect());
            }
        }
        alone.extend(threads.values().filter(|m| m.len() == 1).map(|m| m[0]));
        alone.extend(groups.iter().filter(|g| g.len() == 1).map(|g| g[0]));
        groups.retain(|g| g.len() > 1);

        let paths = if groups.is_empty() { Vec::new() } else { self.all_edit_paths() };
        let mut jobs: Vec<Joined> = Vec::new();
        for members in groups {
            let mut path = BezPath::new();
            for &i in &members {
                path.extend(paths.get(i).and_then(|p| p.clone()).ok_or_else(|| anyhow!("couldn't read a line's path"))?);
            }
            let (first, last) = (&self.shapes[members[0]].params, &self.shapes[members[members.len() - 1]].params);
            let mut params = merged_run_params(self, &members, first, last);
            merge_stroke_width(self, &members, &mut params);
            (params.redwork, params.repeats) = (Some(true), None);
            jobs.push(Joined { members, path, params });
        }
        let mut uids: Vec<usize> = alone.iter().map(|&i| self.shapes[i].uid).collect();
        for &i in &alone {
            let p = &mut self.shapes[i].params;
            (p.kind, p.redwork) = (Some(Kind::Run), Some(true));
        }
        if jobs.is_empty() {
            self.sync()?;
        } else {
            let made = self.become_one(jobs)?;
            uids.extend(made.iter().map(|&i| self.shapes[i].uid));
        }
        let mut made = self.uid_indices(&uids);
        made.sort_unstable();
        Ok((made, lines.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::{mark_param, outline_at};
    use crate::geom::{P, Polyline};

    fn doc(body: &str) -> Document {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="90mm" viewBox="0 0 80 90">{body}</svg>"#
        );
        Document::from_svg(&svg, "t", None).unwrap()
    }

    fn line(id: &str, d: &str, color: &str) -> String {
        format!(r##"<path id="{id}" d="{d}" fill="none" stroke="{color}" stroke-width="0.4"/>"##)
    }

    /// A flower: a stem with two leaves, their veins, three petals and
    /// their stamens. The stem curves, so the leaves stop 0.4 and 0.6 mm
    /// short of it, as they do when they're drawn by eye.
    const FLOWER: [&str; 11] = [
        "M40 78 C38 62 42 50 40 38",
        "M40 62 C30 60 24 54 20 46 C30 46 38 52 40 62",
        "M40 62 C34 57 28 51 24 48.5",
        "M40 68 C50 66 56 60 60 52 C50 52 42 58 40 68",
        "M40 68 C46 63 52 58 56 55",
        "M40 38 C34 34 34 26 40 22 C46 26 46 34 40 38",
        "M40 38 C32 40 25 36 24 29 C31 27 38 31 40 38",
        "M40 38 C48 40 55 36 56 29 C49 27 42 31 40 38",
        "M40 22 L40 14",
        "M24 29 L17 24",
        "M56 29 L63 24",
    ];

    fn flower() -> Document {
        doc(&FLOWER.iter().enumerate().map(|(k, d)| line(&format!("p{k}"), d, "#c8102e")).collect::<String>())
    }

    fn sewn(d: &Document) -> Vec<Polyline> {
        d.plan().blocks.iter().flat_map(|b| b.runs.iter().map(|r| r.pts.clone())).collect()
    }

    fn long(l: &[P]) -> f64 {
        l.windows(2).map(|w| w[0].dist(w[1])).sum()
    }

    fn drawn(d: &Document) -> f64 {
        d.shapes
            .iter()
            .filter_map(|s| match &s.geometry {
                Geometry::Stroke { lines, .. } => Some(lines.iter().map(|(l, _)| long(l)).sum::<f64>()),
                _ => None,
            })
            .sum()
    }

    #[test]
    fn a_flower_drawn_in_lines_is_sewn_in_one_piece() {
        let mut d = flower();
        assert!(d.plan().trim_count() >= 4);
        let was = drawn(&d);
        let all: Vec<usize> = (0..d.shapes.len()).collect();
        assert!(d.can_make_redwork(&all));
        assert_eq!(d.make_redwork(&all).unwrap(), (vec![0], 11));
        assert!(!d.can_make_redwork(&[0]), "it's one already");
        let check = |d: &Document, when: &str| {
            assert_eq!(d.shapes.len(), 1, "{when}");
            assert!((drawn(d) - was).abs() < 1.0, "{when}: the lines are as they were");
            let Geometry::Stroke { lines, .. } = &d.shapes[0].geometry else { panic!("lines") };
            assert_eq!(lines.len(), 11, "{when}: and as many");
            let pieces = sewn(d);
            assert_eq!((pieces.len(), d.plan().trim_count()), (1, 0), "{when}");
            assert!(pieces[0][0].dist(*pieces[0].last().unwrap()) < 5.0, "{when}: it ends where it began");
            // Twice as long as what's drawn, but for the two gaps, the ends
            // tied off and what a stitch cuts off a curve.
            let twice = long(&pieces[0]) / was;
            assert!((1.97..2.03).contains(&twice), "{when}: {twice}");
        };
        check(&d, "made");
        let again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        check(&again, "opened again");
        assert!(again.shapes[0].params.is_redwork());
        assert_eq!(sewn(&again).len(), 1);
    }

    #[test]
    fn its_lines_are_taken_apart_again_as_they_were() {
        let mut d = flower();
        d.make_redwork(&(0..11).collect::<Vec<_>>()).unwrap();
        let (apart, _) = d.release_compound(&[0]).unwrap();
        assert_eq!(apart.len(), 11);
        assert_eq!(d.shapes.len(), 11);
    }

    #[test]
    fn moving_a_line_changes_the_way_and_nothing_is_cut() {
        let mut d = flower();
        d.make_redwork(&(0..11).collect::<Vec<_>>()).unwrap();
        // The last stamen, joined to another petal.
        let mut path = d.all_edit_paths()[0].clone().unwrap();
        let end = path[8].anchors[0].p;
        path[10].anchors[0].p = end;
        (path[10].anchors[0].h_in, path[10].anchors[0].h_out) = (end, end);
        d.set_paths(&[(0, path)]).unwrap();
        assert_eq!(d.plan().trim_count(), 0);
        assert_eq!(sewn(&d).len(), 1);
    }

    #[test]
    fn a_line_further_than_the_gap_has_a_piece_of_its_own() {
        let body: String = [("a", "M10 10 L30 10"), ("b", "M31.5 10 L50 10")].map(|(id, l)| line(id, l, "#c00")).concat();
        let mut d = doc(&body);
        d.make_redwork(&[0, 1]).unwrap();
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(sewn(&d).iter().map(|l| (long(l) / 100.0).round() as i64).sum::<i64>(), 8, "all of it, twice");
        d.shapes[0].params.redwork_gap = Some(2.0);
        let pieces = sewn(&d);
        assert_eq!(pieces.len(), 1);
        assert!((long(&pieces[0]) - 800.0).abs() < 30.0, "{}", long(&pieces[0]));
    }

    #[test]
    fn each_thread_is_one_redwork_and_a_stop_or_whats_between_is_kept() {
        let mut d = doc(&(line("a", "M10 10 L30 10", "#cc0000")
            + &line("b", "M10 20 L30 20", "#0000cc")
            + &line("c", "M30 10 L50 10", "#cc0000")
            + &line("e", "M30 20 L50 20", "#0000cc")));
        assert_eq!(d.make_redwork(&[0, 1, 2, 3]).unwrap(), (vec![0, 1], 4));
        assert_eq!(d.plan().trim_count(), 0);
        let between = line("a", "M10 10 L30 10", "#cc0000")
            + r##"<rect id="leaf" x="25" y="5" width="20" height="10" fill="#00aa00"/>"##
            + &line("b", "M30 10 L50 10", "#cc0000");
        let mut d = doc(&between);
        let (made, lines) = d.make_redwork(&[0, 1, 2]).unwrap();
        assert_eq!((made.len(), lines, d.shapes.len()), (2, 2, 3), "it's still on the leaf");
        assert!(made.iter().all(|&i| d.shapes[i].params.is_redwork()));
        let mut d = doc(&(line("a", "M10 10 L30 10", "#cc0000") + &line("b", "M30 10 L50 10", "#cc0000")));
        d.shapes[0].params.stop = Some(true);
        assert_eq!(d.make_redwork(&[0, 1]).unwrap().0.len(), 2);
        assert_eq!(d.shapes[0].params.stop, Some(true));
    }

    #[test]
    fn a_satin_line_becomes_one_and_what_isnt_a_line_is_left() {
        let mut d = doc(r##"<path id="wide" d="M10 10 L30 10" fill="none" stroke="#c00" stroke-width="2"/>
            <rect id="patch" x="25" y="30" width="20" height="10" fill="#00aa00"/>
            <path id="column" d="M10 60 L40 60 M10 64 L40 64" fill="none" stroke="#c00" stroke-width="2"/>"##);
        assert_eq!(d.shapes[0].params.kind, Some(Kind::Satin));
        d.shapes[2].params.kind = Some(Kind::Satin);
        assert!(d.can_make_redwork(&[0]) && !d.can_make_redwork(&[1]) && !d.can_make_redwork(&[2]));
        assert!(d.make_redwork(&[1, 2]).is_err());
        assert_eq!(d.make_redwork(&[0, 1, 2]).unwrap(), (vec![0], 1));
        assert_eq!(d.shapes[0].params.kind, Some(Kind::Run));
        assert_eq!(d.shapes[2].params.kind, Some(Kind::Satin));
        d.shapes[0].params.lock = Some(true);
        assert!(!d.can_make_redwork(&[0]));
    }

    #[test]
    fn it_starts_at_a_point_on_any_of_its_lines() {
        let mut d = flower();
        d.make_redwork(&(0..11).collect::<Vec<_>>()).unwrap();
        for k in [0, 1, 8, 10] {
            let Geometry::Stroke { lines, .. } = &d.shapes[0].geometry else { panic!("lines") };
            for at in [lines[k].0[0], lines[k].0[lines[k].0.len() / 2], *lines[k].0.last().unwrap()] {
                let s = &d.shapes[0];
                let t = mark_param(&s.geometry, &s.params, at);
                d.shapes[0].params.start = t;
                let back = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
                let s = &back.shapes[0];
                assert!(outline_at(&s.geometry, s.params.start.unwrap()).unwrap().dist(at) < 3.0, "{k}: {t:?}");
                let pieces = sewn(&back);
                assert_eq!(pieces.len(), 1);
                let (a, b) = (pieces[0][0], *pieces[0].last().unwrap());
                assert!(a.dist(at) < 12.0 && b.dist(at) < 12.0, "{k}: {a:?} {b:?}, not {at:?}");
            }
        }
    }

    #[test]
    fn a_shapes_edge_and_a_shapes_outline_are_redwork_by_themselves() {
        let mut d = doc(r##"<rect id="patch" x="10" y="10" width="20" height="10" fill="#c00"/>
            <rect id="other" x="40" y="10" width="20" height="10" fill="#0a0" stroke="#c00" stroke-width="0.3"/>"##);
        d.shapes[0].params.kind = Some(Kind::Run);
        let outline = d.shapes.iter().position(|s| s.outline).unwrap();
        assert_eq!(d.make_redwork(&[0, outline]).unwrap(), (vec![0, outline], 2));
        assert_eq!(d.shapes.len(), 3);
        let red: f64 = d.plan().blocks.iter().filter(|b| b.color == [0xcc, 0, 0]).flat_map(|b| &b.runs).map(|r| long(&r.pts)).sum();
        assert!((red - 4.0 * 600.0).abs() < 60.0, "each edge twice: {red}");
    }

    /// Everything selected, the basting box round it too: with its stop or
    /// without, it's sewn once and first, as it was.
    #[test]
    fn a_basting_box_isnt_made_part_of_it() {
        for stop in [Some(true), None] {
            let mut d = flower();
            assert_eq!(d.add_basting_box(3.0).unwrap().index, 0);
            d.shapes[0].params.stop = stop;
            let was = (d.shapes[0].uid, d.shapes[0].params.clone());
            let all: Vec<usize> = (0..d.shapes.len()).collect();
            assert_eq!(d.make_redwork(&all).unwrap(), (vec![1], 11));
            assert_eq!((d.shapes[0].uid, d.shapes[0].params.clone()), was);
            let plan = d.plan();
            assert_eq!((d.shapes.len(), plan.sew_order[0]), (2, 0));
            // Fitted again, it goes round the drawing, not round itself.
            assert!(d.add_basting_box(3.0).unwrap().refitted);
            assert!(d.shapes[1].params.is_redwork());
        }
    }

    /// A layer named after it isn't one: only `redwork=1` says so.
    #[test]
    fn a_layer_called_redwork_is_sewn_as_it_was() {
        let lines = line("a", "M10 10 L30 10", "#c00") + &line("b", "M30 10 L50 10", "#c00");
        let d = doc(&format!(r#"<g id="redwork">{lines}</g>"#));
        assert!(d.shapes.iter().all(|s| s.params.redwork.is_none()));
        let d = doc(&format!(r#"<g id="flower_redwork=1">{lines}</g>"#));
        assert!(d.shapes.iter().all(|s| s.params.is_redwork()));
    }

    /// A design that doesn't ask for it is sewn as it was; and each design
    /// is planned the same whatever was planned before it.
    #[test]
    fn nothing_changes_until_its_asked_for() {
        let mut d = flower();
        let plain = sewn(&d);
        d.shapes[0].params.redwork = Some(false);
        d.shapes[0].params.redwork_gap = Some(3.0);
        assert_eq!(sewn(&d), plain);
        let mut cache = crate::design::PlanCache::default();
        d.plan_cached(&mut cache);
        d.make_redwork(&(0..11).collect::<Vec<_>>()).unwrap();
        for gap in [Some(0.0), None, Some(2.0)] {
            d.shapes[0].params.redwork_gap = gap;
            let runs = |p: crate::design::Design| p.blocks.iter().flat_map(|b| b.runs.iter().map(|r| r.pts.clone())).collect::<Vec<_>>();
            assert_eq!(runs(d.plan_cached(&mut cache)), sewn(&d), "{gap:?}");
        }
    }
}
