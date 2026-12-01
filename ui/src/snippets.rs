//! Snippets and custom CSS: small changes to the look, each behind a switch on the
//! Customize page (Spicetify's CSS snippets and its user.css).
//!
//! A built-in snippet is a few lines of CSS written against the app's own class
//! names; two of them carry no CSS and are read by the code that draws the song rows
//! instead. The user can add snippets of their own and one big sheet of custom CSS.
//! Everything the user wrote goes through `css_safe::clean` before it reaches the page.
//!
//! On the page this is two `<style>` elements at the end of `<head>`: `#snippets`
//! (the built-in ones that are on, then the user's) and, last of all, `#user-css`.
//! With nothing switched on, and in safe mode, neither exists.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use gloo_timers::callback::Timeout;
use serde::{Deserialize, Serialize};
use wasm_bindgen::JsCast;
use web_sys::Element;

use crate::app;
use crate::css_safe::{self, MAX_SNIPPET, MAX_USER_CSS, clean};
use crate::customize::{self, switch_row};
use crate::icons::{has_art, icon};
use crate::prefs;
use crate::state::{State, st};
use crate::util::*;
use crate::views::section_head;

pub struct Snippet {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// empty: the snippet is only a flag that Rust code reads (`is_on`)
    pub css: &'static str,
}

/// The snippets that come with the app. Each must also look right in the Spotify
/// look, and none may run an animation forever.
pub const SNIPPETS: &[Snippet] = &[
    Snippet {
        id: "round-covers",
        name: "Round covers",
        desc: "every cover is a circle, like a little record",
        css: ".tmain img, .card-item .cov, .np-cover, .np-cover img, .right-cover, .right-cover img { border-radius: 50%; }",
    },
    // (no CSS here: motion.rs turns the cover while this is on, and style.css makes
    // it round by the class motion.rs gives it)
    Snippet {
        id: "spin-cover",
        name: "Spinning cover",
        desc: "the cover in the side panel is round and turns like a record while music plays",
        css: "",
    },
    Snippet {
        id: "compact-rows",
        name: "Compact rows",
        desc: "lower song rows with smaller covers: more songs on the screen",
        css: ".trow { padding-top: 2px; padding-bottom: 2px; }\n.trow.head { padding-top: 6px; padding-bottom: 6px; }\n.tmain { gap: 10px; }\n.tmain img { width: 32px; height: 32px; }\n.ttext { line-height: 1.15; }",
    },
    // (no CSS: views::row_opts leaves the column out, and the grid closes up by itself)
    Snippet { id: "hide-album", name: "Hide the album column", desc: "song rows without the album", css: "" },
    Snippet { id: "hide-date", name: "Hide the date column", desc: "song rows without \"date added\"", css: "" },
    Snippet {
        id: "no-banner",
        name: "No banner",
        desc: "the home page starts with your playlists",
        css: ".hero { display: none; }",
    },
    Snippet {
        id: "no-ears",
        name: "No cat ears",
        desc: "the panels and the pop-ups lose their ears",
        css: ".ears, .card::before, .card::after { display: none; }",
    },
    Snippet {
        id: "sharp-corners",
        name: "Sharp corners",
        desc: "panels, covers and cards get small square corners",
        css: ":root { --r-sm: 4px; --r-md: 4px; --r-lg: 4px; --r-xl: 4px; }",
    },
    Snippet {
        id: "no-hover-lift",
        name: "No hover lift",
        desc: "cards stay where they are under the pointer",
        css: ".card-item:hover, .tile:hover, .top-result:hover, .cz-card:hover { transform: none; }",
    },
    Snippet {
        id: "flag-progress",
        name: "Pastel flag progress",
        desc: "the time and volume bars fill in blue, pink and white",
        css: ".bar-fill { background: linear-gradient(90deg, #5bcefa, #f5a9b8, #fff, #f5a9b8, #5bcefa) !important; }",
    },
    Snippet {
        id: "thick-seek",
        name: "Thicker seek bar",
        desc: "an easier target for the pointer",
        css: "#seek-bar { height: 11px; border-radius: 11px; }\n#seek-bar .bar-fill { border-radius: 11px; }\n#seek-bar .bar-knob { width: 19px; height: 19px; margin-left: -9px; }\n[data-look=\"spotify\"] #seek-bar { height: 8px; }",
    },
    // (only listed when the picture exists, see `needs_art`; the Spotify look keeps its own knob)
    Snippet {
        id: "seek-knob",
        name: "Drawn seek knob",
        desc: "the knob of the bars is the drawn one",
        css: ":root:not([data-look=\"spotify\"]) .bar-knob { background: url(art/icons/knob.png) center / contain no-repeat; border: 0; border-radius: 0; }",
    },
    Snippet {
        id: "thin-scrollbar",
        name: "Thin scrollbar",
        desc: "a hair of a scrollbar",
        css: "::-webkit-scrollbar { width: 6px; height: 6px; }\n::-webkit-scrollbar-thumb { border-width: 2px; }",
    },
    Snippet {
        id: "hidden-scrollbar",
        name: "Hidden scrollbar",
        desc: "no scrollbar at all (the wheel still scrolls)",
        css: "::-webkit-scrollbar { display: none; }",
    },
    Snippet {
        id: "centered-lyrics",
        name: "Centred lyrics",
        desc: "the lyrics page and the lyrics card, in the middle",
        // (the page is a column of its own width and its lines grow from where they
        // stand: the column and the lines go to the middle too)
        css: ".lyrics-view, .lyrics-lines { text-align: center; }\n.lyrics-view { margin-left: auto; margin-right: auto; }\n.lyrics-view p { margin-left: auto; margin-right: auto; transform-origin: center; }\n.lyrics-view p.interlude { justify-content: center; }",
    },
    Snippet {
        id: "bigger-lyrics",
        name: "Bigger lyrics",
        desc: "larger letters on the lyrics page and the lyrics card",
        // (ten more than the size the lyrics page is set to, so its A+ and A− still work)
        css: ".lyrics-view p { font-size: calc(var(--lyr-size, 34px) + 10px); }\n.lyrics-lines { font-size: 20px; }",
    },
    Snippet {
        id: "hide-lyrics-card",
        name: "Hide the lyrics preview",
        desc: "no lyrics card under the cover on the right",
        css: "#lyrics-card { display: none; }",
    },
    Snippet {
        id: "hide-thumbs",
        name: "Hide playlist thumbnails",
        desc: "the sidebar keeps only its buttons",
        css: "#side-thumbs, .side-sep { display: none; }",
    },
    Snippet {
        id: "hide-friends",
        name: "Hide the friends button",
        desc: "one button less in the top bar",
        css: "#btn-friends { display: none; }",
    },
    // (the update dialog is otherwise only reached from the bell: it comes back
    // while its dot shows that an update waits)
    Snippet {
        id: "hide-bell",
        name: "Hide the bell",
        desc: "it comes back by itself while an update waits",
        css: "#btn-bell:not(:has(.bell-dot:not(.hidden))) { display: none; }",
    },
    Snippet {
        id: "hide-buddy",
        name: "Hide the DJ buddy",
        desc: "no headphones friend in the player bar (DJ X stays on the home page)",
        css: "#btn-panel { display: none; }",
    },
    // (only listed when the picture exists, see `needs_art`)
    Snippet {
        id: "paw-cursor",
        name: "Paw cursor",
        desc: "the pointer is a little paw",
        // (not in the Spotify look: that one has nothing drawn)
        css: ":root:not([data-look=\"spotify\"]) body { cursor: url(art/icons/cursor.png) 0 0, auto; }",
    },
];

/// The second half of the paw cursor (over things that can be pressed), added when
/// its own picture exists too.
const PAW_POINTER_CSS: &str =
    ":root:not([data-look=\"spotify\"]) :is(button, .alink, .trow, .bar, .lyrics-view p, .cz-seed) { cursor: url(art/icons/cursor-pointer.png) 0 0, pointer; }\n:root:not([data-look=\"spotify\"]) .trow.head { cursor: inherit; }";

/// The picture in art/icons a snippet is made of. Without the file the snippet is
/// not listed (and does nothing if it was switched on by a backup).
fn needs_art(id: &str) -> Option<&'static str> {
    match id {
        "paw-cursor" => Some("cursor"),
        "seek-knob" => Some("knob"),
        _ => None,
    }
}

/// The snippets this build can show.
pub fn listed() -> impl Iterator<Item = &'static Snippet> {
    SNIPPETS.iter().filter(|s| needs_art(s.id).is_none_or(has_art))
}

/// A snippet the user wrote (store key "userSnippets" holds them all).
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSnippet {
    pub id: String,
    pub name: String,
    pub css: String,
    pub on: bool,
}

/// How many snippets of their own a user may keep (they live in localStorage).
pub const MAX_USER_SNIPPETS: usize = 30;
/// the longest name of one
pub const MAX_NAME: usize = 40;

/// An id this app would have given to a snippet of the user's.
pub fn own_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The user's snippets. One that was damaged in the store is left out.
pub fn user_snippets() -> Vec<UserSnippet> {
    let list: Vec<UserSnippet> = store_get("userSnippets", Vec::new());
    list.into_iter().filter(|u| own_id(&u.id) && u.css.len() <= MAX_SNIPPET).take(MAX_USER_SNIPPETS).collect()
}

/// Which built-in snippets are on at start (store key "snippets": their ids).
pub fn load() -> HashSet<String> {
    let ids: Vec<String> = store_get("snippets", Vec::new());
    ids.into_iter().filter(|id| SNIPPETS.iter().any(|s| s.id == id)).collect()
}

/// Is the built-in snippet on? For the code that already holds the state (the
/// pages' HTML reads the two that are only flags). Safe mode switches them all off.
pub fn is_on(s: &State, id: &str) -> bool {
    !s.safe_mode && s.snippets_on.contains(id)
}

/// Switches a built-in snippet, remembers the choice and draws the page again
/// (the two flag-only ones change how rows are drawn, not the style sheet).
pub fn set(id: &str, on: bool) {
    if !SNIPPETS.iter().any(|s| s.id == id) {
        return;
    }
    let mut ids: Vec<String> = st(|s| {
        if on {
            s.snippets_on.insert(id.to_string());
        } else {
            s.snippets_on.remove(id);
        }
        s.snippets_on.iter().cloned().collect()
    });
    ids.sort();
    store_set("snippets", &ids);
    apply();
    // (the frames keep their own copy of this switch, like Lite mode's)
    if id == "spin-cover" {
        crate::motion::set_spin(st(|s| is_on(s, id)));
    }
    app::render();
}

// ---------- the two style elements ----------

/// Sets the text of the style element `id`, or takes the element away when there is
/// nothing to say. `#user-css` is always the very last child of <head>, `#snippets`
/// the one before it, so custom CSS wins over a snippet and both over the app's own
/// sheet. The text goes in as text (never as HTML).
fn put_style(id: &str, css: &str) {
    let old = try_el(id);
    if css.trim().is_empty() {
        if let Some(e) = old {
            e.remove();
        }
        return;
    }
    let Some(head) = document().query_selector("head").ok().flatten() else { return };
    let el = match old {
        Some(e) => e,
        None => {
            let Ok(e) = document().create_element("style") else { return };
            e.set_id(id);
            e
        }
    };
    el.set_text_content(Some(css));
    let _ = match try_el("user-css").filter(|_| id != "user-css") {
        Some(user) => head.insert_before(&el, Some(&user)),
        None => head.append_child(&el),
    };
}

/// Makes `<style id="snippets">` say what is switched on: the built-in snippets
/// that have CSS, then the user's own (through the sieve). Called at start and
/// after every switch. Uses `st`: never call it inside an `st` closure.
pub fn apply() {
    let (safe, on) = st(|s| (s.safe_mode, s.snippets_on.clone()));
    let mut css = String::new();
    if !safe {
        for sn in listed().filter(|sn| !sn.css.is_empty() && on.contains(sn.id)) {
            css.push_str(sn.css);
            css.push('\n');
        }
        if on.contains("paw-cursor") && has_art("cursor") && has_art("cursor-pointer") {
            css.push_str(PAW_POINTER_CSS);
            css.push('\n');
        }
    }
    put_style("snippets", &css);
    let own: Vec<String> = if safe { Vec::new() } else { user_snippets().into_iter().filter(|u| u.on).map(|u| clean(&u.css).0).collect() };
    put_user_snippets(&own);
}

/// The user's own snippets, each in a style element of its own (`<style data-usnip>`,
/// after #snippets and before #user-css): one that leaves a bracket or a comment
/// open then spoils itself, and not the snippets after it.
fn put_user_snippets(list: &[String]) {
    let Some(head) = document().query_selector("head").ok().flatten() else { return };
    for old in query_all(&head, "style[data-usnip]") {
        old.remove();
    }
    for css in list.iter().filter(|c| !c.trim().is_empty()) {
        let Ok(e) = document().create_element("style") else { continue };
        let _ = e.set_attribute("data-usnip", "");
        e.set_text_content(Some(css));
        let _ = match try_el("user-css") {
            Some(user) => head.insert_before(&e, Some(&user)),
            None => head.append_child(&e),
        };
    }
}

// ---------- custom CSS (user.css) ----------

thread_local! {
    /// the custom CSS as it is saved (in the app's store, name "usercss")
    static USER_CSS: RefCell<String> = const { RefCell::new(String::new()) };
    /// what the box holds while it differs from the saved text (shown on the page
    /// already, as a preview)
    static CSS_DRAFT: RefCell<Option<String>> = const { RefCell::new(None) };
    /// waits 300 ms after the last key, then shows the typed CSS
    static CSS_TIMER: RefCell<Option<Timeout>> = const { RefCell::new(None) };
    /// how many pieces the sieve took out of the CSS that is on the page now
    static CSS_REMOVED: Cell<usize> = const { Cell::new(0) };
    /// the user's snippet in the editor: (the id of the one being changed, name, CSS)
    static EDIT: RefCell<Option<(Option<String>, String, String)>> = const { RefCell::new(None) };
}

/// The custom CSS the box shows: what was typed, else what is saved.
fn css_now() -> String {
    CSS_DRAFT.with(|d| d.borrow().clone()).unwrap_or_else(|| USER_CSS.with(|c| c.borrow().clone()))
}

/// Puts the custom CSS on the page, through the sieve (not in safe mode, and not a
/// text that is too long). Uses `st`.
fn show_user_css(text: &str) {
    if st(|s| s.safe_mode) || text.len() > MAX_USER_CSS {
        CSS_REMOVED.with(|c| c.set(0));
        return put_style("user-css", "");
    }
    let (css, removed) = clean(text);
    CSS_REMOVED.with(|c| c.set(removed));
    put_style("user-css", &css);
}

/// The line under the box: what the sieve did with the text.
fn css_note(safe: bool, text: &str) -> String {
    if let Err(e) = css_safe::check_size(text, MAX_USER_CSS) {
        return e;
    }
    let unsaved = if CSS_DRAFT.with(|d| d.borrow().is_some()) { " · not saved yet" } else { "" };
    if safe {
        return format!("safe mode: your CSS is kept, but not used until you leave safe mode{unsaved}");
    }
    let removed = match CSS_REMOVED.with(|c| c.get()) {
        0 => "the sanitizer removed nothing".to_string(),
        1 => "the sanitizer removed 1 declaration (it could load something from the internet)".to_string(),
        n => format!("the sanitizer removed {n} declarations (they could load something from the internet)"),
    };
    format!("{removed}{unsaved}")
}

fn update_css_note() {
    if let Some(note) = try_el("cz-css-note") {
        set_text(&note, &css_note(st(|s| s.safe_mode), &css_now()));
    }
}

/// Is the Snippets tab on screen with nobody typing in it?
fn tab_idle() -> bool {
    let typing = document().active_element().is_some_and(|a| matches!(a.tag_name().as_str(), "INPUT" | "TEXTAREA"));
    !typing && st(|s| s.view.name == "customize" && s.view.tab == "snippets")
}

/// Reads the saved custom CSS from the app's store and puts it on the page. Once,
/// at start, after the first draw (the store is a file: asking takes a moment).
pub async fn load_user_css() {
    let text: String = prefs::kv_get("usercss").await;
    USER_CSS.with(|c| c.borrow_mut().clone_from(&text));
    // (someone already typing in the box keeps what they typed)
    if CSS_DRAFT.with(|d| d.borrow().is_none()) {
        show_user_css(&text);
        if tab_idle() {
            app::render();
        } else if let Some(field) = try_el("cz-user-css") {
            // the tab is open and another field is being typed in: only the box is
            // filled in ("save" under a box left empty would delete the saved CSS)
            field.unchecked_into::<web_sys::HtmlTextAreaElement>().set_value(&text);
            update_css_note();
        }
    }
}

/// "save": the text in the box becomes the saved custom CSS.
fn save_user_css() {
    let text = try_el("cz-user-css").map(|t| t.unchecked_into::<web_sys::HtmlTextAreaElement>().value()).unwrap_or_else(css_now);
    if let Err(e) = css_safe::check_size(&text, MAX_USER_CSS) {
        return toast(e);
    }
    // (an empty box deletes the file)
    if text.trim().is_empty() {
        prefs::kv_set("usercss", &());
    } else {
        prefs::kv_set("usercss", &text);
    }
    CSS_TIMER.with(|t| t.borrow_mut().take());
    CSS_DRAFT.with(|d| *d.borrow_mut() = None);
    show_user_css(&text);
    USER_CSS.with(|c| *c.borrow_mut() = text);
    update_css_note();
    toast(match CSS_REMOVED.with(|c| c.get()) {
        0 => "custom CSS saved ♡".to_string(),
        n => format!("custom CSS saved ♡ ({n} removed by the sanitizer)"),
    });
}

// ---------- the user's own snippets ----------

fn save_user_list(list: &[UserSnippet]) -> bool {
    store_set("userSnippets", &list)
}

/// What the snippet editor's two fields say (`None` when it is not on screen).
fn read_editor() -> Option<(String, String)> {
    let name = try_el("cz-usnip-name")?.unchecked_into::<web_sys::HtmlInputElement>().value();
    let css = try_el("cz-usnip-css")?.unchecked_into::<web_sys::HtmlTextAreaElement>().value();
    Some((name, css))
}

/// "save snippet": a new snippet of the user's (switched on), or the changed one.
fn save_user() {
    let Some((name, css)) = read_editor() else { return };
    if css.trim().is_empty() {
        return toast("write some CSS for the snippet first~");
    }
    if let Err(e) = css_safe::check_size(&css, MAX_SNIPPET) {
        return toast(e);
    }
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    let name = if name.is_empty() { "my snippet".to_string() } else { name };
    let editing = EDIT.with(|e| e.borrow().as_ref().and_then(|(id, ..)| id.clone()));
    let mut list = user_snippets();
    match editing.and_then(|id| list.iter().position(|u| u.id == id)) {
        Some(i) => {
            list[i].name = name;
            list[i].css = css.clone();
        }
        None => {
            if list.len() >= MAX_USER_SNIPPETS {
                return toast("that is a lot of snippets: delete one first~");
            }
            // (made here; a number added when two are saved in the same millisecond)
            let stamp = js_sys::Date::now() as u64;
            let id = (0..).map(|n| format!("u{stamp}-{n}")).find(|id| list.iter().all(|u| u.id != *id)).unwrap_or_default();
            list.push(UserSnippet { id, name, css: css.clone(), on: true });
        }
    }
    if !save_user_list(&list) {
        return toast("no room to save that snippet (｡•́︿•̀｡)");
    }
    EDIT.with(|e| *e.borrow_mut() = None);
    apply();
    toast(match clean(&css).1 {
        0 => "snippet saved ♡".to_string(),
        n => format!("snippet saved ♡ ({n} removed by the sanitizer)"),
    });
    customize::redraw();
}

/// A click on one of this tab's controls (`data-cz="action:arg"`).
pub fn click(action: &str, arg: &str) {
    match (action, arg) {
        ("snip", id) => {
            let on = !st(|s| s.snippets_on.contains(id));
            set(id, on);
            customize::glide(&format!("snip:{id}"), on);
        }
        ("usnip-on", id) => {
            let mut list = user_snippets();
            let Some(u) = list.iter_mut().find(|u| u.id == id) else { return };
            u.on = !u.on;
            let on = u.on;
            save_user_list(&list);
            apply();
            customize::redraw();
            customize::glide(&format!("usnip-on:{id}"), on);
        }
        ("usnip-edit", id) => {
            let Some(u) = user_snippets().into_iter().find(|u| u.id == id) else { return };
            EDIT.with(|e| *e.borrow_mut() = Some((Some(u.id), u.name, u.css)));
            customize::redraw();
            if let Some(name) = try_el("cz-usnip-name") {
                let _ = name.unchecked_into::<web_sys::HtmlElement>().focus();
            }
        }
        ("usnip-del", id) => {
            let id = id.to_string();
            spawn(async move {
                let Some(u) = user_snippets().into_iter().find(|u| u.id == id) else { return };
                let title = format!("delete \"{}\"?", u.name);
                if app::ask_name(&title, "", "delete", true, "the snippet and its CSS are gone for good").await.is_none() {
                    return;
                }
                let list: Vec<UserSnippet> = user_snippets().into_iter().filter(|u| u.id != id).collect();
                save_user_list(&list);
                // (the editor lets go of the one that is gone)
                if EDIT.with(|e| e.borrow().as_ref().is_some_and(|(e, ..)| e.as_deref() == Some(id.as_str()))) {
                    EDIT.with(|e| *e.borrow_mut() = None);
                }
                apply();
                toast("snippet deleted");
                customize::redraw();
            });
        }
        ("usnip", "save") => save_user(),
        ("usnip", "cancel") => {
            EDIT.with(|e| *e.borrow_mut() = None);
            customize::redraw();
        }
        ("usercss", "save") => save_user_css(),
        _ => {}
    }
}

/// Something was typed in one of this tab's fields (`el` is the field). Nothing
/// here draws the page again: the cursor would leave the field.
pub fn typed(el: &Element) {
    match el.id().as_str() {
        "cz-user-css" => {
            let text = el.unchecked_ref::<web_sys::HtmlTextAreaElement>().value();
            let same = USER_CSS.with(|c| *c.borrow() == text);
            CSS_DRAFT.with(|d| *d.borrow_mut() = if same { None } else { Some(text) });
            // shown on the page once the typing has rested for 300 ms (the sieve and
            // the browser read the whole text each time)
            let t = Timeout::new(300, || {
                show_user_css(&css_now());
                update_css_note();
            });
            CSS_TIMER.with(|c| *c.borrow_mut() = Some(t));
        }
        "cz-usnip-name" | "cz-usnip-css" => {
            // kept, so the page can be drawn again (a switch above was used) without losing it
            let Some((name, css)) = read_editor() else { return };
            EDIT.with(|e| {
                let mut e = e.borrow_mut();
                let id = e.as_ref().and_then(|(id, ..)| id.clone());
                *e = Some((id, name, css));
            });
        }
        _ => {}
    }
}

// ---------- the Snippets tab ----------

/// What custom CSS can count on: these names stay the same between versions.
const SELECTORS: &[&str] = &[
    "#app", ".panel", ".sidebar", ".main", ".right", ".player", ".topbar", ".trow", ".tname", ".tartist", ".card-item", ".cov", ".hero",
    ".ears", ".ear", ".buddy", "#seek-bar", ".bar-fill", ".bar-knob", ".lyrics-view p", ".lyrics-view p.now", ".menu", ".toast",
];

/// The variables of style.css worth knowing (colours, corners, the font).
const VARIABLES: &[&str] = &[
    "--bg", "--panel", "--panel-solid", "--cream", "--plum", "--plum-2", "--plum-soft", "--pink", "--pink-2", "--pink-soft", "--pink-text",
    "--line", "--line-strong", "--blue", "--r-sm … --r-xl", "--font", "--banner",
];

fn code_list(names: &[&str]) -> String {
    names.iter().map(|n| format!("<code>{}</code>", esc(n))).collect()
}

/// One of the user's snippets: its switch, and edit / delete beside it.
fn user_row(u: &UserSnippet) -> String {
    // (the first line of its CSS says what it is)
    let first: String = u.css.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(70).collect();
    format!(
        r#"<div class="cz-usnip">{row}
      <button class="icon-btn" data-cz="usnip-edit:{id}" data-tip="edit this snippet" aria-label="edit {name}">{pen}</button>
      <button class="icon-btn" data-cz="usnip-del:{id}" data-tip="delete this snippet" aria-label="delete {name}">{bin}</button>
    </div>"#,
        row = switch_row(&format!("usnip-on:{}", u.id), u.on, "", &u.name, &first),
        id = esc(&u.id),
        name = esc(&u.name),
        pen = icon("pen"),
        bin = icon("delete"),
    )
}

/// The tab: the built-in snippets, the user's own with their editor, custom CSS.
/// (Called while the page's HTML is built inside `st`: it only looks at `s`.)
pub fn tab_html(s: &State) -> String {
    let rows: String = listed().map(|sn| switch_row(&format!("snip:{}", sn.id), s.snippets_on.contains(sn.id), "", sn.name, sn.desc)).collect();
    let mine = user_snippets();
    let own = if mine.is_empty() {
        r#"<p class="cz-hint">none yet: write one below, it gets a switch of its own</p>"#.to_string()
    } else {
        format!(r#"<div class="cz-list">{}</div>"#, mine.iter().map(user_row).collect::<String>())
    };
    let (editing, name, css) = EDIT.with(|e| e.borrow().clone()).unwrap_or_default();
    let cancel = if editing.is_some() { r#"<button class="chip" data-cz="usnip:cancel">cancel</button>"# } else { "" };
    let user_css = css_now();
    // (each <textarea> is followed by a line break: HTML drops the first one of a
    // text box, which would otherwise be the first one of the user's own text)
    format!(
        r#"{head}<div class="cz-list cz-two">{rows}</div>
    {own_head}{own}
    <div class="cz-form">
      <label class="field">{what}
        <input type="text" id="cz-usnip-name" placeholder="e.g. hot pink titles" maxlength="{MAX_NAME}" value="{name}" spellcheck="false" autocomplete="off">
      </label>
      <label class="field">its CSS
        <textarea id="cz-usnip-css" rows="5" spellcheck="false" autocomplete="off" placeholder=".tname {{ color: hotpink; }}">
{css}</textarea>
      </label>
      <div class="custom-actions">{cancel}<button class="pink-btn" data-cz="usnip:save">{save}</button></div>
    </div>
    {css_head}<div class="cz-form">
      <label class="field">your own style sheet, on top of everything else
        <textarea id="cz-user-css" class="cz-css" rows="14" spellcheck="false" autocomplete="off" placeholder="/* shown on the app as you type */&#10;.tname {{ color: teal; }}">
{user_css}</textarea>
      </label>
      <div class="custom-actions"><span class="cz-note-line" id="cz-css-note">{note}</span><button class="pink-btn" data-cz="usercss:save">save</button></div>
      <p class="cz-hint">@keyframes that run forever make the app redraw 240 times a second; one-shot transitions are fine</p>
      <p class="cz-hint">if the app becomes unusable, Ctrl+Shift+U (safe mode) switches all of this off</p>
      <p class="cz-hint">pictures only from inside the CSS (url(data:image/...)) or from the app's art folder (url(art/...)): anything that would load from the internet is removed</p>
      <p class="cz-hint">names that stay the same between versions:</p>
      <div class="cz-codes">{selectors}</div>
      <p class="cz-hint">and the variables:</p>
      <div class="cz-codes">{variables}</div>
    </div>"#,
        head = section_head("Snippets"),
        own_head = section_head("Your snippets"),
        what = if editing.is_some() { "change the snippet: its name" } else { "new snippet: its name" },
        name = esc(&name),
        css = esc(&css),
        save = if editing.is_some() { "save changes" } else { "save snippet" },
        css_head = section_head("Custom CSS (user.css)"),
        user_css = esc(&user_css),
        note = esc(&css_note(s.safe_mode, &user_css)),
        selectors = code_list(SELECTORS),
        variables = code_list(VARIABLES),
    )
}

/// For "Copy debug info": the ids of the built-in snippets that are on, and how
/// many of the user's own are.
pub fn summary() -> String {
    let mut ids: Vec<String> = st(|s| s.snippets_on.iter().cloned().collect());
    ids.sort();
    let own = user_snippets().iter().filter(|u| u.on).count();
    let mut out = if ids.is_empty() { "none".to_string() } else { ids.join(", ") };
    if own > 0 {
        out.push_str(&format!(" (+{own} of my own)"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_snippets_are_clean_and_named_once() {
        let mut ids = HashSet::new();
        for sn in SNIPPETS {
            assert!(ids.insert(sn.id), "{} twice", sn.id);
            // nothing in a built-in snippet would be stopped by the sieve the user's CSS goes through
            assert_eq!(clean(sn.css), (sn.css.to_string(), 0), "{}", sn.id);
            assert!(!sn.css.contains("infinite"), "{}: no endless animations", sn.id);
        }
        assert_eq!(clean(PAW_POINTER_CSS), (PAW_POINTER_CSS.to_string(), 0));
        // the two that the row code reads carry no CSS
        for id in ["hide-album", "hide-date"] {
            assert!(SNIPPETS.iter().any(|s| s.id == id && s.css.is_empty()), "{id}");
        }
    }
}
