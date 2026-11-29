//! Where customization is kept: the localStorage keys that belong to it, and the
//! app's own store (files next to the login) for data too big for localStorage.

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::bridge::{invoke, invoke_unit};
use crate::util::{spawn, toast};

/// Every localStorage key that is a customization setting. Backup and reset go
/// through this list, so a new setting must be added here (and gets its check in
/// backup.rs, where a backup is read).
pub const KEYS: &[&str] = &[
    "theme",
    "themeTouched",
    "banner",
    "bannerOn",
    "bannerTitle",
    "ext",
    "customizeTab",
    "palette",
    "palettes",
    "snippets",
    "userSnippets",
    // the Layout tab: the sidebar's buttons and thumbnails, the home page, the side panel
    "sidebar",
    "sideThumbs",
    "sidePins",
    "home",
    "npPanel",
    "npRemember",
    // the Shortcuts tab: the keys the user changed
    "keys",
];

/// Reads a value from the app's store (names: see KV_NAMES in src/main.rs). Nothing
/// stored, or something unreadable, gives the default.
pub async fn kv_get<T: DeserializeOwned + Default>(name: &str) -> T {
    let Ok(Some(text)) = invoke::<Option<String>>("kv_get", json!({ "name": name })).await else { return T::default() };
    match serde_json::from_str(&text) {
        Ok(v) => v,
        // the play log is plain lines, not one JSON value: hand the text over as it is
        Err(_) => serde_json::from_value(Value::String(text)).unwrap_or_default(),
    }
}

/// Saves a value in the app's store and waits until it is written (what comes next
/// may load the page again). `&()` deletes it.
pub async fn kv_put<T: Serialize>(name: &str, v: &T) -> Result<(), String> {
    let mut value = serde_json::to_string(v).map_err(|e| e.to_string())?;
    if value == "null" {
        value.clear(); // an empty value = delete the file
    }
    invoke_unit("kv_set", json!({ "name": name, "value": value })).await
}

/// Saves a value in the app's store, in the background. `&()` deletes it.
pub fn kv_set<T: Serialize>(name: &str, v: &T) {
    let Ok(value) = serde_json::to_value(v) else { return };
    let name = name.to_string();
    spawn(async move {
        if let Err(e) = kv_put(&name, &value).await {
            toast(format!("couldn't save {name}: {e}"));
        }
    });
}

/// Adds one line to a store that only grows (the play log), in the background.
#[allow(dead_code)] // first used by the play log
pub fn kv_append(name: &str, line: String) {
    let name = name.to_string();
    spawn(async move {
        let _ = invoke_unit("kv_append", json!({ "name": name, "line": line })).await;
    });
}
