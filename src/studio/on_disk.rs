//! The files the open documents came from, as they were when ZigZag last
//! read or wrote them, so that Save can tell when something else (another
//! app, another computer through a synced folder) has changed one since,
//! and ask before writing over it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use zigzag::document::FileContents;

/// A file as it was.
#[derive(Clone, Debug, PartialEq)]
struct Stamp {
    len: u64,
    /// When it was written, nanoseconds since 1970.
    written: u64,
    sha256: String,
}

fn len_and_time(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let written = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((meta.len(), written.as_nanos() as u64))
}

fn stamp(path: &Path) -> Option<Stamp> {
    let (_, written) = len_and_time(path)?;
    let FileContents { len, sha256 } = FileContents::of(&std::fs::read(path).ok()?);
    Some(Stamp { len, written, sha256 })
}

/// Each open document's file, by the document's tab (its recovery number):
/// two of them can be of one file, when one was saved over the other's.
#[derive(Default)]
pub(crate) struct OnDisk(HashMap<u32, (PathBuf, Stamp)>);

impl OnDisk {
    fn of(&self, tab: u32, path: &Path) -> Option<&Stamp> {
        self.0.get(&tab).filter(|(p, _)| p == path).map(|(_, s)| s)
    }

    /// The document in `tab` was just read from `path`, or written to it,
    /// when that held `file`. (Which may not be what's there by now: a
    /// large file is read off the window's thread, and opens later.)
    pub(crate) fn note_contents(&mut self, tab: u32, path: &Path, file: FileContents) {
        let written = len_and_time(path).map_or(0, |(_, written)| written);
        let FileContents { len, sha256 } = file;
        self.0.insert(tab, (path.to_owned(), Stamp { len, written, sha256 }));
    }

    /// The document in `tab` is of `path` as it is now.
    pub(crate) fn note(&mut self, tab: u32, path: &Path) {
        // (One in the cloud and not on this disk isn't fetched for this.)
        let now = if crate::app::not_downloaded(path) { None } else { stamp(path) };
        match now {
            Some(s) => self.0.insert(tab, (path.to_owned(), s)),
            None => self.0.remove(&tab),
        };
    }

    /// Whether what's in `path` isn't what `tab` last read from it or wrote
    /// to it. (Not if it's gone, or was never noted. A file only
    /// touched, or synced as it was, hasn't changed.)
    pub(crate) fn changed(&self, tab: u32, path: &Path) -> bool {
        let Some(was) = self.of(tab, path) else { return false };
        let Some((len, written)) = len_and_time(path) else { return false };
        if len != was.len {
            return true;
        }
        // (What's in it is what counts, not its date, which another app or
        // a synced folder can leave as it was. But one that's in the cloud
        // and not on this disk isn't fetched if nothing says it's changed.)
        if written == was.written && crate::app::not_downloaded(path) {
            return false;
        }
        stamp(path).is_some_and(|now| now.sha256 != was.sha256)
    }

    /// For `session.json`: a document that comes back with unsaved changes
    /// is still of the file as it was then.
    pub(crate) fn to_json(&self, tab: u32, path: Option<&Path>) -> serde_json::Value {
        path.and_then(|p| self.of(tab, p))
            .map_or(serde_json::Value::Null, |s| serde_json::json!([s.len, s.written, s.sha256]))
    }

    pub(crate) fn restore(&mut self, tab: u32, path: &Path, kept: &serde_json::Value) {
        match (kept[0].as_u64(), kept[1].as_u64(), kept[2].as_str()) {
            (Some(len), Some(written), Some(sha256)) => {
                let s = Stamp { len, written, sha256: sha256.to_owned() };
                self.0.insert(tab, (path.to_owned(), s));
            }
            _ => {
                self.0.remove(&tab);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_other_contents_are_a_change() {
        let dir = std::env::temp_dir().join(format!("zigzag-on-disk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.svg");
        std::fs::write(&file, "one").unwrap();
        let mut disk = OnDisk::default();
        assert!(!disk.changed(1, &file), "never noted");
        disk.note(1, &file);
        assert!(!disk.changed(1, &file));
        // Written again just as it was, then with something else in it.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().append(true).open(&file).unwrap().set_modified(later).unwrap();
        assert!(!disk.changed(1, &file));
        std::fs::write(&file, "two").unwrap();
        assert!(disk.changed(1, &file));
        // The same when it's as long and dated as it was.
        let date = std::fs::metadata(&file).unwrap().modified().unwrap();
        disk.note(3, &file);
        std::fs::write(&file, "six").unwrap();
        std::fs::File::options().append(true).open(&file).unwrap().set_modified(date).unwrap();
        assert!(disk.changed(3, &file));
        // Written since it was read, though noted only now.
        disk.note_contents(3, &file, FileContents::of(b"two"));
        assert!(disk.changed(3, &file));
        disk.note_contents(3, &file, FileContents::of(b"six"));
        assert!(!disk.changed(3, &file));
        // Another tab's document, opened now, is of the file as it is.
        disk.note(2, &file);
        assert!(!disk.changed(2, &file));
        assert!(disk.changed(1, &file));
        assert!(!disk.changed(1, &dir.join("b.svg")), "not the file it's of");
        // What the session keeps says the same after a restart.
        let mut back = OnDisk::default();
        back.restore(4, &file, &disk.to_json(1, Some(&file)));
        assert!(back.changed(4, &file));
        back.note(4, &file);
        assert!(!back.changed(4, &file));
        std::fs::remove_file(&file).unwrap();
        assert!(!back.changed(4, &file), "gone: nothing to write over");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
