//! What the plugin keeps in the IDE's key-value storage (`storage`): the favourites, the recent external
//! folders and the state a dialog opens with. Values are the pages' JSON as they sent it; the pages read
//! them leniently, so a newer or older page never breaks on them.

use openidea_plugin::host;
use serde_json::Value;

/// Favourites of all projects.
pub const GLOBAL_FAVOURITES: &str = "favourites/global";
/// The recent external folders a favourite was started in.
pub const RECENT_FOLDERS: &str = "recent-folders";

/// The key of the favourites of one project, by its root folder (moving the folder leaves them behind). The
/// root is hashed: a storage key is at most 256 bytes.
pub fn project_favourites(root: &str) -> String {
    // FNV-1a, 64 bit: stable across releases, unlike std's hasher
    let hash = root.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("favourites/project/{hash:016x}")
}

/// The most recent external folders remembered.
pub const RECENT_LIMIT: usize = 10;

/// The stored recent folders with `path` on top (no duplicate, at most [`RECENT_LIMIT`]); the page's
/// `addedFolder` does the same.
pub fn added_folder(stored: &Value, path: &str) -> Value {
    let added = hole_core::paths::normalize(path);
    let mut folders = vec![Value::String(added.clone())];
    if let Value::Array(items) = stored {
        folders.extend(
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|f| hole_core::paths::normalize(f) != added)
                .map(|f| Value::String(f.to_owned())),
        );
    }
    folders.truncate(RECENT_LIMIT);
    Value::Array(folders)
}

/// The key of the state a dialog opens with.
pub fn dialog_state(dialog: &str) -> String {
    format!("dialog/{dialog}")
}

/// The key of the sandbox a dialog offers to restart when it closes (after a change of its settings).
pub fn close_offer(dialog: &str) -> String {
    format!("close-offer/{dialog}")
}

/// The storage key of a page state, `None` for a key a page may not use.
pub fn page_state(key: &str) -> Option<String> {
    let valid = !key.is_empty()
        && key.len() <= 128
        && key
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'/' || c == b'-');
    valid.then(|| format!("page/{key}"))
}

/// A stored JSON value; `null` when missing or unreadable.
pub fn get(key: &str) -> Value {
    host::storage::get(key)
        .ok()
        .flatten()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null)
}

/// Stores a JSON value; `null` removes the key.
pub fn set(key: &str, value: &Value) -> Result<(), openidea_plugin::Error> {
    if value.is_null() {
        host::storage::delete(key)
    } else {
        host::storage::set(key, &value.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;
    use serde_json::json;

    #[test]
    fn values_round_trip_and_null_removes() {
        let _host = MockHost::install();
        assert_eq!(get(GLOBAL_FAVOURITES), Value::Null);
        set(GLOBAL_FAVOURITES, &json!([{"name": "x"}])).unwrap();
        assert_eq!(get(GLOBAL_FAVOURITES), json!([{"name": "x"}]));
        set(GLOBAL_FAVOURITES, &Value::Null).unwrap();
        assert_eq!(get(GLOBAL_FAVOURITES), Value::Null);
        assert_ne!(project_favourites("/work/a"), project_favourites("/work/b"));
        assert_eq!(
            project_favourites(&"x".repeat(1000)).len(),
            "favourites/project/".len() + 16
        );
        assert_eq!(
            added_folder(&json!(["/a", "/b/", 3]), "/b/./"),
            json!(["/b", "/a"])
        );
        assert_eq!(
            page_state("network/k3x9a2"),
            Some("page/network/k3x9a2".into())
        );
        assert_eq!(page_state("../x"), None);
    }
}
