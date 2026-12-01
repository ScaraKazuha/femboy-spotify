//! Keyboard shortcuts (Spicetify's keyboard shortcut extension): the table of what
//! the keys do, the user's own keys, the Shortcuts tab where they are changed and
//! the cheat sheet that lists them.
//!
//! A shortcut is known by the PHYSICAL key (`KeyboardEvent.code`), never by the
//! letter it types: the key right of B is "KeyN" on a Russian layout too, where it
//! types "т". A shortcut is written as a combo: the key's name with the modifiers
//! held in front of it, always in this order: "Ctrl+Alt+Shift+N".

use std::cell::Cell;
use std::collections::HashMap;

use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, KeyboardEvent};

use crate::app;
use crate::customize;
use crate::icons::icon;
use crate::state::st;
use crate::util::*;
use crate::views::section_head;

pub struct Action {
    pub id: &'static str,
    pub label: &'static str,
    /// its keys until the user gives it another one
    pub defaults: &'static [&'static str],
    pub run: fn(),
}

/// Everything a key can do. Other parts of the app add their actions at the end.
pub const ACTIONS: &[Action] = &[
    Action { id: "play", label: "Play / pause", defaults: &["Space"], run: app::toggle_play },
    Action { id: "next", label: "Next song", defaults: &["N"], run: app::next },
    Action { id: "prev", label: "Previous song", defaults: &["P"], run: app::prev },
    Action { id: "seek-forward", label: "Forward 10 seconds", defaults: &["ArrowRight"], run: || seek_by(10_000.0) },
    Action { id: "seek-back", label: "Back 10 seconds", defaults: &["ArrowLeft"], run: || seek_by(-10_000.0) },
    Action { id: "volume-up", label: "Volume up", defaults: &["ArrowUp"], run: || volume_by(5.0) },
    Action { id: "volume-down", label: "Volume down", defaults: &["ArrowDown"], run: || volume_by(-5.0) },
    Action { id: "shuffle", label: "Shuffle on / off", defaults: &["S"], run: || press("btn-shuffle") },
    Action { id: "repeat", label: "Repeat: off, all, one", defaults: &["R"], run: || press("btn-repeat") },
    Action { id: "like", label: "Like the playing song", defaults: &["M"], run: app::save_current },
    Action { id: "jump", label: "Jump to the playing song", defaults: &["T"], run: app::jump_to_playing },
    Action { id: "lyrics", label: "Lyrics", defaults: &["L"], run: || press("btn-lyrics") },
    Action { id: "queue", label: "Queue", defaults: &["Q"], run: || press("btn-queue") },
    Action { id: "search", label: "Search", defaults: &["/", "Ctrl+L"], run: focus_search },
    Action { id: "back", label: "Back", defaults: &["Alt+ArrowLeft", "Shift+H"], run: app::go_back },
    Action { id: "forward", label: "Forward", defaults: &["Alt+ArrowRight", "Shift+L"], run: app::go_forward },
    Action { id: "side-next", label: "Next sidebar page", defaults: &["Ctrl+Tab"], run: || walk_sidebar(true) },
    Action { id: "side-prev", label: "Previous sidebar page", defaults: &["Ctrl+Shift+Tab"], run: || walk_sidebar(false) },
    Action { id: "scroll-down", label: "Scroll down", defaults: &["J"], run: || scroll_by(120.0) },
    Action { id: "scroll-up", label: "Scroll up", defaults: &["K"], run: || scroll_by(-120.0) },
    Action { id: "page-down", label: "Scroll a page down", defaults: &["PageDown"], run: || page_by(0.85) },
    Action { id: "page-up", label: "Scroll a page up", defaults: &["PageUp"], run: || page_by(-0.85) },
    Action { id: "top", label: "Go to the top", defaults: &["G"], run: || main_el().set_scroll_top(0) },
    Action { id: "bottom", label: "Go to the bottom", defaults: &["Shift+G"], run: || main_el().set_scroll_top(main_el().scroll_height()) },
    Action { id: "hints", label: "Hint keys", defaults: &["F"], run: crate::hints::start },
    Action { id: "cheats", label: "This cheat sheet", defaults: &["Shift+/"], run: open_cheats },
    Action { id: "palette", label: "Command palette", defaults: &["Ctrl+K"], run: crate::palette::open },
    Action { id: "close", label: "Close hints, menu, full view or mini player", defaults: &["Escape"], run: close_things },
    // the playback extensions (each says so when its switch is off)
    Action { id: "shuffle-plus", label: "Shuffle+ this page", defaults: &[], run: app::shuffle_plus_page },
    Action { id: "loop-a", label: "Loop starts here", defaults: &["["], run: || crate::ext::loop_here(false) },
    Action { id: "loop-b", label: "Loop ends here", defaults: &["]"], run: || crate::ext::loop_here(true) },
    Action { id: "loop-clear", label: "Clear loop", defaults: &["Backslash"], run: crate::ext::loop_clear_said },
    Action { id: "bookmark", label: "Bookmarks", defaults: &["B"], run: crate::bookmarks::open_page },
    // the lyrics page (no keys of their own until the Shortcuts tab gives them some)
    Action { id: "lyrics-bigger", label: "Lyrics: bigger letters", defaults: &[], run: || crate::lyrics::resize(true) },
    Action { id: "lyrics-smaller", label: "Lyrics: smaller letters", defaults: &[], run: || crate::lyrics::resize(false) },
    Action { id: "lyrics-earlier", label: "Lyrics: half a second earlier", defaults: &[], run: || crate::lyrics::shift(true) },
    Action { id: "lyrics-later", label: "Lyrics: half a second later", defaults: &[], run: || crate::lyrics::shift(false) },
    // the big views and the window's modes
    Action { id: "full-view", label: "Full view", defaults: &["F11"], run: crate::fad::open_or_close },
    Action { id: "mini-player", label: "Mini player", defaults: &["Ctrl+M"], run: || app::toggle_window_mode("mini") },
    Action { id: "popup-lyrics", label: "Pop-up lyrics", defaults: &[], run: || app::toggle_window_mode("lyrics") },
    // song rows (Escape lets the selection go again: see `close_things`)
    Action { id: "select-all", label: "Select all songs of the page", defaults: &["Ctrl+A"], run: app::select_all },
];

/// The actions a key that is held down goes on doing. Every other one runs once
/// per press: a held key must not skip song after song, or like and unlike one.
pub const REPEATS: [&str; 8] = ["seek-forward", "seek-back", "volume-up", "volume-down", "scroll-down", "scroll-up", "page-down", "page-up"];

pub fn find(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.id == id)
}

// ---------- what the actions do ----------

fn seek_by(ms: f64) {
    let Some((pos, dur)) = st(|s| s.now.as_ref().map(|t| (s.position(), t.duration_ms))) else { return };
    // (never into the last second: the song would end under the key)
    app::seek_to((pos + ms).min(dur - 1000.0).max(0.0));
}

fn volume_by(step: f64) {
    let v = st(|s| s.volume);
    app::set_volume(v + step, false);
}

/// The same as a click on one of the player bar's buttons.
fn press(id: &str) {
    html_el(id).click();
}

fn focus_search() {
    let _ = html_el("search").focus();
}

fn scroll_by(px: f64) {
    main_el().scroll_by_with_x_and_y(0.0, px);
}

/// Scrolls the main panel by a part of its own height.
fn page_by(part: f64) {
    let main = main_el();
    main.scroll_by_with_x_and_y(0.0, f64::from(main.client_height()) * part);
}

/// Opens the next (or the previous) page of the sidebar. Only the buttons that
/// open a page are walked: "create" opens a menu and the ribbon asks to log out.
fn walk_sidebar(forward: bool) {
    let pages: Vec<Element> =
        doc_query_all(".side-btn[data-nav]").into_iter().filter(|b| !matches!(attr(b, "data-nav").as_deref(), Some("create" | "logout"))).collect();
    let n = pages.len();
    if n == 0 {
        return;
    }
    let next = match pages.iter().position(|b| has_class(b, "active")) {
        Some(i) if forward => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
        None if forward => 0,
        None => n - 1,
    };
    pages[next].unchecked_ref::<HtmlElement>().click();
}

/// Escape. What lies on top goes first: the tags, the palette or a menu (when one
/// of them is open the key never gets here: they take it themselves). Then the full
/// view closes, and a window that is a strip becomes the usual window again. With
/// none of that in the way, the rows that are selected are let go.
fn close_things() {
    crate::hints::clear();
    crate::palette::close();
    crate::menu::close();
    if crate::fad::is_open() {
        crate::fad::close();
    } else if st(|s| s.small()) {
        app::set_window_mode("normal");
    } else {
        app::clear_selection();
    }
}

// ---------- combos ----------

/// The keys a shortcut can be made of, under the names combos use.
const NAMED_KEYS: [&str; 22] = [
    "Backslash", "Comma", "Period", "Minus", "Equal", "Semicolon", "Quote", "Backquote", "Space", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown",
    "Escape", "Tab", "Enter", "Backspace", "PageUp", "PageDown", "Home", "End", "/",
];

fn is_function_key(name: &str) -> bool {
    // (F1 to F12, written without a sign or a leading zero)
    let number = name.strip_prefix('F').filter(|n| !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()));
    number.and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n))
}

/// The name a physical key (`KeyboardEvent.code`) has in a combo. `None` for a key
/// that is only a modifier (ShiftLeft, ControlRight...) and for keys no shortcut uses.
pub fn key_name(code: &str) -> Option<String> {
    if let Some(letter) = code.strip_prefix("Key").filter(|l| l.len() == 1 && l.as_bytes()[0].is_ascii_uppercase()) {
        return Some(letter.to_string());
    }
    if let Some(digit) = code.strip_prefix("Digit").filter(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_digit()) {
        return Some(digit.to_string());
    }
    let name = match code {
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Slash" => "/",
        "NumpadEnter" => "Enter",
        c if is_function_key(c) => c,
        c if c != "/" && NAMED_KEYS.contains(&c) => c,
        _ => return None,
    };
    Some(name.to_string())
}

/// A key with the modifiers held, as a combo.
pub fn combo(code: &str, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
    let key = key_name(code)?;
    Some(format!("{}{}{}{key}", if ctrl { "Ctrl+" } else { "" }, if alt { "Alt+" } else { "" }, if shift { "Shift+" } else { "" }))
}

/// The combo of a key press (`None`: nothing a shortcut can be).
pub fn combo_of(k: &KeyboardEvent) -> Option<String> {
    // (no shortcut uses the Windows key: with it held the key belongs to Windows)
    if k.meta_key() {
        return None;
    }
    combo(&k.code(), k.ctrl_key(), k.alt_key(), k.shift_key())
}

/// A combo taken apart: (Ctrl, Alt, Shift, the key's name).
fn parts(combo: &str) -> (bool, bool, bool, &str) {
    let (ctrl, rest) = combo.strip_prefix("Ctrl+").map_or((false, combo), |r| (true, r));
    let (alt, rest) = rest.strip_prefix("Alt+").map_or((false, rest), |r| (true, r));
    let (shift, key) = rest.strip_prefix("Shift+").map_or((false, rest), |r| (true, r));
    (ctrl, alt, shift, key)
}

/// Is the text a combo this app would have written (a backup may hold anything)?
pub fn is_combo(text: &str) -> bool {
    let key = parts(text).3;
    let one = key.len() == 1 && matches!(key.as_bytes()[0], b'A'..=b'Z' | b'0'..=b'9' | b'[' | b']');
    one || is_function_key(key) || NAMED_KEYS.contains(&key)
}

/// What a combo is called on screen, key by key: "Ctrl+ArrowLeft" is Ctrl and ←,
/// and Shift with the slash key is the question mark it types.
pub fn combo_keys(combo: &str) -> Vec<&str> {
    let (ctrl, alt, shift, key) = parts(combo);
    let question = shift && key == "/";
    let key = match key {
        "/" if question => "?",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "Escape" => "Esc",
        "Backslash" => "\\",
        "Comma" => ",",
        "Period" => ".",
        "Minus" => "-",
        "Equal" => "=",
        "Semicolon" => ";",
        "Quote" => "'",
        "Backquote" => "`",
        "PageUp" => "Page Up",
        "PageDown" => "Page Down",
        k => k,
    };
    let mut keys = Vec::new();
    for (held, name) in [(ctrl, "Ctrl"), (alt, "Alt"), (shift && !question, "Shift")] {
        if held {
            keys.push(name);
        }
    }
    keys.push(key);
    keys
}

/// The same as one short text ("Ctrl+L"), for where there is no room for keycaps.
pub fn combo_text(combo: &str) -> String {
    combo_keys(combo).join("+")
}

// ---------- the user's own keys ----------

/// The keys the user changed (store key "keys"): action id -> its combos. An empty
/// list means the action has no key.
pub type Own = HashMap<String, Vec<String>>;

pub fn own() -> Own {
    store_get("keys", HashMap::new())
}

/// The keys of an action: the user's own, else its usual ones.
pub fn combos(own: &Own, a: &Action) -> Vec<String> {
    match own.get(a.id) {
        Some(list) => list.clone(),
        None => a.defaults.iter().map(|c| (*c).to_string()).collect(),
    }
}

/// Which action a combo runs. Worked out once at start and after every change
/// (`State::keymap`), so a key press never reads the store.
pub fn keymap(own: &Own) -> HashMap<String, &'static str> {
    let mut map = HashMap::new();
    // the usual keys first, then the user's own: a key the user gave away wins
    // over an action that has it by default
    for chosen in [false, true] {
        for a in ACTIONS.iter().filter(|a| own.contains_key(a.id) == chosen) {
            for c in combos(own, a) {
                map.insert(c, a.id);
            }
        }
    }
    map
}

/// The keymap at start.
pub fn load() -> HashMap<String, &'static str> {
    keymap(&own())
}

/// Gives the action `id` the key `combo` as its only one (`None`: no key at all).
/// An action that had that key loses it; its name is handed back.
fn rebind(own: &mut Own, id: &str, combo: Option<&str>) -> Option<&'static str> {
    let mut taken_from = None;
    if let Some(combo) = combo {
        for a in ACTIONS.iter().filter(|a| a.id != id) {
            let mut keys = combos(own, a);
            if keys.iter().any(|k| k == combo) {
                keys.retain(|k| k != combo);
                own.insert(a.id.to_string(), keys);
                taken_from = taken_from.or(Some(a.label));
            }
        }
    }
    own.insert(id.to_string(), combo.into_iter().map(String::from).collect());
    // an action that has its usual keys again is not kept as a change
    own.retain(|action, keys| find(action).is_some_and(|a| !a.defaults.iter().copied().eq(keys.iter().map(String::as_str))));
    taken_from
}

fn save(own: &Own) {
    if own.is_empty() {
        store_remove("keys");
    } else {
        store_set("keys", own);
    }
    let map = keymap(own);
    st(|s| s.keymap = map);
}

// ---------- the Shortcuts tab ----------

// ---------- global hotkeys ----------

/// The actions that can have a global hotkey (the extension "Global hotkeys": such a
/// key works while another program is in front), with the keys they come with.
/// (Two for play / pause: Ctrl+Alt+Space is held by other programs on some computers.)
pub const GLOBAL: &[(&str, &[&str])] = &[
    ("play", &["Ctrl+Alt+Space", "Ctrl+Alt+P"]),
    ("next", &["Ctrl+Alt+ArrowRight"]),
    ("prev", &["Ctrl+Alt+ArrowLeft"]),
    ("volume-up", &["Ctrl+Alt+ArrowUp"]),
    ("volume-down", &["Ctrl+Alt+ArrowDown"]),
    ("like", &["Ctrl+Alt+L"]),
];

/// The global keys the user chose (store key "globalKeys": action -> its one combo,
/// "" for an action without a key).
fn global_own() -> HashMap<String, String> {
    store_get("globalKeys", HashMap::new())
}

/// The global keys of an action as they are now.
pub fn global_combos(id: &str) -> Vec<String> {
    match global_own().get(id) {
        Some(c) if c.is_empty() => Vec::new(),
        Some(c) if is_combo(c) => vec![c.clone()],
        _ => GLOBAL.iter().find(|(a, _)| *a == id).map(|(_, keys)| keys.iter().map(|c| c.to_string()).collect()).unwrap_or_default(),
    }
}

/// The `KeyboardEvent.code` of a combo's key (the other way round from `key_name`).
fn code_of(key: &str) -> String {
    match key {
        "[" => "BracketLeft".into(),
        "]" => "BracketRight".into(),
        "/" => "Slash".into(),
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_uppercase() => format!("Key{k}"),
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() => format!("Digit{k}"),
        k => k.to_string(),
    }
}

/// Every global key as the app's side registers it with Windows: the action, the
/// modifiers, and the key as a `KeyboardEvent.code`.
pub fn global_list() -> Vec<serde_json::Value> {
    let mut list = Vec::new();
    for (id, _) in GLOBAL {
        for c in global_combos(id) {
            let (ctrl, alt, shift, key) = parts(&c);
            list.push(serde_json::json!({ "id": id, "ctrl": ctrl, "alt": alt, "shift": shift, "code": code_of(key) }));
        }
    }
    list
}

/// A key was pressed while a global row waited: Backspace takes the action's key
/// away, anything with Ctrl or Alt becomes its one key (taken from another global
/// action that had it). Then Windows is asked again, when the extension is on.
fn captured_global(a: &'static Action, combo: &str) {
    let (ctrl, alt, _, _) = parts(combo);
    if !matches!(combo, "Backspace" | "Delete") && !(ctrl || alt) {
        toast("a global hotkey needs Ctrl or Alt: without one it would take that key from every program");
        return;
    }
    let mut own = global_own();
    if combo == "Delete" {
        // its usual keys again: another action that took one of them gives it back
        let usual: Vec<String> = GLOBAL.iter().find(|(id, _)| *id == a.id).map(|(_, keys)| keys.iter().map(|c| c.to_string()).collect()).unwrap_or_default();
        for (other, _) in GLOBAL.iter().filter(|(id, _)| *id != a.id) {
            if global_combos(other).iter().any(|c| usual.contains(c)) {
                own.insert(other.to_string(), String::new());
            }
        }
        own.remove(a.id);
        toast(format!("{} has its usual global key again ♡", a.label));
    } else if combo == "Backspace" {
        own.insert(a.id.to_string(), String::new());
        toast(format!("{} has no global key now", a.label));
    } else {
        for (other, _) in GLOBAL.iter().filter(|(id, _)| *id != a.id) {
            if global_combos(other).iter().any(|c| c == combo) {
                own.insert(other.to_string(), String::new());
            }
        }
        own.insert(a.id.to_string(), combo.to_string());
        toast(format!("{}: {} everywhere", a.label, combo_text(combo)));
    }
    store_set("globalKeys", &own);
    if crate::ext::on("global-keys") {
        crate::ext::global_keys(true);
    }
}

thread_local! {
    /// the action whose row waits for its new key ("press a key…")
    static CAPTURE: Cell<Option<&'static str>> = const { Cell::new(None) };
    /// that row is one of the global hotkeys
    static CAPTURE_GLOBAL: Cell<bool> = const { Cell::new(false) };
}

const WAITING: &str = r#"<span class="keys-wait">press a key…</span>"#;

/// The keys of an action as keycaps.
fn keycaps(combos: &[String]) -> String {
    if combos.is_empty() {
        return r#"<span class="keys-none">no key</span>"#.into();
    }
    combos
        .iter()
        .map(|c| format!(r#"<span class="combo">{}</span>"#, combo_keys(c).iter().map(|k| format!("<kbd>{}</kbd>", esc(k))).collect::<String>()))
        .collect::<Vec<_>>()
        .join(r#"<span class="keys-or">or</span>"#)
}

/// The tab. (Called while the page's HTML is built inside `st`: it reads the store,
/// never the state. It never draws a waiting row: drawing the page again ends the wait.)
pub fn tab_html() -> String {
    let own = own();
    let rows: String = ACTIONS
        .iter()
        .map(|a| {
            format!(
                r#"<button class="cz-row cz-key" data-cz="key:{}"><span class="cz-text"><span class="cz-name">{}</span></span><span class="keys">{}</span></button>"#,
                a.id,
                esc(a.label),
                keycaps(&combos(&own, a)),
            )
        })
        .collect();
    let global: String = GLOBAL
        .iter()
        .filter_map(|(id, _)| find(id))
        .map(|a| {
            format!(
                r#"<button class="cz-row cz-key" data-cz="gkey:{}"><span class="cz-text"><span class="cz-name">{}</span></span><span class="keys">{}</span></button>"#,
                a.id,
                esc(a.label),
                keycaps(&global_combos(a.id)),
            )
        })
        .collect();
    format!(
        r#"{head}<div class="cz-form">
      <p class="cz-hint">click a shortcut, then press its new key. Esc leaves it as it was, Backspace takes its key away, Delete gives it its usual key back. A key is known by its place on the keyboard, so it stays the same key on every layout.</p>
      <div class="custom-actions">
        <button class="chip icon-chip" data-cz="keys:cheats">{sheet}cheat sheet</button>
        <button class="chip icon-chip" data-cz="keys:reset">{reset}reset all</button>
      </div>
    </div>
    <div class="cz-list cz-two">{rows}</div>
    {ghead}<div class="cz-form">
      <p class="cz-hint">these work while a game or another program is in front, once the extension "Global hotkeys" is switched on (Extensions tab). Changed the same way; a global key needs Ctrl or Alt.</p>
    </div>
    <div class="cz-list cz-two">{global}</div>"#,
        ghead = section_head("Global hotkeys"),
        head = section_head("Shortcuts"),
        sheet = icon("shortcuts"),
        reset = icon("reset"),
    )
}

/// The row that waits for a key, while it is still on the page. (When the page was
/// drawn again, or another page opened, nothing waits any more.)
fn waiting_row() -> Option<Element> {
    CAPTURE.with(|c| c.get())?;
    let row = query(&main_el(), ".cz-key.capture");
    // (the row waits only while the keyboard is on it: see `left_row`)
    let waits = row.as_ref().is_some_and(|r| document().active_element().as_ref() == Some(r));
    if !waits {
        CAPTURE.with(|c| c.set(None));
        if let Some(row) = &row {
            stop_waiting(row);
        }
        return None;
    }
    row
}

/// Does the Shortcuts tab wait for a key? Then the next key press is its answer
/// (`captured`) and does nothing else.
pub fn capturing() -> bool {
    waiting_row().is_some()
}

/// Shows a row's keys again in place of "press a key…".
fn stop_waiting(row: &Element) {
    remove_class(row, "capture");
    let id = attr(row, "data-cz").unwrap_or_default();
    let keys = match id.strip_prefix("gkey:") {
        Some(global) => keycaps(&global_combos(global)),
        None => find(id.trim_start_matches("key:")).map(|a| keycaps(&combos(&own(), a))).unwrap_or_default(),
    };
    if let Some(k) = query(row, ".keys") {
        k.set_inner_html(&keys);
    }
}

/// The keyboard left `row`. A row that waited for its key shows its keys again, so
/// a key pressed after a click somewhere else is not swallowed as its answer.
pub fn left_row(row: &Element) {
    if CAPTURE.with(|c| c.get()).is_some() && has_class(row, "capture") {
        CAPTURE.with(|c| c.set(None));
        stop_waiting(row);
    }
}

/// A click on one of the tab's controls (`data-cz="key:<id>"`, `"keys:reset"`,
/// `"keys:cheats"`); `el` is that control.
pub fn click(action: &str, arg: &str, el: &Element) {
    match (action, arg) {
        ("keys", "reset") => {
            CAPTURE.with(|c| c.set(None));
            save(&Own::new());
            // (the global ones too: Windows is asked again when they are in use)
            store_remove("globalKeys");
            if crate::ext::on("global-keys") {
                crate::ext::global_keys(true);
            }
            toast("every shortcut has its usual key again ♡");
            customize::redraw();
        }
        ("keys", "cheats") => open_cheats(),
        ("key" | "gkey", id) => {
            let Some(a) = find(id) else { return };
            // the row that waited until now gives up; a second click on it is all that does
            let waited = waiting_row();
            if let Some(row) = &waited {
                stop_waiting(row);
            }
            CAPTURE.with(|c| c.set(None));
            if waited.as_ref() == Some(el) {
                return;
            }
            // the keyboard is on the row while it waits (a click made by a hint key
            // does not put it there): when it leaves, the wait is over (`left_row`)
            let _ = el.unchecked_ref::<HtmlElement>().focus();
            add_class(el, "capture");
            if let Some(k) = query(el, ".keys") {
                k.set_inner_html(WAITING);
            }
            CAPTURE.with(|c| c.set(Some(a.id)));
            CAPTURE_GLOBAL.with(|g| g.set(action == "gkey"));
        }
        _ => {}
    }
}

/// The key pressed while a row waited: Escape leaves the action as it was,
/// Backspace takes its key away, anything else becomes its only key.
pub fn captured(combo: &str) {
    let Some(a) = CAPTURE.with(|c| c.take()).and_then(find) else { return };
    if CAPTURE_GLOBAL.with(|g| g.replace(false)) {
        if combo != "Escape" {
            captured_global(a, combo);
        }
        customize::redraw();
        customize::focus_cz(&format!("gkey:{}", a.id));
        return;
    }
    if combo == "Delete" {
        // its usual keys again: each is taken from whichever action has it now
        let mut own = own();
        for usual in a.defaults {
            rebind(&mut own, a.id, Some(usual));
        }
        own.remove(a.id);
        save(&own);
        toast(format!("{} has its usual key again ♡", a.label));
    } else if combo != "Escape" {
        let mut own = own();
        let new = Some(combo).filter(|c| *c != "Backspace");
        let taken_from = rebind(&mut own, a.id, new);
        save(&own);
        toast(match (new, taken_from) {
            (None, _) => format!("{} has no key now", a.label),
            (Some(c), Some(other)) => format!("{}: {} (taken from {other})", a.label, combo_text(c)),
            (Some(c), None) => format!("{}: {}", a.label, combo_text(c)),
        });
    }
    customize::redraw();
    customize::focus_cz(&format!("key:{}", a.id));
}

// ---------- the cheat sheet ----------

/// Shows the cheat sheet: every action with the keys it has now.
pub fn open_cheats() {
    // (a strip has no room for it: it would be open without being seen, and keep
    // the keys to itself)
    if st(|s| s.small()) {
        return;
    }
    let boxed = el("cheats");
    let Some(card) = query(&boxed, ".card") else { return };
    let own = own();
    let rows: String = ACTIONS
        .iter()
        .map(|a| format!(r#"<div class="cheat"><span class="cheat-name">{}</span><span class="keys">{}</span></div>"#, esc(a.label), keycaps(&combos(&own, a))))
        .collect();
    // (two columns, filled top to bottom: the first one holds half the actions)
    card.set_inner_html(&format!(
        r#"<h2>keyboard shortcuts</h2><div class="cheats" style="--rows: {}">{rows}</div><p class="hint">change them on the Shortcuts tab of the {} page · Esc closes</p>"#,
        ACTIONS.len().div_ceil(2),
        if crate::icons::plain() { "Customize" } else { "Femboy Workspace" },
    ));
    remove_class(&boxed, "hidden");
}

pub fn close_cheats() {
    let boxed = el("cheats");
    if has_class(&boxed, "hidden") {
        return;
    }
    add_class(&boxed, "hidden");
    // (its rows are made again when it opens)
    if let Some(card) = query(&boxed, ".card") {
        card.set_inner_html("");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_combo_is_made_of_the_physical_key() {
        assert_eq!(combo("KeyN", false, false, false).as_deref(), Some("N"));
        assert_eq!(combo("KeyK", true, false, false).as_deref(), Some("Ctrl+K"));
        assert_eq!(combo("Slash", false, false, true).as_deref(), Some("Shift+/"));
        assert_eq!(combo("Tab", true, false, true).as_deref(), Some("Ctrl+Shift+Tab"));
        assert_eq!(combo("ArrowLeft", true, true, true).as_deref(), Some("Ctrl+Alt+Shift+ArrowLeft"));
        assert_eq!(combo("Digit7", false, true, false).as_deref(), Some("Alt+7"));
        assert_eq!(combo("BracketLeft", false, false, false).as_deref(), Some("["));
        assert_eq!(combo("F12", false, false, false).as_deref(), Some("F12"));
        assert_eq!(combo("NumpadEnter", false, false, false).as_deref(), Some("Enter"));
        // a modifier by itself is not a shortcut, nor is a key the table does not know
        for code in ["ShiftLeft", "ControlRight", "AltLeft", "MetaLeft", "F13", "F0", "F", "Key", "Keyn", "/", "", "NumpadAdd"] {
            assert_eq!(combo(code, false, false, true), None, "{code}");
        }
    }

    #[test]
    fn every_usual_key_is_a_combo_and_is_used_once() {
        let mut seen = std::collections::HashSet::new();
        for a in ACTIONS {
            for c in a.defaults {
                assert!(is_combo(c), "{c}");
                assert!(seen.insert(*c), "{c} is the usual key of two actions");
            }
        }
        // an action's id is its name in the store and on its row
        let ids: std::collections::HashSet<&str> = ACTIONS.iter().map(|a| a.id).collect();
        assert_eq!(ids.len(), ACTIONS.len());
        assert!(ACTIONS.iter().all(|a| a.id.chars().all(|c| c.is_ascii_lowercase() || c == '-')));
        assert!(REPEATS.iter().all(|id| find(id).is_some()));
        for bad in ["", "n", "Shift+", "Ctrl+Ctrl+N", "Shift+Ctrl+N", "<b>", "F13", "Meta+N"] {
            assert!(!is_combo(bad), "{bad}");
        }
    }

    #[test]
    fn a_combo_is_shown_the_way_it_is_typed() {
        assert_eq!(combo_keys("Shift+/"), ["?"]);
        assert_eq!(combo_keys("Ctrl+Shift+/"), ["Ctrl", "?"]);
        assert_eq!(combo_keys("/"), ["/"]);
        assert_eq!(combo_keys("Alt+ArrowLeft"), ["Alt", "←"]);
        assert_eq!(combo_keys("Ctrl+Shift+Tab"), ["Ctrl", "Shift", "Tab"]);
        assert_eq!(combo_text("Shift+G"), "Shift+G");
        assert_eq!(combo_text("Escape"), "Esc");
    }

    #[test]
    fn the_usual_keys_work_until_they_are_changed() {
        let map = keymap(&Own::new());
        for (combo, id) in [("Space", "play"), ("N", "next"), ("/", "search"), ("Ctrl+L", "search"), ("Shift+H", "back"), ("Shift+/", "cheats"), ("Ctrl+K", "palette")] {
            assert_eq!(map.get(combo).copied(), Some(id), "{combo}");
        }
        assert_eq!(map.get("X"), None);
    }

    #[test]
    fn a_new_key_replaces_the_old_one_and_is_taken_from_its_owner() {
        let mut own = Own::new();
        // "next" on X: X skips, N does nothing
        assert_eq!(rebind(&mut own, "next", Some("X")), None);
        let map = keymap(&own);
        assert_eq!((map.get("X").copied(), map.get("N")), (Some("next"), None));
        // "previous" on X too: it is taken from "next", which has no key left
        assert_eq!(rebind(&mut own, "prev", Some("X")), Some("Next song"));
        let map = keymap(&own);
        assert_eq!((map.get("X").copied(), map.get("P"), map.get("N")), (Some("prev"), None, None));
        assert_eq!(own.get("next"), Some(&vec![]));
        // one of the two keys of "search" goes to another action: the other one stays
        assert_eq!(rebind(&mut own, "like", Some("/")), Some("Search"));
        let map = keymap(&own);
        assert_eq!((map.get("/").copied(), map.get("Ctrl+L").copied(), map.get("M")), (Some("like"), Some("search"), None));
        // no key at all
        assert_eq!(rebind(&mut own, "play", None), None);
        assert_eq!(keymap(&own).get("Space"), None);
        // the usual key again: the action is no longer kept as changed
        rebind(&mut own, "play", Some("Space"));
        assert!(!own.contains_key("play"));
        rebind(&mut own, "prev", Some("P"));
        rebind(&mut own, "next", Some("N"));
        rebind(&mut own, "like", Some("M"));
        assert_eq!(own.len(), 1, "{own:?}"); // ("search" still lacks its slash)
        assert_eq!(rebind(&mut own, "no-such-action", Some("X")), None);
        assert!(!own.contains_key("no-such-action"));
    }
}
