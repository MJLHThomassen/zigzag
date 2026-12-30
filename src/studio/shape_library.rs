//! The shape library: your own drawings, kept between designs, and a set to
//! start with. Drag one onto the canvas for a shape, or choose it in the
//! Pattern menu for a pattern. Only the outline is kept: what's placed is
//! like a shape just drawn. The panel is in `panel.rs`.
mod file;
mod panel;
#[cfg(test)]
mod tests;
mod tools;

pub(crate) use panel::{paint_in, search_field};

use crate::app::Studio;
use file::{Entry, Shelf};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;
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
/// The most points a drawing has.
const POINTS: usize = 20_000;
/// How finely one is drawn in the window: a part of its size.
const FINE: f64 = 1.0 / 1000.0;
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
    /// It's a pattern: lines, whatever the picker says, at the size it was
    /// drawn. Its id in the design it was made in, which it follows.
    pattern: Option<u64>,
    /// It as it is in the file, with what this version doesn't know.
    file: serde_json::Map<String, serde_json::Value>,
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
            pattern: None,
            file: Default::default(),
            drawn: OnceLock::new(),
        })
    }

    /// Its lines, and whether each is closed.
    fn lines(&self) -> Vec<(Polyline, bool)> {
        self.path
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
            .collect()
    }

    fn bounds(&self) -> Bounds {
        bezier::bounds(&self.path)
    }

    pub fn drawn(&self) -> &Drawn {
        self.drawn.get_or_init(|| {
            let bounds = self.bounds();
            let fine = bounds.width().max(bounds.height()) * FINE;
            let lines: Vec<(Polyline, bool)> = self
                .lines()
                .into_iter()
                .filter_map(|(l, closed)| {
                    let l = if closed {
                        zigzag::boolean::simplify_rings(&[l], fine).pop()?
                    } else {
                        zigzag::design::simplify_line(&l, fine)
                    };
                    Some((l, closed))
                })
                .collect();
            let mut triangles = Vec::new();
            if self.fills() {
                let rings: Vec<Polyline> = lines.iter().map(|l| l.0.clone()).collect();
                for part in zigzag::boolean::parts(&rings, FillRule::NonZero) {
                    crate::shapes_view::triangulate(&part, &mut triangles);
                }
            }
            Drawn { triangles, lines, bounds }
        })
    }

    /// Whether it has an area: a pattern, or a drawing with an open line in
    /// it, is always lines.
    fn fills(&self) -> bool {
        self.pattern.is_none() && self.path.iter().all(|sp| sp.closed)
    }
}

/// What comes with ZigZag: shapes, then the Pattern menu's patterns. Most
/// shapes are Phosphor's (see NOTICE), some without their holes; the rest
/// are our own. (No religious symbols.)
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
        .filter_map(|p| Item::new(p.id, &p.name, &p.folder, path_of(p)))
        .map(|p| Item { pattern: Some(p.id), ..p });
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
    /// What's in the file, with what's been done since.
    shelf: Shelf,
    /// Where each of yours is in it, by its id.
    at: HashMap<u64, usize>,
    /// The file (`None`: kept nowhere, as in tests).
    file: Option<file::File>,
    /// Why its file couldn't be read, if it couldn't.
    pub unread: Option<String>,
    /// Remains visible to a tool checking on a pending change until a
    /// subsequent acknowledged save (which also retries prior changes).
    save_error: Option<String>,
    /// What's been listed since anything changed.
    lists: RefCell<Lists>,
    ui: panel::PanelUi,
}

#[derive(Default)]
struct Lists {
    /// The language it was all listed in: names are searched as shown.
    language: &'static str,
    /// By folder and search, and whether only what can be filled is.
    keys: HashMap<(Option<String>, String, bool), Rc<[Key]>>,
    /// With all of the folders, and with only those that patterns are in.
    folders: [Option<Rc<[String]>>; 2],
}

impl ShapeLibrary {
    /// Your shapes from last time; saved from now on.
    pub fn load() -> ShapeLibrary {
        if let Some(path) = crate::dock::config_file("shapes.json") {
            return Self::load_from(path);
        }
        let error = std::io::ErrorKind::NotFound.to_string();
        Self {
            unread: Some(error.clone()),
            save_error: Some(tr!("Couldn't save the library: {error}", error = error)),
            ..Default::default()
        }
    }

    fn load_from(path: PathBuf) -> ShapeLibrary {
        let (shelf, file, unread) = file::File::open(path);
        let mut l = ShapeLibrary { shelf, file, unread, ..Default::default() };
        l.changed();
        l
    }

    fn changed(&mut self) {
        let entries = self.shelf.entries.iter().enumerate();
        self.at = entries
            .filter_map(|(k, e)| match e {
                Entry::Shape(s) => Some((s.id, k)),
                Entry::Other(_) => None,
            })
            .collect();
        self.lists.take();
    }

    /// Change the library here at once, and its file as soon as that's
    /// written.
    fn change(&mut self, f: impl Fn(&mut Shelf) + Send + Sync + 'static) {
        f(&mut self.shelf);
        self.changed();
        if let Some(file) = &mut self.file {
            file.save(Arc::new(f));
        }
    }

    /// Poll acknowledgements for up to `patience` in total. A timeout
    /// leaves outstanding changes queued and the file marked as saving.
    fn saved(&mut self, patience: Duration) -> Result<Option<String>, String> {
        let deadline = std::time::Instant::now() + patience;
        let mut went = Ok(None);
        while let Some(file) = self.file.as_mut().filter(|f| f.saving())
            && let Some((said, news)) = file.answer(deadline.saturating_duration_since(std::time::Instant::now()))
        {
            self.save_error = said.as_ref().err().cloned();
            if let Some(shelf) = news {
                self.shelf = shelf;
                self.changed();
            }
            went = match (said, went) {
                (Ok(None), Ok(before)) => Ok(before),
                (said, _) => said,
            };
        }
        went
    }

    /// The app is closing: finish what's being written.
    pub fn finish(&mut self) {
        self.file = None;
    }

    /// The picker's Outline is on: shown and placed as outlines.
    pub fn outline(&self) -> bool {
        self.shelf.outline
    }

    pub fn get(&self, key: Key) -> Option<&Item> {
        match key {
            Key::Starter(k) => STARTERS.get(k),
            Key::Mine(id) => match self.shelf.entries.get(*self.at.get(&id)?)? {
                Entry::Shape(s) => Some(s),
                Entry::Other(_) => None,
            },
        }
    }

    /// Its name as it's shown.
    pub fn name(&self, key: Key) -> &str {
        match key {
            Key::Starter(k) => STARTERS.get(k).map_or("", |s| tr(&s.name)),
            Key::Mine(_) => self.get(key).map_or("", |s| &s.name),
        }
    }

    /// The lists made since anything changed, in the language it's in now.
    fn lists(&self) -> std::cell::RefMut<'_, Lists> {
        let mut lists = self.lists.borrow_mut();
        let language = zigzag::i18n::language();
        // (Nor every search there's been.)
        if lists.language != language || lists.keys.len() > 32 {
            *lists = Lists { language, ..Default::default() };
        }
        lists
    }

    /// All of them, yours first, that are in `folder` (`None`: any) and
    /// match what's typed.
    pub fn list(&self, folder: Option<&str>, query: &str) -> Rc<[Key]> {
        self.list_of(folder, query, false)
    }

    /// [`Self::list`]; if `solid`, only those that can be filled.
    fn list_of(&self, folder: Option<&str>, query: &str, solid: bool) -> Rc<[Key]> {
        let mut lists = self.lists();
        let asked = (folder.map(str::to_owned), query.trim().to_owned(), solid);
        let made = lists.keys.entry(asked).or_insert_with_key(|(_, query, _)| {
            let mine = self.shelf.shapes().map(|s| (Key::Mine(s.id), s, &*s.name));
            let starters = STARTERS.iter().enumerate().map(|(k, s)| (Key::Starter(k), s, tr(&s.name)));
            mine.chain(starters)
                .filter(|(_, s, name)| {
                    folder.is_none_or(|f| s.folder == f)
                        && (!solid || s.fills())
                        && (query.is_empty() || found(query, name, folder_label(&s.folder)))
                })
                .map(|(key, ..)| key)
                .collect()
        });
        made.clone()
    }

    /// The folders your shapes are in that didn't come with ZigZag, the
    /// first one always.
    fn my_folders(&self) -> Vec<String> {
        let mut folders: Vec<&str> = self.shelf.shapes().map(|s| &*s.folder).collect();
        folders.sort_unstable();
        folders.dedup();
        folders.retain(|f| !f.is_empty() && !is_starter_folder(f));
        folders.sort_by_key(|f| f.to_lowercase());
        std::iter::once("").chain(folders).map(str::to_owned).collect()
    }

    /// Every folder there is something in, or a pattern (`patterns`).
    pub fn folders(&self, patterns: bool) -> Rc<[String]> {
        let mut lists = self.lists();
        let made = lists.folders[usize::from(patterns)].get_or_insert_with(|| {
            let shown = |s: &&Item| s.pattern.is_some() || !patterns;
            let mine: std::collections::HashSet<&str> =
                self.shelf.shapes().filter(shown).map(|s| &*s.folder).collect();
            let mut folders = self.my_folders();
            folders.retain(|f| mine.contains(&**f));
            for s in STARTERS.iter().filter(shown) {
                if !folders.contains(&s.folder) {
                    folders.push(s.folder.clone());
                }
            }
            folders.into()
        });
        made.clone()
    }

    /// Keep a drawing, at the front. Its name gets a number if there's one
    /// of that name already. `pattern`: see [`Item::pattern`].
    pub fn add(
        &mut self,
        name: &str,
        folder: &str,
        path: BezPath,
        pattern: Option<u64>,
    ) -> anyhow::Result<Key> {
        let mut item = Item::new(0, name, folder, path)
            .ok_or_else(|| anyhow::anyhow!("{}", tr("Choose a simpler drawing.")))?;
        item.pattern = pattern;
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        std::time::SystemTime::now().hash(&mut hash);
        item.name.hash(&mut hash);
        item.id = hash.finish();
        while self.at.contains_key(&item.id) {
            item.id = item.id.wrapping_add(1);
        }
        let id = item.id;
        self.change(move |l| {
            let mut item = item.clone();
            item.name = l.free_name(&item.name, id, item.pattern.is_none());
            l.entries.insert(0, Entry::Shape(Box::new(item)));
        });
        Ok(Key::Mine(id))
    }

    /// Whether this same drawing is kept under this name.
    fn has(&self, name: &str, path: &BezPath) -> bool {
        Item::new(0, name, "", path.clone()).is_some_and(|new| {
            let d = bezier::to_svg_d_to(&new.path, 1);
            self.shelf.shapes().any(|s| s.name == new.name && bezier::to_svg_d_to(&s.path, 1) == d)
        })
    }

    fn edit(&mut self, id: u64, f: impl Fn(&mut Item) + Send + Sync + 'static) {
        self.change(move |l| {
            if let Some(s) = l.shape_mut(id) {
                f(s);
            }
        });
    }

    /// Another name for one of yours, with a number if another has it.
    pub fn rename(&mut self, id: u64, name: &str) {
        let name: String = name.trim().chars().take(NAME_CHARS).collect();
        if name.is_empty() || self.get(Key::Mine(id)).is_none_or(|s| s.name == name) {
            return;
        }
        self.change(move |l| {
            let name = l.free_name(&name, id, true);
            if let Some(s) = l.shape_mut(id) {
                s.name = name;
            }
        });
    }

    /// Put it in a folder, by the name it's kept by (see `folder_typed`).
    pub fn move_to(&mut self, id: u64, folder: String) {
        self.edit(id, move |s| s.folder = folder.clone());
    }

    /// Another drawing for one of yours (if it's still there).
    fn redraw(&mut self, id: u64, path: BezPath) {
        let Some(new) = Item::new(id, "", "", path) else { return };
        if self.get(Key::Mine(id)).is_none_or(|s| s.path == new.path) {
            return;
        }
        self.edit(id, move |s| {
            s.path = new.path.clone();
            s.drawn = OnceLock::new();
            s.file.remove("d");
        });
    }

    pub fn delete(&mut self, id: u64) {
        self.change(move |l| l.delete(id));
    }

    pub fn set_outline(&mut self, on: bool) {
        self.change(move |l| l.outline = on);
    }

    /// Whether it's a pattern: one that comes with ZigZag, or one of yours.
    pub fn is_pattern(&self, key: Key) -> bool {
        self.get(key).is_some_and(|s| s.pattern.is_some())
    }

    /// The pattern's id in the design it was made in, if it's one of yours.
    pub fn made_as(&self, key: Key) -> Option<u64> {
        self.get(key).filter(|_| matches!(key, Key::Mine(_)))?.pattern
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
        let size = item.bounds().width().max(item.bounds().height()) / 10.0;
        // (Your own pattern is the size you drew it.)
        let k = if size > PATTERN_MOST_MM && item.pattern.is_none() { PATTERN_MM / size } else { 1.0 };
        let lines = item.lines().iter().map(|(l, c)| (l.iter().map(|&p| p * k).collect(), *c)).collect();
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
    let fills: std::collections::HashSet<_> = indices.iter()
        .filter_map(|&i| doc.shapes.get(i))
        .filter(|s| matches!(s.geometry, Geometry::Fill { .. }))
        .map(|s| &s.id)
        .collect();
    let paths = doc.all_edit_paths();
    let mut order: Vec<usize> = indices.iter().copied().filter(|&i| {
        doc.shapes.get(i).is_some_and(|s| !s.outline || !fills.contains(&s.id))
    }).collect();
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

/// One of the library's in the design, as one of its patterns: the same
/// one again if it has it already. `made`: see [`Item::pattern`].
pub(crate) fn add_pattern(
    doc: &mut Document,
    new: Pattern,
    made: Option<u64>,
) -> anyhow::Result<u64> {
    let same = |p: &&Pattern| p.name == new.name && p.lines == new.lines;
    if let Some(p) = doc.settings.patterns.iter().find(same) {
        return Ok(p.id);
    }
    doc.save_pattern_except(new, made)
}

impl Studio {
    /// Say so if the library couldn't be saved.
    pub(crate) fn library_saved(&mut self, ctx: &eframe::egui::Context) {
        if let Ok(Some(said)) | Err(said) = self.shapes.saved(Duration::ZERO) {
            self.ws.status = said;
        }
        if self.shapes.file.as_ref().is_some_and(|f| f.saving()) {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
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
        self.shapes.add(&name, folder, path, None)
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

    /// A pattern just drawn and saved in the design: kept in the library if
    /// it's `new`, and drawn again there if it was. `path` is it as it's
    /// drawn, if there is that (else empty).
    pub(crate) fn keep_pattern(&mut self, pattern: &Pattern, path: BezPath, new: bool) {
        let drawn = Some(path).filter(|p| !p.is_empty()).unwrap_or_else(|| path_of(pattern));
        if !new {
            let kept = self.shapes.shelf.shapes().find(|s| s.pattern == Some(pattern.id));
            if let Some(id) = kept.map(|s| s.id) {
                self.shapes.redraw(id, drawn);
            }
        } else if !self.shapes.has(&pattern.name, &drawn) {
            let r = self.shapes.add(&pattern.name, &pattern.folder, drawn, Some(pattern.id));
            if let Err(e) = r {
                self.ws.status = tr!("Couldn't save the library: {error}", error = format!("{e:#}"));
            }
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
