//! Backup, restore and reset of everything the Customize page changes (Spicetify's
//! config backup).
//!
//! A backup is one JSON text: the settings in `prefs::KEYS` as they are stored, and
//! the custom CSS. Nothing about the login is in it (that never is in localStorage).
//!
//! A backup may come from someone else, so restoring one reads it like any text
//! from a stranger: only names in `prefs::KEYS` are looked at, every value is read
//! into the shape it should have and written again from that, CSS goes through the
//! sieve, colours are read as colours, and an extension that talks to another site
//! is never switched on by it.

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use wasm_bindgen::JsCast;
use web_sys::Element;

use crate::app;
use crate::bridge;
use crate::css_safe::{MAX_SNIPPET, MAX_USER_CSS, clean};
use crate::customize;
use crate::ext;
use crate::icons::icon;
use crate::pages;
use crate::prefs;
use crate::snippets::{self, UserSnippet};
use crate::state::{HOME_TILES_MAX, HomeCfg, State};
use crate::theme::{self, Palette};
use crate::util::*;
use crate::views::section_head;

const APP: &str = "femboy-spotify";
const VERSION: u64 = 1;
/// The longest text taken as a backup (one with a banner picture and a lot of CSS fits).
pub const MAX_BACKUP: usize = 8 * 1024 * 1024;
/// The longest value of a setting that has no check of its own in `checked`.
const MAX_PLAIN_VALUE: usize = 256 * 1024;
/// The longest banner picture (app::downscale makes them well under 1 MB).
const MAX_BANNER: usize = 4 * 1024 * 1024;
/// What "reset everything" never touches, whatever is added to `prefs::KEYS`.
const NOT_RESET: [&str; 4] = ["volume", "shuffle", "repeat", "history"];
/// A line for the user that has to outlive the page being loaded again: stored
/// here, shown and removed at the next start (`after_reload`).
const NOTE_KEY: &str = "backupNote";

// ---------- making a backup ----------

/// The backup as text. The banner picture is left out unless asked for: it is
/// most of the text when it is in.
pub async fn export(with_banner: bool) -> String {
    let mut keys = Map::new();
    for name in prefs::KEYS {
        if !with_banner && matches!(*name, "banner" | "bannerOn") {
            continue;
        }
        if let Some(raw) = store_raw(name) {
            keys.insert((*name).to_string(), Value::String(raw));
        }
    }
    let usercss: String = prefs::kv_get("usercss").await;
    let backup = json!({ "app": APP, "version": VERSION, "app_version": bridge::app_version().await, "keys": keys, "usercss": usercss });
    serde_json::to_string_pretty(&backup).unwrap_or_default()
}

// ---------- reading one ----------

/// What a backup holds once everything in it was checked.
#[derive(Default, Debug)]
struct Read {
    /// (name in `prefs::KEYS`, its value as it goes into localStorage)
    keys: Vec<(String, String)>,
    usercss: String,
    /// it had an extension that talks to another site switched on (left out)
    online: bool,
    /// settings that did not read as what they should be (left out)
    refused: usize,
}

/// A name or a title out of a backup: no control characters, not longer than `max`.
fn short(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

/// Does the text read as the id of a playlist (letters and digits, not long)?
fn id_like(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The extension switches of a backup: only extensions this app has, and none that
/// sends data to another site (`network` says so for an id; `None`: no such
/// extension). Someone else's backup must not switch on something that tells a
/// third party what you listen to.
fn tidy_ext(map: HashMap<String, bool>, network: impl Fn(&str) -> Option<bool>, online: &mut bool) -> HashMap<String, bool> {
    let mut out = HashMap::new();
    for (id, on) in map {
        match network(&id) {
            Some(false) => {
                out.insert(id, on);
            }
            Some(true) => *online |= on,
            None => {}
        }
    }
    out
}

fn ext_network(id: &str) -> Option<bool> {
    ext::EXTS.iter().find(|e| e.id == id).map(|e| e.network)
}

/// One setting of a backup: read as what it should be and written again from that.
/// `None`: it is not that, and is left out. (A setting added to `prefs::KEYS` gets
/// its own arm here; until then it only has to be JSON of a modest size.)
fn checked(name: &str, raw: &str, online: &mut bool) -> Option<String> {
    use serde_json::{from_str, to_string};
    match name {
        "theme" => {
            let v: String = from_str(raw).ok()?;
            ["light", "dark", "auto", "spotify"].contains(&v.as_str()).then(|| to_string(&v).ok())?
        }
        "themeTouched" | "bannerOn" | "npPanel" | "npRemember" => to_string(&from_str::<bool>(raw).ok()?).ok(),
        // the Layout tab: only buttons this app has, numbers within their limits,
        // ids that read as ids, names of a modest length
        "sidebar" => to_string(&pages::fit_sidebar(from_str(raw).ok()?)).ok(),
        "sideThumbs" => {
            let n: usize = from_str(raw).ok()?;
            (n <= pages::THUMBS_MAX).then(|| to_string(&n).ok())?
        }
        "sidePins" => {
            let ids: Vec<String> = from_str(raw).ok()?;
            let ids: Vec<String> = ids.into_iter().filter(|id| id_like(id)).take(pages::PINS_MAX).collect();
            to_string(&ids).ok()
        }
        "home" => {
            let cfg: HomeCfg = from_str(raw).ok()?;
            let names = |list: Vec<String>| -> Vec<String> { list.iter().map(|n| short(n, 120)).filter(|n| !n.is_empty()).take(80).collect() };
            let cfg = HomeCfg {
                order: names(cfg.order),
                hidden: names(cfg.hidden),
                tiles: cfg.tiles.min(HOME_TILES_MAX),
                hero: if id_like(&cfg.hero) { cfg.hero } else { String::new() },
            };
            to_string(&cfg).ok()
        }
        "banner" => {
            // a picture written into the text itself, never an address to fetch
            // (it is put into a `url('...')`: see app::apply_banner)
            let v: String = from_str(raw).ok()?;
            let fine = v.len() <= MAX_BANNER && v.starts_with("data:image/") && !v.contains(['\'', '"', '\\', ')', '\n', '\r']);
            fine.then(|| to_string(&v).ok())?
        }
        "bannerTitle" => to_string(&short(&from_str::<String>(raw).ok()?, 40)).ok(),
        "customizeTab" => {
            let v: String = from_str(raw).ok()?;
            customize::TABS.iter().any(|(k, _, _)| *k == v).then(|| to_string(&v).ok())?
        }
        "palette" => {
            let v: String = from_str(raw).ok()?;
            (theme::is_builtin(&v) || theme::own_id(&v)).then(|| to_string(&v).ok())?
        }
        "palettes" => {
            let list: Vec<Palette> = from_str(raw).ok()?;
            let list: Vec<Palette> = list
                .into_iter()
                .filter(|p| theme::own_id(&p.id))
                // (every colour is read as a colour and written again from its numbers)
                .filter_map(|p| Some(Palette { name: short(&p.name, 30), seeds: p.colours()?.hex(), ..p }))
                .take(theme::MAX_USER)
                .collect();
            to_string(&list).ok()
        }
        "ext" => to_string(&tidy_ext(from_str(raw).ok()?, ext_network, online)).ok(),
        // the lyrics page: a size within its limits, one of the two alignments
        "lyrics" => to_string(&from_str::<crate::lyrics::LyricsCfg>(raw).ok()?.fit()).ok(),
        // the New releases page: one of its three numbers of days, one of its three kinds
        "releases" => to_string(&from_str::<crate::releases::Cfg>(raw).ok()?.fit()).ok(),
        // the full view: its five switches (anything else in there is not written back)
        "fad" => to_string(&from_str::<crate::fad::FadCfg>(raw).ok()?).ok(),
        // the Shortcuts tab: only actions this app has, only keys it would have written
        "keys" => {
            let own: crate::keys::Own = from_str(raw).ok()?;
            let own: crate::keys::Own = own
                .into_iter()
                .filter(|(id, _)| crate::keys::find(id).is_some())
                .map(|(id, keys)| (id, keys.into_iter().filter(|k| crate::keys::is_combo(k)).take(4).collect()))
                .collect();
            to_string(&own).ok()
        }
        "snippets" => {
            let ids: Vec<String> = from_str(raw).ok()?;
            let ids: Vec<String> = ids.into_iter().filter(|id| snippets::SNIPPETS.iter().any(|s| s.id == id)).collect();
            to_string(&ids).ok()
        }
        "userSnippets" => {
            let list: Vec<UserSnippet> = from_str(raw).ok()?;
            let list: Vec<UserSnippet> = list
                .into_iter()
                .filter(|u| snippets::own_id(&u.id) && u.css.len() <= MAX_SNIPPET)
                .map(|u| UserSnippet { name: short(&u.name, snippets::MAX_NAME), css: clean(&u.css).0, ..u })
                .take(snippets::MAX_USER_SNIPPETS)
                .collect();
            to_string(&list).ok()
        }
        _ => (raw.len() <= MAX_PLAIN_VALUE && from_str::<Value>(raw).is_ok()).then(|| raw.to_string()),
    }
}

/// Reads the text of a backup. `Err` (with words for the user) when it is not one.
fn read(text: &str) -> Result<Read, String> {
    if text.len() > MAX_BACKUP {
        return Err("that is too long for a backup (｡•́︿•̀｡)".into());
    }
    let text = text.trim().trim_start_matches('\u{feff}');
    let v: Value = serde_json::from_str(text).map_err(|_| "that is not a backup: it does not read as JSON".to_string())?;
    if v["app"] != APP {
        return Err("that is not a femboy spotify backup".into());
    }
    match v["version"].as_u64() {
        Some(VERSION) => {}
        Some(n) if n > VERSION => return Err("that backup was made by a newer version of the app".into()),
        _ => return Err("that backup has no version this app knows".into()),
    }
    let mut out = Read::default();
    // only the names of prefs::KEYS are asked for: any other name in the backup is never seen
    for name in prefs::KEYS {
        let Some(raw) = v["keys"].get(*name).and_then(Value::as_str) else { continue };
        match checked(name, raw, &mut out.online) {
            Some(value) => out.keys.push(((*name).to_string(), value)),
            None => out.refused += 1,
        }
    }
    match v["usercss"].as_str() {
        Some(css) if css.len() <= MAX_USER_CSS => out.usercss = clean(css).0,
        Some(_) => out.refused += 1,
        None => {}
    }
    Ok(out)
}

// ---------- restoring one ----------

/// Restores a backup: the settings in it replace this app's (a setting that is not
/// in it goes back to its default; the banner picture stays when the backup has
/// none). Gives back how many settings were written. The page must be loaded again
/// afterwards; a line about what happened waits for that start (`after_reload`).
pub async fn import(text: &str) -> Result<usize, String> {
    let mut got = read(text)?;
    // an extension that talks to another site stays as it is switched on THIS
    // computer: the backup neither turns it on nor off
    let mine: HashMap<String, bool> = store_get("ext", HashMap::new());
    let mine: Vec<(String, bool)> = mine.into_iter().filter(|(id, _)| ext_network(id) == Some(true)).collect();
    if !mine.is_empty() {
        let theirs = got.keys.iter().position(|(k, _)| k == "ext");
        let mut map: HashMap<String, bool> = theirs.and_then(|i| serde_json::from_str(&got.keys[i].1).ok()).unwrap_or_default();
        map.extend(mine);
        let raw = serde_json::to_string(&map).map_err(|e| e.to_string())?;
        match theirs {
            Some(i) => got.keys[i].1 = raw,
            None => got.keys.push(("ext".into(), raw)),
        }
    }
    // the store first (a file, written before anything else changes), then localStorage
    let css = if got.usercss.trim().is_empty() { prefs::kv_put("usercss", &()).await } else { prefs::kv_put("usercss", &got.usercss).await };
    css.map_err(|e| format!("couldn't save the custom CSS: {e}"))?;
    let has_banner = got.keys.iter().any(|(k, _)| k == "banner");
    for name in prefs::KEYS {
        if has_banner || !matches!(*name, "banner" | "bannerOn") {
            store_remove(name);
        }
    }
    let written = got.keys.iter().filter(|(name, raw)| store_set_raw(name, raw)).count();
    let left_out = got.refused + got.keys.len() - written;
    let mut note = format!("backup restored ♡ ({written} setting{})", if written == 1 { "" } else { "s" });
    if got.online {
        note.push_str(" · online extensions must be switched on by hand");
    }
    if left_out > 0 {
        note.push_str(&format!(" · {left_out} could not be used"));
    }
    store_set_raw(NOTE_KEY, &note);
    Ok(written)
}

/// At start: says what the restore or the reset before this start did, once.
pub fn after_reload() {
    let Some(note) = store_raw(NOTE_KEY) else { return };
    store_remove(NOTE_KEY);
    // (a moment later, when the page is on screen)
    later(600, move || toast(note));
}

fn reload() {
    let _ = window().location().reload();
}

/// "restore": asks first (everything on the Customize page is replaced), then
/// restores the backup and loads the page again.
pub fn restore(text: String) {
    spawn(async move {
        if text.trim().is_empty() {
            return toast("paste the text of a backup first~");
        }
        // (looked at before the question, so a text that is no backup says so at once)
        if let Err(e) = read(&text) {
            return toast(e);
        }
        let what = "your look, palettes, extensions, snippets, shortcuts, layout and custom CSS are replaced by the ones in the backup";
        if app::ask_name("restore this backup?", "", "restore", true, what).await.is_none() {
            return;
        }
        match import(&text).await {
            Ok(_) => reload(),
            Err(e) => toast(e),
        }
    });
}

/// "reset everything": asks first, then every customization setting goes back to
/// stock and the page is loaded again. `all`: the data the extensions collected
/// goes too.
fn reset(all: bool) {
    spawn(async move {
        let what = if all {
            "the look, palettes, banner, extensions, snippets, shortcuts, layout and custom CSS go back to stock, and your bin, bookmarks, play history, ratings and a saved ListenBrainz token are deleted. Your login, your volume and everything in your Spotify account stay."
        } else {
            "the look, palettes, banner, extensions, snippets, shortcuts, layout and custom CSS go back to stock. Your login, your volume, everything in your Spotify account and your bin, bookmarks, play history and ratings stay."
        };
        if app::ask_name("reset everything?", "", "reset", true, what).await.is_none() {
            return;
        }
        let mut names = vec!["usercss"];
        if all {
            names.extend(["trash", "bookmarks", "ratings", "plays"]);
        }
        for name in names {
            if let Err(e) = prefs::kv_put(name, &()).await {
                return toast(format!("couldn't reset: {e}"));
            }
        }
        if all {
            // the ListenBrainz token is a file on the app's side: it goes too
            if let Err(e) = crate::bridge::invoke_unit("scrobble_token_set", serde_json::json!({ "token": "" })).await {
                return toast(format!("couldn't reset: {e}"));
            }
            // (and the song that plays is not written into the play history that
            // was just deleted when the page is left below)
            crate::stats::forget_open();
        }
        for name in prefs::KEYS.iter().filter(|k| !NOT_RESET.contains(*k)) {
            store_remove(name);
        }
        store_set_raw(NOTE_KEY, "everything is back to stock ♡");
        reload();
    });
}

// ---------- the Backup tab ----------

fn ticked(id: &str) -> bool {
    try_el(id).is_some_and(|e| e.unchecked_into::<web_sys::HtmlInputElement>().checked())
}

/// A click on one of this tab's buttons (`data-cz="backup:<arg>"`).
pub fn click(arg: &str) {
    match arg {
        "copy" => {
            let with_banner = ticked("cz-backup-banner");
            spawn(async move { crate::menu::copy(export(with_banner).await, "backup") });
        }
        "save" => {
            let with_banner = ticked("cz-backup-banner");
            spawn(async move {
                let text = export(with_banner).await;
                match bridge::invoke::<String>("export_config", json!({ "json": text })).await {
                    Ok(path) => toast(format!("backup saved ♡ {path}")),
                    Err(e) => toast(format!("couldn't save the backup: {e}")),
                }
            });
        }
        "import" => {
            let text = try_el("cz-backup-text").map(|t| t.unchecked_into::<web_sys::HtmlTextAreaElement>().value()).unwrap_or_default();
            restore(text);
        }
        "reset" => reset(ticked("cz-reset-all")),
        _ => {}
    }
}

/// A backup file was chosen (`el` is the file field): restored like a pasted one.
pub fn file_picked(el: &Element) {
    let field: web_sys::HtmlInputElement = el.clone().unchecked_into();
    let Some(file) = field.files().and_then(|f| f.get(0)) else { return };
    spawn(async move {
        let text = customize::read_text(file, MAX_BACKUP).await;
        // (emptied, so choosing the same file again is a change too)
        field.set_value("");
        match text {
            Some(text) => restore(text),
            None => toast("couldn't read that file (｡•́︿•̀｡)"),
        }
    });
}

/// The tab. (Called while the page's HTML is built inside `st`: it only looks at `s`.)
pub fn tab_html(s: &State) -> String {
    format!(
        r#"{backup}<div class="cz-form">
      <p class="cz-hint">your look, palettes, banner title, extensions, snippets, shortcuts, layout and custom CSS as one text. Your login is never in it.</p>
      <label class="cz-check"><input type="checkbox" id="cz-backup-banner">include my banner picture (it makes the backup large)</label>
      <div class="custom-actions">
        <button class="chip icon-chip" data-cz="backup:copy">{export}copy backup</button>
        <button class="chip icon-chip" data-cz="backup:save">{file}save backup file</button>
      </div>
    </div>
    {restore}<div class="cz-form">
      <label class="field">choose a backup file
        <input type="file" id="cz-backup-file" accept=".json">
      </label>
      <label class="field">or paste its text
        <textarea id="cz-backup-text" rows="6" spellcheck="false" autocomplete="off" placeholder="{{ &quot;app&quot;: &quot;femboy-spotify&quot;, ... }}"></textarea>
      </label>
      <div class="custom-actions"><button class="chip icon-chip" data-cz="backup:import">{import}restore</button></div>
    </div>
    {reset_head}<div class="cz-form">
      <p class="cz-hint">back to how the app looked on its first day. Your login, your volume and your Spotify library stay.</p>
      <label class="cz-check"><input type="checkbox" id="cz-reset-all">also delete my bin, bookmarks, play history and ratings</label>
      <div class="custom-actions">
        <button class="chip" data-cz="safe:toggle">{safe}</button>
        <button class="pink-btn danger icon-chip" data-cz="backup:reset">{reset}reset everything</button>
      </div>
      <p class="cz-hint">safe mode starts the app without custom CSS, snippets and your own palettes (Ctrl+Shift+U does the same from anywhere)</p>
    </div>"#,
        backup = section_head("Backup"),
        export = icon("export"),
        file = icon("backup"),
        restore = section_head("Restore"),
        import = icon("import"),
        reset_head = section_head("Reset"),
        safe = if s.safe_mode { "leave safe mode" } else { "start in safe mode" },
        reset = icon("reset"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backup(keys: Value, usercss: &str) -> String {
        json!({ "app": APP, "version": 1, "app_version": "1.1.2", "keys": keys, "usercss": usercss }).to_string()
    }

    fn value<'a>(r: &'a Read, name: &str) -> Option<&'a str> {
        r.keys.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    #[test]
    fn only_a_backup_of_this_app_is_read() {
        assert!(read("hello").is_err());
        assert!(read("[1, 2]").is_err());
        assert!(read(r#"{ "app": "spicetify", "version": 1, "keys": {} }"#).is_err());
        assert!(read(r#"{ "app": "femboy-spotify", "version": 2, "keys": {} }"#).is_err());
        assert!(read(r#"{ "app": "femboy-spotify", "keys": {} }"#).is_err());
        let empty = read("\u{feff} { \"app\": \"femboy-spotify\", \"version\": 1 } ").unwrap();
        assert!(empty.keys.is_empty() && empty.usercss.is_empty() && empty.refused == 0);
    }

    #[test]
    fn what_was_saved_comes_back() {
        let palettes = r##"[{"id":"my-1-0","name":"Cotton","dark":false,"seeds":["#ecdff4","#fbf2f8","#fff5f4","#6d3462","#8f6088","#ff7fb2","#ddb3d8","#5b7fb0"]}]"##;
        let text = backup(
            json!({
                "theme": "\"dark\"", "themeTouched": "true", "palette": "\"my-1-0\"", "palettes": palettes,
                "ext": "{\"skip-explicit\":true,\"lite\":false}", "snippets": "[\"round-covers\",\"hide-album\"]",
                "userSnippets": "[{\"id\":\"u1-0\",\"name\":\"teal\",\"css\":\".tname { color: teal }\",\"on\":true}]",
                "bannerTitle": "\"My Mix\"", "customizeTab": "\"backup\"",
            }),
            ".hero { display: none }",
        );
        let r = read(&text).unwrap();
        assert_eq!((r.refused, r.online), (0, false));
        assert_eq!(r.usercss, ".hero { display: none }");
        assert_eq!(value(&r, "theme"), Some("\"dark\""));
        assert_eq!(value(&r, "palette"), Some("\"my-1-0\""));
        assert_eq!(value(&r, "palettes"), Some(palettes));
        assert_eq!(value(&r, "snippets"), Some("[\"round-covers\",\"hide-album\"]"));
        assert_eq!(value(&r, "userSnippets"), Some("[{\"id\":\"u1-0\",\"name\":\"teal\",\"css\":\".tname { color: teal }\",\"on\":true}]"));
        let ext: HashMap<String, bool> = serde_json::from_str(value(&r, "ext").unwrap()).unwrap();
        assert_eq!((ext.get("skip-explicit"), ext.get("lite"), ext.len()), (Some(&true), Some(&false), 2));
        assert_eq!(r.keys.len(), 9);
    }

    #[test]
    fn a_strangers_backup_is_tidied() {
        let text = backup(
            json!({
                // names this app does not keep are never looked at
                "credentials": "\"secret\"", "volume": "100", "safeMode": "true",
                // not what they should be: left out
                "theme": "\"<script>\"", "themeTouched": "\"yes\"", "customizeTab": "\"nowhere\"",
                "banner": "\"https://tracker.example/pixel.png\"", "palette": "\"../x\"",
                // partly fine
                "palettes": r##"[{"id":"my-1-0","name":"ok\n","dark":true,"seeds":["#000","#111","#222","#fff","#eee","#f0f","#333","#00f"]},
                                 {"id":"my-1-1","name":"bad","seeds":["red; }","#111","#222","#fff","#eee","#f0f","#333","#00f"]},
                                 {"id":"strawberry","name":"takes a built-in id","seeds":["#000","#111","#222","#fff","#eee","#f0f","#333","#00f"]}]"##,
                "ext": "{\"skip-explicit\":true,\"no-such-thing\":true}",
                "snippets": "[\"round-covers\",\"no-such-snippet\"]",
                "userSnippets": "[{\"id\":\"u1\",\"name\":\"x\",\"css\":\"a { background: url(https://tracker.example/a.png); color: red }\",\"on\":true},{\"id\":\"../bad id\",\"css\":\"a{}\"}]",
            }),
            "@import url(https://tracker.example/x.css); .tname { color: teal }",
        );
        let r = read(&text).unwrap();
        assert!(!format!("{r:?}").contains("tracker"), "{r:?}");
        assert_eq!(r.usercss, " .tname { color: teal }");
        for gone in ["credentials", "volume", "safeMode", "theme", "themeTouched", "customizeTab", "banner", "palette"] {
            assert_eq!(value(&r, gone), None, "{gone}");
        }
        assert_eq!(r.refused, 5);
        let palettes: Vec<Palette> = serde_json::from_str(value(&r, "palettes").unwrap()).unwrap();
        assert_eq!(palettes.len(), 1);
        assert_eq!((palettes[0].name.as_str(), palettes[0].seeds[0].as_str()), ("ok", "#000000"));
        assert_eq!(value(&r, "ext"), Some("{\"skip-explicit\":true}"));
        assert_eq!(value(&r, "snippets"), Some("[\"round-covers\"]"));
        let own: Vec<UserSnippet> = serde_json::from_str(value(&r, "userSnippets").unwrap()).unwrap();
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].css, "a { color: red }");
        // a banner is a picture inside the text, and cannot end the url('...') it is put in
        let mut online = false;
        assert!(checked("banner", "\"data:image/jpeg;base64,AAAA\"", &mut online).is_some());
        assert!(checked("banner", "\"data:image/png,x') url(https://tracker.example\"", &mut online).is_none());
    }

    #[test]
    fn the_layout_comes_back_tidied() {
        let text = backup(
            json!({
                "sidebar": "[{\"id\":\"recent\",\"hidden\":false},{\"id\":\"<img>\",\"hidden\":false},{\"id\":\"queue\",\"hidden\":true}]",
                "sideThumbs": "3", "sidePins": "[\"pl2\",\"../x\",\"a b\"]",
                "home": "{\"order\":[\"tiles\",\"hero\",\"shelf:Made For you\\n\"],\"hidden\":[\"chips\"],\"tiles\":200,\"hero\":\"not an id!\"}",
                "npPanel": "false", "npRemember": "\"yes\"",
            }),
            "",
        );
        let r = read(&text).unwrap();
        // (npRemember is not yes or no: left out)
        assert_eq!(r.refused, 1);
        let side: Vec<pages::SideEntry> = serde_json::from_str(value(&r, "sidebar").unwrap()).unwrap();
        let ids: Vec<&str> = side.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids[..5], ["recent", "queue", "library", "create", "liked"]);
        assert!(side[1].hidden && !side[0].hidden);
        assert_eq!(value(&r, "sideThumbs"), Some("3"));
        assert_eq!(value(&r, "sidePins"), Some("[\"pl2\"]"));
        let home: HomeCfg = serde_json::from_str(value(&r, "home").unwrap()).unwrap();
        assert_eq!(home.order, ["tiles", "hero", "shelf:Made For you"]);
        assert_eq!((home.hidden.len(), home.tiles, home.hero.as_str()), (1, HOME_TILES_MAX, ""));
        assert_eq!(value(&r, "npPanel"), Some("false"));
        // a number of thumbnails the sidebar cannot show is left out
        let mut online = false;
        assert!(checked("sideThumbs", "4000", &mut online).is_none());
        assert!(checked("sideThumbs", "-1", &mut online).is_none());
    }

    #[test]
    fn the_shortcuts_come_back_tidied() {
        let mut online = false;
        // an action this app does not have and a text that is no key are left out;
        // an action without a key stays one
        let raw = r#"{"next":["X","<b onclick=x>","Shift+/"],"no-such-action":["Y"],"like":[]}"#;
        let own: crate::keys::Own = serde_json::from_str(&checked("keys", raw, &mut online).unwrap()).unwrap();
        assert_eq!(own.get("next"), Some(&vec!["X".to_string(), "Shift+/".to_string()]));
        assert_eq!(own.get("like"), Some(&vec![]));
        assert_eq!(own.len(), 2);
        assert!(checked("keys", "[\"N\"]", &mut online).is_none());
    }

    #[test]
    fn an_online_extension_is_never_switched_on() {
        let network = |id: &str| match id {
            "lyrics-site" => Some(true),
            "skip-explicit" => Some(false),
            _ => None,
        };
        let map: HashMap<String, bool> = [("lyrics-site".to_string(), true), ("skip-explicit".to_string(), true), ("gone".to_string(), true)].into();
        let mut online = false;
        let out = tidy_ext(map, network, &mut online);
        let want: HashMap<String, bool> = [("skip-explicit".to_string(), true)].into();
        assert!(online);
        assert_eq!(out, want);
        // one that was off in the backup is left out too, without a word
        let mut online = false;
        let out = tidy_ext([("lyrics-site".to_string(), false)].into(), network, &mut online);
        assert!(out.is_empty() && !online);
        // (the extensions this build has: none of them may be switched on by default and talk to another site)
        assert!(ext::EXTS.iter().all(|e| !(e.network && e.default_on)));
    }
}
