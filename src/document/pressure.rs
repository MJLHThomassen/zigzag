//! The pen pressure kept along a painted line, through edits of its path
//! (see [`crate::stitch::pressure`]). Every edit that writes a path takes
//! it over to the new one ([`Document::pressure_along`]); one that makes a
//! path of two objects' says which ([`Document::pressure_of`]).

use super::Document;
use crate::bezier::BezPath;
use crate::stitch::pressure::Pressure;
use std::sync::Arc;

/// Paths, each with the pressure along its lines.
pub type Pressed = Vec<(BezPath, Option<Arc<Pressure>>)>;

impl Document {
    /// The outlines of the objects at `indices`, with the pen pressure
    /// along each: what a path about to be made of them takes it from.
    /// Nothing if none of them has any.
    pub fn pressure_of(&self, indices: &[usize]) -> Pressed {
        let kept = |i: usize| self.shapes.get(i).and_then(|s| s.pressure.clone());
        if indices.iter().all(|&i| kept(i).is_none()) {
            return Vec::new();
        }
        let Ok(tree) = self.parsed() else { return Vec::new() };
        indices
            .iter()
            .filter_map(|&i| Some((self.usvg_path(&tree, i).ok()?.0, kept(i))))
            .collect()
    }

    /// The pressure along `path`, made of the outlines `of`.
    pub fn pressure_along(path: &BezPath, of: &Pressed) -> Option<Arc<Pressure>> {
        let from: Vec<_> = of.iter().map(|(p, kept)| (&p[..], kept.as_deref())).collect();
        Pressure::carried(&from, path).map(Arc::new)
    }

    /// Give object `uid`, and the other part of its element if it has one,
    /// this pen pressure along its path.
    pub fn keep_pressure(&mut self, uid: usize, pressure: Option<Arc<Pressure>>) {
        let Some(id) = self.shapes.iter().find(|s| s.uid == uid).map(|s| s.id.clone()) else {
            return;
        };
        for s in &mut self.shapes {
            if s.uid == uid || (!id.is_empty() && s.id == id) {
                s.pressure.clone_from(&pressure);
            }
        }
    }

    /// [`Document::set_path`] for a path whose points were moved: a painted
    /// line's pen pressure goes with them, each point keeping its own.
    /// (Otherwise a line made shorter would be one that was cut.)
    pub fn set_moved_path(&mut self, index: usize, path: &BezPath) -> anyhow::Result<()> {
        let uid = self.shapes.get(index).map(|s| s.uid);
        let was = self.pressure_of(&[index]);
        self.set_path(index, path)?;
        if let (Some(uid), Some((was, Some(kept)))) = (uid, was.first()) {
            self.keep_pressure(uid, kept.moved(was, path).map(Arc::new));
        }
        Ok(())
    }

    /// Whether an object at `indices` is sewn as wide as a pen was pressed,
    /// or could be: a line painted with a pen that says how hard.
    pub fn has_pressure(&self, indices: &[usize]) -> bool {
        indices.iter().any(|&i| self.shapes.get(i).is_some_and(|s| s.pressure.is_some()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bezier::{self, SubPath};
    use crate::geom::P;
    use crate::params::Kind;
    use crate::stitch::pressure::{ATTR, Recording};
    use crate::stitch::satin::SatinBrush;
    use crate::svg::Geometry;

    /// A line 60 mm long, painted light, then hard, then light again, up to
    /// 4 mm wide.
    fn painted() -> Document {
        let mut d = Document::empty();
        let path = vec![SubPath {
            anchors: [-300.0, 0.0, 300.0].map(|x| bezier::Anchor::corner(P::new(x, 0.0))).to_vec(),
            closed: false,
        }];
        let i = d.add_drawing_stroke(&path, [20, 40, 160], Kind::Satin, 4.0).unwrap();
        d.shapes[i].params.satin_brush = Some(SatinBrush::Pressure);
        let r = Recording::new([(0.0, 0.25), (0.5, 1.0), (1.0, 0.25)]);
        d.shapes[i].pressure = Pressure::of(vec![r]).map(Arc::new);
        d.sync().unwrap();
        d
    }

    /// How wide object `i` sews nearest `x`, mm.
    fn width(d: &Document, i: usize, x: f64) -> f64 {
        let rails: Vec<_> = crate::design::satin_rails(&d.shapes[i]).into_iter().map(|r| r.unwrap()).collect();
        let pairs = rails.iter().flat_map(|r| r.a.iter().zip(&r.b));
        let off = |a: P, b: P| ((a.x + b.x) / 2.0 - x).abs();
        let (a, b) = pairs.min_by(|m, n| off(*m.0, *m.1).total_cmp(&off(*n.0, *n.1))).unwrap();
        a.dist(*b) / 10.0
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.12
    }

    fn reopened(d: &mut Document) -> Document {
        Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap()
    }

    #[test]
    fn a_painted_lines_pressure_is_saved_and_opened() {
        let mut d = painted();
        assert!(near(width(&d, 0, 0.0), 4.0) && near(width(&d, 0, -300.0), 1.0), "{}", width(&d, 0, -300.0));
        let svg = d.to_svg().unwrap();
        assert_eq!(svg.matches(ATTR).count(), 1, "{svg}");
        let mut again = reopened(&mut d);
        assert_eq!(again.shapes[0].pressure, d.shapes[0].pressure);
        assert_eq!(again.shapes[0].params.satin_brush, Some(SatinBrush::Pressure));
        assert_eq!(again.to_svg().unwrap(), svg, "saved again, it's the same");
        // Round, it's one width, and Pressure finds the widths again.
        again.shapes[0].params.satin_brush = None;
        let mut round = reopened(&mut again);
        assert!(near(width(&round, 0, -300.0), 4.0) && near(width(&round, 0, 0.0), 4.0));
        round.shapes[0].params.satin_brush = Some(SatinBrush::Pressure);
        assert!(near(width(&round, 0, -300.0), 1.0));
        // Wider all along with another Width.
        round.shapes[0].params.width = Some(6.0);
        assert!(near(width(&round, 0, 0.0), 6.0) && near(width(&round, 0, -300.0), 1.5));
        // Taken off, so is the attribute.
        round.shapes[0].pressure = None;
        assert!(!round.to_svg().unwrap().contains(ATTR));
    }

    #[test]
    fn the_plan_follows_the_pressure() {
        let mut d = painted();
        let opt = crate::design::PlanOptions::default();
        let count = |d: &Document| crate::design::plan("t", &d.shapes, &opt).stitch_count();
        let pressed = count(&d);
        let mut cache = crate::design::PlanCache::default();
        let kept = crate::design::plan_cached("t", &d.shapes, &opt, &mut cache).stitch_count();
        assert_eq!(pressed, kept);
        d.shapes[0].pressure = Pressure::of(vec![Recording::new([(0.0, 1.0), (1.0, 0.3)])]).map(Arc::new);
        let other = crate::design::plan_cached("t", &d.shapes, &opt, &mut cache);
        assert_eq!(other.stitch_count(), count(&d), "stitches kept from before aren't used for other widths");
        let span = |p: &crate::design::Design| {
            let points = p.blocks.iter().flat_map(|b| &b.runs).flat_map(|r| &r.pts);
            points.filter(|q| q.x < -280.0).map(|q| q.y.abs()).fold(0.0, f64::max)
        };
        assert!(span(&other) > 15.0, "{}", span(&other));
    }

    #[test]
    fn a_cut_line_keeps_its_widths_on_both_sides() {
        let mut d = painted();
        let made = d.scissors(0, 0, 0, 0.5).unwrap();
        assert_eq!(made.len(), 2);
        for d in [&d.clone(), &reopened(&mut d)] {
            let (first, second) = (made[0], made[1]);
            assert!(near(width(d, first, -300.0), 1.0) && near(width(d, first, -150.0), 2.5));
            assert!(near(width(d, second, -150.0), 2.5) && near(width(d, second, 0.0), 4.0));
            assert!(near(width(d, second, 300.0), 1.0));
        }
        // And joined again, it's the line it was.
        let i = d.join_ends(made[0], (0, true), made[1], (0, false), 1.0).unwrap();
        for x in [-300.0, -150.0, 0.0, 150.0, 300.0] {
            assert!(near(width(&d, i, x), width(&painted(), 0, x)), "{x}: {}", width(&d, i, x));
        }
    }

    #[test]
    fn a_line_rubbed_out_in_the_middle_keeps_its_widths_either_side() {
        // (Painted with another brush for now, it can still be given its
        // widths.)
        for brush in [Some(SatinBrush::Pressure), None] {
            let mut d = painted();
            d.shapes[0].params.satin_brush = brush;
            let r = 50.0;
            let band = vec![[(-r, -r), (r, -r), (r, r), (-r, r)].map(|(x, y)| P::new(x, y)).to_vec()];
            let made = d.erase(&[0], &band, &|p| p.x.abs() < r, 1.0).unwrap().objects;
            assert_eq!(made.len(), 2);
            let mut d = reopened(&mut d);
            for s in &mut d.shapes {
                s.params.satin_brush = Some(SatinBrush::Pressure);
            }
            assert!(near(width(&d, 0, -300.0), 1.0) && near(width(&d, 0, -150.0), 2.5), "{brush:?}");
            assert!(near(width(&d, 1, 150.0), 2.5) && near(width(&d, 1, 300.0), 1.0), "{brush:?}");
        }
    }

    #[test]
    fn two_painted_lines_in_one_path_come_apart_with_their_own_widths() {
        let mut d = painted();
        let mut path = d.edit_path(0).unwrap();
        path.push(SubPath {
            anchors: [-300.0, 300.0].map(|x| bezier::Anchor::corner(P::new(x, 200.0))).to_vec(),
            closed: false,
        });
        let lines = [[(0.0, 0.25), (1.0, 1.0)], [(0.0, 1.0), (1.0, 0.5)]].map(Recording::new);
        d.set_path(0, &path).unwrap();
        d.shapes[0].pressure = Pressure::of(lines.to_vec()).map(Arc::new);
        let (made, _) = d.release_compound(&[0]).unwrap();
        assert_eq!(made.len(), 2);
        let d = reopened(&mut d);
        assert!(near(width(&d, 0, -300.0), 1.0) && near(width(&d, 0, 300.0), 4.0));
        assert!(near(width(&d, 1, -300.0), 4.0) && near(width(&d, 1, 300.0), 2.0));
    }

    #[test]
    fn painted_lines_merged_as_runs_keep_their_widths() {
        let mut d = painted();
        let on = vec![SubPath {
            anchors: [(300.0, 0.0), (300.0, 400.0)].map(|(x, y)| bezier::Anchor::corner(P::new(x, y))).to_vec(),
            closed: false,
        }];
        let i = d.add_drawing_stroke(&on, [20, 40, 160], Kind::Satin, 4.0).unwrap();
        d.shapes[i].pressure = Pressure::of(vec![Recording::new([(0.0, 0.25), (1.0, 1.0)])]).map(Arc::new);
        for s in &mut d.shapes {
            s.params = crate::params::Params { kind: Some(Kind::Run), ..Default::default() };
        }
        d.sync().unwrap();
        assert_eq!(d.merge_runs(&[0, 1]).unwrap().len(), 1);
        assert_eq!(d.shapes.len(), 1);
        let kept = d.shapes[0].pressure.clone().unwrap();
        let line = kept.line(0).unwrap();
        // (600 units of the one, 400 of the other.)
        let turned = line.at(0.0) > 0.6;
        let at = |t: f64| line.at(if turned { 1.0 - t } else { t });
        for (t, p) in [(0.0, 0.25), (0.3, 1.0), (0.6, 0.25), (1.0, 1.0)] {
            assert!((at(t) - p).abs() < 0.04, "{t}: {line:?}");
        }
    }

    #[test]
    fn lines_made_redwork_keep_how_hard_they_were_painted() {
        let mut d = painted();
        let on = vec![SubPath {
            anchors: [(300.0, 0.0), (300.0, 400.0)].map(|(x, y)| bezier::Anchor::corner(P::new(x, y))).to_vec(),
            closed: false,
        }];
        d.add_drawing_stroke(&on, [20, 40, 160], Kind::Run, 0.4).unwrap();
        d.shapes[0].params = crate::params::Params { kind: Some(Kind::Run), ..Default::default() };
        d.sync().unwrap();
        let (made, lines) = d.make_redwork(&[0, 1]).unwrap();
        assert_eq!((made.len(), lines, d.shapes.len()), (1, 2, 1));
        let mut again = reopened(&mut d);
        assert_eq!(again.shapes[0].pressure, d.shapes[0].pressure);
        // A satin again, the painted line has its widths, and the one drawn
        // without a pen is even.
        let p = &mut again.shapes[0].params;
        *p = crate::params::Params { kind: Some(Kind::Satin), width: Some(4.0), ..Default::default() };
        p.satin_brush = Some(SatinBrush::Pressure);
        assert!(near(width(&again, 0, -300.0), 1.0) && near(width(&again, 0, 0.0), 4.0), "{}", width(&again, 0, -300.0));
    }

    #[test]
    fn layers_under_a_painted_satin_stay_under_it_where_its_narrow() {
        let mut d = painted();
        let opt = crate::design::PlanOptions::default();
        let sewn = |d: &Document| -> Vec<P> {
            let plan = crate::design::plan("t", &d.shapes, &opt);
            plan.blocks.iter().flat_map(|b| &b.runs).flat_map(|r| &r.pts).copied().collect()
        };
        let flat = sewn(&d).len();
        d.shapes[0].params.pads = Some(2);
        let raised = sewn(&d);
        assert!(raised.len() > flat, "{} {flat}", raised.len());
        // (A layer as wide as the line's widest would reach 1.3 mm out at
        // its ends, which are 1 mm across.)
        for q in raised {
            let half = width(&d, 0, q.x) / 2.0 * 10.0;
            assert!(q.y.abs() <= half + 5.0, "{q:?} {half}");
        }
    }

    #[test]
    fn a_line_turned_round_reversed_or_simplified_keeps_its_widths() {
        let mut d = painted();
        // (Hard at one end, so that it shows which.)
        d.shapes[0].pressure = Pressure::of(vec![Recording::new([(0.0, 1.0), (1.0, 0.25)])]).map(Arc::new);
        d.reverse_paths(&[0]).unwrap();
        assert!(near(width(&d, 0, -300.0), 4.0) && near(width(&d, 0, 300.0), 1.0));
        d.simplify_paths(&[0], 5.0).unwrap();
        assert!(near(width(&d, 0, -300.0), 4.0) && near(width(&d, 0, 0.0), 2.5) && near(width(&d, 0, 300.0), 1.0));
        // Moved, it goes along.
        d.transform(&[0], crate::geom::translation(P::new(50.0, 80.0))).unwrap();
        assert!(near(width(&d, 0, -250.0), 4.0) && near(width(&d, 0, 350.0), 1.0));
        let copies = d.duplicate(&[0], P::new(0.0, 100.0)).unwrap();
        assert_eq!(d.shapes[copies[0]].pressure, d.shapes[0].pressure);
    }

    #[test]
    fn a_dragged_point_keeps_its_width() {
        let mut d = painted();
        let mut path = d.edit_path(0).unwrap();
        // The end drawn in along the line itself.
        path[0].anchors[2] = bezier::Anchor::corner(P::new(100.0, 0.0));
        let mut cut = d.clone();
        d.set_moved_path(0, &path).unwrap();
        assert!(near(width(&d, 0, 0.0), 4.0) && near(width(&d, 0, 100.0), 1.0), "{}", width(&d, 0, 100.0));
        let d = reopened(&mut d);
        assert!(near(width(&d, 0, 100.0), 1.0));
        // Set as the path it is, it's what was there.
        cut.set_path(0, &path).unwrap();
        assert!(near(width(&cut, 0, 100.0), 3.0));
    }

    #[test]
    fn a_closed_line_is_sewn_as_it_was_pressed_all_round() {
        let mut d = Document::empty();
        // A figure of eight, which crosses itself: its border runs round
        // its outline, not along the line as it was painted.
        for crossed in [false, true] {
            let mut pts = [(-200.0, -200.0), (200.0, -200.0), (200.0, 200.0), (-200.0, 200.0)];
            if crossed {
                pts.swap(2, 3);
            }
            let anchors = pts.map(|(x, y)| bezier::Anchor::corner(P::new(x, y))).to_vec();
            let i = d.add_drawing_stroke(&vec![SubPath { anchors, closed: true }], [0; 3], Kind::Satin, 4.0).unwrap();
            let p = &mut d.shapes[i].params;
            (p.border, p.width, p.satin_brush) = (Some(true), Some(4.0), Some(SatinBrush::Pressure));
            // Light along the top, hard along the bottom.
            let length = if crossed { 800.0 + 800.0 * 2f64.sqrt() } else { 1600.0 };
            let side = |d: f64| d / length;
            let down = if crossed { 400.0 * 2f64.sqrt() } else { 400.0 };
            let r = Recording::new([
                (0.0, 0.3), (side(400.0), 0.3), (side(400.0 + down), 1.0), (side(800.0 + down), 1.0), (1.0, 0.3),
            ]);
            d.shapes[i].pressure = Pressure::of(vec![r]).map(Arc::new);
            d.sync().unwrap();
            assert!(matches!(d.shapes[i].geometry, Geometry::Fill { .. }));
            let rails: Vec<_> = crate::design::satin_rails(&d.shapes[i]).into_iter().map(|r| r.unwrap()).collect();
            let across = |y: f64| {
                rails
                    .iter()
                    .flat_map(|r| r.a.iter().zip(&r.b))
                    .map(|(a, b)| (*a, *b, a.lerp(*b, 0.5)))
                    .filter(|(_, _, m)| m.x.abs() < 60.0 && (m.y - y).abs() < 25.0)
                    .map(|(a, b, _)| a.dist(b) / 10.0)
                    .collect::<Vec<_>>()
            };
            let (top, bottom) = (across(-200.0), across(200.0));
            assert!(!top.is_empty() && top.iter().all(|w| near(*w, 1.2)), "{crossed} {top:?}");
            assert!(!bottom.is_empty() && bottom.iter().all(|w| near(*w, 4.0)), "{crossed} {bottom:?}");
        }
    }
}
