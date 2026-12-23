//! Persistent access to the user's open designs, Open Recent and Browse
//! folders. The native Open and Save sheets grant access for this launch.
//! Keep bookmarks beside the paths in the sandbox, never in the design.
use base64::{Engine, engine::general_purpose::STANDARD};
use objc2::{rc::Retained, runtime::Bool};
use objc2_foundation::{
    NSData, NSURL, NSURLBookmarkCreationOptions, NSURLBookmarkResolutionOptions,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// The bookmarks as last written or read. One can only be made of a file
/// that's there: for one on a drive that isn't plugged in, the one it had is
/// kept, or it would need opening by hand again.
static KNOWN: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());

fn known() -> MutexGuard<'static, BTreeMap<PathBuf, String>> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

fn bookmark(path: &Path) -> Option<String> {
    let url = if path.is_dir() {
        NSURL::from_directory_path(path)?
    } else {
        NSURL::from_file_path(path)?
    };
    let data = url
        .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
            NSURLBookmarkCreationOptions::WithSecurityScope,
            None,
            None,
        )
        .ok()?;
    Some(STANDARD.encode(data.to_vec()))
}

// Rebuild the list with the owning metadata. Clearing Open Recent also
// clears its grants, while tabs still open retain their own bookmarks.
pub(crate) fn with_bookmarks<'a>(
    mut record: Value,
    paths: impl Iterator<Item = &'a Path>,
) -> Value {
    let grants: HashMap<_, _> = paths
        .filter_map(|path| {
            let made = bookmark(path);
            let mut known = known();
            let grant = match made {
                Some(b) => known.entry(path.to_owned()).insert_entry(b).get().clone(),
                None => known.get(path)?.clone(),
            };
            Some((path.to_str()?, grant))
        })
        .collect();
    if !grants.is_empty() {
        record["bookmarks"] = serde_json::json!(grants);
    }
    record
}

pub(crate) struct Access(Retained<NSURL>);

impl Drop for Access {
    fn drop(&mut self) {
        // SAFETY: Access owns exactly one successful start on this URL.
        unsafe { self.0.stopAccessingSecurityScopedResource() };
    }
}

fn resolve(path: &Path, encoded: &str) -> Option<Access> {
    let data = NSData::with_bytes(&STANDARD.decode(encoded).ok()?);
    let mut stale = Bool::NO;
    let options = NSURLBookmarkResolutionOptions::WithSecurityScope
        | NSURLBookmarkResolutionOptions::WithoutUI
        | NSURLBookmarkResolutionOptions::WithoutMounting;
    // SAFETY: stale is a live out parameter. The next save makes a fresh
    // bookmark from the active grant, including when this one was stale.
    let url = unsafe {
        NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
            &data, options, None, &mut stale,
        )
    }
    .ok()?;
    // Never substitute a moved file for a document now at the old path.
    if url.to_file_path()?.as_path() != path {
        return None;
    }
    // SAFETY: this is the retained security-scoped URL from resolution.
    if unsafe { url.startAccessingSecurityScopedResource() } {
        Some(Access(url))
    } else {
        None
    }
}

pub(crate) fn restore_access() -> Vec<Access> {
    let mut active = HashMap::new();
    for name in ["session.json", "recent.json", "browse-folders.json"] {
        let Some(record) = crate::dock::config_file(name)
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            continue;
        };
        if let Some(grants) = record["bookmarks"].as_object() {
            for (path, value) in grants {
                let path = PathBuf::from(path);
                if let Some(encoded) = value.as_str() {
                    known().entry(path.clone()).or_insert_with(|| encoded.to_owned());
                }
                if !active.contains_key(&path)
                    && let Some(encoded) = value.as_str()
                    && let Some(grant) = resolve(&path, encoded)
                {
                    active.insert(path, grant);
                }
            }
        }
    }
    active.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_the_list_retains_no_grants() {
        let empty = serde_json::json!({"files": []});
        assert_eq!(with_bookmarks(empty.clone(), std::iter::empty()), empty);
        assert!(resolve(Path::new("/"), "not a bookmark").is_none());
    }

    #[test]
    fn a_file_on_a_drive_thats_away_keeps_its_grant() {
        let away = Path::new("/Volumes/No Such Drive/rose.svg");
        known().insert(away.to_owned(), "kept".into());
        let v = with_bookmarks(serde_json::json!({}), [away].into_iter());
        assert_eq!(v["bookmarks"][away.to_str().unwrap()], "kept");
        // One never granted gets none.
        let other = Path::new("/Volumes/No Such Drive/other.svg");
        assert!(with_bookmarks(serde_json::json!({}), [other].into_iter())["bookmarks"].is_null());
    }
}
