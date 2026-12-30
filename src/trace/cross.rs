//! A picture as cross-stitch: a grid of crosses, each in one thread, as a
//! chart for sewing by hand is. Every thread's crosses become one
//! Cross-stitch object whose outline is the squares they're in, on a grid
//! of the object's own (`grid=`, see [`crate::params::Params::grid`]), so
//! it stays the same crosses when it's moved, turned or resized.

use super::{Image, is_white, nearest_with_dist, white_background};
use anyhow::{Result, bail};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

/// The most crosses across and down a picture may have together: a hoop
/// of 400 mm filled with the smallest there are comes to this.
const MOST: usize = 160_000;
/// What's said of one with more.
pub const TOO_MANY: &str = "that's too many crosses to sew. Make them bigger, or the picture smaller";

/// Threads a picture can be made in.
pub const COLORS: std::ops::RangeInclusive<u32> = 2..=20;
/// How big a cross can be, mm.
pub const CELL_MM: std::ops::RangeInclusive<f64> = 1.0..=10.0;
/// The most crosses that count as a speck.
pub const SPECKS: std::ops::RangeInclusive<u32> = 1..=50;

/// Crosses changed by hand: a cell (counted along the rows from the top
/// left) and its thread, or none.
pub type Edits = BTreeMap<u32, Option<[u8; 3]>>;

/// Crosses changed by hand, and the grid they were changed on. On another
/// one (bigger crosses, more of the picture) they're where they were in the
/// picture: see [`on_grid`].
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "gui-gl", derive(serde::Serialize, serde::Deserialize))]
pub struct Drawn {
    /// How many crosses across and down.
    pub grid: (usize, usize),
    /// Of which part of the picture: left, top, right and bottom, pixels.
    pub of: [u32; 4],
    pub crosses: Edits,
}

/// What's been drawn, in the order it was, as crosses of a grid of `cols` by
/// `rows` over the part `of` the picture. A cell has what was drawn where
/// its middle is; and nothing's lost for being smaller than a cell now: if
/// there's no middle in it, it's the cell it's in.
///
/// It's worked out again from what was drawn for each grid, never from the
/// last one, so going through any number of them wears nothing away.
pub fn on_grid(drawn: &[Drawn], (cols, rows): (usize, usize), of: [u32; 4]) -> Edits {
    // The cells of `n` over `now` with their middle in cell `k` of `was_n`
    // over `was`; if none has, the one it's in, and that it's just that.
    let cells = |k: usize, was_n: usize, was: [u32; 2], n: usize, now: [u32; 2]| -> (std::ops::Range<usize>, bool) {
        let across = |v: f64| {
            let at = f64::from(was[0]) + v * (f64::from(was[1]) - f64::from(was[0])) / was_n as f64;
            (at - f64::from(now[0])) * n as f64 / (f64::from(now[1]) - f64::from(now[0])).max(1.0)
        };
        let first = |v: f64| (across(v) - 0.5).ceil().clamp(0.0, n as f64) as usize;
        let own = first(k as f64)..first(k as f64 + 1.0);
        if !own.is_empty() {
            return (own, false);
        }
        let at = across(k as f64 + 0.5);
        let at = if (0.0..n as f64).contains(&at) { at as usize } else { n };
        (at..(at + 1).min(n), true)
    };
    let mut out = Edits::new();
    if cols.saturating_mul(rows) > MOST {
        return out;
    }
    for d in drawn {
        if (d.grid, d.of) == ((cols, rows), of) {
            out.extend(d.crosses.iter().map(|(&k, &c)| (k, c)));
            continue;
        }
        let (mut now, mut small) = (Edits::new(), Edits::new());
        for (&k, &c) in d.crosses.iter().filter(|_| d.grid.0 > 0 && d.grid.1 > 0) {
            let (x, y) = (k as usize % d.grid.0, k as usize / d.grid.0);
            let (xs, a) = cells(x, d.grid.0, [d.of[0], d.of[2]], cols, [of[0], of[2]]);
            let (ys, b) = cells(y, d.grid.1, [d.of[1], d.of[3]], rows, [of[1], of[3]]);
            let to = if a || b { &mut small } else { &mut now };
            to.extend(ys.flat_map(|y| xs.clone().map(move |x| ((y * cols + x) as u32, c))));
        }
        out.extend(small);
        out.extend(now);
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "gui-gl", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct CrossOptions {
    /// How many threads, 2 to 20. 0: as many as it has colors clearly apart.
    pub colors: u32,
    /// How wide the picture is, mm (to the nearest whole cross).
    pub width_mm: f64,
    /// How big a cross is, mm.
    pub cell_mm: f64,
    /// Fewer crosses than this in one thread, together, take the thread
    /// round them. 1 keeps them all.
    pub specks: u32,
    /// Leave out a white background (see [`super::TraceOptions`]).
    pub remove_background: bool,
    /// How many times each cross is sewn, 1 to 3.
    pub times: u32,
    /// The threads to choose from; none keeps the picture's own colors.
    pub threads: Vec<[u8; 3]>,
    /// Threads found that aren't sewn.
    pub left_out: Vec<[u8; 3]>,
    /// Crosses changed by hand, on this grid. (Not saved: they're worked
    /// out from what was [`Drawn`].)
    #[cfg_attr(feature = "gui-gl", serde(skip))]
    pub edits: Edits,
}

impl Default for CrossOptions {
    fn default() -> Self {
        CrossOptions {
            colors: 0,
            width_mm: 80.0,
            cell_mm: 2.0,
            specks: 3,
            remove_background: true,
            times: 1,
            threads: Vec::new(),
            left_out: Vec::new(),
            edits: Default::default(),
        }
    }
}

impl CrossOptions {
    /// The size of a cross. (Any size at all: a placed picture made smaller
    /// or bigger keeps the one it was made with, and its frame's size.)
    fn cell(&self) -> f64 {
        if self.cell_mm.is_finite() { self.cell_mm.clamp(0.05, 200.0) } else { 2.0 }
    }

    /// How many crosses across and down a picture this many pixels big is.
    pub fn grid(&self, (w, h): (u32, u32)) -> (usize, usize) {
        let cell = self.cell();
        let width = if self.width_mm.is_finite() { self.width_mm.clamp(1.0, 2000.0) } else { 80.0 };
        let cols = (width / cell).round().max(1.0);
        let rows = (cols * f64::from(h) / f64::from(w.max(1))).round().clamp(1.0, 1e6);
        (cols as usize, rows as usize)
    }
}

/// A picture made into crosses.
#[derive(Clone, Debug, PartialEq)]
pub struct Crossed {
    pub cols: usize,
    pub rows: usize,
    pub cell_mm: f64,
    pub times: u32,
    /// How many threads were looked for: what was asked, or was found right.
    pub wanted: u32,
    /// Every thread found, the one of the most crosses first, with those
    /// left out.
    pub colors: Vec<[u8; 3]>,
    /// Those of them that aren't sewn.
    pub left_out: Vec<[u8; 3]>,
    /// Each cell's thread, along the rows from the top left; none where
    /// nothing's sewn.
    pub cells: Vec<Option<[u8; 3]>>,
}

impl Crossed {
    /// How many crosses are sewn.
    pub fn crosses(&self) -> usize {
        self.cells.iter().flatten().count()
    }

    /// The threads sewn, the one of the most crosses first.
    pub fn sewn(&self) -> Vec<[u8; 3]> {
        by_use(&self.cells)
    }

    /// The part of the picture that's sewn: left, top, right and bottom, as
    /// parts of its width and height.
    pub fn sewn_part(&self) -> Option<[f64; 4]> {
        let mut at = (0..self.cells.len()).filter(|&k| self.cells[k].is_some()).map(|k| (k % self.cols, k / self.cols));
        let (x, y) = at.next()?;
        let [l, t, r, b] = at.fold([x, y, x, y], |[l, t, r, b], (x, y)| [l.min(x), t.min(y), r.max(x), b.max(y)]);
        let (w, h) = (self.cols as f64, self.rows as f64);
        Some([l as f64 / w, t as f64 / h, (r + 1) as f64 / w, (b + 1) as f64 / h])
    }

    /// The picture as SVG text in millimetres: an object for each thread.
    pub fn svg(&self) -> String {
        let cell = self.cell_mm;
        let (w, h) = (self.cols as f64 * cell, self.rows as f64 * cell);
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.2}mm\" height=\"{h:.2}mm\" viewBox=\"0 0 {w:.2} {h:.2}\">\n"
        );
        for (k, c) in self.sewn().into_iter().enumerate() {
            let _ = write!(svg, "  <path id=\"Crosses-{}_cross_cell={cell}_grid={cell}:0:0:{cell}", k + 1);
            if self.times > 1 {
                let _ = write!(svg, "_times={}", self.times);
            }
            svg.push_str("\" d=\"");
            for ring in outline(&self.cells, self.cols, c) {
                for (i, (x, y)) in ring.into_iter().enumerate() {
                    svg.push(if i == 0 { 'M' } else { 'L' });
                    crate::bezier::write_num(&mut svg, x as f64 * cell);
                    svg.push(' ');
                    crate::bezier::write_num(&mut svg, y as f64 * cell);
                }
                svg.push('Z');
            }
            let _ = writeln!(svg, "\" fill=\"#{:02x}{:02x}{:02x}\" fill-rule=\"evenodd\"/>", c[0], c[1], c[2]);
        }
        svg.push_str("</svg>\n");
        svg
    }
}

/// Those of `colors` that are left out: each of `picked` is the nearest of
/// them there is now, if it's still near one.
pub fn left_out(colors: &[[u8; 3]], picked: &[[u8; 3]]) -> Vec<[u8; 3]> {
    picked.iter().map(|&c| nearest_with_dist(c, colors)).filter(|&(_, d)| d < 5.0).map(|(c, _)| c).collect()
}

fn by_use(cells: &[Option<[u8; 3]>]) -> Vec<[u8; 3]> {
    let mut n: HashMap<[u8; 3], usize> = HashMap::new();
    for &c in cells.iter().flatten() {
        *n.entry(c).or_default() += 1;
    }
    let mut out: Vec<_> = n.into_iter().collect();
    out.sort_by_key(|&(c, n)| (std::cmp::Reverse(n), c));
    out.into_iter().map(|(c, _)| c).collect()
}

/// Round the cells of one thread: closed lines of grid corners, a hole's
/// too, that never cross themselves (cells that touch only at a corner are
/// gone round one by one).
fn outline(cells: &[Option<[u8; 3]>], cols: usize, color: [u8; 3]) -> Vec<Vec<(usize, usize)>> {
    let rows = cells.len() / cols.max(1);
    let on = |x: isize, y: isize| {
        x >= 0 && y >= 0 && (x as usize) < cols && (y as usize) < rows
            && cells[y as usize * cols + x as usize] == Some(color)
    };
    // The edges with a cell on their right as they go: 0 east, 1 south,
    // 2 west, 3 north; known by the corner they begin at.
    let is_edge = |x: usize, y: usize, way: u8| {
        let (x, y) = (x as isize, y as isize);
        let (inside, outside) = match way {
            0 => ((x, y), (x, y - 1)),
            1 => ((x - 1, y), (x, y)),
            2 => ((x - 1, y - 1), (x - 1, y)),
            _ => ((x, y - 1), (x - 1, y - 1)),
        };
        on(inside.0, inside.1) && !on(outside.0, outside.1)
    };
    let wide = cols + 1;
    let mut done = vec![0u8; wide * (rows + 1)];
    let mut out = Vec::new();
    for y in 0..rows {
        for x in 0..cols {
            if !is_edge(x, y, 0) || done[y * wide + x] & 1 != 0 {
                continue;
            }
            let (mut at, mut way) = ((x, y), 0u8);
            let mut ring = Vec::new();
            loop {
                done[at.1 * wide + at.0] |= 1 << way;
                match way {
                    0 => at.0 += 1,
                    1 => at.1 += 1,
                    2 => at.0 -= 1,
                    _ => at.1 -= 1,
                }
                // (Right first: round this cell, not on to one across a corner.)
                let Some(next) = [1, 0, 3].into_iter().map(|t| (way + t) % 4).find(|&w| is_edge(at.0, at.1, w)) else { break };
                if next != way {
                    ring.push(at);
                }
                way = next;
                if at == (x, y) && way == 0 {
                    break;
                }
            }
            out.push(ring);
        }
    }
    out
}

/// CIELAB (D65), where how far apart two colors are is about how different
/// they look.
fn lab(c: [f64; 3]) -> [f64; 3] {
    let l = c.map(|v| {
        let v = v / 255.0;
        if v > 0.04045 { ((v + 0.055) / 1.055).powf(2.4) } else { v / 12.92 }
    });
    let f = [
        (0.4124 * l[0] + 0.3576 * l[1] + 0.1805 * l[2]) / 0.9505,
        0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2],
        (0.0193 * l[0] + 0.1192 * l[1] + 0.9505 * l[2]) / 1.089,
    ]
    .map(|v| if v > 0.008856 { v.cbrt() } else { 7.787 * v + 16.0 / 116.0 });
    [116.0 * f[1] - 16.0, 500.0 * (f[0] - f[1]), 200.0 * (f[1] - f[2])]
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

/// The shades a picture has, near ones together, and how much of it each is.
struct Shades {
    /// Which shade a pixel is of, by its color's [`bin`].
    of: Vec<u16>,
    lab: Vec<[f64; 3]>,
    rgb: Vec<[u8; 3]>,
    weight: Vec<f64>,
}

fn bin(p: &[u8]) -> usize {
    usize::from(p[0] >> 3) << 10 | usize::from(p[1] >> 3) << 5 | usize::from(p[2] >> 3)
}

/// How much a pixel on a soft edge counts beside one in a flat area. (The
/// blend of two colors between them isn't a color of the picture.)
const EDGE: f64 = 0.02;

impl Shades {
    /// Of the pixels that are sewn (`skip`: not this one).
    fn of(img: &Image, skip: impl Fn(&[u8]) -> bool) -> Self {
        let (w, h) = (img.raster.width as usize, img.raster.height as usize);
        let px = img.rgba();
        let at = |x: usize, y: usize| &px[(y * w + x) * 4..][..4];
        // Enough of them to know its colors by, however big it is.
        let step = ((w * h) as f64 / 400_000.0).sqrt().ceil().max(1.0) as usize;
        let mut n = vec![0.0f64; 1 << 15];
        let mut sum = vec![[0.0f64; 3]; 1 << 15];
        for y in (0..h).step_by(step) {
            for x in (0..w).step_by(step) {
                let p = at(x, y);
                if skip(p) {
                    continue;
                }
                let near = |q: &[u8]| q[3] >= 128 && (0..3).all(|i| p[i].abs_diff(q[i]) <= 24);
                let flat = near(at(x.saturating_sub(1), y))
                    && near(at((x + 1).min(w - 1), y))
                    && near(at(x, y.saturating_sub(1)))
                    && near(at(x, (y + 1).min(h - 1)));
                let k = if flat { 1.0 } else { EDGE };
                let b = bin(p);
                n[b] += k;
                for i in 0..3 {
                    sum[b][i] += k * f64::from(p[i]);
                }
            }
        }
        let mut s = Shades { of: vec![u16::MAX; 1 << 15], lab: Vec::new(), rgb: Vec::new(), weight: Vec::new() };
        for b in (0..n.len()).filter(|&b| n[b] > 0.0) {
            let c = sum[b].map(|v| v / n[b]);
            s.of[b] = s.lab.len() as u16;
            s.lab.push(lab(c));
            s.rgb.push(c.map(|v| v.round() as u8));
            s.weight.push(n[b]);
        }
        s
    }

    /// Up to `most` of its colors, each unlike the ones before it, until
    /// what's left is within `reach` of one of them or is next to nothing.
    fn seeds(&self, most: usize, reach: f64) -> Vec<[f64; 3]> {
        let all: f64 = self.weight.iter().sum();
        let Some(first) = (0..self.lab.len()).max_by(|&a, &b| self.weight[a].total_cmp(&self.weight[b])) else {
            return Vec::new();
        };
        let mut seeds = vec![self.lab[first]];
        let mut far: Vec<f64> = self.lab.iter().map(|&l| apart(l, seeds[0])).collect();
        while seeds.len() < most {
            let score = |i: usize| if far[i] > reach * reach && self.weight[i] > all * 0.0005 { self.weight[i].powf(0.6) * far[i] } else { 0.0 };
            let Some(next) = (0..far.len()).max_by(|&a, &b| score(a).total_cmp(&score(b))).filter(|&i| score(i) > 0.0) else { break };
            seeds.push(self.lab[next]);
            for (d, &l) in far.iter_mut().zip(&self.lab) {
                *d = d.min(apart(l, self.lab[next]));
            }
        }
        seeds
    }

    /// The picture's colors brought down to `most`: which one each shade
    /// is, and what they are.
    fn brought_down(&self, most: usize) -> (Vec<usize>, Vec<[u8; 3]>) {
        let mut to = self.seeds(most, 4.0);
        let mut is = vec![0; self.lab.len()];
        for _ in 0..16 {
            let mut sum = vec![([0.0; 3], 0.0); to.len()];
            let mut moved = false;
            for (i, &l) in self.lab.iter().enumerate() {
                let k = (0..to.len()).min_by(|&a, &b| apart(l, to[a]).total_cmp(&apart(l, to[b]))).unwrap_or(0);
                moved |= std::mem::replace(&mut is[i], k) != k;
                let (s, n) = &mut sum[k];
                (0..3).for_each(|j| s[j] += l[j] * self.weight[i]);
                *n += self.weight[i];
            }
            for (t, (s, n)) in to.iter_mut().zip(sum) {
                if n > 0.0 {
                    *t = s.map(|v| v / n);
                }
            }
            if !moved {
                break;
            }
        }
        // (The shade there's most of, not the mean: a flat color stays itself.)
        let rgb = (0..to.len())
            .map(|k| {
                (0..is.len())
                    .filter(|&i| is[i] == k)
                    .max_by(|&a, &b| self.weight[a].total_cmp(&self.weight[b]))
                    .map_or([0; 3], |i| self.rgb[i])
            })
            .collect();
        (is, rgb)
    }
}

/// What isn't sewn of a picture: what's see-through, and its white when
/// that's its background and it's to go.
fn bare(img: &Image, remove_background: bool) -> impl Fn(&[u8]) -> bool {
    let white = remove_background && white_background(&img.raster);
    move |p| p[3] < 128 || (white && is_white([p[0], p[1], p[2]]))
}

/// Groups of cells in one thread that touch, if only at a corner (as
/// they're sewn: in one go).
fn groups(cells: &[Option<[u8; 3]>], cols: usize) -> Vec<Vec<usize>> {
    let mut seen = vec![false; cells.len()];
    let mut out = Vec::new();
    for first in 0..cells.len() {
        if cells[first].is_none() || std::mem::replace(&mut seen[first], true) {
            continue;
        }
        let mut group = vec![first];
        let mut k = 0;
        while let Some(&at) = group.get(k) {
            for q in round(at, cols, cells.len()) {
                if cells[q] == cells[first] && !std::mem::replace(&mut seen[q], true) {
                    group.push(q);
                }
            }
            k += 1;
        }
        out.push(group);
    }
    out
}

/// The up to eight cells round one.
fn round(at: usize, cols: usize, n: usize) -> impl Iterator<Item = usize> {
    let (x, y) = ((at % cols) as isize, (at / cols) as isize);
    let rows = (n / cols) as isize;
    (-1..=1)
        .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
        .filter(|&d| d != (0, 0))
        .map(move |(dx, dy)| (x + dx, y + dy))
        .filter(move |&(x, y)| x >= 0 && y >= 0 && x < cols as isize && y < rows)
        .map(move |(x, y)| y as usize * cols + x as usize)
}

/// Make `img` into crosses with `o`.
pub fn cross(img: &Image, o: &CrossOptions) -> Result<Crossed> {
    let (w, h) = img.size();
    let (cols, rows) = o.grid((w, h));
    if cols.saturating_mul(rows) > MOST {
        bail!(TOO_MANY);
    }
    let skip = bare(img, o.remove_background);
    let shades = Shades::of(img, &skip);
    let wanted = match o.colors {
        0 => (shades.seeds(8, 12.0).len() as u32).max(*COLORS.start()),
        n => n.clamp(*COLORS.start(), *COLORS.end()),
    };
    let (is, rgb) = shades.brought_down(wanted as usize);
    // (Two that come to one thread of the chart are one.)
    let rgb: Vec<[u8; 3]> = rgb.into_iter().map(|c| nearest_with_dist(c, &o.threads).0).collect();
    let mut threads = rgb.clone();
    threads.sort_unstable();
    threads.dedup();
    let thread: Vec<usize> = rgb.iter().map(|c| threads.binary_search(c).unwrap_or(0)).collect();
    // Which thread a pixel of a color is, worked out once for each.
    let mut known = vec![usize::MAX; 1 << 15];
    let mut thread_of = |p: &[u8]| {
        let b = bin(p);
        if known[b] == usize::MAX {
            let shade = match shades.of[b] {
                // (A pixel that wasn't looked at: the shade most like it.)
                u16::MAX => {
                    let l = lab([p[0], p[1], p[2]].map(f64::from));
                    (0..shades.lab.len()).min_by(|&a, &b| apart(l, shades.lab[a]).total_cmp(&apart(l, shades.lab[b])))
                }
                s => Some(usize::from(s)),
            };
            known[b] = shade.map_or(0, |s| thread[is[s]]);
        }
        known[b]
    };
    // Each cell's thread is the one most of it is in: edges stay sharp, where
    // the cell's mean would be a blend that's in neither.
    let px = img.rgba();
    let mut cells: Vec<Option<[u8; 3]>> = Vec::with_capacity(cols * rows);
    let mut votes = vec![0u32; threads.len()];
    // (As many samples across a cell as it has pixels, 12 at most.)
    let across = ((f64::from(w) / cols as f64).round() as usize).clamp(1, 12);
    let sample = |k: usize, n: usize, size: u32| {
        (((k as f64 + 0.5) / (n * across) as f64 * f64::from(size)) as usize).min(size as usize - 1)
    };
    for r in 0..rows {
        for c in 0..cols {
            votes.fill(0);
            let mut none = 0;
            for y in 0..across {
                let y = sample(r * across + y, rows, h);
                for x in 0..across {
                    let x = sample(c * across + x, cols, w);
                    let p = &px[(y * w as usize + x) * 4..][..4];
                    if skip(p) || threads.is_empty() { none += 1 } else { votes[thread_of(p)] += 1 }
                }
            }
            let most = (0..votes.len()).max_by_key(|&k| (votes[k], std::cmp::Reverse(k)));
            cells.push(most.filter(|_| none * 2 <= across * across).map(|k| threads[k]));
        }
    }
    // Specks take what there's most of round them, bare cloth too.
    if o.specks > 1 {
        for _ in 0..2 {
            for group in groups(&cells, cols) {
                let own = cells[group[0]];
                if group.len() >= o.specks as usize {
                    continue;
                }
                let mut near: Vec<(Option<[u8; 3]>, usize)> = Vec::new();
                for q in group.iter().flat_map(|&at| round(at, cols, cells.len())).filter(|&q| cells[q] != own) {
                    match near.iter_mut().find(|(c, _)| *c == cells[q]) {
                        Some((_, n)) => *n += 1,
                        None => near.push((cells[q], 1)),
                    }
                }
                if let Some(&(to, _)) = near.iter().rev().max_by_key(|(_, n)| *n) {
                    group.iter().for_each(|&q| cells[q] = to);
                }
            }
        }
    }
    let mut colors = by_use(&cells);
    // (The threads may have changed a little since, with another number of
    // them or another chart: what was picked is the nearest there is now.)
    for (&k, &c) in &o.edits {
        if let Some(cell) = cells.get_mut(k as usize) {
            *cell = c.map(|c| nearest_with_dist(c, &threads).0);
        }
    }
    for c in by_use(&cells) {
        if !colors.contains(&c) {
            colors.push(c);
        }
    }
    let left_out = left_out(&colors, &o.left_out);
    for cell in &mut cells {
        *cell = cell.filter(|c| !left_out.contains(c));
    }
    Ok(Crossed {
        cols,
        rows,
        cell_mm: o.cell(),
        times: o.times.clamp(1, 3),
        wanted,
        colors,
        left_out,
        cells,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;
    use crate::geom::P;
    use vectorcraft_trace::Raster;

    const RED: [u8; 3] = [210, 30, 40];
    const BLUE: [u8; 3] = [20, 60, 200];

    /// A red square with a blue one in it, a lone blue dot, on white: 20
    /// crosses of 10 px each way.
    fn picture() -> Image {
        Image {
            raster: Raster::from_fn(200, 200, |x, y| {
                let (c, r) = (x / 10, y / 10);
                let blue = (8..12).contains(&c) && (8..12).contains(&r) || (c, r) == (1, 1);
                let red = (4..16).contains(&c) && (4..16).contains(&r);
                let [r, g, b] = if blue { BLUE } else if red { RED } else { [255; 3] };
                [r, g, b, 255]
            }),
        }
    }

    fn options() -> CrossOptions {
        CrossOptions { width_mm: 40.0, ..Default::default() }
    }

    fn count(c: &Crossed, color: [u8; 3]) -> usize {
        c.cells.iter().filter(|&&k| k == Some(color)).count()
    }

    #[test]
    fn each_cell_is_the_thread_most_of_it_is_in() {
        let c = cross(&picture(), &options()).unwrap();
        assert_eq!((c.cols, c.rows), (20, 20));
        assert_eq!(c.colors, [RED, BLUE]);
        // (The lone blue one is a speck, on bare cloth: left bare.)
        assert_eq!((count(&c, RED), count(&c, BLUE)), (144 - 16, 16));
        let all = cross(&picture(), &CrossOptions { specks: 1, ..options() }).unwrap();
        assert_eq!(count(&all, BLUE), 17);
        // With its background, that's sewn too.
        let whole = cross(&picture(), &CrossOptions { remove_background: false, ..options() }).unwrap();
        assert_eq!(whole.crosses(), 400);
        assert_eq!(c.wanted, 2);
    }

    #[test]
    fn threads_are_the_charts_and_near_ones_come_to_one() {
        let o = CrossOptions { threads: vec![[200, 0, 0], [0, 0, 0]], ..options() };
        let c = cross(&picture(), &o).unwrap();
        assert!(c.colors.iter().all(|k| o.threads.contains(k)), "{:?}", c.colors);
        let one = CrossOptions { threads: vec![[90, 90, 90]], ..options() };
        assert_eq!(cross(&picture(), &one).unwrap().colors, [[90, 90, 90]]);
    }

    #[test]
    fn crosses_are_drawn_rubbed_out_and_left_out_by_hand() {
        let mut o = options();
        o.edits.insert(0, Some(BLUE));
        o.edits.insert(4 * 20 + 4, None);
        // (One of a bigger picture, before it was made smaller.)
        o.edits.insert(1_000_000, Some(RED));
        let c = cross(&picture(), &o).unwrap();
        assert_eq!((c.cells[0], c.cells[84]), (Some(BLUE), None));
        o.left_out = vec![RED];
        let c = cross(&picture(), &o).unwrap();
        assert_eq!((c.sewn(), c.colors.len()), (vec![BLUE], 2));
        o.left_out.push(BLUE);
        assert_eq!(cross(&picture(), &o).unwrap().crosses(), 0);
    }

    /// On bigger or smaller crosses, or more of the picture, what was drawn
    /// is where it was in it; and on the ones it was drawn on, it's the same
    /// again.
    #[test]
    fn whats_drawn_stays_where_it_is_in_the_picture() {
        let of = [0, 0, 200, 200];
        let crosses: Edits = [(0, Some(RED)), (1, Some(RED)), (20 * 10 + 10, None), (399, Some(BLUE))].into();
        let drawn = [Drawn { grid: (20, 20), of, crosses: crosses.clone() }];
        assert_eq!(on_grid(&drawn, (20, 20), of), crosses);
        // Twice as big, the two are one; half as big, each is four.
        assert_eq!(on_grid(&drawn, (10, 10), of), [(0, Some(RED)), (55, None), (99, Some(BLUE))].into());
        let small = on_grid(&drawn, (40, 40), of);
        assert_eq!(small.len(), 16);
        assert!([0, 1, 2, 3, 40, 43].iter().all(|k| small[k] == Some(RED)));
        // Whatever the size, none of it is lost, nor anywhere else.
        for n in 2..=60 {
            let now = on_grid(&drawn, (n, n), of);
            assert_eq!(now.get(&0), Some(&Some(RED)), "{n}");
            assert_eq!(now.get(&((n * n - 1) as u32)), Some(&Some(BLUE)), "{n}");
            assert!(now.values().any(|c| c.is_none()) || n < 3, "{n}");
        }
        // Only the bottom right of the picture, 5 crosses of it each way.
        assert_eq!(on_grid(&drawn, (5, 5), [150, 150, 200, 200]), [(24, Some(BLUE))].into());
        // Drawn on another grid since, that's over it, and only that.
        let since = Drawn { grid: (10, 10), of, crosses: [(0, Some(BLUE))].into() };
        let both = on_grid(&[drawn[0].clone(), since], (20, 20), of);
        assert_eq!((both[&0], both[&21], both[&399], both.len()), (Some(BLUE), Some(BLUE), Some(BLUE), 6));
        // More crosses than are ever made aren't worked out.
        assert!(on_grid(&drawn, (100_000, 100_000), of).is_empty());
    }

    #[test]
    fn odd_sizes_and_pictures_dont_break_it() {
        for (w, h) in [(1, 1), (1, 300), (300, 1), (7, 5)] {
            let img = Image { raster: Raster::from_fn(w, h, |x, _| [x as u8, 90, 20, 255]) };
            cross(&img, &options()).unwrap_or_else(|e| panic!("{w}x{h}: {e}"));
        }
        let clear = Image { raster: Raster::from_fn(20, 20, |_, _| [0; 4]) };
        assert_eq!(cross(&clear, &options()).unwrap().crosses(), 0);
        for (width_mm, cell_mm) in [(f64::NAN, 2.0), (0.0, 0.0), (1e9, 10.0)] {
            let _ = cross(&picture(), &CrossOptions { width_mm, cell_mm, ..options() });
        }
        let e = cross(&picture(), &CrossOptions { width_mm: 1000.0, cell_mm: 1.0, ..options() }).unwrap_err();
        assert!(e.to_string().contains("too many crosses"), "{e}");
    }

    /// Placed, moved, turned, stretched and mirrored, it's the same crosses.
    #[test]
    fn its_crosses_stay_the_same_whatever_is_done_to_it() {
        use crate::geom::{IDENTITY, affine_apply, affine_mul, rotate_about, scale_about, translation};
        let c = cross(&picture(), &options()).unwrap();
        let mut d = Document::empty();
        d.add_svg(&c.svg(), Default::default()).unwrap();
        assert_eq!(d.shapes.len(), 2);
        assert_eq!(d.shapes[0].color, RED);
        let needle = |d: &Document| -> Vec<P> {
            d.plan().blocks.iter().flat_map(|b| &b.runs).flat_map(|r| r.pts.iter().copied()).collect()
        };
        let first = needle(&d);
        assert!(first.len() > 144 * 2, "{}", first.len());
        let at = P::new(13.0, -7.0);
        let mut all = IDENTITY;
        for (what, m) in [
            ("moved", translation(P::new(33.3, 7.7))),
            ("grown", scale_about(at, 1.25, 1.25)),
            ("stretched", scale_about(at, 1.0, 1.2)),
            ("turned", rotate_about(at, 30.0)),
            ("mirrored", scale_about(at, -1.0, 1.0)),
            ("both", affine_mul(rotate_about(at, 15.0), scale_about(at, 0.8, 0.8))),
        ] {
            d.transform(&[0, 1], m).unwrap();
            all = affine_mul(m, all);
            let want: Vec<P> = first.iter().map(|&p| affine_apply(all, p)).collect();
            // Read again from its own SVG as well.
            let again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
            for d in [&d, &again] {
                let now = needle(d);
                let far = |a: &[P], b: &[P]| a.iter().filter(|p| b.iter().all(|q| p.dist(*q) > 2.5)).count();
                // (But a tie-in's few stitches, which are as long as ever.)
                assert!(far(&now, &want) < 12 && far(&want, &now) < 12, "{what}: {} {}", far(&now, &want), far(&want, &now));
            }
        }
        // An older ZigZag, which reads only `cell`, has them as big.
        let (p, svg) = (&d.shapes[0].params, d.to_svg().unwrap());
        assert!(p.cell.is_some_and(|mm| (mm - p.cross_cell()).abs() < 0.01), "{:?} {}", p.cell, p.cross_cell());
        assert!(svg.contains(&format!("cell={}", p.cell.unwrap_or_default())), "{svg}");
        // A cell size set by hand goes back to the grid every shape has.
        d.shapes[0].params.set_cross_cell(Some(3.0));
        assert_eq!((d.shapes[0].params.cross_cell(), d.shapes[0].params.grid), (3.0, None));
    }

    #[test]
    fn twice_and_three_times_sewn_go_over_the_same_crosses() {
        let stitches = |times| {
            let mut d = Document::empty();
            d.add_svg(&cross(&picture(), &CrossOptions { times, ..options() }).unwrap().svg(), Default::default()).unwrap();
            let p = d.plan();
            (p.stitch_count(), p.trim_count())
        };
        let (one, two, three) = (stitches(1), stitches(2), stitches(3));
        assert!(two.0 * 10 > one.0 * 18 && two.0 < one.0 * 21 / 10, "{one:?} {two:?}");
        assert!(three.0 * 10 > one.0 * 27, "{one:?} {three:?}");
        assert_eq!((one.1, one.1), (two.1, three.1));
    }

    /// Cells that touch only at a corner are gone round apart, so no line
    /// crosses itself and each is inside.
    #[test]
    fn outlines_hold_just_their_cells() {
        let (cols, rows) = (9, 7);
        let mut seed = 7u32;
        let cells: Vec<Option<[u8; 3]>> = (0..cols * rows)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (seed >> 16 & 1 == 0).then_some(RED)
            })
            .collect();
        let rings: Vec<Vec<P>> = outline(&cells, cols, RED)
            .into_iter()
            .map(|r| r.into_iter().map(|(x, y)| P::new(x as f64, y as f64)).collect())
            .collect();
        for r in 0..rows {
            for c in 0..cols {
                let inside = crate::geom::point_inside(&rings, crate::geom::FillRule::EvenOdd, P::new(c as f64 + 0.5, r as f64 + 0.5));
                assert_eq!(inside, cells[r * cols + c].is_some(), "{c},{r}");
            }
        }
        for ring in &rings {
            let mut corners = ring.iter().map(|p| (p.x as i64, p.y as i64)).collect::<Vec<_>>();
            corners.sort_unstable();
            let n = corners.len();
            corners.dedup();
            assert_eq!(corners.len(), n);
        }
    }
}
