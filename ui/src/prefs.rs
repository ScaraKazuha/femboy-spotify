//! Where customization is kept: the localStorage keys that belong to it, and the
//! app's own store (files next to the login) for data too big for localStorage.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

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
    // the language (the globe in the top bar)
    "lang",
    "palette",
    "palettes",
    "snippets",
    "userSnippets",
    // the Layout tab: the sidebar's buttons and thumbnails, the home page, the side panel
    "sidebar",
    // how many of those buttons stand above the divider (it is dragged like a slider)
    "sideOpen",
    "sideThumbs",
    "sidePins",
    "home",
    "npPanel",
    "npRemember",
    // the Shortcuts tab: the keys the user changed
    "keys",
    "globalKeys",
    // the lyrics page: the size of its letters, where its lines stand, the song's colours
    "lyrics",
    // the full view: what it shows (its switches are on the Extensions tab)
    "fad",
    // the New releases page: how many days back, albums or singles
    "releases",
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

/// The same for a value the page changes and saves again (the bin, the bookmarks).
/// `Err`: the store could not be read, and the caller must not save over what may
/// still be in it. (A value that is there but does not read is nothing stored,
/// as in `kv_get`.)
pub async fn kv_load<T: DeserializeOwned + Default>(name: &str) -> Result<T, String> {
    let text = invoke::<Option<String>>("kv_get", json!({ "name": name })).await?;
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default())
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

thread_local! {
    /// the newest value of each name that waits to be written...
    static KV_NEXT: RefCell<HashMap<String, Value>> = RefCell::new(HashMap::new());
    /// ...and the names a write is on its way for
    static KV_WRITING: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// Saves a value in the app's store, in the background. `&()` deletes it. One write
/// per name at a time, the newest value last: two that are on their way together
/// could land in either order, and the older one would be what is kept.
pub fn kv_set<T: Serialize>(name: &str, v: &T) {
    let Ok(value) = serde_json::to_value(v) else { return };
    KV_NEXT.with(|n| n.borrow_mut().insert(name.to_string(), value));
    if !KV_WRITING.with(|w| w.borrow_mut().insert(name.to_string())) {
        return; // (the write that is on its way takes this value next)
    }
    let name = name.to_string();
    spawn(async move {
        while let Some(value) = KV_NEXT.with(|n| n.borrow_mut().remove(&name)) {
            if let Err(e) = kv_put(&name, &value).await {
                toast(format!("couldn't save {name}: {e}"));
            }
        }
        KV_WRITING.with(|w| w.borrow_mut().remove(&name));
    });
}

/// Adds one line to a store that only grows (the play log), in the background.
pub fn kv_append(name: &str, line: String) {
    // the demo keeps the log in the page's own localStorage: written at once, so a
    // line added while the page is being left (a reload in the middle of a song)
    // is kept too
    if crate::bridge::is_demo() {
        let _ = crate::demo::kv_append(name, &line);
        return;
    }
    let name = name.to_string();
    spawn(async move {
        let _ = invoke_unit("kv_append", json!({ "name": name, "line": line })).await;
    });
}
