//! Persistent access to the user's open designs, Open Recent and Browse
//! folders. The native Open and Save sheets grant access for this launch.
//! Keep bookmarks beside the paths in the sandbox, never in the design.
use base64::{Engine, engine::general_purpose::STANDARD};
use objc2::{rc::Retained, runtime::Bool};
use objc2_foundation::{
    NSData, NSURL, NSURLBookmarkCreationOptions, NSURLBookmarkResolutionOptions,
};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
        .filter_map(|path| Some((path.to_str()?, bookmark(path)?)))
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
}
