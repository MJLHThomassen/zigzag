//! Pen pressure along a painted line: what the Pressure brush takes its
//! width from ([`super::satin::SatinBrush::Pressure`]).
//!
//! What's kept is how hard the pen was pressed, not how wide the satin is:
//! the brush's Width stays the widest the stroke gets, and another Width
//! makes all of it wider or narrower. It's kept by how far along the line
//! each reading is, a fraction of its length, beside the path in the SVG
//! ([`ATTR`]), so the stroke stays one line to edit. [`carry`] takes it over
//! to the line an edit makes of it.
//!
//! After VectorCraft's `PressureProfile` (`crates/doc/src/appearance/
//! profile.rs`, MIT OR Apache-2.0): the recording, its smoothing over a
//! distance along the line, and how it's thinned.

use crate::bezier::SubPath;
use crate::geom::{P, Polyline};

/// The attribute of an SVG element that keeps the pen pressure along its
/// path (see [`Pressure::text`]).
pub const ATTR: &str = "data-zigzag-pressure";

/// How narrow the lightest touch sews (units: 1 mm), or as wide as the
/// brush if that's narrower: thinner than this a satin sews ragged.
pub const NARROWEST: f64 = 10.0;

/// The pen pressure along each line of a path, in the path's order: none
/// for a line that was drawn without a pen, which is sewn at full width.
#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub struct Pressure {
    lines: Vec<Option<Recording>>,
}

/// The pen pressure along one line: (how far along it, pressure), both
/// from 0 to 1, in order along the line.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    points: Vec<(f64, f64)>,
}

impl std::hash::Hash for Recording {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.points.len().hash(h);
        for (t, p) in &self.points {
            (t.to_bits(), p.to_bits()).hash(h);
        }
    }
}

impl Pressure {
    /// The pressure of a path of these lines. None if no line has any.
    pub fn of(lines: Vec<Option<Recording>>) -> Option<Self> {
        lines.iter().any(Option::is_some).then_some(Pressure { lines })
    }

    /// Line `k`'s.
    pub fn line(&self, k: usize) -> Option<&Recording> {
        self.lines.get(k)?.as_ref()
    }

    /// As it's kept in the SVG: `along,pressure` for each reading, a `;`
    /// between lines, nothing for a line without one.
    pub fn text(&self) -> String {
        let number = |v: f64| {
            let s = format!("{v:.4}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        };
        let line = |r: &Option<Recording>| {
            let points = r.iter().flat_map(|r| &r.points);
            points.map(|&(t, p)| format!("{},{}", number(t), number(p))).collect::<Vec<_>>().join(" ")
        };
        self.lines.iter().map(line).collect::<Vec<_>>().join(";")
    }

    /// Read from the SVG. A line that can't be read has none.
    pub fn parse(text: &str) -> Option<Self> {
        Pressure::of(text.split(';').map(Recording::parse).collect())
    }

    /// The pressure of path `to`, made of the lines of the paths `from`
    /// (an edited path's own as they were; both of two that were joined).
    /// None if no part of it was pressed.
    pub fn carried(from: &[(&[SubPath], Option<&Pressure>)], to: &[SubPath]) -> Option<Self> {
        let lines: Vec<(&SubPath, Option<&Recording>)> = from
            .iter()
            .flat_map(|(path, kept)| {
                path.iter().enumerate().map(move |(k, sp)| (sp, kept.and_then(|p| p.line(k))))
            })
            .collect();
        if lines.iter().all(|l| l.1.is_none()) {
            return None;
        }
        // (Line for line, a path that has as many as it had.)
        let paired = lines.len() == to.len();
        Pressure::of(
            to.iter()
                .enumerate()
                .map(|(k, sp)| carry(&lines, paired.then_some(k), sp))
                .collect(),
        )
    }

    /// The pressure of `to`, the clean shape a line pressed as `kept` was
    /// read as (a circle, for a wobbly one): at each place what it was where
    /// the line went by, however far off that is, whichever way round it's
    /// drawn and wherever it starts.
    pub fn redrawn(from: &SubPath, kept: &Recording, to: &[SubPath]) -> Option<Self> {
        let from = [(Walk::of(from)?, Some(kept))];
        let along = |sp| {
            let readings = beside(&from, &Walk::of(sp)?)?;
            Recording::new(readings.into_iter().filter_map(|(t, p, _)| Some((t, p?))))
        };
        Pressure::of(to.iter().map(along).collect())
    }

    /// This path's pressure once its points were moved, to `to`: each line
    /// that has the points it had keeps the pressure at each, wherever it
    /// went. (A line drawn shorter by its end is squeezed; [`Self::carried`]
    /// takes it for one that was cut there.)
    pub fn moved(&self, was: &[SubPath], to: &[SubPath]) -> Option<Self> {
        if was.len() != to.len() || !was.iter().zip(to).all(|(a, b)| alike(a, b)) {
            return Self::carried(&[(was, Some(self))], to);
        }
        let lines = was.iter().zip(to).enumerate();
        Pressure::of(lines.map(|(k, (a, b))| by_points(a, self.line(k)?, b)).collect())
    }
}

impl Recording {
    /// The most readings a line keeps, once thinned.
    const MOST: usize = 512;
    /// How far (in pressure) thinning may move the recorded curve.
    const TOLERANCE: f64 = 0.01;

    /// From readings in order along a line: held to 0 to 1, those that
    /// aren't numbers left out, and thinned to the ones that matter. None
    /// without any.
    pub fn new(readings: impl IntoIterator<Item = (f64, f64)>) -> Option<Self> {
        let pts = thin(clean(readings), 16 * Self::MOST);
        let keep = simplify(&pts, Self::TOLERANCE);
        let pts: Vec<_> = pts.into_iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| p).collect();
        Self::exact(pts)
    }

    /// From readings that are all kept (unless there are too many).
    fn exact(readings: impl IntoIterator<Item = (f64, f64)>) -> Option<Self> {
        // (As it's written in the SVG: read back, it's the same.)
        let round = |v: f64| (v * 1e4).round() / 1e4;
        let mut points: Vec<_> = thin(clean(readings), Self::MOST);
        points.iter_mut().for_each(|p| *p = (round(p.0), round(p.1)));
        points.dedup();
        (!points.is_empty()).then_some(Recording { points })
    }

    fn parse(text: &str) -> Option<Self> {
        let read = |word: &str| {
            let (t, p) = word.split_once(',')?;
            let (t, p) = (t.parse::<f64>().ok()?, p.parse::<f64>().ok()?);
            (t.is_finite() && p.is_finite()).then_some((t, p))
        };
        Self::exact(text.split_ascii_whitespace().map(read).collect::<Option<Vec<_>>>()?)
    }

    /// The pressure `t` of the way along, straight from reading to reading.
    pub fn at(&self, t: f64) -> f64 {
        let p = &self.points;
        let i = p.partition_point(|q| q.0 <= t);
        match (i.checked_sub(1).map(|k| p[k]), p.get(i)) {
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * ((t - a.0) / (b.0 - a.0)),
            (Some(a), None) => a.1,
            (None, Some(b)) => b.1,
            (None, None) => 1.0,
        }
    }

    /// Smoothed over `radius` either side (a fraction of the line's
    /// length), round and round for a closed one; an open line's two ends
    /// keep their readings. By distance rather than by reading, so that it
    /// makes no difference how often the pen sent one.
    pub fn smoothed(&self, radius: f64, closed: bool) -> Self {
        if !radius.is_finite() || radius < 1e-9 || (self.points.len() < 3 && !closed) {
            return self.clone();
        }
        let radius = radius.min(if closed { 0.5 } else { 1.0 });
        let points: Vec<(f64, f64)> = if closed {
            // (The time round before it, and the one after.)
            let round = |by: f64| self.points.iter().map(move |&(t, p)| (t + by, p));
            round(-1.0).chain(round(0.0)).chain(round(1.0)).collect()
        } else {
            self.points.clone()
        };
        // What the pressure adds up to, up to each reading.
        let mut area = Vec::with_capacity(points.len());
        area.push(points[0].0 * points[0].1);
        for w in points.windows(2) {
            area.push(area[area.len() - 1] + (w[1].0 - w[0].0) * (w[0].1 + w[1].1) * 0.5);
        }
        let up_to = |t: f64| {
            let i = points.partition_point(|&(at, _)| at <= t);
            if i == 0 {
                return t * points[0].1;
            }
            let (at, p) = points[i - 1];
            let end = points.get(i).map_or(p, |&(next, q)| p + (q - p) * ((t - at) / (next - at)));
            area[i - 1] + (t - at) * (p + end) * 0.5
        };
        // Where a reading comes into the stretch it's averaged over, and
        // where it leaves it; and some between, where the mean can curve.
        let mut at = vec![0.0, 1.0];
        at.extend(
            points
                .iter()
                .flat_map(|&(t, _)| [t, t - radius, t + radius])
                .filter(|t| (0.0..=1.0).contains(t)),
        );
        at.sort_by(f64::total_cmp);
        at.dedup();
        let between = at.windows(2).flat_map(|w| (0..4).map(move |k| w[0] + (w[1] - w[0]) * k as f64 / 4.0));
        let mean = |t: f64| {
            if !closed && (t == 0.0 || t == 1.0) {
                return (t, self.at(t));
            }
            let (a, b) = if closed { (t - radius, t + radius) } else { ((t - radius).max(0.0), (t + radius).min(1.0)) };
            (t, (up_to(b) - up_to(a)) / (b - a))
        };
        Self::new(between.chain([1.0]).map(mean)).unwrap_or_else(|| self.clone())
    }
}

/// Readings held to 0 to 1 that only go forward along the line.
fn clean(readings: impl IntoIterator<Item = (f64, f64)>) -> Vec<(f64, f64)> {
    let mut last: f64 = 0.0;
    readings
        .into_iter()
        .filter(|(t, p)| t.is_finite() && p.is_finite())
        .map(|(t, p)| {
            last = last.max(t.clamp(0.0, 1.0));
            (last, p.clamp(0.0, 1.0))
        })
        .collect()
}

/// At most `most` of `pts`, evenly spread, the two ends among them.
fn thin(pts: Vec<(f64, f64)>, most: usize) -> Vec<(f64, f64)> {
    let n = pts.len();
    if n <= most {
        return pts;
    }
    (0..most).map(|i| pts[i * (n - 1) / (most - 1)]).collect()
}

/// Which readings to keep so that the line through them stays within `tol`
/// (in pressure) of every one (Douglas and Peucker's way, up and down only).
fn simplify(pts: &[(f64, f64)], tol: f64) -> Vec<bool> {
    let n = pts.len();
    let mut keep = vec![false; n];
    if n == 0 {
        return keep;
    }
    (keep[0], keep[n - 1]) = (true, true);
    let mut spans = vec![(0, n - 1)];
    while let Some((a, b)) = spans.pop() {
        let ((t0, p0), (t1, p1)) = (pts[a], pts[b]);
        let off = |k: usize| {
            let f = if t1 > t0 { (pts[k].0 - t0) / (t1 - t0) } else { 0.0 };
            (pts[k].1 - (p0 + (p1 - p0) * f)).abs()
        };
        let furthest = (a + 1..b).map(|k| (off(k), k)).max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((d, k)) = furthest
            && d > tol
        {
            keep[k] = true;
            spans.extend([(a, k), (k, b)]);
        }
    }
    keep
}

/// A line's points, and how far along it each is (units).
struct Walk {
    pts: Polyline,
    along: Vec<f64>,
}

impl Walk {
    fn of(sp: &SubPath) -> Option<Self> {
        let (mut pts, closed) = crate::svg::flatten_bez(&vec![sp.clone()]).pop()?;
        if closed {
            pts.push(pts[0]);
        }
        let mut at = 0.0;
        let along = std::iter::once(0.0)
            .chain(pts.windows(2).map(|w| {
                at += w[0].dist(w[1]);
                at
            }))
            .collect();
        (at.is_finite() && at > 1e-9).then_some(Walk { pts, along })
    }

    fn len(&self) -> f64 {
        self.along[self.along.len() - 1]
    }

    /// The point `d` along it, and the way it goes there.
    fn at(&self, d: f64) -> (P, P) {
        let i = self.along.partition_point(|&a| a <= d).clamp(1, self.pts.len() - 1);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        let step = self.along[i] - self.along[i - 1];
        let t = if step > 0.0 { ((d - self.along[i - 1]) / step).clamp(0.0, 1.0) } else { 0.0 };
        (a.lerp(b, t), (b - a).norm())
    }
}

/// How far apart (units: 0.3 mm) a line is asked for the pressure it had
/// where it was, and at the most and the least how often.
const EVERY: f64 = 3.0;
const MOST_ASKED: f64 = 1000.0;
const LEAST_ASKED: f64 = 16.0;
/// A line nowhere further than this (units: 1 mm) from the one it was made
/// of is still that line, or a part of it.
const STILL: f64 = 10.0;
/// What a line across the way another goes counts as further off (units):
/// where a stroke crosses itself, each strand keeps its own.
const ACROSS: f64 = 20.0;
/// What a step along the line counts as further off, for each unit and at
/// the most (units): where a stroke lies on itself, it goes on as it was.
const JUMP: f64 = 0.02;
const JUMP_MOST: f64 = 2.0;

/// All along `line`: how far, how hard the one of `sources` that goes by
/// there was pressed (none if it was drawn without a pen), and how far off
/// that one is.
fn beside(sources: &[(Walk, Option<&Recording>)], line: &Walk) -> Option<Vec<(f64, Option<f64>, f64)>> {
    let n = (line.len() / EVERY).clamp(LEAST_ASKED, MOST_ASKED).ceil() as usize;
    let mut last: Option<(usize, f64)> = None;
    (0..=n)
        .map(|k| {
            let t = k as f64 / n as f64;
            let (q, way) = line.at(t * line.len());
            // (What it costs, how far off, which line, how far along it.)
            let mut best = (f64::INFINITY, 0.0, 0, 0.0);
            for (s, (walk, _)) in sources.iter().enumerate() {
                for (i, w) in walk.pts.windows(2).enumerate() {
                    let ab = w[1] - w[0];
                    let l2 = ab.dot(ab);
                    if l2 <= 0.0 {
                        continue;
                    }
                    let u = ((q - w[0]).dot(ab) / l2).clamp(0.0, 1.0);
                    let off = q.dist(w[0] + ab * u);
                    if off >= best.0 {
                        continue;
                    }
                    let along = walk.along[i] + l2.sqrt() * u;
                    let jump = match last {
                        Some((of, at)) if of == s => ((along - at).abs() * JUMP).min(JUMP_MOST),
                        Some(_) => JUMP_MOST,
                        None => 0.0,
                    };
                    let cost = off + ACROSS * (1.0 - (ab.dot(way) / l2.sqrt()).abs()) + jump;
                    if cost < best.0 {
                        best = (cost, off, s, along);
                    }
                }
            }
            let (_, off, s, along) = best;
            last = Some((s, along));
            let (walk, kept) = sources.get(s)?;
            Some((t, kept.map(|r| r.at(along / walk.len())), off))
        })
        .collect()
}

/// The pressure along `to`, a line made of `from` (lines with the pressure
/// along each) by an edit: where it runs along one of them, what that had
/// there, whichever way round it runs; cut short, closed, opened, or joined
/// with another. Where the edit pulled it further away, a line with as many
/// points as it had (`own`, its place in `from`) keeps the pressure each
/// had, and what's between two of them stays between them; any other goes
/// on, away from them all, as it was pressed where it left them.
fn carry(from: &[(&SubPath, Option<&Recording>)], own: Option<usize>, to: &SubPath) -> Option<Recording> {
    let own = own.and_then(|k| from.get(k)).filter(|(sp, _)| alike(sp, to));
    if let Some((sp, kept)) = own
        && sp.anchors.iter().zip(&to.anchors).all(|(a, b)| {
            a.p.dist(b.p).max(a.h_in.dist(b.h_in)).max(a.h_out.dist(b.h_out)) < 1e-2
        })
    {
        return kept.cloned();
    }
    let line = Walk::of(to)?;
    let sources: Vec<(Walk, Option<&Recording>)> =
        from.iter().filter_map(|(sp, kept)| Some((Walk::of(sp)?, *kept))).collect();
    // (Along, pressure if it was drawn with a pen, how far off.)
    let mut readings = beside(&sources, &line)?;
    let furthest = readings.iter().fold(0.0, |far: f64, r| far.max(r.2));
    if furthest > STILL
        && let Some((sp, kept)) = own
    {
        return kept.and_then(|r| by_points(sp, r, to));
    }
    if readings.iter().any(|r| r.2 <= STILL) {
        readings.retain(|r| r.2 <= STILL);
    }
    let pressed = readings.iter().any(|r| r.1.is_some());
    pressed.then(|| Recording::new(readings.into_iter().map(|(t, p, _)| (t, p.unwrap_or(1.0)))))?
}

/// Whether two lines have as many points, both closed or both open.
fn alike(a: &SubPath, b: &SubPath) -> bool {
    a.closed == b.closed && a.anchors.len() == b.anchors.len()
}

/// `kept` along `was`, as it goes along `to`, whose points are the same
/// ones moved: each keeps its pressure, wherever it is along the line now.
fn by_points(was: &SubPath, kept: &Recording, to: &SubPath) -> Option<Recording> {
    // How far along each of the points is.
    let places = |sp: &SubPath| -> Option<Vec<f64>> {
        let mut at = 0.0;
        let mut places = vec![0.0];
        for (a, b) in sp.segments() {
            let c = sp.cubic(a, b);
            let (mut p, n) = (c[0], 24);
            for k in 1..=n {
                let q = crate::bezier::cubic_at(&c, k as f64 / n as f64);
                at += p.dist(q);
                p = q;
            }
            places.push(at);
        }
        (at.is_finite() && at > 1e-9).then(|| places.iter().map(|d| d / at).collect())
    };
    let (old, new) = (places(was)?, places(to)?);
    let mut points = kept.points.clone();
    points.extend(old.iter().map(|&t| (t, kept.at(t))));
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-3);
    let moved = |t: f64| {
        let i = old.partition_point(|&o| o <= t).clamp(1, old.len() - 1);
        let span = old[i] - old[i - 1];
        let f = if span > 0.0 { ((t - old[i - 1]) / span).clamp(0.0, 1.0) } else { 0.0 };
        new[i - 1] + (new[i] - new[i - 1]) * f
    };
    Recording::exact(points.into_iter().map(|(t, p)| (moved(t), p)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bezier::{self, Anchor};

    fn line(pts: &[(f64, f64)], closed: bool) -> SubPath {
        let anchors = pts.iter().map(|&(x, y)| Anchor::corner(P::new(x, y))).collect();
        SubPath { anchors, closed }
    }

    /// Light at the start, heavy at the end.
    fn growing() -> Recording {
        Recording::new([(0.0, 0.2), (1.0, 1.0)]).unwrap()
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.02
    }

    fn one(from: &SubPath, kept: &Recording, to: &SubPath) -> Recording {
        carry(&[(from, Some(kept))], Some(0), to).unwrap()
    }

    #[test]
    fn a_recording_is_read_back_as_it_was_written() {
        let r = Recording::new((0..=300).map(|k| {
            let t = k as f64 / 300.0;
            (t, 0.5 + 0.4 * (t * 9.0).sin())
        }))
        .unwrap();
        assert!(r.points.len() < 60, "thinned: {}", r.points.len());
        for k in 0..=50 {
            let t = k as f64 / 50.0;
            assert!((r.at(t) - (0.5 + 0.4 * (t * 9.0).sin())).abs() < 0.015);
        }
        let all = Pressure::of(vec![None, Some(r), Some(growing())]).unwrap();
        assert_eq!(Pressure::parse(&all.text()), Some(all));
    }

    #[test]
    fn what_cant_be_read_has_no_pressure() {
        for bad in ["", ";;", "0,x", "0", "nan,1", "0,inf", "0 1", "0,.5,1"] {
            assert_eq!(Pressure::parse(bad), None, "{bad}");
        }
        // (Out of range or out of order it's put right; a line that can't
        // be read leaves the others theirs.)
        let p = Pressure::parse("0,-3 .6,9 .4,.5;what;0,.5").unwrap();
        assert_eq!(p.line(0).unwrap().points, [(0.0, 0.0), (0.6, 1.0), (0.6, 0.5)]);
        assert!(p.line(1).is_none());
        assert_eq!(p.line(2).unwrap().at(0.7), 0.5);
        // However long a line's is, it's thinned.
        let long = (0..20_000).map(|k| format!("{},{}", k as f64 / 2e4, k % 2)).collect::<Vec<_>>().join(" ");
        assert!(Pressure::parse(&long).unwrap().line(0).unwrap().points.len() <= Recording::MOST);
    }

    #[test]
    fn smoothing_takes_out_jitter_and_leaves_the_swell() {
        // A swell with a pen's jitter on it.
        let swell = |t: f64| 0.2 + 0.7 * (std::f64::consts::PI * t).sin();
        let jitter = |k: usize| if k.is_multiple_of(2) { 0.08 } else { -0.08 };
        let raw = Recording::new((0..=200).map(|k| {
            let t = k as f64 / 200.0;
            (t, swell(t) + jitter(k))
        }))
        .unwrap();
        let smooth = raw.smoothed(0.03, false);
        for k in 5..=95 {
            let t = k as f64 / 100.0;
            assert!((smooth.at(t) - swell(t)).abs() < 0.03, "{t}: {}", smooth.at(t));
        }
        assert_eq!((smooth.at(0.0), smooth.at(1.0)), (raw.at(0.0), raw.at(1.0)));
    }

    #[test]
    fn smoothing_doesnt_depend_on_how_often_the_pen_reads() {
        // The same pressure, a step half way, read often in its first half
        // and seldom in its second.
        let step = |t: f64| if t < 0.5 { 0.2 } else { 0.8 };
        let even = Recording::new((0..=100).map(|k| (k as f64 / 100.0, step(k as f64 / 100.0)))).unwrap();
        let first = (0..500).map(|k| k as f64 / 1000.0);
        let uneven =
            Recording::new(first.chain([0.5, 0.75, 1.0]).map(|t| (t, step(t)))).unwrap();
        let (a, b) = (even.smoothed(0.1, false), uneven.smoothed(0.1, false));
        for k in 0..=20 {
            let t = k as f64 / 20.0;
            assert!((a.at(t) - b.at(t)).abs() < 0.04, "{t}: {} {}", a.at(t), b.at(t));
        }
    }

    #[test]
    fn a_closed_line_has_no_step_where_it_starts() {
        let r = Recording::new([(0.0, 0.1), (0.3, 0.9), (1.0, 0.9)]).unwrap();
        let smooth = r.smoothed(0.1, true);
        assert!(near(smooth.at(0.0), smooth.at(1.0)), "{smooth:?}");
        assert!(smooth.at(0.0) > 0.4 && smooth.at(0.0) < 0.9);
    }

    #[test]
    fn a_line_turned_round_or_cut_keeps_its_pressure_where_it_was() {
        let was = line(&[(0.0, 0.0), (300.0, 0.0), (300.0, 100.0)], false);
        let r = growing();
        let back = one(&was, &r, &bezier::reversed(&was));
        assert!(near(back.at(0.0), 1.0) && near(back.at(1.0), 0.2) && near(back.at(0.25), 0.8));
        // The last quarter of it.
        let end = one(&was, &r, &line(&[(300.0, 0.0), (300.0, 100.0)], false));
        assert!(near(end.at(0.0), 0.8) && near(end.at(1.0), 1.0), "{end:?}");
        // A point put into it, and one taken out, change nothing.
        let more = one(&was, &r, &line(&[(0.0, 0.0), (90.0, 0.0), (300.0, 0.0), (300.0, 100.0)], false));
        for k in 0..=10 {
            assert!(near(more.at(k as f64 / 10.0), r.at(k as f64 / 10.0)));
        }
    }

    #[test]
    fn a_point_dragged_away_takes_its_pressure_with_it() {
        let was = line(&[(0.0, 0.0), (100.0, 0.0), (200.0, 0.0)], false);
        let r = Recording::new([(0.0, 0.2), (0.5, 1.0), (1.0, 0.2)]).unwrap();
        // The end drawn out to four times as far: the middle's still the
        // widest, though it's a fifth of the way along now.
        let far = line(&[(0.0, 0.0), (100.0, 0.0), (500.0, 0.0)], false);
        let now = one(&was, &r, &far);
        assert!(near(now.at(0.2), 1.0) && near(now.at(0.6), 0.6) && near(now.at(1.0), 0.2), "{now:?}");
        // Put back by its point, it's as it was. (Set as a path without
        // saying so, it's the first part of the long one.)
        let long = Pressure::of(vec![Some(now.clone())]).unwrap();
        let again = long.moved(&[far.clone()], &[was.clone()]).unwrap();
        let again = again.line(0).unwrap();
        assert!(near(one(&far, &now, &was).at(1.0), now.at(0.4)));
        for k in 0..=10 {
            assert!(near(again.at(k as f64 / 10.0), r.at(k as f64 / 10.0)), "{again:?}");
        }
    }

    #[test]
    fn two_lines_joined_keep_each_its_own_pressure() {
        let (a, b) = (line(&[(0.0, 0.0), (100.0, 0.0)], false), line(&[(100.0, 0.0), (200.0, 0.0)], false));
        let light = Recording::new([(0.0, 0.3)]).unwrap();
        let both = line(&[(0.0, 0.0), (100.0, 0.0), (200.0, 0.0)], false);
        let r = carry(&[(&a, Some(&light)), (&b, None)], None, &both).unwrap();
        // (The one drawn without a pen is as wide as it was: full width.)
        assert!(near(r.at(0.25), 0.3) && near(r.at(0.75), 1.0), "{r:?}");
        assert_eq!(carry(&[(&a, None), (&b, None)], None, &both), None);
    }

    #[test]
    fn a_line_drawn_on_goes_on_as_it_was_pressed_at_its_end() {
        let was = line(&[(0.0, 0.0), (100.0, 0.0)], false);
        // On from the end and back over where it began, 5 mm away.
        let on = line(&[(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)], false);
        let r = one(&was, &growing(), &on);
        assert!(near(r.at(0.2), 0.6), "{r:?}");
        for t in [0.45, 0.6, 0.8, 1.0] {
            assert!(near(r.at(t), 1.0), "{t}: {r:?}");
        }
    }

    #[test]
    fn each_strand_of_a_loop_keeps_its_own_pressure() {
        // Along, round, and back up across itself at (100, 0).
        let was = line(&[(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (100.0, 100.0), (100.0, -100.0)], false);
        let r = Recording::new([(0.0, 0.2), (0.5, 0.2), (0.7, 1.0), (1.0, 1.0)]).unwrap();
        let cut = line(&[(0.0, 0.0), (200.0, 0.0), (200.0, 60.0)], false);
        let first = one(&was, &r, &cut);
        assert!(near(first.at(100.0 / 260.0), 0.2), "{first:?}");
    }

    #[test]
    fn a_closed_line_opened_elsewhere_keeps_its_pressure_where_it_was() {
        let ring = line(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)], true);
        let r = Recording::new([(0.0, 0.2), (0.5, 1.0), (1.0, 0.2)]).unwrap();
        let open = line(&[(100.0, 100.0), (0.0, 100.0), (0.0, 0.0), (100.0, 0.0), (100.0, 100.0)], false);
        let now = one(&ring, &r, &open);
        assert!(near(now.at(0.0), 1.0) && near(now.at(0.5), 0.2) && near(now.at(1.0), 1.0), "{now:?}");
    }

    #[test]
    fn lines_without_any_length_have_none() {
        let dot = line(&[(5.0, 5.0), (5.0, 5.0)], false);
        assert_eq!(carry(&[(&dot, Some(&growing()))], None, &line(&[(0.0, 0.0), (9.0, 0.0)], false)), None);
        assert_eq!(carry(&[(&line(&[(0.0, 0.0), (9.0, 0.0)], false), Some(&growing()))], None, &dot), None);
    }
}
