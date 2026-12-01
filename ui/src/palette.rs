//! The command palette (Ctrl+K, Spicetify's Power Bar): one field that finds a
//! playlist, a page, an action, a switch, a look or a sleep timer by a few letters
//! of its name. Enter does it.
//!
//! The list of what can be found is made when the palette opens and let go when it
//! closes; nothing is kept in between.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{Element, Event, HtmlElement, KeyboardEvent};

use crate::app;
use crate::icons::icon;
use crate::keys;
use crate::state::st;
use crate::util::*;

/// How many rows the palette shows.
const MAX_ROWS: usize = 12;

/// One thing the palette can find.
struct Entry {
    icon: &'static str,
    label: String,
    /// what it is, or its key: the small print at the end of its row
    kind: String,
    run: Rc<dyn Fn()>,
}

thread_local! {
    static ENTRIES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    /// which entries the rows show now, and which row Enter runs
    static ROWS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static PICK: Cell<usize> = const { Cell::new(0) };
    /// what had the keyboard before the palette opened: it gets it back
    static BEFORE: RefCell<Option<HtmlElement>> = const { RefCell::new(None) };
}

// ---------- finding ----------

/// How well `text` answers the typed `query`, or `None` when it does not: the
/// query's letters must all be in the text, in their order (case does not matter,
/// spaces in the query are skipped). The whole query in one piece counts most, then
/// letters that start a word and letters that follow each other; a shorter text
/// wins over a longer one.
pub fn score(query: &str, text: &str) -> Option<i32> {
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let typed = query.trim().to_lowercase();
    let letters: Vec<char> = typed.chars().filter(|c| !c.is_whitespace()).collect();
    if letters.is_empty() {
        return Some(0);
    }
    let word_start = |i: usize| i == 0 || !text[i - 1].is_alphanumeric();
    let mut total = -(text.len() as i32);
    // in one piece: at the very start, at the start of a word, anywhere
    let piece: Vec<char> = typed.chars().collect();
    if let Some(at) = text.windows(piece.len()).position(|w| w == piece.as_slice()) {
        return Some(total + if at == 0 { 300 } else if word_start(at) { 200 } else { 120 });
    }
    // spread out: every letter counts, more at the start of a word or right after
    // the letter before it
    let (mut at, mut last) = (0, None);
    for c in letters {
        let i = at + text[at..].iter().position(|t| *t == c)?;
        total += 1;
        if word_start(i) {
            total += 8;
        }
        if i > 0 && last == Some(i - 1) {
            total += 5;
        }
        last = Some(i);
        at = i + 1;
    }
    Some(total)
}

/// The rows for a query: the best `MAX_ROWS` of `labels`, best first (equal ones
/// stay in the order they are listed).
fn best<'a>(query: &str, labels: impl Iterator<Item = &'a str>) -> Vec<usize> {
    let mut found: Vec<(usize, i32)> = labels.enumerate().filter_map(|(i, l)| Some((i, score(query, l)?))).collect();
    found.sort_by_key(|(_, s)| std::cmp::Reverse(*s));
    found.into_iter().take(MAX_ROWS).map(|(i, _)| i).collect()
}

// ---------- what can be found ----------

fn entry(list: &mut Vec<Entry>, icon: &'static str, label: impl Into<String>, kind: impl Into<String>, run: impl Fn() + 'static) {
    list.push(Entry { icon, label: label.into(), kind: kind.into(), run: Rc::new(run) });
}

fn open_page(name: &'static str) {
    let v = st(|s| s.new_view(name));
    app::go(v, true);
}

/// Everything the palette offers, made from what the app knows right now.
fn entries() -> Vec<Entry> {
    use crate::ext;
    use crate::theme;
    // what the state knows, copied out in one go
    let (playlists, pages, cards, exts, safe, sleeping) = st(|s| {
        let playlists: Vec<(String, String)> = s.playlists.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
        // the artists that are followed and the albums that are saved, as far as their
        // names are known (from searches and the history)
        let mut cards: Vec<(String, String, bool)> = s
            .cards
            .values()
            .filter(|c| s.followed.contains(&c.uri) || s.saved_albums.contains(&c.uri))
            .map(|c| (c.uri.clone(), c.name.clone(), c.kind == "artist"))
            .collect();
        cards.sort_by(|a, b| a.1.cmp(&b.1));
        let exts: Vec<(&'static ext::Ext, bool)> = ext::EXTS.iter().map(|e| (e, ext::is_on(s, e.id))).collect();
        let sleeping = s.sleep.until > 0.0 || s.sleep.end_of_track.is_some();
        (playlists, crate::pages::offered(s), cards, exts, s.safe_mode, sleeping)
    });
    let mut list = Vec::new();
    for (id, name) in playlists {
        entry(&mut list, "disc", name, "playlist", move || app::open_playlist_by_id(&id));
    }
    entry(&mut list, "home", "Home", "page", app::go_home);
    entry(&mut list, "library", "Your Library", "page", || open_page("library"));
    entry(&mut list, "heart", "Liked Songs", "page", app::open_liked);
    entry(&mut list, "bookmark", "Queue", "page", app::open_queue);
    entry(&mut list, "pie", "Recently played", "page", app::open_recent);
    entry(&mut list, "mic", "Lyrics", "page", || open_page("lyrics"));
    let customize = if crate::icons::plain() { "Customize" } else { "Femboy Workspace" };
    for (tab, label, ico) in crate::customize::TABS {
        entry(&mut list, ico, format!("{customize}: {label}"), "page", move || app::open_customize_tab(tab));
    }
    for p in pages {
        entry(&mut list, p.icon, p.title, "page", move || crate::pages::open(p.id));
    }
    for (uri, name, artist) in cards {
        entry(&mut list, if artist { "user" } else { "disc" }, name, if artist { "artist" } else { "album" }, move || app::open_card(uri.clone()));
    }
    // (not the palette's own key, nor the one that closes it: both mean nothing in here)
    let own = keys::own();
    for a in keys::ACTIONS.iter().filter(|a| !matches!(a.id, "palette" | "close")) {
        let key = keys::combos(&own, a).first().map(|c| keys::combo_text(c)).unwrap_or_default();
        entry(&mut list, "shortcuts", a.label, key, a.run);
    }
    for (e, on) in exts {
        let label = format!("turn {} {}", if on { "off" } else { "on" }, e.name);
        entry(&mut list, "extensions", label, "extension", move || {
            ext::set(e.id, !on);
            toast(format!("{}: {}", e.name, if on { "off" } else { "on" }));
        });
    }
    for (id, name) in [("light", "Light"), ("dark", "Dark"), ("auto", "Same as Windows"), ("spotify", "Spotify (for normies)")] {
        entry(&mut list, "palette", format!("theme: {name}"), "look", move || theme::set(id));
    }
    // (the user's own palettes are off in safe mode)
    let mine = if safe { Vec::new() } else { theme::user_palettes() };
    for p in theme::builtins().into_iter().chain(mine) {
        entry(&mut list, "palette", format!("theme: {}", p.name), "palette", move || theme::set_palette(&p.id));
    }
    for min in [5u32, 10, 15, 30, 45, 60] {
        let label = if min == 60 { "sleep timer: 1 hour".to_string() } else { format!("sleep timer: {min} minutes") };
        entry(&mut list, "timer", label, "timer", move || app::set_sleep(Some(min)));
    }
    entry(&mut list, "timer", "sleep timer: end of song", "timer", || app::set_sleep(None));
    if sleeping {
        entry(&mut list, "timer", "sleep timer: off", "timer", || {
            app::clear_sleep();
            toast("sleep timer off");
        });
    }
    list
}

// ---------- the palette on screen ----------

fn is_open() -> bool {
    !has_class(&el("palette"), "hidden")
}

/// Marks the row Enter runs.
fn mark_pick() {
    let pick = PICK.with(|p| p.get());
    for (n, row) in query_all(&el("palette-list"), ".pal-row").iter().enumerate() {
        toggle(row, "pick", n == pick);
    }
}

/// Draws the rows for what is typed.
fn draw() {
    let query = input("palette-input").value();
    // (what is typed is looked for in the label as it is shown, and in its English)
    let texts: Vec<String> = ENTRIES.with(|e| {
        e.borrow()
            .iter()
            .map(|x| {
                let said = crate::lang::say(&x.label);
                if said == x.label { said } else { format!("{said} {}", x.label) }
            })
            .collect()
    });
    let rows = best(&query, texts.iter().map(String::as_str));
    let html: String = ENTRIES.with(|e| {
        let e = e.borrow();
        rows.iter()
            .enumerate()
            .map(|(n, i)| {
                let x = &e[*i];
                format!(
                    r#"<button class="pal-row" data-row="{n}" tabindex="-1">{}<span class="pal-label{}">{}</span><span class="pal-kind">{}</span></button>"#,
                    icon(x.icon),
                    // (a name the user owns is never translated: lang.rs)
                    if matches!(x.kind.as_str(), "playlist" | "artist" | "album") { " mi-raw" } else { "" },
                    esc(&x.label),
                    esc(&x.kind),
                )
            })
            .collect()
    });
    let html = if rows.is_empty() {
        format!(r#"<div class="pal-none">nothing here is called that: Enter searches Spotify for "{}"</div>"#, esc(query.trim()))
    } else {
        html
    };
    el("palette-list").set_inner_html(&html);
    ROWS.with(|r| *r.borrow_mut() = rows);
    PICK.with(|p| p.set(0));
    mark_pick();
}

/// Runs the entry of row `n` (the palette closes first: what runs may open a
/// dialog or move the keyboard somewhere).
fn run_row(n: usize) {
    let Some(i) = ROWS.with(|r| r.borrow().get(n).copied()) else { return };
    let Some(run) = ENTRIES.with(|e| e.borrow().get(i).map(|x| x.run.clone())) else { return };
    close();
    run();
}

/// Ctrl+K: opens the palette (or closes it when it is open).
pub fn open() {
    if is_open() {
        return close();
    }
    // (the mini player and the lyrics strip have no room for it: it would be open
    // without being seen, and keep the keys to itself)
    if st(|s| s.small()) {
        return;
    }
    let list = entries();
    ENTRIES.with(|e| *e.borrow_mut() = list);
    let before = document().active_element().and_then(|a| a.dyn_into::<HtmlElement>().ok());
    BEFORE.with(|b| *b.borrow_mut() = before);
    let field = input("palette-input");
    field.set_value("");
    draw();
    remove_class(&el("palette"), "hidden");
    let _ = field.focus();
}

pub fn close() {
    if !is_open() {
        return;
    }
    add_class(&el("palette"), "hidden");
    el("palette-list").set_inner_html("");
    ENTRIES.with(|e| e.borrow_mut().clear());
    ROWS.with(|r| r.borrow_mut().clear());
    // (the hidden field lets go of the keyboard at once, not a frame later: the
    // next key is not typed into it)
    let _ = html_el("palette-input").blur();
    if let Some(before) = BEFORE.with(|b| b.borrow_mut().take()).filter(|b| b.is_connected()) {
        let _ = before.focus();
    }
}

fn on(target: &web_sys::EventTarget, event: &str, f: impl FnMut(Event) + 'static) {
    let c = Closure::<dyn FnMut(Event)>::new(f);
    let _ = target.add_event_listener_with_callback(event, c.as_ref().unchecked_ref());
    c.forget();
}

fn row_of(e: &Event) -> Option<usize> {
    let row: Element = event_element(e).and_then(|t| closest(&t, "[data-row]"))?;
    attr(&row, "data-row")?.parse().ok()
}

pub fn setup() {
    let field = el("palette-input");
    on(&field, "input", |_| draw());
    // the keys of the list, by their place on the keyboard (Escape and the palette's
    // own key are the app's key handler's: events::bind_keys)
    on(&field, "keydown", |e| {
        let k: &KeyboardEvent = e.unchecked_ref();
        let rows = ROWS.with(|r| r.borrow().len());
        match k.code().as_str() {
            "ArrowDown" | "ArrowUp" => {
                e.prevent_default();
                if rows > 0 {
                    let step = if k.code() == "ArrowDown" { 1 } else { rows - 1 };
                    PICK.with(|p| p.set((p.get() + step) % rows));
                    mark_pick();
                }
            }
            "Enter" | "NumpadEnter" => {
                e.prevent_default();
                // (what runs may wait for keys of its own, as the hint keys do: this
                // Enter is not one of them)
                e.stop_propagation();
                if k.repeat() {
                    return;
                }
                if rows > 0 {
                    return run_row(PICK.with(|p| p.get()));
                }
                // nothing is called that: it is a search
                let query = input("palette-input").value().trim().to_string();
                if query.chars().count() >= 2 {
                    close();
                    input("search").set_value(&query);
                    app::do_search(query);
                }
            }
            // (the keyboard stays in the field: there is nothing else to walk to)
            "Tab" => e.prevent_default(),
            _ => {}
        }
    });
    let list = el("palette-list");
    on(&list, "click", |e| {
        if let Some(n) = row_of(&e) {
            run_row(n);
        }
    });
    on(&list, "mouseover", |e| {
        if let Some(n) = row_of(&e) {
            PICK.with(|p| p.set(n));
            mark_pick();
        }
    });
    // a click beside the card closes it
    on(&el("palette"), "click", |e| {
        if event_element(&e).is_some_and(|t| t.id() == "palette") {
            close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const LABELS: [&str; 8] = [
        "Boykisser Mix",
        "Meme Mix",
        "night drive ✧",
        "turn on Skip explicit songs",
        "theme: Goth Pink",
        "theme: Blueberry",
        "Scroll a page down",
        "sleep timer: 5 minutes",
    ];

    fn first(query: &str) -> Option<&'static str> {
        best(query, LABELS.into_iter()).first().map(|i| LABELS[*i])
    }

    #[test]
    fn letters_in_their_order_find_a_name() {
        assert_eq!(first("boyk"), Some("Boykisser Mix"));
        assert_eq!(first("bmix"), Some("Boykisser Mix"));
        assert_eq!(first("turn on skip explicit"), Some("turn on Skip explicit songs"));
        assert_eq!(first("theme: goth"), Some("theme: Goth Pink"));
        assert_eq!(first("blue"), Some("theme: Blueberry"));
        assert_eq!(first("ND"), Some("night drive ✧"));
        assert_eq!(first("zzz"), None);
        assert_eq!(score("xim", "Meme Mix"), None);
    }

    #[test]
    fn the_better_match_comes_first() {
        // the start of the name beats the start of a later word, which beats the middle of one
        assert!(score("me", "Meme Mix") > score("me", "theme: Blueberry"));
        assert!(score("mix", "Meme Mix") > score("mix", "a remix"));
        // letters that follow each other beat letters spread out
        assert!(score("page", "Scroll a page down") > score("page", "pink a guest"));
        // of two equal matches the shorter name wins
        assert!(score("mix", "Meme Mix") > score("mix", "Boykisser Mix"));
        // nothing typed: everything, in the order it is listed
        assert_eq!(best("", LABELS.into_iter()), [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(best("  ", ["b", "a"].into_iter()), [0, 1]);
    }

    #[test]
    fn no_more_rows_than_fit() {
        let many: Vec<String> = (0..40).map(|i| format!("playlist {i}")).collect();
        assert_eq!(best("play", many.iter().map(String::as_str)).len(), MAX_ROWS);
    }
}
