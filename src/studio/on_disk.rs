//! The files the open documents came from, as they were when ZigZag last
//! read or wrote them, so that Save can tell when something else (another
//! app, another computer through a synced folder) has changed one since,
//! and ask before writing over it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
    // (Before it's read: written meanwhile, it's looked at again.)
    let (len, written) = len_and_time(path)?;
    let sha256 = zigzag::cloud::fonts::sha256_hex(&std::fs::read(path).ok()?);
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

    /// The document in `tab` was just opened from `path`, or saved to it.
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
    pub(crate) fn changed(&mut self, tab: u32, path: &Path) -> bool {
        let Some(was) = self.of(tab, path) else { return false };
        if len_and_time(path).is_none_or(|now| now == (was.len, was.written)) {
            return false;
        }
        match stamp(path) {
            Some(now) if now.sha256 != was.sha256 => true,
            Some(now) => {
                self.0.insert(tab, (path.to_owned(), now));
                false
            }
            None => false,
        }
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
