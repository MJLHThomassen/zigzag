//! The Shape tool's ready-made shapes (hearts, a moon, a leaf, a rabbit…):
//! outlines to drag out as a rectangle is, which come in as ordinary paths.

use crate::bezier::{self, BezPath};
use crate::geom::P;
use std::sync::LazyLock;

/// A ready-made shape. They're shown in this order, [`COLUMNS`] to a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    Heart,
    FolkHeart,
    Diamond,
    Club,
    Spade,
    Crescent,
    Egg,
    Teardrop,
    Leaf,
    Flower,
    Scallop,
    Cloud,
    Plaque,
    Shield,
    Pennant,
    Flag,
    Pie,
    HalfCircle,
    Rabbit,
    Bear,
    Duck,
    Person,
    Plane,
    Car,
}

/// How many the grid has in a row.
pub const COLUMNS: usize = 6;

pub const PRESETS: [Preset; 24] = [
    Preset::Heart,
    Preset::FolkHeart,
    Preset::Diamond,
    Preset::Club,
    Preset::Spade,
    Preset::Crescent,
    Preset::Egg,
    Preset::Teardrop,
    Preset::Leaf,
    Preset::Flower,
    Preset::Scallop,
    Preset::Cloud,
    Preset::Plaque,
    Preset::Shield,
    Preset::Pennant,
    Preset::Flag,
    Preset::Pie,
    Preset::HalfCircle,
    Preset::Rabbit,
    Preset::Bear,
    Preset::Duck,
    Preset::Person,
    Preset::Plane,
    Preset::Car,
];

/// A shape ready to use: its outline, in a box of 1 by 1, and what an icon
/// of it is filled with.
struct Ready {
    outline: BezPath,
    /// How wide it's drawn for its height.
    aspect: f64,
    /// Its outline as points, and the triangles (three of them each) that
    /// fill it: the window's painter only fills convex shapes itself.
    points: Vec<(f32, f32)>,
    triangles: Vec<[u32; 3]>,
}

static READY: LazyLock<Vec<Ready>> = LazyLock::new(|| PRESETS.iter().map(|p| ready(p.data())).collect());

fn ready(d: &str) -> Ready {
    let drawn = bezier::from_svg_d(d);
    let b = bezier::bounds(&drawn);
    let (w, h) = (b.width(), b.height());
    let outline = bezier::transform(&drawn, [1.0 / w, 0.0, 0.0, 1.0 / h, -b.min.x / w, -b.min.y / h]);
    let mut points: Vec<P> = Vec::new();
    for sp in &outline {
        for (i, j) in sp.segments() {
            let s = bezier::sample(&sp.cubic(i, j), 8);
            points.extend(&s[..s.len() - 1]);
        }
    }
    let triangles = triangles(&points);
    Ready {
        outline,
        aspect: w / h,
        points: points.iter().map(|q| (q.x as f32, q.y as f32)).collect(),
        triangles,
    }
}

/// Fill a simple outline with triangles, cutting off one corner at a time.
fn triangles(points: &[P]) -> Vec<[u32; 3]> {
    let cross = |a: P, b: P, c: P| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let mut left: Vec<usize> = (0..points.len()).collect();
    let area: f64 = (0..points.len())
        .map(|i| cross(P::new(0.0, 0.0), points[i], points[(i + 1) % points.len()]))
        .sum();
    if area < 0.0 {
        left.reverse();
    }
    let mut out = Vec::new();
    while left.len() > 2 {
        let n = left.len();
        let corner = (0..n).find(|&k| {
            let (i, j, l) = (left[(k + n - 1) % n], left[k], left[(k + 1) % n]);
            let (a, b, c) = (points[i], points[j], points[l]);
            cross(a, b, c) > 0.0
                && left.iter().filter(|&&q| q != i && q != j && q != l).all(|&q| {
                    let q = points[q];
                    cross(a, b, q) < 0.0 || cross(b, c, q) < 0.0 || cross(c, a, q) < 0.0
                })
        });
        // (None: what's left is flat.)
        let Some(k) = corner else { break };
        out.push([left[(k + n - 1) % n] as u32, left[k] as u32, left[(k + 1) % n] as u32]);
        left.remove(k);
    }
    out
}

impl Preset {
    fn ready(self) -> &'static Ready {
        &READY[self as usize]
    }

    /// Its name, in English: also a key (see `ShapeKind::name`).
    pub fn name(self) -> &'static str {
        match self {
            Preset::Heart => "Heart",
            Preset::FolkHeart => "Folk Heart",
            Preset::Diamond => "Diamond",
            Preset::Club => "Club",
            Preset::Spade => "Spade",
            Preset::Crescent => "Crescent",
            Preset::Egg => "Egg",
            Preset::Teardrop => "Teardrop",
            Preset::Leaf => "Leaf",
            Preset::Flower => "Flower",
            Preset::Scallop => "Scallop",
            Preset::Cloud => "Cloud",
            Preset::Plaque => "Plaque",
            Preset::Shield => "Shield",
            Preset::Pennant => "Pennant",
            Preset::Flag => "Flag",
            Preset::Pie => "Pie",
            Preset::HalfCircle => "Half Circle",
            Preset::Rabbit => "Rabbit",
            Preset::Bear => "Bear",
            Preset::Duck => "Duck",
            Preset::Person => "Person",
            Preset::Plane => "Plane",
            Preset::Car => "Car",
        }
    }

    /// How wide it is for its height, as it's meant to look.
    pub fn aspect(self) -> f64 {
        self.ready().aspect
    }

    /// Its width and height (mm) with `long` as the longer.
    pub fn sized(self, long: f64) -> (f64, f64) {
        let a = self.aspect();
        if a >= 1.0 { (long, long / a) } else { (long * a, long) }
    }

    /// It filling the box with corners `a` and `b`, the right way up
    /// whichever way the box was dragged.
    pub fn path(self, a: P, b: P) -> BezPath {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        bezier::transform(&self.ready().outline, [(b.x - a.x).abs(), 0.0, 0.0, (b.y - a.y).abs(), x, y])
    }

    /// Its outline (in a box of 1 by 1) and the triangles that fill it, for
    /// its icon.
    pub fn filling(self) -> (&'static [(f32, f32)], &'static [[u32; 3]]) {
        let r = self.ready();
        (&r.points, &r.triangles)
    }

    /// Its outline as SVG path data, any size.
    fn data(self) -> &'static str {
        match self {
            Preset::Heart => 
                "M50 94C20 68 3 50 3 30C3 15 14 6 27 6C38 6 46 13 50 24C54 13 62 6 73 6C86 6 97 15 97 30C97 50 80 68 50 94Z",
            Preset::FolkHeart => 
                "M50 97C45 72 10 58 10 28C10 12 21 3 31 3C41 3 48 11 50 22C52 11 59 3 69 3C79 3 90 12 90 28C90 58 55 72 50 97Z",
            Preset::Diamond => "M50 3L83 50L50 97L17 50Z",
            Preset::Club => 
                "M37 41A22 22 0 1 1 63 41A21 21 0 1 1 55 66C56 78 60 88 67 96L33 96C40 88 44 78 45 66A21 21 0 1 1 37 41Z",
            Preset::Spade => 
                "M50 3C56 22 95 40 95 63C95 77 85 84 75 84C66 84 59 80 55 73C56 82 60 90 67 96L33 96C40 90 44 82 45 73C41 80 34 84 25 84C15 84 5 77 5 63C5 40 44 22 50 3Z",
            Preset::Crescent => "M66 5A47 47 0 1 0 95 66A39 39 0 0 1 66 5Z",
            Preset::Egg => "M50 3C70 3 87 36 87 60C87 83 70 97 50 97C30 97 13 83 13 60C13 36 30 3 50 3Z",
            Preset::Teardrop => 
                "M50 3C54 22 83 45 83 66C83 84 68 97 50 97C32 97 17 84 17 66C17 45 46 22 50 3Z",
            Preset::Leaf => "M96 4C96 62 58 95 20 87L10 97L3 90L13 80C5 42 38 4 96 4Z",
            Preset::Flower => 
                "M30 24.5A20 20 0 1 1 70 24.5A20 20 0 1 1 82.4 62.5A20 20 0 1 1 50 86A20 20 0 1 1 17.6 62.5A20 20 0 1 1 30 24.5Z",
            Preset::Scallop => 
                "M37.1 10.3A13 13 0 0 1 62.9 10.3A13 13 0 0 1 83.8 25.5A13 13 0 0 1 91.7 50A13 13 0 0 1 83.8 74.5A13 13 0 0 1 62.9 89.7A13 13 0 0 1 37.1 89.7A13 13 0 0 1 16.2 74.5A13 13 0 0 1 8.3 50A13 13 0 0 1 16.2 25.5A13 13 0 0 1 37.1 10.3Z",
            Preset::Cloud => 
                "M24 81C9 81 2 71 4 61C6 51 14 46 22 47C22 31 33 20 47 20C58 20 66 26 70 36C84 32 96 42 96 58C96 72 87 81 75 81Z",
            Preset::Plaque => 
                "M20 14L80 14A15 15 0 0 0 95 29L95 71A15 15 0 0 0 80 86L20 86A15 15 0 0 0 5 71L5 29A15 15 0 0 0 20 14Z",
            Preset::Shield => "M11 6L89 6L89 48C89 74 72 88 50 97C28 88 11 74 11 48Z",
            Preset::Pennant => "M14 6L86 6L86 70L50 96L14 70Z",
            Preset::Flag => 
                "M5 24C20 12 35 12 50 22C65 32 80 32 95 20L95 76C80 88 65 88 50 78C35 68 20 68 5 80Z",
            Preset::Pie => "M50 90L4 44A65 65 0 0 1 96 44Z",
            Preset::HalfCircle => "M4 73A46 46 0 0 1 96 73Z",
            Preset::Rabbit => 
                "M35 47C22 30 22 3 34 3C45 3 47 24 47 41L53 41C53 24 55 3 66 3C78 3 78 30 65 47C78 52 85 62 85 73C85 89 68 97 50 97C32 97 15 89 15 73C15 62 22 52 35 47Z",
            Preset::Bear => 
                "M33 19C26 4 4 8 6 26C7 34 11 38 14 41C8 49 5 57 5 64C5 84 26 93 50 93C74 93 95 84 95 64C95 57 92 49 86 41C89 38 93 34 94 26C96 8 74 4 67 19C56 15 44 15 33 19Z",
            Preset::Duck => 
                "M3 36C7 30 12 28 17 28C17 14 26 6 38 6C51 6 59 16 58 28C57 36 53 40 54 45C66 49 80 46 97 34C99 64 88 92 56 92C28 92 12 80 14 64C15 55 22 51 25 46C21 44 19 42 18 40C12 42 6 40 3 36Z",
            Preset::Person => 
                "M50 3C60 3 68 11 68 21C68 28 65 33 60 37C72 38 82 36 88 35C98 34 99 48 90 51C82 54 74 55 68 56C68 65 76 76 80 84C84 95 70 100 64 92C58 84 54 77 50 73C46 77 42 84 36 92C30 100 16 95 20 84C24 76 32 65 32 56C26 55 18 54 10 51C1 48 2 34 12 35C18 36 28 38 40 37C35 33 32 28 32 21C32 11 40 3 50 3Z",
            Preset::Plane => 
                "M50 3C56 3 58 13 58 22L58 36L97 60L97 70L58 59L57 80L70 90L70 97L50 91L30 97L30 90L43 80L42 59L3 70L3 60L42 36L42 22C42 13 44 3 50 3Z",
            Preset::Car => 
                "M3 62C3 52 9 49 20 47L30 31C33 27 36 25 41 25L62 25C67 25 70 27 73 31L84 46C94 48 97 53 97 61L97 69C97 72 95 73 92 73L88 73A11 11 0 0 1 66 73L36 73A11 11 0 0 1 14 73L8 73C5 73 3 72 3 69Z",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_is_one_closed_outline_that_fills_its_box() {
        for p in PRESETS {
            let path = p.path(P::new(300.0, 250.0), P::new(100.0, 50.0));
            assert_eq!(path.len(), 1, "{p:?}");
            assert!(path[0].closed, "{p:?}");
            let b = bezier::bounds(&path);
            for (got, want) in [(b.min.x, 100.0), (b.min.y, 50.0), (b.max.x, 300.0), (b.max.y, 250.0)] {
                assert!((got - want).abs() < 0.5, "{p:?}: {got} for {want}");
            }
            let (w, h) = p.sized(30.0);
            assert!((w.max(h) - 30.0).abs() < 1e-9 && (w / h - p.aspect()).abs() < 1e-9, "{p:?}");
        }
    }

    /// The triangles cover the outline exactly: none missing, none over
    /// another. That also shows that no outline crosses itself.
    #[test]
    fn every_icon_is_filled_whole() {
        for p in PRESETS {
            let (pts, tris) = p.filling();
            let cross = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
                ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)) as f64 / 2.0
            };
            let whole: f64 = (0..pts.len()).map(|i| cross((0.0, 0.0), pts[i], pts[(i + 1) % pts.len()])).sum();
            let filled: f64 = tris
                .iter()
                .map(|t| cross(pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]).abs())
                .sum();
            assert!((whole.abs() - filled).abs() < 1e-3, "{p:?}: {filled} of {whole}");
            assert!(tris.len() + 2 >= pts.len() - 2, "{p:?}");
        }
    }
}
