//! Rows that follow a line too steep to be moved across the shape as it is.
//!
//! A line moved straight across a shape keeps its look the whole way, but
//! where it leans its rows lie closer together: twice as close at 60°, and
//! a chevron of two such halves is twice as dense all over. So the steeper
//! a line gets, the nearer each row is to a parallel of it, one distance
//! from it all the way along: what other programs call a guided fill by
//! parallel offset (Wilcom's Florentine effect).
//!
//! A row `v` from a line is the line widened by a disc of that radius (the
//! top of it, or below the line the bottom): where the line folds, the rows
//! on the inside of the fold meet in a corner, and those outside go round
//! it. The disc is made smaller and given a point as far out as it was, for
//! a line that only just needs it: rows whose lean keeps them no closer
//! than that point lets them be moved across still, and the change from the
//! one to the other comes a little at a time as the line is turned.
//!
//! The rows go on along the way from the line's start to its end just as
//! the line does, so they're a grid laid over the shape: how high each row
//! is at each place along the way, and how far it has run by there. A fill
//! is laid where the grid is square, and taken back.

use crate::geom::{P, Polyline};

/// The grid's rows and columns are this far apart, units: a corner in the
/// rows is cut off by no more than this.
const STEP: f64 = 2.0;
/// But no more than so many each way, across a shape of any size.
const MOST: f64 = 1000.0;
/// The grid goes past the shape by this much, units: rows are widened for
/// pull.
const PAST: f64 = 20.0;

/// The line, as a height over the way it goes.
#[derive(Clone, Copy)]
pub(super) struct Heights<'a> {
    /// Its height at places `dx` apart, from the start of the way on. Past
    /// its ends it runs straight on.
    pub g: &'a [f64],
    pub dx: f64,
    /// Rows leaning so far that they'd be closer together than this much of
    /// a row's spacing are parallels, that far apart: from 0 to 1.
    pub close: f64,
}

impl Heights<'_> {
    /// The line's straight piece `k`: where it starts, how high, and its
    /// slope. (0 is the run before the first place, and the last the run
    /// past the last.)
    fn piece(&self, k: usize) -> (f64, f64, f64) {
        let last = self.g.len() - 1;
        let at = k.saturating_sub(1).min(last);
        let from = at.min(last - 1);
        let slope = (self.g[from + 1] - self.g[from]) / self.dx;
        (at as f64 * self.dx, self.g[at], slope)
    }

    fn pieces(&self) -> usize {
        self.g.len() + 1
    }

    /// The piece `x` along.
    fn piece_at(&self, x: f64) -> usize {
        ((x / self.dx).floor() + 1.0).clamp(0.0, (self.pieces() - 1) as f64) as usize
    }

    /// How high the row `v` above the line is, `x` along: as high as any
    /// of the line's pieces from `lo` to `hi` lifts it, and which does.
    fn above(&self, x: f64, v: f64, (lo, hi): (usize, usize)) -> (f64, usize) {
        let c = self.close;
        // The disc is `c` across to its side, its point 1 up; the straight
        // sides of the point touch it `touch` out.
        let touch = c * (1.0 - c * c).max(0.0).sqrt();
        let reach = c * v;
        let lo = lo.max(self.piece_at(x - reach));
        let hi = hi.min(self.piece_at(x + reach));
        let mut best = (f64::NEG_INFINITY, lo.min(hi));
        for k in lo..=hi {
            let (from, height, slope) = self.piece(k);
            // Where on it the row's own slope is this piece's...
            let run = (1.0 + slope * slope).sqrt();
            let (out, up) = if c * run <= 1.0 { (0.0, 1.0) } else { (c * slope / run, c * run) };
            let at = x + v * out;
            let to = if k == 0 { from } else { from + self.dx };
            if (k == 0 || at >= from) && (k + 1 == self.pieces() || at <= to) {
                let y = height + slope * (x - from) + v * up;
                if y > best.0 {
                    best = (y, k);
                }
            }
            // ...or the corner it starts at.
            let u = ((x - from) / v.max(1e-12)).abs();
            if u <= c || x == from {
                let lift = if u <= touch { 1.0 - u * touch / (c * c) } else { (c * c - u * u).max(0.0).sqrt() };
                let y = height + v * lift;
                if y > best.0 {
                    best = (y, k);
                }
            }
        }
        best
    }

    /// The line upside down.
    fn turned_over(g: &[f64]) -> Vec<f64> {
        g.iter().map(|y| -y).collect()
    }

    /// How far from the line (above it, or below it: less than nothing)
    /// the row through a point is.
    fn row_through(&self, x: f64, y: f64) -> f64 {
        let (from, height, slope) = self.piece(self.piece_at(x));
        let off = y - (height + slope * (x - from));
        let over;
        let (line, sign) = if off < 0.0 {
            over = Self::turned_over(self.g);
            (Heights { g: &over, ..*self }, -1.0)
        } else {
            (*self, 1.0)
        };
        // (A row rises at least as fast as it's moved from the line.)
        let (mut lo, mut hi) = (0.0, off.abs());
        for _ in 0..60 {
            let v = (lo + hi) * 0.5;
            if line.above(x, v, (0, line.pieces() - 1)).0 < sign * y {
                lo = v;
            } else {
                hi = v;
            }
        }
        sign * (lo + hi) * 0.5
    }
}

/// The rows over a shape.
#[derive(Clone)]
pub(super) struct Parallels {
    step: f64,
    x0: f64,
    v0: f64,
    cols: usize,
    /// Row by row, for each column: how high the row is, and how far it has
    /// run since the middle of the line.
    y: Vec<f64>,
    s: Vec<f64>,
    /// Where the rows are laid out from (see [`Parallels::new`]).
    pub origin: P,
}

impl Parallels {
    /// The rows of `line` over the box from `lo` to `hi`. `origin`: a point
    /// anywhere, to be known where the rows are straight.
    pub fn new(line: Heights, lo: P, hi: P, origin: P) -> Parallels {
        let (lo, hi) = (lo - P::new(PAST, PAST), hi + P::new(PAST, PAST));
        let step = STEP.max((hi.x - lo.x).max(hi.y - lo.y) / MOST);
        // (Columns are at the same places whatever part of the shape is
        // filled, and rows from the line itself: so what's sewn of one
        // partly covered is as it was.)
        let first = (lo.x / step).floor();
        let cols = ((hi.x / step).ceil() - first) as usize + 1;
        let x0 = first * step;
        let over = Heights::turned_over(line.g);
        let over = Heights { g: &over, ..line };
        // Out from the line each way, until the box is behind.
        let out = |line: Heights, top: f64| {
            let mut rows: Vec<f64> = Vec::new();
            let mut from = vec![0; cols];
            for j in 0.. {
                let start = rows.len();
                rows.resize(start + cols, 0.0);
                let row = &mut rows[start..];
                lay(line, x0, step, j as f64 * step, row, &mut from);
                if row.iter().all(|&y| y >= top) {
                    break;
                }
            }
            rows
        };
        let up = out(line, hi.y);
        let down = out(over, -lo.y);
        let below = down.len() / cols - 1;
        let mut y: Vec<f64> = Vec::with_capacity(up.len() + below * cols);
        for row in down.chunks(cols).skip(1).rev() {
            y.extend(row.iter().map(|y| -y));
        }
        y.extend(up);
        // How far each has run, from the middle of the line's way.
        let mid = (line.g.len() - 1) as f64 * line.dx * 0.5;
        let mid = (((mid - x0) / step).round().max(0.0) as usize).min(cols - 1);
        let mut s = Vec::with_capacity(y.len());
        for row in y.chunks(cols) {
            let start = s.len();
            let mut run = 0.0;
            s.push(0.0);
            for w in row.windows(2) {
                run += step.hypot(w[1] - w[0]);
                s.push(run);
            }
            let by = s[start + mid];
            s[start..].iter_mut().for_each(|s| *s -= by);
        }
        let mut it = Parallels { step, x0, v0: -(below as f64) * step, cols, y, s, origin: P::default() };
        // (Only what places the needle points along a row: anything will
        // do that's the same whatever is filled.)
        it.origin = P::new(origin.x, line.row_through(origin.x, origin.y));
        it
    }

    fn rows(&self) -> usize {
        self.y.len() / self.cols
    }

    /// A point `x` along the way and `y` up, where the rows are straight:
    /// how far its row has run by there, and which it is.
    pub fn straighten(&self, q: P) -> P {
        let at = (q.x - self.x0) / self.step;
        let i = (at.floor().max(0.0) as usize).min(self.cols - 2);
        let t = at - i as f64;
        let on = |of: &[f64], j: usize| {
            let k = j * self.cols + i;
            of[k] + t * (of[k + 1] - of[k])
        };
        let (mut lo, mut hi) = (0, self.rows() - 1);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if on(&self.y, mid) <= q.y {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (a, b) = (on(&self.y, lo), on(&self.y, hi));
        let r = (q.y - a) / (b - a).max(1e-9);
        let (a, b) = (on(&self.s, lo), on(&self.s, hi));
        P::new(a + r * (b - a), self.v0 + (lo as f64 + r) * self.step)
    }

    /// And back.
    pub fn bend(&self, q: P) -> P {
        let at = (q.y - self.v0) / self.step;
        let j = (at.floor().max(0.0) as usize).min(self.rows() - 2);
        let r = at - j as f64;
        let on = |of: &[f64], i: usize| {
            let k = j * self.cols + i;
            of[k] + r * (of[k + self.cols] - of[k])
        };
        let (mut lo, mut hi) = (0, self.cols - 1);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if on(&self.s, mid) <= q.x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (a, b) = (on(&self.s, lo), on(&self.s, hi));
        let t = (q.x - a) / (b - a).max(1e-9);
        let (a, b) = (on(&self.y, lo), on(&self.y, hi));
        P::new(self.x0 + (lo as f64 + t) * self.step, a + t * (b - a))
    }
}

/// How high the row `v` above the line is at each of the columns `step`
/// apart from `x0` on. `from`: room to work in, as many as there are.
///
/// (What lifts a row further along the way is further along the line, so
/// the middle column is done first, and those on either side of it need
/// only what's on theirs.)
fn lay(line: Heights, x0: f64, step: f64, v: f64, row: &mut [f64], from: &mut [usize]) {
    let mut todo = vec![(0, row.len(), 0, line.pieces() - 1)];
    while let Some((a, b, lo, hi)) = todo.pop() {
        if a >= b {
            continue;
        }
        let mid = (a + b) / 2;
        (row[mid], from[mid]) = line.above(x0 + mid as f64 * step, v, (lo, hi));
        // (A corner's lift is found from the piece that starts at it.)
        let k = from[mid];
        todo.push((a, mid, lo, (k + 1).min(hi)));
        todo.push((mid + 1, b, k.saturating_sub(1).max(lo), hi));
    }
}

/// The needle points of a row, and more where a stitch from one to the
/// next, straight as it is, would leave the row by more than `astray`: at
/// the point of the row furthest from it. (Two rows side by side don't
/// leave the corners of their folds bare, each cut off elsewhere.) No
/// stitch is left shorter than `least`, nor longer than `longest` where the
/// rows' bends have drawn it out. The section is given where its rows are
/// straight.
pub(super) fn keep_to_rows(section: &[P], back: impl Fn(P) -> P, astray: f64, least: f64, longest: f64) -> Polyline {
    let mut out = Vec::with_capacity(section.len());
    let Some(&first) = section.first() else { return out };
    out.push(back(first));
    let mut todo = Vec::new();
    for w in section.windows(2) {
        let mut from = w[0];
        todo.push((w[1], back(w[1])));
        while let Some((to, b)) = todo.pop() {
            let a = out[out.len() - 1];
            let n = (from.dist(to) / STEP).ceil() as usize;
            // (The step from one row to the next goes straight.)
            let along = (from.y - to.y).abs() < 1e-6 && a.dist(b) > 1e-9;
            let off = |q: P| crate::geom::cross(q - a, (b - a).norm()).abs();
            let furthest = (1..n)
                .filter(|_| along)
                .map(|k| from.lerp(to, k as f64 / n as f64))
                .map(|flat| (flat, back(flat)))
                .filter(|(_, q)| a.dist(*q) >= least && q.dist(b) >= least)
                .max_by(|(_, p), (_, q)| off(*p).total_cmp(&off(*q)));
            let furthest = furthest.filter(|(_, q)| off(*q) > astray).or_else(|| {
                let mid = from.lerp(to, 0.5);
                (a.dist(b) > longest && n > 1).then(|| (mid, back(mid)))
            });
            match furthest {
                Some((flat, q)) => {
                    todo.push((to, b));
                    todo.push((flat, q));
                }
                _ => {
                    out.push(b);
                    from = to;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Down and up again steeply, a level stretch, and a gentle rise.
    fn heights() -> Vec<f64> {
        let steps = [(0, 0.0), (12, -200.0), (22, 40.0), (35, 40.0), (50, 90.0)];
        (0..=50)
            .map(|k| {
                let i = steps.iter().rposition(|s| s.0 <= k).unwrap().min(steps.len() - 2);
                let ((a, y), (b, z)) = (steps[i], steps[i + 1]);
                y + (z - y) * (k - a) as f64 / (b - a) as f64
            })
            .collect()
    }

    #[test]
    fn a_row_is_as_far_from_the_line_all_along() {
        let g = heights();
        let line = Heights { g: &g, dx: 10.0, close: 1.0 };
        let (lo, hi) = (P::new(-50.0, -400.0), P::new(550.0, 300.0));
        let rows = Parallels::new(line, lo, hi, P::default());
        // (The line, and as it goes on past its ends.)
        let end = |x: f64, k: usize| P::new(x, g[k] + (g[k + 1] - g[k]) / 10.0 * (x - k as f64 * 10.0));
        let mut drawn: Polyline = g.iter().enumerate().map(|(k, &y)| P::new(k as f64 * 10.0, y)).collect();
        drawn.insert(0, end(-900.0, 0));
        drawn.push(end(1500.0, g.len() - 2));
        let far = |q: P| {
            drawn
                .windows(2)
                .map(|w| {
                    let ab = w[1] - w[0];
                    q.dist(w[0] + ab * ((q - w[0]).dot(ab) / ab.dot(ab)).clamp(0.0, 1.0))
                })
                .fold(f64::MAX, f64::min)
        };
        for x in (0..=500).step_by(7) {
            for y in (-400..=300).step_by(11) {
                let q = P::new(x as f64, y as f64);
                let at = rows.straighten(q);
                // (To within how a fold's corner is cut off.)
                assert!((at.y.abs() - far(q)).abs() < STEP, "{q:?}: row {:.1}, {:.1} away", at.y, far(q));
                assert!(rows.bend(at).dist(q) < 1e-6, "{q:?} and back");
            }
        }
    }

    #[test]
    fn a_gentle_stretch_is_moved_across_as_it_is() {
        // Rows may come up to twice as close: those of the last stretch
        // don't, and go as fast from the line as they're moved.
        let g = heights();
        let line = Heights { g: &g, dx: 10.0, close: 0.5 };
        for v in [3.0, 40.0, 200.0] {
            let (y, _) = line.above(499.0, v, (0, line.pieces() - 1));
            assert!((y - (g[50] - 1.0 / 3.0 + v)).abs() < 1e-9, "{v}: {y}");
        }
        // The steep one before it is held to half as close as it'd be
        // anywhere it's still there.
        let slope = 24.0f64;
        let (y, _) = line.above(190.0, 2.0, (0, line.pieces() - 1));
        let want = g[19] + 2.0 * 0.5 * (slope / 10.0).hypot(1.0) * 1.0;
        assert!((y - want).abs() < 1.0, "{y} for {want}");
    }
}
