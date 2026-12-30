//! The library's file, `shapes.json` in ZigZag's settings folder, written
//! on a thread of its own. Nothing in it is ever dropped: what this version
//! doesn't know is written back as it was, and a file that can't be read is
//! kept under another name.
use super::Item;
use anyhow::Context;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use zigzag::bezier;
use zigzag::i18n::tr;
use zigzag::tr;

/// The file's version. It goes up only when a ZigZag that knows the one
/// before could spoil the file by adding to it: such a file is left alone.
/// A new field needs none, as one that isn't known is kept.
const VERSION: u64 = 1;

/// What's in the file.
#[derive(Clone, Debug, Default)]
pub(super) struct Shelf {
    /// Yours, the newest first.
    pub entries: Vec<Entry>,
    /// The picker's Outline is on.
    pub outline: bool,
    /// Whatever else is in it.
    more: Map<String, Value>,
}

#[derive(Clone, Debug)]
pub(super) enum Entry {
    Shape(Box<Item>),
    /// One this version can't show, as it is in the file.
    Other(Value),
}

/// Something done to the library: to what's in the window at once, then to
/// what's in the file.
pub(super) type Change = Arc<dyn Fn(&mut Shelf) + Send + Sync>;

impl Shelf {
    pub fn shapes(&self) -> impl Iterator<Item = &Item> {
        self.entries.iter().filter_map(|e| match e {
            Entry::Shape(s) => Some(&**s),
            Entry::Other(_) => None,
        })
    }

    pub fn shape_mut(&mut self, id: u64) -> Option<&mut Item> {
        self.entries.iter_mut().find_map(|e| match e {
            Entry::Shape(s) if s.id == id => Some(&mut **s),
            _ => None,
        })
    }

    pub fn delete(&mut self, id: u64) {
        self.entries
            .retain(|e| !matches!(e, Entry::Shape(s) if s.id == id));
    }

    /// Number an occupied name. A drawing kept as a pattern retains
    /// the pattern's name even if a starter happens to share it.
    pub fn free_name(&self, name: &str, id: u64, reserve_starters: bool) -> String {
        let mut taken: HashSet<String> = self
            .shapes()
            .filter(|s| s.id != id)
            .map(|s| s.name.to_lowercase())
            .collect();
        if reserve_starters {
            for item in super::STARTERS.iter() {
                taken.insert(item.name.to_lowercase());
                taken.insert(tr(&item.name).to_lowercase());
            }
        }
        let numbered = (2..).map(|n| {
            let end = format!(" {n}");
            name.chars()
                .take(super::NAME_CHARS - end.len())
                .chain(end.chars())
                .collect()
        });
        std::iter::once(name.to_owned())
            .chain(numbered)
            .find(|n| !taken.contains(&n.to_lowercase()))
            .unwrap_or_default()
    }

    fn parse(text: &[u8]) -> Result<Shelf, Unread> {
        let damaged = |e: anyhow::Error| Unread::Damaged(e);
        let v: Value = serde_json::from_slice(text).map_err(|e| damaged(e.into()))?;
        let Value::Object(mut more) = v else {
            return Err(damaged(anyhow::anyhow!("not a library")));
        };
        if more
            .get("version")
            .is_some_and(|v| v.as_u64().is_none_or(|v| v > VERSION))
        {
            return Err(Unread::Newer);
        }
        let list = match more.remove("shapes") {
            None => Vec::new(),
            Some(Value::Array(list)) => list,
            Some(_) => return Err(damaged(anyhow::anyhow!("not a library"))),
        };
        let mut ids = HashSet::new();
        let entries = list
            .into_iter()
            .map(|v| match Item::from_file(&v) {
                Some(mut s) => {
                    // (Two with one id would be changed as one.)
                    while !ids.insert(s.id) {
                        s.id = s.id.wrapping_add(1);
                    }
                    Entry::Shape(Box::new(s))
                }
                None => Entry::Other(v),
            })
            .collect();
        let outline = more
            .get("outline")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok(Shelf {
            entries,
            outline,
            more,
        })
    }

    fn text(&self) -> anyhow::Result<Vec<u8>> {
        let mut v = self.more.clone();
        v.insert("version".into(), VERSION.into());
        v.insert("outline".into(), self.outline.into());
        let entries = self.entries.iter().map(|e| match e {
            Entry::Shape(s) => s.to_file(),
            Entry::Other(v) => v.clone(),
        });
        v.insert("shapes".into(), entries.collect());
        Ok(serde_json::to_vec_pretty(&v)?)
    }
}

impl Item {
    fn from_file(v: &Value) -> Option<Item> {
        let text = |k: &str| v[k].as_str().unwrap_or_default();
        // (Kept in mm.)
        let path = bezier::from_svg_d(v["d"].as_str()?);
        let path = bezier::transform(&path, [10.0, 0.0, 0.0, 10.0, 0.0, 0.0]);
        let mut s = Item::new(v["id"].as_u64()?, text("name"), text("folder"), path)?;
        s.pattern = v["pattern"].as_u64();
        s.file = v.as_object()?.clone();
        Some(s)
    }

    fn to_file(&self) -> Value {
        let mut v = self.file.clone();
        v.insert("id".into(), self.id.into());
        v.insert("name".into(), self.name.clone().into());
        v.insert("folder".into(), self.folder.clone().into());
        if let Some(id) = self.pattern {
            v.insert("pattern".into(), id.into());
        }
        // (As it was written, unless it's been drawn again since.)
        v.entry("d").or_insert_with(|| {
            bezier::to_svg_d(&bezier::transform(
                &self.path,
                [0.1, 0.0, 0.0, 0.1, 0.0, 0.0],
            ))
            .into()
        });
        Value::Object(v)
    }
}

/// Why what's in the file isn't shown.
pub(super) enum Unread {
    /// It isn't a library: it's kept under another name once there's
    /// something to save.
    Damaged(anyhow::Error),
    /// A later ZigZag's, which this one could spoil.
    Newer,
    /// The disk wouldn't have it read.
    Disk(std::io::Error),
}

impl Unread {
    fn why(self, path: &Path) -> anyhow::Error {
        let file = path.display().to_string();
        match self {
            Unread::Damaged(e) => e.context(file),
            Unread::Newer => {
                anyhow::anyhow!("{file}: {}", tr("it's from a newer version of ZigZag"))
            }
            Unread::Disk(e) => anyhow::Error::from(e).context(file),
        }
    }
}

/// How a save went.
struct Saved {
    /// The changes it was for, the last one's number.
    upto: u64,
    /// What's in the file, if it held something this window didn't know of
    /// (another window saved to it).
    news: Option<Shelf>,
    /// What there is to say about it: an error if it couldn't be saved.
    said: Said,
}

type Said = Result<Option<String>, String>;

/// The file, as the thread that writes it knows it.
struct Keeper {
    path: PathBuf,
    /// What's in it, and the text that was.
    known: Shelf,
    text: Vec<u8>,
    /// What isn't in it yet.
    unsaved: Vec<Change>,
}

impl Keeper {
    /// Read the file, and write it with the changes in it.
    fn save(&mut self) -> anyhow::Result<(Option<Shelf>, Option<String>)> {
        let dir = self.path.parent().context("no folder")?;
        std::fs::create_dir_all(dir)?;
        // (One window at a time: between the reading and the writing,
        // another's shapes would be lost.)
        let lock = std::fs::File::create(self.path.with_extension("lock"))?;
        lock.lock()?;
        let (mut news, mut said) = (false, None);
        match read(&self.path) {
            Ok(None) => {}
            Ok(Some((_, text))) if text == self.text => {}
            Ok(Some((shelf, _))) => {
                self.known = shelf;
                news = true;
            }
            Err(Unread::Damaged(e)) => {
                let kept = aside(&self.path);
                std::fs::rename(&self.path, &kept)?;
                said = Some(tr!(
                    "Couldn't read the library ({error}); it's kept in {file}.",
                    error = format!("{e:#}"),
                    file = kept.display()
                ));
            }
            Err(e) => return Err(e.why(&self.path)),
        }
        let mut next = self.known.clone();
        for change in &self.unsaved {
            change(&mut next);
        }
        let text = next.text()?;
        zigzag::safe_write::write(&self.path, &text)?;
        self.unsaved.clear();
        (self.known, self.text) = (next, text);
        Ok((news.then(|| self.known.clone()), said))
    }

    fn run(mut self, changes: Receiver<(u64, Change)>, saved: Sender<Saved>) {
        while let Ok((mut upto, change)) = changes.recv() {
            self.unsaved.push(change);
            // (Those that came while it was writing go in together.)
            for (n, change) in changes.try_iter() {
                upto = n;
                self.unsaved.push(change);
            }
            let (news, said) = match self.save() {
                Ok((news, said)) => (news, Ok(said)),
                Err(e) => (
                    None,
                    Err(tr!(
                        "Couldn't save the library: {error}",
                        error = format!("{e:#}")
                    )),
                ),
            };
            // (No one's there to be told once the window's gone.)
            let _ = saved.send(Saved { upto, news, said });
        }
        // Once more at the end, for what couldn't be saved then.
        if !self.unsaved.is_empty() {
            let _ = self.save();
        }
    }
}

/// What's in the file, and its text; `None` if there isn't one.
fn read(path: &Path) -> Result<Option<(Shelf, Vec<u8>)>, Unread> {
    match std::fs::read(path) {
        Ok(text) => Ok(Some((Shelf::parse(&text)?, text))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Unread::Disk(e)),
    }
}

/// A name beside the file's that nothing has: `shapes-unreadable.json`.
fn aside(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let first = path.with_file_name(format!("{stem}-unreadable.json"));
    std::iter::once(first)
        .chain((2..).map(|n| path.with_file_name(format!("{stem}-unreadable-{n}.json"))))
        .find(|p| !p.exists())
        .unwrap_or_default()
}

/// The thread that keeps the file, and what it hasn't answered for.
pub(super) struct File {
    changes: Option<Sender<(u64, Change)>>,
    saved: Receiver<Saved>,
    thread: Option<std::thread::JoinHandle<()>>,
    waiting: Vec<(u64, Change)>,
    last: u64,
}

impl File {
    /// What's in the file, and the file to save to from now on. The text
    /// says why it can't be read, if it can't.
    pub fn open(path: PathBuf) -> (Shelf, Option<File>, Option<String>) {
        let (known, text, unread) = match read(&path) {
            Ok(Some((shelf, text))) => (shelf, text, None),
            Ok(None) => Default::default(),
            Err(e) => (
                Shelf::default(),
                Vec::new(),
                Some(format!("{:#}", e.why(&path))),
            ),
        };
        let shelf = known.clone();
        let (changes, rx) = channel();
        let (tx, saved) = channel();
        let keeper = Keeper {
            path,
            known,
            text,
            unsaved: Vec::new(),
        };
        let thread = std::thread::Builder::new()
            .name("zigzag-library".into())
            .spawn(move || keeper.run(rx, tx))
            .ok();
        // Keep the disconnected receiver on startup failure so the next
        // change reports the failure instead of pretending it was saved.
        let file = Some(File {
            changes: Some(changes),
            saved,
            thread,
            waiting: Vec::new(),
            last: 0,
        });
        (shelf, file, unread)
    }

    pub fn save(&mut self, change: Change) {
        self.last += 1;
        self.waiting.push((self.last, change.clone()));
        if let Some(changes) = &self.changes {
            let _ = changes.send((self.last, change));
        }
    }

    pub fn saving(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Take the thread's next answer, waiting `patience` for it: what to say
    /// about it, and what's in the file if that's news.
    pub fn answer(&mut self, patience: Duration) -> Option<(Said, Option<Shelf>)> {
        use std::sync::mpsc::RecvTimeoutError;
        let Saved { upto, news, said } = match self.saved.recv_timeout(patience) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => return None,
            Err(RecvTimeoutError::Disconnected) => {
                self.waiting.clear();
                return Some((Err(tr!("Couldn't save the library: {error}", error = std::io::ErrorKind::BrokenPipe.to_string())), None));
            }
        };
        self.waiting.retain(|(n, _)| *n > upto);
        let news = news.map(|mut shelf| {
            // (With what's been done since.)
            for (_, change) in &self.waiting {
                change(&mut shelf);
            }
            shelf
        });
        Some((said, news))
    }
}

impl Drop for File {
    /// What's still being written is finished.
    fn drop(&mut self) {
        self.changes.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
