//! The shape library: your own drawings, kept between designs, and a set to
//! start with. Drag one onto the canvas for a shape, or choose it in the
//! Pattern menu for a pattern. Only the outline is kept: what's placed is
//! like a shape just drawn. The panel is in `panel.rs`.
mod panel;
#[cfg(test)]
mod tests;
mod tools;

pub(crate) use panel::{paint_in, search_field};

use crate::app::Studio;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};
use zigzag::bezier::{self, BezPath};
use zigzag::document::Document;
use zigzag::document::patterns::Pattern;
use zigzag::geom::{Bounds, FillRule, P, Polyline};
use zigzag::i18n::tr;
use zigzag::params::{Kind, defaults::OUTLINE_SATIN_WIDTH};
use zigzag::tr;

/// The most letters a name, and a folder's, has (as a pattern's do).
const NAME_CHARS: usize = 64;
const FOLDER_CHARS: usize = 48;
/// The most points a drawing has: past it, drawing the tiles would lag.
const POINTS: usize = 20_000;
/// The furthest a point is from the middle, design units (10 m).
const REACH: f64 = 1e5;
/// The starters are drawn on a grid of 256, all 40 mm wide: at one scale,
/// so the puzzle's pieces fit each other.
const STARTER_SCALE: f64 = 400.0 / 256.0;
/// As a pattern: a drawing larger than this (mm) is made `PATTERN_MM`.
const PATTERN_MOST_MM: f64 = 15.0;
const PATTERN_MM: f64 = 10.0;

/// One of the library's shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Starter(usize),
    /// Your own, by its id.
    Mine(u64),
}

#[derive(Clone, Debug)]
pub(crate) struct Item {
    id: u64,
    name: String,
    /// Yours are in the first folder, "", until they're moved.
    folder: String,
    /// Its outline (design units), in the middle of (0, 0).
    path: BezPath,
    drawn: OnceLock<Drawn>,
}

/// An item as it's drawn in the window.
#[derive(Clone, Debug)]
pub(crate) struct Drawn {
    /// Its area's triangles, three corners each.
    pub triangles: Vec<P>,
    /// Its lines, and whether each is closed.
    pub lines: Vec<(Polyline, bool)>,
    pub bounds: Bounds,
}

impl Item {
    /// `None` if the path isn't one to keep: empty, far too large or small,
    /// or with too many points.
    fn new(id: u64, name: &str, folder: &str, path: BezPath) -> Option<Item> {
        let path: BezPath = path.into_iter().filter(|sp| sp.anchors.len() > 1).collect();
        let points = path.iter().flat_map(|sp| &sp.anchors);
        let sane = |p: P| p.x.is_finite() && p.y.is_finite() && p.x.abs().max(p.y.abs()) < REACH;
        if points.clone().count() > POINTS
            || !points.clone().all(|a| sane(a.p) && sane(a.h_in) && sane(a.h_out))
        {
            return None;
        }
        let b = bezier::bounds(&path);
        if path.is_empty() || b.width().max(b.height()) < 2.0 {
            return None;
        }
        let c = b.center();
        let name: String = name.trim().chars().take(NAME_CHARS).collect();
        Some(Item {
            id,
            name: if name.is_empty() { tr("Shape").into() } else { name },
            folder: folder.trim().chars().take(FOLDER_CHARS).collect(),
            path: bezier::transform(&path, [1.0, 0.0, 0.0, 1.0, -c.x, -c.y]),
            drawn: OnceLock::new(),
        })
    }

    pub fn drawn(&self) -> &Drawn {
        self.drawn.get_or_init(|| {
            let lines: Vec<(Polyline, bool)> = self
                .path
                .iter()
                .map(|sp| {
                    let mut pts: Polyline = vec![sp.anchors[0].p];
                    for (a, b) in sp.segments() {
                        pts.extend(bezier::sample(&sp.cubic(a, b), 10).into_iter().skip(1));
                    }
                    if sp.closed && pts.len() > 1 && pts.first() == pts.last() {
                        pts.pop();
                    }
                    (pts, sp.closed)
                })
                .collect();
            let mut triangles = Vec::new();
            if self.fills() {
                let rings: Vec<Polyline> = lines.iter().map(|l| l.0.clone()).collect();
                for part in zigzag::boolean::parts(&rings, FillRule::NonZero) {
                    crate::shapes_view::triangulate(&part, &mut triangles);
                }
            }
            Drawn { triangles, lines, bounds: bezier::bounds(&self.path) }
        })
    }

    /// Whether it has an area: a drawing with an open line in it is always
    /// lines.
    fn fills(&self) -> bool {
        self.path.iter().all(|sp| sp.closed)
    }
}

/// What comes with ZigZag: shapes, then the Pattern menu's patterns. Most
/// shapes are Phosphor's (see NOTICE), as one outline without holes; the
/// rest are our own.
static STARTERS: LazyLock<Vec<Item>> = LazyLock::new(|| {
    let list: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../shapes/starter.json")).unwrap_or_default();
    let k = STARTER_SCALE;
    let shapes = list.iter().filter_map(|v| {
        let path = bezier::from_svg_d(v["d"].as_str()?);
        let path = bezier::transform(&path, [k, 0.0, 0.0, k, 0.0, 0.0]);
        Item::new(0, v["name"].as_str()?, v["folder"].as_str()?, path)
    });
    // (Its id is the pattern's; a shape's is 0.)
    let patterns = zigzag::document::patterns::STARTERS
        .iter()
        .filter_map(|p| Item::new(p.id, &p.name, &p.folder, path_of(p)));
    shapes.chain(patterns).collect()
});

/// A pattern's lines as a path, design units.
fn path_of(pattern: &Pattern) -> BezPath {
    let corner = |&(x, y): &(f64, f64)| bezier::Anchor::corner(P::new(x * 10.0, y * 10.0));
    pattern
        .lines
        .iter()
        .map(|l| {
            let closed = l.len() > 3 && l.first() == l.last();
            let l = if closed { &l[1..] } else { &l[..] };
            bezier::SubPath { anchors: l.iter().map(corner).collect(), closed }
        })
        .collect()
}

/// The starters' names and folders, for the translations.
#[cfg(test)]
pub(crate) fn words() -> impl Iterator<Item = &'static str> {
    STARTERS.iter().filter(|s| s.id == 0).flat_map(|s| [s.name.as_str(), s.folder.as_str()])
}

/// The starters' folders, in order.
fn starter_folders() -> Vec<&'static str> {
    let mut folders: Vec<&str> = Vec::new();
    for s in STARTERS.iter() {
        if !folders.contains(&s.folder.as_str()) {
            folders.push(&s.folder);
        }
    }
    folders
}

pub(crate) fn is_starter_folder(name: &str) -> bool {
    STARTERS.iter().any(|s| s.folder == name)
}

/// A folder's name as it's shown.
fn folder_label(name: &str) -> &str {
    if name.is_empty() {
        tr("My Shapes")
    } else if is_starter_folder(name) {
        tr(name)
    } else {
        name
    }
}

/// The folder someone means by a name they typed: one that comes with
/// ZigZag, by its name as it's shown, is that one in any language.
fn folder_typed(name: &str) -> String {
    let name = name.trim();
    if name == tr("My Shapes") {
        return String::new();
    }
    starter_folders()
        .into_iter()
        .find(|f| tr(f) == name)
        .unwrap_or(name)
        .chars()
        .take(FOLDER_CHARS)
        .collect()
}

/// Whether every word typed is in the name or its folder's.
pub(crate) fn found(query: &str, name: &str, folder: &str) -> bool {
    let text = format!("{name} {folder}").to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| text.contains(w))
}

#[derive(Default)]
pub(crate) struct ShapeLibrary {
    /// Yours, the newest first.
    mine: Vec<Item>,
    /// The picker's Outline is on: shown and placed as outlines.
    pub outline: bool,
    path: Option<PathBuf>,
    /// Why its file couldn't be read, if it couldn't.
    pub unread: Option<String>,
    ui: panel::PanelUi,
}

impl ShapeLibrary {
    /// Your shapes from last time; saved from now on.
    pub fn load() -> ShapeLibrary {
        Self::load_from(crate::dock::config_file("shapes.json"))
    }

    fn load_from(path: Option<PathBuf>) -> ShapeLibrary {
        let mut l = ShapeLibrary { path, ..Default::default() };
        if let Err(e) = l.read() {
            l.unread = Some(format!("{e:#}"));
        }
        l
    }

    /// What's in the file, if there is one: another window may have saved
    /// to it since. A file that can't be read is an error, so that it's
    /// never written over.
    fn read(&mut self) -> anyhow::Result<()> {
        use anyhow::Context;
        let Some(path) = &self.path else { return Ok(()) };
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e).with_context(|| path.display().to_string()),
        };
        let v: serde_json::Value =
            serde_json::from_str(&text).with_context(|| path.display().to_string())?;
        self.outline = v["outline"].as_bool().unwrap_or(false);
        self.mine = v["shapes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                // (Kept in mm.)
                let path = bezier::from_svg_d(e["d"].as_str()?);
                let path = bezier::transform(&path, [10.0, 0.0, 0.0, 10.0, 0.0, 0.0]);
                let text = |k: &str| e[k].as_str().unwrap_or_default();
                Item::new(e["id"].as_u64()?, text("name"), text("folder"), path)
            })
            .collect();
        Ok(())
    }

    fn write(&self, path: &Path) -> anyhow::Result<()> {
        let shapes: Vec<_> = self
            .mine
            .iter()
            .map(|s| {
                let mm = bezier::transform(&s.path, [0.1, 0.0, 0.0, 0.1, 0.0, 0.0]);
                serde_json::json!({
                    "id": s.id, "name": s.name, "folder": s.folder, "d": bezier::to_svg_d(&mm),
                })
            })
            .collect();
        let v = serde_json::json!({ "shapes": shapes, "outline": self.outline });
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        zigzag::safe_write::write(path, serde_json::to_string_pretty(&v)?.as_bytes())?;
        Ok(())
    }

    /// Change the library and save it. If it can't be saved, it stays as it
    /// was.
    fn change<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> anyhow::Result<R> {
        let was = (self.mine.clone(), self.outline);
        let done = self.read().map(|()| f(self)).and_then(|r| {
            if let Some(path) = self.path.clone() {
                self.write(&path)?;
            }
            Ok(r)
        });
        if done.is_err() {
            (self.mine, self.outline) = was;
        }
        done
    }

    pub fn get(&self, key: Key) -> Option<&Item> {
        match key {
            Key::Starter(k) => STARTERS.get(k),
            Key::Mine(id) => self.mine.iter().find(|s| s.id == id),
        }
    }

    /// Its name as it's shown.
    pub fn name(&self, key: Key) -> &str {
        match key {
            Key::Starter(k) => STARTERS.get(k).map_or("", |s| tr(&s.name)),
            Key::Mine(_) => self.get(key).map_or("", |s| &s.name),
        }
    }

    /// All of them, yours first, that are in `folder` (`None`: any) and
    /// match what's typed.
    pub fn list(&self, folder: Option<&str>, query: &str) -> Vec<Key> {
        let mine = self.mine.iter().map(|s| (Key::Mine(s.id), s));
        mine.chain(STARTERS.iter().enumerate().map(|(k, s)| (Key::Starter(k), s)))
            .filter(|(key, s)| {
                folder.is_none_or(|f| s.folder == f)
                    && found(query, self.name(*key), folder_label(&s.folder))
            })
            .map(|(key, _)| key)
            .collect()
    }

    /// The folders your shapes are in that didn't come with ZigZag, the
    /// first one always.
    fn my_folders(&self) -> Vec<String> {
        let mut folders = vec![String::new()];
        for s in &self.mine {
            if !folders.contains(&s.folder) && !is_starter_folder(&s.folder) {
                folders.push(s.folder.clone());
            }
        }
        folders[1..].sort_by_key(|f| f.to_lowercase());
        folders
    }

    /// Every folder there is something in.
    pub fn folders(&self) -> Vec<String> {
        let mut folders = self.my_folders();
        folders.retain(|f| self.mine.iter().any(|s| s.folder == *f));
        folders.extend(starter_folders().into_iter().map(str::to_owned));
        folders
    }

    /// Keep a drawing, at the front. Its name gets a number if there's one
    /// of that name already.
    pub fn add(&mut self, name: &str, folder: &str, path: BezPath) -> anyhow::Result<Key> {
        let mut item = Item::new(0, name, folder, path)
            .ok_or_else(|| anyhow::anyhow!("{}", tr("Choose a simpler drawing.")))?;
        let id = self.change(|l| {
            let base = item.name.clone();
            let mut n = 2;
            while l.mine.iter().any(|s| s.name == item.name) {
                item.name = format!("{base} {n}");
                n += 1;
            }
            use std::hash::{Hash, Hasher};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            std::time::SystemTime::now().hash(&mut hash);
            item.name.hash(&mut hash);
            item.id = hash.finish();
            while l.mine.iter().any(|s| s.id == item.id) {
                item.id = item.id.wrapping_add(1);
            }
            let id = item.id;
            l.mine.insert(0, item);
            id
        })?;
        Ok(Key::Mine(id))
    }

    /// Whether this same drawing is kept under this name.
    fn has(&self, name: &str, path: &BezPath) -> bool {
        Item::new(0, name, "", path.clone()).is_some_and(|new| {
            let d = bezier::to_svg_d_to(&new.path, 1);
            self.mine.iter().any(|s| s.name == new.name && bezier::to_svg_d_to(&s.path, 1) == d)
        })
    }

    fn edit(&mut self, id: u64, f: impl FnOnce(&mut Item)) -> anyhow::Result<()> {
        self.change(|l| {
            if let Some(s) = l.mine.iter_mut().find(|s| s.id == id) {
                f(s);
            }
        })
    }

    pub fn rename(&mut self, id: u64, name: &str) -> anyhow::Result<()> {
        let name: String = name.trim().chars().take(NAME_CHARS).collect();
        if name.is_empty() || self.get(Key::Mine(id)).is_none_or(|s| s.name == name) {
            return Ok(());
        }
        self.edit(id, |s| s.name = name)
    }

    /// Put it in a folder, by the name it's kept by (see `folder_typed`).
    pub fn move_to(&mut self, id: u64, folder: String) -> anyhow::Result<()> {
        self.edit(id, |s| s.folder = folder)
    }

    pub fn delete(&mut self, id: u64) -> anyhow::Result<()> {
        self.change(|l| l.mine.retain(|s| s.id != id))
    }

    pub fn set_outline(&mut self, on: bool) -> anyhow::Result<()> {
        self.change(|l| l.outline = on)
    }

    /// The pattern it is, if it's one of those that come with ZigZag.
    pub fn pattern_id(&self, key: Key) -> Option<u64> {
        match key {
            Key::Starter(k) => STARTERS.get(k).map(|s| s.id).filter(|&id| id > 0),
            Key::Mine(_) => None,
        }
    }

    /// One repeat of it as a pattern (not in any design yet).
    pub fn as_pattern(&self, key: Key) -> Option<Pattern> {
        let item = self.get(key)?;
        let d = item.drawn();
        let size = d.bounds.width().max(d.bounds.height()) / 10.0;
        let k = if size > PATTERN_MOST_MM { PATTERN_MM / size } else { 1.0 };
        let lines = d.lines.iter().map(|(l, c)| (l.iter().map(|&p| p * k).collect(), *c)).collect();
        let mut lines =
            zigzag::design::motif_lines(&zigzag::svg::Geometry::Stroke { lines, width: 0.0 });
        zigzag::editor::tools::agent::simplify_pattern(&mut lines);
        let p = Pattern {
            id: 0,
            name: self.name(key).to_owned(),
            folder: item.folder.clone(),
            lines,
        };
        p.valid().then_some(p)
    }
}

/// The path's rings (or lines), as points.
fn rings(path: &BezPath) -> Vec<Polyline> {
    let ring = |sp: &bezier::SubPath| {
        let ends = sp.segments();
        ends.iter().flat_map(|&(a, b)| bezier::sample(&sp.cubic(a, b), 10)).collect()
    };
    path.iter().map(ring).collect()
}

/// How often the ring goes round `p`: one way counts up, the other down.
fn turns(ring: &Polyline, p: P) -> i32 {
    (0..ring.len())
        .map(|k| (ring[k], ring[(k + 1) % ring.len()]))
        .filter(|(a, b)| (a.y > p.y) != (b.y > p.y))
        .filter(|(a, b)| p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x)
        .map(|(a, b)| if b.y > a.y { 1 } else { -1 })
        .sum()
}

/// The subpaths turned so that they fill the same by the nonzero rule as
/// they do by `rule`, what's around everything going the one way round (so
/// objects put together don't cancel each other out).
fn wound(path: BezPath, rule: FillRule) -> BezPath {
    let rings = rings(&path);
    let area = |r: &Polyline| -> f64 {
        (0..r.len()).map(|k| (r[k], r[(k + 1) % r.len()])).map(|(a, b)| a.x * b.y - b.x * a.y).sum()
    };
    let areas: Vec<f64> = rings.iter().map(area).collect();
    let largest = areas.iter().copied().fold(0.0, |m: f64, a| if a.abs() > m.abs() { a } else { m });
    path.iter()
        .enumerate()
        .map(|(i, sp)| {
            let turn = match rule {
                FillRule::NonZero => largest < 0.0,
                FillRule::EvenOdd => {
                    let depth = rings
                        .iter()
                        .enumerate()
                        .filter(|&(j, r)| {
                            j != i && rings[i].first().is_some_and(|&p| turns(r, p) % 2 != 0)
                        })
                        .count();
                    (areas[i] > 0.0) != (depth % 2 == 0)
                }
            };
            if turn && sp.closed { bezier::reversed(sp) } else { sp.clone() }
        })
        .collect()
}

/// One of the objects put together as one drawing.
struct Part {
    path: BezPath,
    /// It hides what's under it.
    fill: bool,
}

/// Several objects as one drawing. What's wholly on top of another is cut
/// out of it, so a face keeps its eyes, and what's wholly under one is left
/// out. (Two that are both on top of a third and overlap each other aren't
/// cut out: turned about, they'd fill where they overlap.)
fn together(parts: Vec<Part>) -> BezPath {
    if parts.len() < 2 || parts.iter().flat_map(|p| &p.path).any(|sp| !sp.closed) {
        return parts.into_iter().flat_map(|p| p.path).collect();
    }
    let rings: Vec<Vec<Polyline>> = parts.iter().map(|p| rings(&p.path)).collect();
    let bounds: Vec<Bounds> = parts.iter().map(|p| bezier::bounds(&p.path)).collect();
    // Whether all of `a` is on `b`, and whether any of it is.
    let on = |a: usize, b: usize| {
        let inside = |&p: &P| rings[b].iter().map(|r| turns(r, p)).sum::<i32>() != 0;
        let mut points = rings[a].iter().flatten().map(inside);
        let first = points.next() == Some(true);
        let same = points.all(|on| on == first);
        (first && same, first || !same)
    };
    // (Each with what it's on.)
    let mut stacked = Vec::new();
    let mut hidden = vec![false; parts.len()];
    let mut crossing = Vec::new();
    for b in 0..parts.len() {
        for a in 0..b {
            let (p, q) = (&bounds[a], &bounds[b]);
            if p.min.x > q.max.x || q.min.x > p.max.x || p.min.y > q.max.y || q.min.y > p.max.y {
                continue;
            }
            let (under, over) = (on(a, b), on(b, a));
            if over.0 {
                stacked.push((b, a));
            } else if under.0 && parts[b].fill {
                hidden[a] = true;
            } else if under.0 {
                // (It's seen inside a line that goes round it.)
                stacked.push((a, b));
            } else if under.1 || over.1 {
                crossing.push((a, b));
            }
        }
    }
    let mut cut = vec![false; parts.len()];
    for (over, _) in stacked.into_iter().filter(|(_, under)| !hidden[*under]) {
        cut[over] = !cut[over];
    }
    let clash = |&(a, b): &(usize, usize)| cut[a] && cut[b] && !hidden[a] && !hidden[b];
    for (a, b) in crossing.into_iter().filter(clash).collect::<Vec<_>>() {
        (cut[a], cut[b]) = (false, false);
    }
    parts
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !hidden[*i])
        .flat_map(|(i, p)| if cut[i] { p.path.iter().map(bezier::reversed).collect() } else { p.path })
        .collect()
}

/// A fill's subpath closed, as it's filled: one that comes back to where it
/// started without being closed has one point there, not two.
fn closed(mut sp: bezier::SubPath) -> bezier::SubPath {
    if !sp.closed
        && sp.anchors.len() > 2
        && let (Some(first), Some(last)) = (sp.anchors.first().copied(), sp.anchors.last().copied())
        && (first.p - last.p).len() < 1e-3
    {
        sp.anchors.pop();
        sp.anchors[0].h_in = first.p + (last.h_in - last.p);
    }
    sp.closed = true;
    sp
}

/// The outline of these objects together, as one drawing: their curves,
/// without their stitches or threads.
pub(crate) fn outline_of(doc: &Document, indices: &[usize]) -> BezPath {
    use zigzag::svg::Geometry;
    // (A fill's own outline is drawn along it: once is enough.)
    let whole = |i: &usize| doc.shapes.get(*i).is_some_and(|s| !s.outline);
    let any = indices.iter().any(whole);
    let paths = doc.all_edit_paths();
    let mut order: Vec<usize> = indices.iter().copied().filter(|i| !any || whole(i)).collect();
    order.sort_unstable();
    let mut parts = Vec::new();
    for i in order {
        let Some(s) = doc.shapes.get(i).filter(|s| s.photo.is_none()) else { continue };
        let path = match paths.get(i).cloned().flatten() {
            Some(p) => p,
            None => doc.edit_path(i).unwrap_or_default(),
        };
        parts.push(match &s.geometry {
            Geometry::Fill { rule, .. } => {
                let path = path.into_iter().filter(|sp| sp.anchors.len() > 1).map(closed).collect();
                Part { path: wound(path, *rule), fill: true }
            }
            Geometry::Stroke { .. } => Part { path: wound(path, FillRule::NonZero), fill: false },
        });
    }
    let mut out = together(parts);
    // (An open line in it makes it all lines, and the first is asked: see
    // `Document::add_drawing_path`.)
    out.sort_by_key(|sp| sp.closed);
    out
}

impl Studio {
    /// Say so if the library couldn't be saved.
    fn library_saved<T>(&mut self, r: anyhow::Result<T>) -> Option<T> {
        r.map_err(|e| {
            self.ws.status = tr!("Couldn't save the library: {error}", error = format!("{e:#}"));
        })
        .ok()
    }

    /// The objects' outline, in the library. Its name is theirs.
    pub(crate) fn keep_in_library(
        &mut self,
        indices: &[usize],
        name: Option<&str>,
        folder: &str,
    ) -> anyhow::Result<Key> {
        let path = outline_of(&self.ed.doc, indices);
        anyhow::ensure!(!path.is_empty(), "{}", tr("There's no outline to keep."));
        let named = indices.first().and_then(|&i| self.ed.names.get(i));
        let named = named.map(|n| n.strip_suffix(" (outline)").unwrap_or(n).to_owned());
        let name = name.map(str::to_owned).or(named).unwrap_or_default();
        self.shapes.add(&name, folder, path)
    }

    /// Object › Add to Library: what's selected, its name to be typed.
    pub(crate) fn add_to_library(&mut self) {
        let sel = self.sel_indices();
        let group = match self.rename_target() {
            Some(crate::app::RenameOf::Group(g, _)) => Some(self.group_label(&g)),
            _ => None,
        };
        // (Into the folder that's open, if it's one of yours.)
        let open = self.shapes.ui.folder.clone();
        let folder = open.filter(|f| !is_starter_folder(f)).unwrap_or_default();
        match self.keep_in_library(&sel, group.as_deref(), &folder) {
            Ok(key) => {
                self.shapes.show_new(key, folder);
                self.dock.reveal(crate::dock::PanelId::Library);
                let place = self.dock.place_of(self.dock.lead_of(crate::dock::PanelId::Library));
                if place != crate::dock::Place::Float && self.dock_iconic(place) {
                    self.dock_ui.flyout = Some(crate::dock::PanelId::Library);
                }
            }
            Err(e) => self.ws.status = tr!("Couldn't add it: {error}", error = format!("{e:#}")),
        }
    }

    /// A pattern just made, kept in the library too: `path` as it's drawn,
    /// if it was (else empty).
    pub(crate) fn keep_pattern(&mut self, pattern: &Pattern, path: BezPath) {
        let drawn = Some(path).filter(|p| !p.is_empty()).unwrap_or_else(|| path_of(pattern));
        if !self.shapes.has(&pattern.name, &drawn) {
            let r = self.shapes.add(&pattern.name, &pattern.folder, drawn);
            self.library_saved(r);
        }
    }

    /// Put one of the library's shapes in the design, its middle at `at`
    /// (design units), `scale` times its size: a new object, selected, as
    /// one just drawn is.
    pub(crate) fn place_from_library(
        &mut self,
        key: Key,
        at: P,
        scale: f64,
        outline: bool,
    ) -> anyhow::Result<usize> {
        let item = self.shapes.get(key).ok_or_else(|| anyhow::anyhow!("no such shape"))?;
        let path = bezier::transform(&item.path, [scale, 0.0, 0.0, scale, at.x, at.y]);
        let fill = item.fills() && !outline;
        // (How wide it is as satin: less for one as small as a pattern.)
        let b = bezier::bounds(&path);
        let width = (b.width().max(b.height()) / 100.0).clamp(0.5, OUTLINE_SATIN_WIDTH);
        let name = self.shapes.name(key).to_owned();
        let color = self.ed.new_shape_color();
        let mut placed = 0;
        self.structural(|d| {
            // (An outline is a line, so satin goes along it, not across.)
            let i = if fill {
                d.add_drawing_path(&path, color, Kind::Fill)?
            } else {
                d.add_drawing_line(&path, color, Kind::Run, width)?
            };
            let uid = d.shapes[i].uid;
            // (A name with a word in it that's a stitch setting can't be
            // an object's: it keeps the one it was given.)
            let _ = d.rename(i, &name);
            placed = d.shapes.iter().position(|s| s.uid == uid).unwrap_or(i);
            Ok(())
        })?;
        self.set_selection(&[placed]);
        self.ws.status = tr!("Added {name}.", name = name);
        Ok(placed)
    }
}
