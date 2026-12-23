//! Smooth sub-pixel fields: cubic B-spline interpolation of a coverage plane.
//!
//! Method: cubic B-spline interpolation with a recursive prefilter, as described in M. Unser, A.
//! Aldroubi and M. Eden, "B-spline signal processing" (IEEE Trans. Signal Processing, 1993) and P.
//! Thévenaz, T. Blu and M. Unser, "Interpolation revisited" (IEEE Trans. Medical Imaging, 2000).
//! Written from those papers.
//!
//! Interpolating coverage (an area fraction), not colour, and then comparing classes, puts an
//! edge where two classes are equally present, which is accurate to a fraction of a pixel.

/// Gaussian blur of a `w × h` plane (σ in pixels, edges repeated). Linear, so per-pixel weights that
/// sum to one across planes still do.
pub(crate) fn blur_plane(plane: &mut [f32], w: usize, h: usize, sigma: f64) {
    if w == 0 || h == 0 || plane.len() < w * h || sigma.is_nan() || sigma <= 0.0 {
        return;
    }
    let r = (3.0 * sigma).ceil() as i64;
    let k: Vec<f64> = (-r..=r).map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp()).collect();
    let sum: f64 = k.iter().sum();
    let at = |src: &[f32], x: i64, y: i64| {
        f64::from(src.get(y.clamp(0, h as i64 - 1) as usize * w + x.clamp(0, w as i64 - 1) as usize).copied().unwrap_or(0.0))
    };
    let mut tmp = vec![0.0f32; w * h];
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let v: f64 = k.iter().enumerate().map(|(j, kv)| kv * at(plane, x + j as i64 - r, y)).sum();
            if let Some(d) = tmp.get_mut(y as usize * w + x as usize) {
                *d = (v / sum) as f32;
            }
        }
    }
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let v: f64 = k.iter().enumerate().map(|(j, kv)| kv * at(&tmp, x, y + j as i64 - r)).sum();
            if let Some(d) = plane.get_mut(y as usize * w + x as usize) {
                *d = (v / sum) as f32;
            }
        }
    }
}

/// Replace samples by cubic B-spline coefficients so that interpolation passes through them
/// (Unser's recursive filter, mirror boundaries).
fn prefilter_line(c: &mut [f64]) {
    let n = c.len();
    if n < 2 {
        return;
    }
    let z = 3.0f64.sqrt() - 2.0;
    let gain = (1.0 - z) * (1.0 - 1.0 / z);
    for v in c.iter_mut() {
        *v *= gain;
    }
    // Causal initial value: the exact mirror-boundary sum for short lines, a truncated one for long.
    let at = |k: usize| c.get(k).copied().unwrap_or(0.0);
    let horizon = ((1e-9f64).ln() / z.abs().ln()).ceil() as usize;
    let first = if horizon < n {
        let mut zk = z;
        let mut sum = at(0);
        for k in 1..horizon {
            sum += zk * at(k);
            zk *= z;
        }
        sum
    } else {
        let iz = 1.0 / z;
        let mut zk = z;
        let mut z2n = z.powi(n as i32 - 1);
        let mut sum = at(0) + z2n * at(n - 1);
        z2n = z2n * z2n * iz;
        for k in 1..n - 1 {
            sum += (zk + z2n) * at(k);
            zk *= z;
            z2n *= iz;
        }
        sum / (1.0 - zk * zk)
    };
    if let Some(v) = c.first_mut() {
        *v = first;
    }
    for k in 1..n {
        let prev = c.get(k - 1).copied().unwrap_or(0.0);
        if let Some(v) = c.get_mut(k) {
            *v += z * prev;
        }
    }
    let (a, b) = (c.get(n - 2).copied().unwrap_or(0.0), c.get(n - 1).copied().unwrap_or(0.0));
    if let Some(last) = c.last_mut() {
        *last = (z / (z * z - 1.0)) * (z * a + b);
    }
    for k in (0..n - 1).rev() {
        let next = c.get(k + 1).copied().unwrap_or(0.0);
        if let Some(v) = c.get_mut(k) {
            *v = z * (next - *v);
        }
    }
}

/// [`prefilter_line`] down every column of a plane `w` wide, all the columns together, a row at a
/// time: the same sums in the same order for each.
fn prefilter_columns(c: &mut [f64], w: usize, h: usize) {
    if h < 2 || w == 0 {
        return;
    }
    let z = 3.0f64.sqrt() - 2.0;
    let gain = (1.0 - z) * (1.0 - 1.0 / z);
    c.iter_mut().for_each(|v| *v *= gain);
    let horizon = ((1e-9f64).ln() / z.abs().ln()).ceil() as usize;
    let mut first: Vec<f64> = c[..w].to_vec();
    let add = |first: &mut [f64], times: f64, row: &[f64]| first.iter_mut().zip(row).for_each(|(s, v)| *s += times * v);
    let mut zk = z;
    if horizon < h {
        for row in c.chunks_exact(w).take(horizon).skip(1) {
            add(&mut first, zk, row);
            zk *= z;
        }
    } else {
        let iz = 1.0 / z;
        let mut z2n = z.powi(h as i32 - 1);
        add(&mut first, z2n, &c[(h - 1) * w..h * w]);
        z2n = z2n * z2n * iz;
        for row in c.chunks_exact(w).take(h - 1).skip(1) {
            add(&mut first, zk + z2n, row);
            zk *= z;
            z2n *= iz;
        }
        first.iter_mut().for_each(|s| *s /= 1.0 - zk * zk);
    }
    c[..w].copy_from_slice(&first);
    for k in 1..h {
        let (before, here) = c[(k - 1) * w..(k + 1) * w].split_at_mut(w);
        here.iter_mut().zip(before).for_each(|(v, prev)| *v += z * *prev);
    }
    let (before, last) = c[(h - 2) * w..h * w].split_at_mut(w);
    last.iter_mut().zip(before).for_each(|(b, a)| *b = (z / (z * z - 1.0)) * (z * *a + *b));
    for k in (0..h - 1).rev() {
        let (here, after) = c[k * w..(k + 2) * w].split_at_mut(w);
        here.iter_mut().zip(after).for_each(|(v, next)| *v = z * (*next - *v));
    }
}

/// B-spline coefficients of a `w × h` plane.
fn coefficients(plane: &[f32], w: usize, h: usize) -> Vec<f64> {
    let mut c: Vec<f64> = plane.iter().map(|&v| f64::from(v)).collect();
    for row in c.chunks_mut(w.max(1)) {
        prefilter_line(row);
    }
    prefilter_columns(&mut c, w, h);
    c
}

/// First tap and the four cubic B-spline weights for every output sample along one axis.
fn taps(n_in: usize, u: usize) -> Vec<(i64, [f64; 4])> {
    (0..n_in * u)
        .map(|i| {
            let x = (i as f64 + 0.5) / u as f64 - 0.5;
            let i0 = x.floor();
            let t = x - i0;
            let t2 = t * t;
            let t3 = t2 * t;
            let w = [(1.0 - t).powi(3) / 6.0, (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0, (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0, t3 / 6.0];
            (i0 as i64 - 1, w)
        })
        .collect()
}

/// A plane to be smoothly upsampled `u` times (sample centres stay aligned), clamped to `0..=1`, a
/// row at a time as each is wanted ([`Rows`]).
pub(crate) struct Upsampled {
    coef: Vec<f64>,
    w: usize,
    /// The four samples behind each column of the output and their weights, and each row's.
    across: Vec<([usize; 4], [f64; 4])>,
    down: Vec<([usize; 4], [f64; 4])>,
}

impl Upsampled {
    pub(crate) fn new(plane: &[f32], w: usize, h: usize, u: usize) -> Option<Upsampled> {
        if w == 0 || h == 0 || u == 0 || plane.len() < w * h {
            return None;
        }
        // Whole-sample mirror boundaries, matching the prefilter.
        let clampi = |v: i64, n: usize| {
            if n < 2 {
                return 0;
            }
            let period = 2 * (n as i64 - 1);
            let m = v.rem_euclid(period);
            (if m < n as i64 { m } else { period - m }) as usize
        };
        let mirrored = |n: usize| taps(n, u).into_iter().map(|(base, wt)| (std::array::from_fn(|j| clampi(base + j as i64, n)), wt)).collect();
        Some(Upsampled { coef: coefficients(&plane[..w * h], w, h), w, across: mirrored(w), down: mirrored(h) })
    }

    /// Its rows, to be read more or less in order.
    pub(crate) fn rows(&self) -> Rows<'_> {
        Rows { of: self, wide: std::array::from_fn(|_| (usize::MAX, vec![0.0; self.across.len()])) }
    }
}

/// Reads an [`Upsampled`] plane, keeping the last few of its source rows widened.
pub(crate) struct Rows<'a> {
    of: &'a Upsampled,
    /// Source rows (which, and widened), each kept at its number's remainder.
    wide: [(usize, Vec<f64>); 4],
}

impl Rows<'_> {
    /// Output row `y`.
    pub(crate) fn read(&mut self, y: usize, out: &mut [f32]) {
        let Upsampled { coef, w, across, down } = self.of;
        let (from, wt) = &down[y];
        // (Up to four source rows one after another, some of them twice at the top and bottom,
        // where they're mirrored: each has a place of its own.)
        for &r in from {
            let (which, wide) = &mut self.wide[r % 4];
            if *which != r {
                *which = r;
                let row = &coef[r * w..(r + 1) * w];
                for (d, (at, wt)) in wide.iter_mut().zip(across) {
                    *d = 0.0 + wt[0] * row[at[0]] + wt[1] * row[at[1]] + wt[2] * row[at[2]] + wt[3] * row[at[3]];
                }
            }
        }
        let [a, b, c, d] = from.map(|r| self.wide[r % 4].1.as_slice());
        for ((((o, a), b), c), d) in out.iter_mut().zip(a).zip(b).zip(c).zip(d) {
            let s = 0.0 + wt[0] * a + wt[1] * b + wt[2] * c + wt[3] * d;
            *o = s.clamp(0.0, 1.0) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upsample(plane: &[f32], w: usize, h: usize, u: usize) -> Vec<f32> {
        let Some(up) = Upsampled::new(plane, w, h, u) else { return Vec::new() };
        let mut out = vec![0.0; w * u * h * u];
        let mut rows = up.rows();
        out.chunks_mut(w * u).enumerate().for_each(|(y, row)| rows.read(y, row));
        out
    }

    #[test]
    fn a_row_at_a_time_is_the_whole_plane_at_once_to_the_bit() {
        // Sizes either side of where the prefilter's first value is cut short, and tiny ones.
        for (w, h) in [(1, 1), (1, 7), (2, 2), (3, 5), (5, 3), (16, 15), (17, 40), (64, 31)] {
            let plane: Vec<f32> = (0..w * h).map(|i| ((i * 7919 + i * i * 31) % 1009) as f32 / 900.0 - 0.05).collect();
            for u in [1, 2, 3, 8] {
                let (rows, whole) = (upsample(&plane, w, h, u), upsample_plainly(&plane, w, h, u));
                assert!(rows.iter().map(|v| v.to_bits()).eq(whole.iter().map(|v| v.to_bits())), "{w} x {h}, {u} times");
            }
        }
    }

    /// B-spline coefficients of a `w × h` plane.
    fn coefficients_plainly(plane: &[f32], w: usize, h: usize) -> Vec<f64> {
        let mut c: Vec<f64> = plane.iter().map(|&v| f64::from(v)).collect();
        for row in c.chunks_mut(w.max(1)) {
            prefilter_line(row);
        }
        let mut col = vec![0.0f64; h];
        for x in 0..w {
            for (y, v) in col.iter_mut().enumerate() {
                *v = c.get(y * w + x).copied().unwrap_or(0.0);
            }
            prefilter_line(&mut col);
            for (y, v) in col.iter().enumerate() {
                if let Some(dst) = c.get_mut(y * w + x) {
                    *dst = *v;
                }
            }
        }
        c
    }

    /// The plane smoothly upsampled `u` times (sample centres stay aligned), clamped to `0..=1`.
    fn upsample_plainly(plane: &[f32], w: usize, h: usize, u: usize) -> Vec<f32> {
        if w == 0 || h == 0 || u == 0 || plane.len() < w * h {
            return Vec::new();
        }
        let coef = coefficients_plainly(plane, w, h);
        let (tx, ty) = (taps(w, u), taps(h, u));
        let ow = w * u;
        // Whole-sample mirror boundaries, matching the prefilter.
        let clampi = |v: i64, n: usize| {
            if n < 2 {
                return 0;
            }
            let period = 2 * (n as i64 - 1);
            let m = v.rem_euclid(period);
            (if m < n as i64 { m } else { period - m }) as usize
        };
        let mut tmp = vec![0.0f64; h * ow];
        for y in 0..h {
            let row = coef.get(y * w..(y + 1) * w).unwrap_or(&[]);
            for (ox, &(base, wt)) in tx.iter().enumerate() {
                let mut s = 0.0;
                for (j, wj) in wt.iter().enumerate() {
                    s += wj * row.get(clampi(base + j as i64, w)).copied().unwrap_or(0.0);
                }
                if let Some(d) = tmp.get_mut(y * ow + ox) {
                    *d = s;
                }
            }
        }
        let mut out = vec![0.0f32; ow * h * u];
        for (oy, &(base, wt)) in ty.iter().enumerate() {
            let rows: [usize; 4] = std::array::from_fn(|j| clampi(base + j as i64, h));
            for ox in 0..ow {
                let mut s = 0.0;
                for (j, wj) in wt.iter().enumerate() {
                    s += wj * tmp.get(rows[j] * ow + ox).copied().unwrap_or(0.0);
                }
                if let Some(d) = out.get_mut(oy * ow + ox) {
                    *d = s.clamp(0.0, 1.0) as f32;
                }
            }
        }
        out
    }

    #[test]
    fn a_constant_plane_stays_constant() {
        let up = upsample(&[0.5; 6 * 5], 6, 5, 4);
        assert_eq!(up.len(), 24 * 20);
        assert!(up.iter().all(|&v| (v - 0.5).abs() < 1e-4));
    }

    #[test]
    fn interpolation_passes_through_the_samples() {
        // Sample (x, y) lives at the centre of its u×u block, i.e. between output samples; with
        // u = 1 the output is the input.
        let plane: Vec<f32> = (0..30).map(|i| ((i * 7) % 11) as f32 / 11.0).collect();
        let up = upsample(&plane, 6, 5, 1);
        for (a, b) in plane.iter().zip(&up) {
            assert!((a - b).abs() < 1e-4, "{a} vs {b}");
        }
    }

    #[test]
    fn a_blurred_step_crosses_half_where_the_edge_is() {
        // A vertical edge half-way through column 4: columns 0..4 are 0, column 4 is 0.5, then 1.
        let (w, h) = (9, 3);
        let plane: Vec<f32> = (0..w * h)
            .map(|i| match i % w {
                0..=3 => 0.0,
                4 => 0.5,
                _ => 1.0,
            })
            .collect();
        let u = 8;
        let up = upsample(&plane, w, h, u);
        let row = &up[(h * u / 2) * (w * u)..(h * u / 2 + 1) * (w * u)];
        let x = row.iter().position(|&v| v >= 0.5).unwrap_or(0);
        // The 0.5 crossing sits at the centre of column 4 → output sample 4.5 * u = 36.
        assert!((x as f64 - 36.0).abs() <= 1.5, "crossing at {x}");
    }

    #[test]
    fn degenerate_input_is_empty_not_a_panic() {
        assert!(upsample(&[], 0, 0, 4).is_empty());
        assert!(upsample(&[1.0], 1, 1, 0).is_empty());
        assert!(upsample(&[1.0], 2, 2, 3).is_empty());
    }
}
