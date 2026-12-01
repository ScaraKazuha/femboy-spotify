//! The pink pop-up menus: a song's "•••" / right click, a list's "•••", sorting,
//! the theme and app menus. They work with the mouse and with the keyboard (the
//! arrows, Enter and Escape: `key`).

use std::cell::RefCell;
use std::rc::Rc;

use gloo_timers::callback::Timeout;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{Element, HtmlElement, KeyboardEvent};

use crate::app;
use crate::bridge;
use crate::icons::{hydrate, icon, icon_cls};
use crate::state::st;
use crate::types::TrackItem;
use crate::util::*;
use crate::views::SORTS;

type Run = Rc<dyn Fn()>;
type Sub = Rc<dyn Fn() -> Vec<Item>>;

#[derive(Clone)]
pub enum Item {
    Sep,
    Entry(Entry),
}

#[derive(Clone, Default)]
pub struct Entry {
    pub icon: String,
    /// a drawn picture from art/icons (instead of a line icon)
    pub art: String,
    pub label: String,
    /// what the pink tooltip says when the pointer rests on the entry
    pub tip: String,
    pub on: bool,
    pub disabled: bool,
    /// the label is a name the user owns (a playlist, an artist, a palette): it is
    /// never translated (lang.rs)
    pub raw: bool,
    pub run: Option<Run>,
    pub sub: Option<Sub>,
}

/// a menu entry that runs `f`
pub fn item(icon: &str, label: impl Into<String>, f: impl Fn() + 'static) -> Item {
    Item::Entry(Entry { icon: icon.into(), label: label.into(), run: Some(Rc::new(f)), ..Default::default() })
}

/// an entry that opens a sub-menu
pub fn sub(icon: &str, label: impl Into<String>, f: impl Fn() -> Vec<Item> + 'static) -> Item {
    Item::Entry(Entry { icon: icon.into(), label: label.into(), sub: Some(Rc::new(f)), ..Default::default() })
}

pub fn disabled(icon: &str, label: impl Into<String>) -> Item {
    Item::Entry(Entry { icon: icon.into(), label: label.into(), disabled: true, ..Default::default() })
}

/// the same entry, ticked when `on`
pub fn with_on(it: Item, on: bool) -> Item {
    match it {
        Item::Entry(mut e) => {
            e.on = on;
            Item::Entry(e)
        }
        s => s,
    }
}

/// the same entry, its label marked as a name (see `Entry::raw`)
pub fn named(it: Item) -> Item {
    match it {
        Item::Entry(mut e) => {
            e.raw = true;
            Item::Entry(e)
        }
        s => s,
    }
}

/// the same entry, with a tooltip
pub fn with_tip(it: Item, tip: &str) -> Item {
    match it {
        Item::Entry(mut e) => {
            e.tip = tip.into();
            Item::Entry(e)
        }
        s => s,
    }
}

thread_local! {
    static MENU: RefCell<Option<(Element, Element)>> = const { RefCell::new(None) };
    static ITEMS: RefCell<Vec<Item>> = const { RefCell::new(Vec::new()) };
    static SUB_ITEMS: RefCell<Vec<Item>> = const { RefCell::new(Vec::new()) };
    static OWNER: RefCell<Option<Element>> = const { RefCell::new(None) };
    /// the entry of the main menu whose sub-menu is open
    static SUB_PARENT: RefCell<Option<Element>> = const { RefCell::new(None) };
    /// waits a moment before the pointer on another entry switches the sub-menu
    static SUB_TIMER: RefCell<Option<Timeout>> = const { RefCell::new(None) };
    /// what had the keyboard before the menu opened: it gets it back
    static BEFORE: RefCell<Option<HtmlElement>> = const { RefCell::new(None) };
}

/// How long the pointer may rest on another entry before the open sub-menu gives
/// way: long enough to cross the entries in between on a slanted way into it.
const SUB_DELAY_MS: u32 = 180;

fn menu_el() -> Element {
    MENU.with(|m| m.borrow().as_ref().map(|x| x.0.clone())).expect("menu not set up")
}

fn sub_el() -> Element {
    MENU.with(|m| m.borrow().as_ref().map(|x| x.1.clone())).expect("menu not set up")
}

/// Is a menu on screen? Then the keys belong to it (`key`).
pub fn is_open() -> bool {
    MENU.with(|m| m.borrow().as_ref().is_some_and(|x| !has_class(&x.0, "hidden")))
}

fn close_sub() {
    SUB_TIMER.with(|t| t.borrow_mut().take());
    add_class(&sub_el(), "hidden");
    if let Some(parent) = SUB_PARENT.with(|p| p.borrow_mut().take()) {
        remove_class(&parent, "sub-open");
    }
}

pub fn close() {
    if !is_open() {
        return;
    }
    // (asked before the menu is hidden: a hidden entry no longer has the keyboard)
    let inside = document().active_element().is_some_and(|a| closest(&a, ".menu").is_some());
    close_sub();
    add_class(&menu_el(), "hidden");
    if let Some(o) = OWNER.with(|o| o.borrow_mut().take()) {
        remove_class(&o, "menu-open");
    }
    // the keyboard goes back to where it was, unless it has moved on by itself
    let before = BEFORE.with(|b| b.borrow_mut().take());
    if let Some(before) = before.filter(|b| inside && b.is_connected()) {
        let _ = before.focus();
    }
}

fn menu_html(items: &[Item]) -> String {
    // a menu where no entry has a picture does not keep a column free for them
    let pictures = items.iter().any(|it| matches!(it, Item::Entry(e) if !e.icon.is_empty() || !e.art.is_empty()));
    items
        .iter()
        .enumerate()
        .map(|(i, it)| match it {
            Item::Sep => r#"<div class="menu-sep"></div>"#.to_string(),
            Item::Entry(e) => {
                let pic = if !e.art.is_empty() && crate::icons::plain() {
                    // Spotify theme: its own marks for liked / not liked
                    icon(if e.art == "unlike" { "check-circle" } else { "plus-circle" })
                } else if !e.art.is_empty() {
                    format!(r#"<img class="ico art" src="art/icons/{}.png" alt="" draggable="false">"#, e.art)
                } else if !e.icon.is_empty() {
                    icon(&e.icon)
                } else if pictures {
                    r#"<span class="ico"></span>"#.into()
                } else {
                    String::new()
                };
                format!(
                    r#"<button class="menu-item {} {}" data-mi="{i}" {}{}>
      {pic}<span class="mi-label{}">{}</span>{}{}</button>"#,
                    if e.sub.is_some() { "has-sub" } else { "" },
                    if e.on { "on" } else { "" },
                    if e.disabled { "disabled" } else { "" },
                    if e.tip.is_empty() { String::new() } else { format!(r#" data-tip="{}""#, esc(&e.tip)) },
                    if e.raw { " mi-raw" } else { "" },
                    esc(&e.label),
                    // the chosen one of a set (the theme, the sort order) is ticked
                    if e.on { icon_cls("check", "mi-check") } else { String::new() },
                    if e.sub.is_some() { icon_cls("chevron-right", "mi-arrow") } else { String::new() },
                )
            }
        })
        .collect()
}

/// Places a menu with a top corner at (x, y), kept inside the window: its left
/// corner, or its right one when `from_right` (the menu is as wide as its entries
/// make it, so it is measured first). `flip_x`: where its right edge goes instead
/// when it does not fit to the right of x.
fn place(m: &Element, x: f64, y: f64, mut from_right: bool, flip_x: Option<f64>) {
    set_style(m, "left", "0px");
    set_style(m, "top", "0px");
    remove_class(m, "hidden");
    let h: &HtmlElement = m.unchecked_ref();
    let w = f64::from(h.offset_width());
    let hh = f64::from(h.offset_height());
    let mut left = if from_right { x - w } else { x };
    if left + w > inner_width() - 8.0 {
        left = match flip_x {
            Some(f) => {
                from_right = true;
                f - w
            }
            None => inner_width() - w - 8.0,
        };
    }
    let top = y.min(inner_height() - hh - 8.0).max(8.0);
    set_style(m, "left", &format!("{}px", left.max(8.0)));
    set_style(m, "top", &format!("{top}px"));
    // it pops out of the corner it hangs on
    let origin = format!("{} {}", if top < y - 1.0 { "center" } else { "top" }, if from_right { "right" } else { "left" });
    set_style(m, "transform-origin", &origin);
}

fn pop_in(m: &Element) {
    remove_class(m, "open");
    let _ = m.unchecked_ref::<HtmlElement>().offset_width();
    add_class(m, "open");
}

pub enum At {
    Point(f64, f64),
    /// below an element, right-aligned with it
    Under(Element),
}

/// The entries of a menu that can be chosen, top to bottom.
fn enabled(m: &Element) -> Vec<Element> {
    query_all(m, ".menu-item:not(:disabled)")
}

fn focus(entry: &Element) {
    let _ = entry.unchecked_ref::<HtmlElement>().focus();
}

/// The keyboard starts on a menu's first entry.
fn focus_first(m: &Element) {
    if let Some(first) = enabled(m).first() {
        focus(first);
    }
}

pub fn show(items: Vec<Item>, at: At, owner: Option<Element>) {
    close();
    // the mini player and the lyrics strip are 124 px high: no menu fits in there
    if st(|s| s.small()) {
        return;
    }
    let before = document().active_element().and_then(|a| a.dyn_into::<HtmlElement>().ok());
    BEFORE.with(|b| *b.borrow_mut() = before);
    let m = menu_el();
    m.set_inner_html(&menu_html(&items));
    hydrate(&m);
    ITEMS.with(|i| *i.borrow_mut() = items);
    if let Some(o) = &owner {
        add_class(o, "menu-open");
    }
    OWNER.with(|o| *o.borrow_mut() = owner);
    match at {
        At::Under(e) => {
            let r = e.get_bounding_client_rect();
            place(&m, r.right(), r.bottom() + 6.0, true, None);
        }
        At::Point(x, y) => place(&m, x, y, false, None),
    }
    pop_in(&m);
    focus_first(&m);
}

fn open_sub(btn: &Element, items: Vec<Item>) {
    close_sub();
    let s = sub_el();
    s.set_inner_html(&menu_html(&items));
    hydrate(&s);
    SUB_ITEMS.with(|i| *i.borrow_mut() = items);
    add_class(btn, "sub-open");
    SUB_PARENT.with(|p| *p.borrow_mut() = Some(btn.clone()));
    let r = btn.get_bounding_client_rect();
    place(&s, r.right() + 4.0, r.top() - 6.0, false, Some(r.left() - 4.0));
    pop_in(&s);
}

/// Opens the sub-menu of the main menu's entry `btn`, or closes the open one when
/// that entry has none.
fn switch_sub(btn: &Element) {
    match item_at(&ITEMS, btn) {
        Some(Item::Entry(Entry { sub: Some(s), disabled: false, .. })) => open_sub(btn, s()),
        _ => close_sub(),
    }
}

/// The pointer is on the main menu's entry `btn`.
fn hovered(btn: Element) {
    // the keyboard follows the pointer: the arrows go on from here
    focus(&btn);
    let open = SUB_PARENT.with(|p| p.borrow().clone());
    if open.as_ref() == Some(&btn) {
        // back on the entry whose sub-menu is open: it stays
        SUB_TIMER.with(|t| t.borrow_mut().take());
    } else if open.is_none() {
        switch_sub(&btn);
    } else {
        // a sub-menu is open and the pointer is on another entry. It may only be
        // crossing it on a slanted way into the sub-menu: that one stays for a
        // moment (the wait is called off when the pointer gets there)
        let timer = Timeout::new(SUB_DELAY_MS, move || switch_sub(&btn));
        SUB_TIMER.with(|t| *t.borrow_mut() = Some(timer));
    }
}

/// A key while a menu is open, by its place on the keyboard: the arrows walk the
/// entries (and open or leave a sub-menu), Enter chooses, Escape closes. No other
/// key does anything meanwhile (events::bind_keys hands every key here).
pub fn key(k: &KeyboardEvent) {
    let (m, s) = (menu_el(), sub_el());
    let active = document().active_element();
    let in_sub = active.as_ref().is_some_and(|a| s.contains(Some(a.as_ref())));
    let list = if in_sub { &s } else { &m };
    let current = active.filter(|a| list.contains(Some(a.as_ref()))).and_then(|a| closest(&a, "[data-mi]"));
    let code = k.code();
    // (in Hebrew a sub-menu opens to the left: the two arrows change places)
    let code = match code.as_str() {
        "ArrowRight" if crate::lang::rtl() => "ArrowLeft".to_string(),
        "ArrowLeft" if crate::lang::rtl() => "ArrowRight".to_string(),
        _ => code,
    };
    match code.as_str() {
        "ArrowDown" | "ArrowUp" => {
            let entries = enabled(list);
            let n = entries.len();
            let at = current.and_then(|c| entries.iter().position(|e| *e == c));
            let next = match (at, code == "ArrowDown") {
                (Some(i), true) => i + 1,
                (Some(i), false) => i + n - 1,
                (None, true) => 0,
                (None, false) => n.saturating_sub(1),
            };
            if n > 0 {
                focus(&entries[next % n]);
            }
            // (walking on in the main menu leaves the sub-menu that was open)
            if !in_sub {
                close_sub();
            }
        }
        "ArrowRight" | "Enter" | "NumpadEnter" => {
            if let Some(c) = current {
                let it = item_at(if in_sub { &SUB_ITEMS } else { &ITEMS }, &c);
                let has_sub = matches!(&it, Some(Item::Entry(e)) if e.sub.is_some() && !e.disabled);
                if has_sub {
                    run_item(it, &c);
                    focus_first(&s);
                } else if code != "ArrowRight" {
                    // (the right arrow only opens sub-menus: it never runs an entry)
                    run_item(it, &c);
                }
            }
        }
        "ArrowLeft" => {
            // (a sub-menu with nothing to choose in it never had the keyboard)
            let parent = SUB_PARENT.with(|p| p.borrow().clone());
            close_sub();
            if let Some(parent) = parent.filter(|_| in_sub) {
                focus(&parent);
            }
        }
        "Escape" => close(),
        // (the keyboard stays in the menu)
        "Tab" => {}
        // Space presses the entry that has the keyboard, by itself
        _ => return,
    }
    k.prevent_default();
}

fn run_item(it: Option<Item>, btn: &Element) {
    let Some(Item::Entry(e)) = it else { return };
    if e.disabled {
        return;
    }
    if let Some(s) = e.sub {
        return open_sub(btn, s());
    }
    close();
    if let Some(r) = e.run {
        r();
    }
}

fn item_at(list: &'static std::thread::LocalKey<RefCell<Vec<Item>>>, btn: &Element) -> Option<Item> {
    let i: usize = attr(btn, "data-mi")?.parse().ok()?;
    list.with(|l| l.borrow().get(i).cloned())
}

fn on(target: &web_sys::EventTarget, event: &str, f: impl FnMut(web_sys::Event) + 'static) {
    let c = Closure::<dyn FnMut(web_sys::Event)>::new(f);
    let _ = target.add_event_listener_with_callback(event, c.as_ref().unchecked_ref());
    c.forget();
}

pub fn setup() {
    let doc = document();
    let body = doc.body().expect("no body");
    let m = doc.create_element("div").unwrap();
    m.set_class_name("menu hidden");
    let s = doc.create_element("div").unwrap();
    s.set_class_name("menu sub hidden");
    let _ = body.append_child(&m);
    let _ = body.append_child(&s);
    MENU.with(|x| *x.borrow_mut() = Some((m.clone(), s.clone())));

    on(&m, "click", |e| {
        if let Some(b) = event_element(&e).and_then(|t| closest(&t, "[data-mi]")) {
            run_item(item_at(&ITEMS, &b), &b);
        }
    });
    on(&m, "mouseover", |e| {
        if let Some(b) = event_element(&e).and_then(|t| closest(&t, "[data-mi]")) {
            hovered(b);
        }
    });
    // the pointer made it into the sub-menu: it stays open
    on(&s, "mouseover", |e| {
        SUB_TIMER.with(|t| t.borrow_mut().take());
        if let Some(b) = event_element(&e).and_then(|t| closest(&t, "[data-mi]")) {
            focus(&b);
        }
    });
    on(&s, "click", |e| {
        if let Some(b) = event_element(&e).and_then(|t| closest(&t, "[data-mi]")) {
            run_item(item_at(&SUB_ITEMS, &b), &b);
        }
    });
    let opts = web_sys::AddEventListenerOptions::new();
    opts.set_capture(true);
    let down = Closure::<dyn FnMut(web_sys::Event)>::new(|e: web_sys::Event| {
        if event_element(&e).and_then(|t| closest(&t, ".menu")).is_none() {
            close();
        }
    });
    let _ = doc.add_event_listener_with_callback_and_add_event_listener_options("mousedown", down.as_ref().unchecked_ref(), &opts);
    down.forget();
    // (the keys of an open menu come from the app's one key handler: events::bind_keys)
    on(&window(), "blur", |_| close());
    on(&window(), "resize", |_| close());
    on(&main_el(), "scroll", |_| close());
}

// ---------- the menus ----------

pub fn copy(text: String, what: &'static str) {
    spawn(async move {
        if bridge::copy_text(&text).await {
            toast(format!("{what} copied ♡"));
        } else {
            toast(format!("couldn't copy the {what}"));
        }
    });
}

fn open_link(uri: &str) -> String {
    format!("https://open.spotify.com/{}", uri.trim_start_matches("spotify:").replacen(':', "/", 1))
}

fn sleep_items() -> Vec<Item> {
    // "end of song" and "turn off" have a picture where there is one to show (a
    // drawing that was dropped in, or the Spotify look's line icon): a name that
    // draws nothing would only keep an empty column free in the menu
    let pic = |name: &'static str| if crate::icons::plain() || crate::icons::has_art(name) { name } else { "" };
    let mut items: Vec<Item> = [5u32, 10, 15, 30, 45, 60]
        .into_iter()
        .map(|m| item("", if m == 60 { "1 hour".to_string() } else { format!("{m} minutes") }, move || app::set_sleep(Some(m))))
        .collect();
    items.push(item(pic("end-of-song"), "End of song", || app::set_sleep(None)));
    if app::sleep_active() {
        items.push(Item::Sep);
        items.push(item(pic("timer-off"), "Turn off timer", || {
            app::clear_sleep();
            toast("sleep timer off");
        }));
    }
    items
}

/// The sleep timer's menu by itself: a click on the time it has left, in the player bar.
pub fn open_sleep_menu(btn: Element) {
    show(sleep_items(), At::Under(btn), None);
}

/// A song's menu. `index` is its row on screen (-1 for the now-playing song).
pub fn open_track_menu(t: Option<TrackItem>, at: At, index: i64, owner: Option<Element>) {
    let Some(t) = t.filter(|t| t.uri.starts_with("spotify:track:")) else { return };
    // the row is one of several selected ones: the menu is about all of them
    let selected = st(|s| if index >= 0 && s.view.is_selected(index as usize) { s.selected_tracks() } else { Vec::new() });
    if selected.len() >= 2 {
        return open_selection_menu(selected, at, index, owner);
    }
    let (mine, in_mine, saved, holding, here) = st(|s| {
        let mine: Vec<_> = s.playlists.iter().filter(|p| p.editable).cloned().collect();
        let in_mine = s.view.kind == "playlist" && mine.iter().any(|p| p.id == s.view.id);
        // the playlists that hold the song already
        let holding = s.in_playlists.get(&t.uri).cloned().unwrap_or_default();
        // (the playlist open now: "Remove from this playlist" is about this one, even
        // when another page is open by the time it is chosen)
        let here = (s.view.id.clone(), s.view.title.clone(), s.view.seq);
        (mine, in_mine, s.saved.contains(&t.id), holding, here)
    });
    let artists = t.artist_list.clone();
    let link = format!("https://open.spotify.com/track/{}", t.id);
    let mut items = vec![];
    {
        let t = t.clone();
        items.push(sub("plus", "Add to playlist", move || {
            if mine.is_empty() {
                return vec![disabled("", "no playlists you can edit yet")];
            }
            mine.iter()
                .map(|p| {
                    let (p, t) = (p.clone(), t.clone());
                    // (ticked: the song is in it. Choosing it again asks first)
                    let has = holding.contains(&p.id);
                    with_on(named(item("", p.name.clone(), move || app::add_to_playlist(p.clone(), t.clone()))), has)
                })
                .collect()
        }));
    }
    if in_mine {
        let t = t.clone();
        items.push(item("minus", "Remove from this playlist", move || app::remove_from_playlist(t.clone(), here.clone())));
    }
    {
        let t = t.clone();
        items.push(Item::Entry(Entry {
            art: if saved { "unlike" } else { "add" }.into(),
            label: if saved { "Remove from Liked Songs" } else { "Save to Liked Songs" }.into(),
            run: Some(Rc::new(move || app::toggle_saved(t.clone(), Some(!saved)))),
            ..Default::default()
        }));
    }
    {
        let t = t.clone();
        items.push(item("play-next", "Play next", move || app::play_next(vec![t.clone()])));
    }
    {
        let t = t.clone();
        items.push(item("queue", "Add to queue", move || app::add_to_queue(t.clone())));
    }
    let timer = if app::sleep_active() { format!("Sleep timer ({})", app::sleep_label()) } else { "Sleep timer".into() };
    items.push(sub("timer", timer, sleep_items));
    items.push(Item::Sep);
    {
        let t = t.clone();
        items.push(item("radio", "Go to song radio", move || app::open_radio(t.clone())));
    }
    if artists.len() > 1 {
        items.push(sub("user", "Go to artist", move || {
            artists
                .iter()
                .map(|a| {
                    let uri = a.uri.clone();
                    named(item("", a.name.clone(), move || app::open_artist(uri.clone())))
                })
                .collect()
        }));
    } else if let Some(a) = artists.first() {
        let uri = a.uri.clone();
        items.push(item("user", "Go to artist", move || app::open_artist(uri.clone())));
    } else {
        items.push(disabled("user", "Go to artist"));
    }
    match t.album_uri.clone() {
        Some(u) => items.push(item("disc", "Go to album", move || app::open_album(u.clone()))),
        None => items.push(disabled("disc", "Go to album")),
    }
    items.push(Item::Sep);
    crate::ext::track_menu(&t, index, &mut items);
    // the song that plays: its big views
    if index < 0 {
        items.push(item("full-view", "Full view", crate::fad::open_or_close));
        items.push(item("lyrics-popup", "Pop-up lyrics", || app::toggle_window_mode("lyrics")));
        items.push(Item::Sep);
    }
    {
        let t = t.clone();
        items.push(item("info", "Song info", move || crate::stats::open_info(t.clone())));
    }
    let uri = t.uri.clone();
    items.push(sub("share", "Share", move || {
        let (link, uri) = (link.clone(), uri.clone());
        vec![
            item("link", "Copy song link", move || copy(link.clone(), "song link")),
            item("link", "Copy Spotify URI", move || copy(uri.clone(), "Spotify URI")),
        ]
    }));
    let row = owner.or_else(|| if index >= 0 { query(&main_el(), &format!(".trow[data-index=\"{index}\"]")) } else { None });
    show(items, at, row);
}

/// "Artist - Title", a line per song.
fn song_lines(tracks: &[TrackItem]) -> String {
    tracks.iter().map(|t| if t.artists.is_empty() { format!("{}\n", t.name) } else { format!("{} - {}\n", t.artists, t.name) }).collect()
}

/// The playlists that can be edited, as the entries of an "Add to playlist"
/// sub-menu that adds many songs at once (`add` gets the chosen playlist).
/// `but`: the id of a playlist to leave out (the one the page shows).
fn playlist_entries(but: String, add: fn(crate::types::Playlist)) -> Vec<Item> {
    let mine: Vec<_> = st(|s| s.playlists.iter().filter(|p| p.editable && p.id != but).cloned().collect());
    if mine.is_empty() {
        return vec![disabled("", "no playlists you can edit yet")];
    }
    mine.into_iter().map(|p| named(item("", p.name.clone(), move || add(p.clone())))).collect()
}

/// The menu of a row that is one of several selected rows: what can be done with
/// all of them. The entries take the selected songs from the page when they are
/// chosen (the menu keeps no copy of them).
fn open_selection_menu(selected: Vec<TrackItem>, at: At, index: i64, owner: Option<Element>) {
    let n = selected.len();
    let (all_saved, bin, shuffle, here) = st(|s| {
        let all_saved = selected.iter().all(|t| s.saved.contains(&t.id));
        let here = if s.view.kind == "playlist" { s.view.id.clone() } else { String::new() };
        (all_saved, crate::ext::is_on(s, "trash-bin"), crate::ext::is_on(s, "shuffle-plus"), here)
    });
    drop(selected);
    // (50 at a time is what the queue takes)
    let many = n > 50;
    let mut items = vec![
        disabled("", format!("{n} songs selected")),
        Item::Sep,
        sub("plus", "Add to playlist", move || playlist_entries(here.clone(), |p| on_selection(move |tracks| app::add_many_to_playlist(p.clone(), tracks))())),
        Item::Entry(Entry {
            art: if all_saved { "unlike" } else { "add" }.into(),
            label: if all_saved { "Remove from Liked Songs" } else { "Save to Liked Songs" }.into(),
            run: Some(Rc::new(on_selection(move |tracks| app::set_saved_many(tracks, !all_saved)))),
            ..Default::default()
        }),
        item("play-next", if many { "Play the first 50 next" } else { "Play next" }, on_selection(app::play_next)),
        item("queue", if many { "Add the first 50 to queue" } else { "Add to queue" }, on_selection(app::add_all_to_queue)),
        Item::Sep,
    ];
    if bin {
        items.push(item("trash", "Throw in the bin", on_selection(|tracks| crate::trash::bin_tracks(&tracks))));
    }
    if shuffle {
        let label = if crate::icons::plain() { "Shuffle+ selection" } else { "Shuffle+ selection ✧" };
        items.push(item("shuffle-true", label, on_selection(|tracks| app::shuffle_plus(tracks, "selection"))));
    }
    items.push(item("link", "Copy song list", on_selection(|tracks| copy(song_lines(&tracks), "song list"))));
    let row = owner.or_else(|| query(&main_el(), &format!(".trow[data-index=\"{index}\"]")));
    show(items, at, row);
}

/// A menu entry's action on the songs that are selected when it is chosen. (The
/// rows may have changed under the open menu, the queue moving on for one: then
/// the selection is gone, and nothing is done to songs that were not selected.)
fn on_selection(f: impl Fn(Vec<TrackItem>) + 'static) -> impl Fn() + 'static {
    move || {
        let tracks = st(|s| s.selected_tracks());
        if tracks.is_empty() {
            toast("the list changed: nothing is selected any more");
        } else {
            f(tracks);
        }
    }
}

/// The "•••" of a page: next to a list's or an artist's play button, in the queue and
/// history headers, next to the search tabs. What it offers depends on the page.
pub fn open_list_menu(btn: Element) {
    // (the page without the lists a menu has no use for, see View::light)
    let (v, playlist, saved_album, following, queued, on_shelf) = st(|s| {
        let p = s.playlists.iter().find(|x| x.id == s.view.id).cloned();
        let on_shelf = s.home_items.contains_key(&s.view.id);
        (s.view.light(), p, s.saved_albums.contains(&s.view.uri), s.followed.contains(&s.view.uri), !s.queue_uris.is_empty(), on_shelf)
    });
    let mut items = vec![];
    // (the queue page's songs are in the queue already)
    if let Some(tracks) = v.tracks.as_ref().filter(|t| !t.is_empty() && v.name != "queue") {
        // "Add to queue" adds the first 50 songs: the entry keeps only those
        let first: Vec<TrackItem> = tracks.iter().take(50).cloned().collect();
        items.push(item("queue", "Add to queue", move || app::add_all_to_queue(first.clone())));
        if try_el("list-shuffle").is_some() {
            items.push(item("shuffle", "Shuffle play", || {
                if let Some(b) = try_el("list-shuffle") {
                    b.unchecked_into::<HtmlElement>().click();
                }
            }));
        }
    }
    if v.name == "queue" {
        items.push(if queued { item("clear-queue", "Clear queue", app::clear_queue) } else { disabled("clear-queue", "Clear queue") });
    }
    // what can be done with the page's songs as a list. (The entries take the songs
    // from the page when they are chosen: the menu keeps no copy.)
    if v.tracks.as_ref().is_some_and(|t| !t.is_empty()) {
        let here = if v.kind == "playlist" { v.id.clone() } else { String::new() };
        items.push(sub("plus", "Add all to playlist…", move || playlist_entries(here.clone(), app::add_page_to_playlist)));
        // a page that is not a playlist as it stands (an album, a song radio, the
        // queue, search results, an artist's songs) and a list that is sorted or
        // searched can be kept as a new playlist
        let saveable = match v.name.as_str() {
            "list" => !matches!(v.kind.as_str(), "liked" | "playlist") || crate::views::is_reordered(&v),
            "queue" | "search" | "artist" => true,
            _ => false,
        };
        if saveable {
            items.push(with_tip(item("create", "Save as playlist", app::save_as_playlist), "a new playlist with the songs this page shows, in this order"));
        }
        items.push(item("link", "Copy song list", || {
            let lines = st(|s| song_lines(s.view_list()));
            copy(lines, "song list");
        }));
    }
    if v.name == "artist" && !v.uri.is_empty() {
        let uri = v.uri.clone();
        let link = open_link(&v.uri);
        items.push(Item::Sep);
        items.push(item(if following { "following" } else { "follow" }, if following { "Unfollow" } else { "Follow" }, move || {
            app::toggle_follow(uri.clone())
        }));
        items.push(item("link", "Copy link to artist", move || copy(link.clone(), "artist link")));
    }
    if v.kind == "playlist" {
        // a thumbnail needs the playlist's picture: one from the library or from
        // Spotify's shelves can be pinned (and one that is pinned can always be let go)
        let pinned = crate::pages::side_pins().contains(&v.id);
        let can_pin = pinned || playlist.is_some() || on_shelf;
        items.push(Item::Sep);
        {
            let (id, name) = (v.id.clone(), v.title.clone());
            items.push(item("copy-playlist", "Make a copy", move || app::copy_playlist(id.clone(), name.clone())));
        }
        // (only a playlist that can be edited: the others are not ours to change)
        if playlist.as_ref().is_some_and(|p| p.editable) {
            let (id, name) = (v.id.clone(), v.title.clone());
            items.push(item("clear-queue", "Remove duplicates", move || app::remove_duplicates(id.clone(), name.clone())));
        }
        match playlist {
            Some(p) if p.owner == "you" => {
                let p2 = p.clone();
                items.push(Item::Sep);
                items.push(item("rename", "Rename", move || app::rename_playlist(p.clone())));
                items.push(item("delete", "Delete", move || app::remove_playlist(p2.clone())));
            }
            Some(p) => {
                items.push(Item::Sep);
                items.push(item("minus", "Remove from Your Library", move || app::remove_playlist(p.clone())));
            }
            None => {}
        }
        let link = format!("https://open.spotify.com/playlist/{}", v.id);
        items.push(Item::Sep);
        if can_pin {
            let id = v.id.clone();
            items.push(item(if pinned { "pin-on" } else { "pin" }, if pinned { "Unpin" } else { "Pin to sidebar" }, move || app::toggle_pin(&id)));
        }
        items.push(item("link", "Copy link to playlist", move || copy(link.clone(), "playlist link")));
    }
    if v.kind == "album" {
        let uri = v.uri.clone();
        items.push(Item::Sep);
        items.push(item(
            if saved_album { "album-saved" } else { "save-album" },
            if saved_album { "Remove from Your Library" } else { "Save to Your Library" },
            move || app::toggle_follow(uri.clone()),
        ));
        if let Some(a) = v.tracks.as_ref().and_then(|t| t.first()).and_then(|t| t.artist_list.first()) {
            let u = a.uri.clone();
            items.push(item("user", "Go to artist", move || app::open_artist(u.clone())));
        }
        let link = open_link(&v.uri);
        items.push(Item::Sep);
        items.push(item("link", "Copy link to album", move || copy(link.clone(), "album link")));
    }
    crate::ext::list_menu(&v, &mut items);
    // a menu never starts with a line
    if matches!(items.first(), Some(Item::Sep)) {
        items.remove(0);
    }
    if !items.is_empty() {
        show(items, At::Under(btn), None);
    }
}

pub fn open_sort_menu(btn: Element) {
    let (cur, arrow, rated) = st(|s| (crate::views::sort_key(s, &s.view).to_string(), crate::views::sort_arrow(s, &s.view), crate::views::sort_offered(s, "rating")));
    let items = SORTS
        .iter()
        // ("Your rating" is there while the heart ratings are)
        .filter(|(k, _)| *k != "rating" || rated)
        .map(|(k, label)| {
            let k = k.to_string();
            // the order in use is ticked, like the theme in its menu, and says which
            // way it runs: choosing it again turns it round
            let on = cur == k;
            let turns = on && k != "custom";
            let text = if on && !arrow.is_empty() { format!("{label} {arrow}") } else { label.to_string() };
            let entry = item("", text, move || {
                st(|s| {
                    let v = &mut s.view;
                    let again = k != "custom" && v.sort_key == k;
                    v.sort_desc = again && !v.sort_desc;
                    v.sort_key = k.clone();
                });
                // "Your plays" needs the play log: read now if it was not yet (the
                // page is drawn again when it is here)
                if k == "plays" {
                    crate::stats::ensure_loaded();
                }
                app::render();
            });
            let entry = if turns { with_tip(entry, "choose it again to turn the order round") } else { entry };
            with_on(entry, on)
        })
        .collect();
    show(items, At::Under(btn), None);
}

/// The palettes as menu entries: the built-in ones, then the user's own (listed but
/// off in safe mode), then the way to the page where more is done with them.
fn palette_items() -> Vec<Item> {
    use crate::theme;
    let active = theme::active();
    let safe = st(|s| s.safe_mode);
    let entry = |p: theme::Palette| {
        let id = p.id.clone();
        with_on(named(item("", p.name, move || theme::set_palette(&id))), active == p.id)
    };
    let mut items: Vec<Item> = theme::builtins().into_iter().map(&entry).collect();
    let mine = theme::user_palettes();
    if !mine.is_empty() {
        items.push(Item::Sep);
        items.extend(mine.into_iter().map(|p| if safe { named(disabled("", p.name)) } else { entry(p) }));
    }
    items.push(Item::Sep);
    let more = if crate::icons::plain() { "More in Customize…" } else { "More in Femboy Workspace…" };
    items.push(item("palette", more, || app::open_customize_tab("themes")));
    items
}

pub fn open_theme_menu(btn: Element) {
    let c = crate::theme::choice();
    // a palette of its own colours is neither the stock light nor the stock dark
    let stock = matches!(crate::theme::active().as_str(), "strawberry" | "midnight");
    show(
        vec![
            with_on(item("sun", "Light", || crate::theme::set("light")), c == "light" && stock),
            with_on(item("moon", "Dark", || crate::theme::set("dark")), c == "dark" && stock),
            with_on(item("theme-auto", "Same as Windows", || crate::theme::set("auto")), c == "auto"),
            Item::Sep,
            sub("palette", "Palettes", palette_items),
            Item::Sep,
            with_on(item("sparkle", "Spotify (for normies)", || crate::theme::set("spotify")), c == "spotify"),
        ],
        At::Under(btn),
        None,
    );
}

/// The globe's menu: the languages, each under its own name (lang.rs).
pub fn open_lang_menu(btn: Element) {
    let now = crate::lang::current();
    let items = crate::lang::LANGS
        .iter()
        .map(|(code, name)| {
            let code = *code;
            with_on(named(item("", *name, move || crate::lang::set(code))), now == code)
        })
        .collect();
    show(items, At::Under(btn), None);
}

/// The playlists the banner can feature: "picked by the app", then the library.
fn feature_items() -> Vec<Item> {
    let (playlists, chosen) = st(|s| (s.playlists.clone(), s.home_cfg.hero.clone()));
    // (a choice that is no longer in the library counts as none, as on the banner)
    let auto = !playlists.iter().any(|p| p.id == chosen);
    let mut items = vec![with_on(item("", "Picked by the app", || app::set_home_hero("")), auto)];
    if !playlists.is_empty() {
        items.push(Item::Sep);
    }
    items.extend(playlists.into_iter().map(|p| {
        let on = p.id == chosen;
        with_on(named(item("", p.name, move || app::set_home_hero(&p.id))), on)
    }));
    items
}

/// The pen on the home page's banner: the banner itself (its picture and title are
/// on the Themes tab), the order of the home page, and the playlist the banner plays.
pub fn open_hero_menu(btn: Element) {
    show(
        vec![
            item("pen", "Change banner…", || app::open_customize_tab("themes")),
            item("layout", "Rearrange home", app::edit_home),
            sub("heart", "Feature a playlist", feature_items),
        ],
        At::Under(btn),
        None,
    );
}

/// the sidebar's "+" button
pub fn open_create_menu(btn: Element) {
    let r = btn.get_bounding_client_rect();
    show(
        vec![
            item("create", "Create playlist", app::create_playlist),
            item("search", "Search", || {
                let _ = html_el("search").focus();
            }),
        ],
        At::Point(r.right() + 8.0, r.top()),
        None,
    );
}

/// What to paste when asking for help: the version and what is switched on. Nothing
/// about the account or what was played.
fn debug_info(version: &str) -> String {
    let mut exts: Vec<String> = st(|s| s.ext.iter().cloned().collect());
    exts.sort();
    let palette = crate::theme::active();
    format!(
        "femboy spotify v{version}\ntheme: {}\npalette: {}\nextensions: {}\nsnippets: {}\nsafe mode: {}\n",
        crate::theme::choice(),
        if palette.is_empty() { "(the Spotify look's own)" } else { &palette },
        if exts.is_empty() { "none".to_string() } else { exts.join(", ") },
        crate::snippets::summary(),
        if st(|s| s.safe_mode) { "on" } else { "off" },
    )
}

/// the "•••" in the top bar: version, start with Windows, updates, the log file
pub fn open_app_menu(btn: Element) {
    spawn(async move {
        let v = bridge::app_version().await;
        let auto = bridge::invoke::<bool>("autostart_get", serde_json::json!({})).await.unwrap_or(false);
        let r = btn.get_bounding_client_rect();
        show(
            vec![
                disabled("sparkle", format!("femboy spotify v{v} ♡")),
                Item::Sep,
                item("cat", if crate::icons::plain() { "Customize" } else { "Femboy Workspace ♡" }, app::open_customize),
                item("info", "What's new", crate::whatsnew::open),
                with_on(
                    item("autostart", "Start with Windows", move || {
                        spawn(async move {
                            match bridge::invoke_unit("autostart_set", serde_json::json!({ "on": !auto })).await {
                                Ok(()) => toast(if !auto { "starts with Windows now ♡" } else { "won't start with Windows" }),
                                Err(e) => toast(format!("couldn't change it: {e}")),
                            }
                        })
                    }),
                    auto,
                ),
                item("bell", "Check for updates", || {
                    spawn(async {
                        app::check_for_update().await;
                        // an update that waits is offered right here (the bell that
                        // otherwise leads to it may be hidden by a snippet)
                        if st(|s| s.update.is_some()) {
                            app::show_update();
                        } else {
                            toast("you have the newest version ♡");
                        }
                    })
                }),
                Item::Sep,
                item("browse", "Open log file", || {
                    spawn(async {
                        match bridge::invoke_unit("reveal_log", serde_json::json!({})).await {
                            Ok(()) if bridge::is_demo() => toast("the demo keeps no log file~"),
                            Ok(()) => {}
                            Err(e) => toast(format!("couldn't open the log file: {e}")),
                        }
                    })
                }),
                item("info", "Copy debug info", move || copy(debug_info(&v), "debug info")),
            ],
            At::Point(r.left(), r.bottom() + 6.0),
            None,
        );
    });
}
