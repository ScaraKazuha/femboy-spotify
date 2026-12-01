//! What the interface does: pages, playback (Spotify Connect), DJ X, devices,
//! volume, Liked Songs, playlists, queue, lyrics, sign-in and updates.

use serde_json::json;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::Element;

use crate::bridge::{invoke, invoke_unit, invoke_value};
use crate::icons::{hydrate, set_icon};
use crate::state::{State, View, st};
use crate::types::*;
use crate::util::*;
use crate::views::{self, DJ_ART, DJ_URI, NO_ARTIST};

pub const NO_DEVICE: &str = "no-spotify-device";

// ---------- pages ----------

pub fn render() {
    // nobody sees the main panel while the full view lies over it, or while the
    // window is a strip: it is drawn once when it is uncovered (fad::close,
    // set_window_mode)
    if st(|s| s.covered()) {
        return;
    }
    let name = st(|s| {
        // rearranging the home page ends when another page is opened
        if s.view.name != "home" {
            s.home_edit = false;
        }
        s.view.name.clone()
    });
    if name != "customize" {
        crate::customize::left();
    }
    let html = st(views::page_html);
    let main = main_el();
    // (a page whose data arrives while it still fades in is simply there: what is
    // drawn now would start the fade a second time. `go` puts the class on after this)
    remove_class(&main, "page-in");
    main.set_inner_html(&html);
    crate::motion::look_again();
    hydrate(&main);
    fit_hero_title();
    update_sidebar();
    let (back, fwd) = st(|s| (!s.back.is_empty(), !s.forward.is_empty()));
    toggle(&el("btn-back"), "off", !back);
    toggle(&el("btn-forward"), "off", !fwd);
    fix_list_window();
    // the Trash page asks Spotify for the names it could not show
    if name == "trash" {
        crate::trash::page_drawn();
    }
    // the lyrics page's lines were drawn anew, without their marks: the line that
    // is sung is marked at once, not only when the next one starts
    if name == "lyrics" {
        resync_lyrics();
    }
    // the New releases page: what it lists is seen now, and Spotify is asked when
    // the page was just opened (last here: that may draw the page once more)
    if name == "releases" {
        crate::releases::page_drawn();
    }
}

/// A new page opens at the top; the page being left remembers where it was scrolled.
pub fn go(view: View, push: bool) {
    // (a page that is asked for is meant to be seen: by a key, or from the palette)
    crate::fad::make_way();
    // (a menu that is open belongs to the page being left: its entries would act on
    // the new page)
    crate::menu::close();
    let top = main_el().scroll_top() as f64;
    st(|s| {
        if push {
            let cur = std::mem::take(&mut s.view);
            s.park(cur, top, false);
            s.forward.clear();
        }
        s.view = view;
        // a jump that waited for another page is called off by going somewhere else
        s.pending_jump = None;
    });
    main_el().set_scroll_top(0);
    render();
    // (typing in the search box swaps one page of results for the next: the same
    // page to the eye, and it does not fade in at every letter)
    if push {
        page_in();
    }
}

thread_local! {
    /// takes the class `page-in` off the main panel again, a moment after `page_in`
    static PAGE_IN: std::cell::RefCell<Option<gloo_timers::callback::Timeout>> = const { std::cell::RefCell::new(None) };
    /// the same for the side panel's `panel-in` (toggle_np_panel)
    static PANEL_IN: std::cell::RefCell<Option<gloo_timers::callback::Timeout>> = const { std::cell::RefCell::new(None) };
}

/// The page that was just opened fades in softly, once (the keyframes `page-in`
/// in style.css). Only for a page someone went to: a page that is drawn again
/// because its data arrived does not fade a second time.
fn page_in() {
    let main = main_el();
    // off and, after the page was measured once, on again: the fade starts anew
    // when the page before it was still fading
    remove_class(&main, "page-in");
    let _ = main.unchecked_ref::<web_sys::HtmlElement>().offset_width();
    add_class(&main, "page-in");
    let done = gloo_timers::callback::Timeout::new(260, || remove_class(&main_el(), "page-in"));
    PAGE_IN.with(|t| *t.borrow_mut() = Some(done));
}

pub fn go_home() {
    let v = st(|s| s.new_view("home"));
    go(v, true);
}

/// Draws the page that back / forward returned to, scrolled to where it was left.
/// The scroll is set after drawing (the page before may have been shorter), then a
/// long list draws the rows around that place.
fn render_at(scroll: f64) {
    render();
    main_el().set_scroll_top(scroll as i32);
    fix_list_window();
}

pub fn go_back() {
    // (the same for the page before; with none to go back to, the page that is
    // there is drawn)
    crate::fad::close();
    crate::menu::close();
    let top = main_el().scroll_top() as f64;
    let scroll = st(|s| {
        let prev = s.back.pop()?;
        let cur = std::mem::replace(&mut s.view, prev);
        s.park(cur, top, true);
        s.unpark();
        s.pending_jump = None;
        Some(s.view.scroll)
    });
    if let Some(scroll) = scroll {
        render_at(scroll);
        page_in();
    }
}

pub fn go_forward() {
    crate::fad::close();
    crate::menu::close();
    let top = main_el().scroll_top() as f64;
    let scroll = st(|s| {
        let next = s.forward.pop()?;
        let cur = std::mem::replace(&mut s.view, next);
        s.park(cur, top, false);
        s.unpark();
        s.pending_jump = None;
        Some(s.view.scroll)
    });
    if let Some(scroll) = scroll {
        render_at(scroll);
        page_in();
    }
}

/// Re-draws the page if `seq` is the one on screen. A list that was opened to jump
/// to the playing song has its songs now: the jump is made.
fn render_if(seq: u64) {
    if st(|s| s.view.seq == seq) {
        render();
    }
    jump_if_waiting(seq);
}

/// Something went wrong that belongs to no page: it is only said.
pub fn fail(e: &str) {
    toast(format!("oopsie: {e}"));
}

/// The page `seq` could not be loaded. It is said, and that page (on screen, or in
/// back / forward by now) shows "couldn't load this" with a button that asks again
/// (`retry_view`). Only that page: whatever else was opened meanwhile is not touched.
fn fail_view(seq: u64, e: &str) {
    let there = st(|s| {
        // (a list that did not load is not jumped into)
        if s.pending_jump.as_ref().is_some_and(|p| p.0 == seq) {
            s.pending_jump = None;
        }
        s.update_view(seq, |v| {
            v.loading = false;
            v.error = Some(e.into());
            if v.tracks.is_none() {
                v.tracks = Some(vec![]);
            }
        });
        s.view.seq == seq || s.back.iter().chain(&s.forward).any(|v| v.seq == seq)
    });
    // (a page that is gone, like search results that were typed over, has nothing
    // left to say it about)
    if !there {
        return;
    }
    fail(e);
    render_if(seq);
}

/// "try again" on a page that could not be loaded: the page that is open asks
/// again, in place. It goes straight to the page's loader, so no new entry is put
/// in the history and nobody asks whether that page "is open already".
pub fn retry_view() {
    let page = st(|s| {
        let v = &mut s.view;
        v.error.take()?;
        if v.name == "recent" {
            // (its cards are what loads: none yet)
            v.cards = None;
        } else {
            v.loading = true;
        }
        Some((v.seq, v.name.clone(), v.kind.clone(), v.id.clone(), v.uri.clone(), v.q.clone()))
    });
    let Some((seq, name, kind, id, uri, q)) = page else { return };
    render();
    match (name.as_str(), kind.as_str()) {
        ("list", "liked") => spawn(load_liked(seq)),
        ("list", "playlist") => spawn(load_playlist_tracks(seq, id)),
        ("list", "album") => spawn(load_album(seq, uri)),
        ("list", "radio") => spawn(load_radio(seq, id)),
        ("artist", _) => spawn(load_artist(seq, uri)),
        ("search", _) => spawn(load_search(seq, q)),
        ("recent", _) => spawn(load_recent(seq)),
        // (no loader is known for this page: it must not say "loading" for ever)
        _ => {
            st(|s| s.update_view(seq, |v| v.loading = false));
            render_if(seq);
        }
    }
}

pub fn open_liked() {
    let (view, have) = st(|s| {
        let mut v = s.new_view("list");
        v.kind = "liked".into();
        v.title = "Liked Songs".into();
        v.sub = "your favorite songs ♡".into();
        v.tracks = s.liked.clone();
        v.loading = s.liked.is_none();
        (v, s.liked.is_some())
    });
    let seq = view.seq;
    go(view, true);
    if !have {
        spawn(load_liked(seq));
    }
}

/// Asks for Liked Songs and gives them to their page `seq`.
async fn load_liked(seq: u64) {
    match invoke::<Vec<TrackItem>>("liked", json!({})).await {
        Ok(list) => {
            st(|s| {
                for t in &list {
                    s.saved.insert(t.id.clone());
                }
                s.cache_tracks(&list);
                s.update_view(seq, |v| {
                    v.tracks = Some(list.clone());
                    v.loading = false;
                    v.error = None;
                });
                s.liked = Some(list);
            });
            render_if(seq);
        }
        Err(e) => fail_view(seq, &e),
    }
}

/// history of what you played in femboy spotify (kept on this computer)
fn remember(t: &Track) {
    // shy mode: nothing is remembered here (Spotify itself still sees the play)
    if crate::ext::on("shy-mode") {
        return;
    }
    let mut h: Vec<TrackItem> = store_get("history", vec![]);
    h.retain(|x| x.uri != t.uri);
    h.insert(0, item(t.clone()));
    h.truncate(100);
    store_set("history", &h);
}

pub fn open_playlist(p: Playlist) {
    let view = st(|s| {
        let mut v = s.new_view("list");
        v.kind = "playlist".into();
        v.id = p.id.clone();
        v.title = p.name.clone();
        v.sub = if p.owner.is_empty() { "playlist".into() } else { format!("by {}", p.owner) };
        v.image = p.image.clone();
        v.loading = true;
        v
    });
    let seq = view.seq;
    go(view, true);
    spawn(load_playlist_tracks(seq, p.id));
}

/// Asks for the songs of the playlist `id` and gives them to its page `seq`
/// (when it opens, and again after its duplicates were removed).
async fn load_playlist_tracks(seq: u64, id: String) {
    match invoke::<Vec<TrackItem>>("playlist_tracks", json!({ "id": id })).await {
        Ok(tracks) => {
            st(|s| {
                s.cache_tracks(&tracks);
                s.update_view(seq, |v| {
                    v.tracks = Some(tracks.clone());
                    v.loading = false;
                    v.error = None;
                });
            });
            render_if(seq);
        }
        Err(e) => fail_view(seq, &e),
    }
}

pub fn open_playlist_by_id(id: &str) {
    let p = st(|s| s.playlists.iter().find(|x| x.id == id).cloned().or_else(|| s.home_items.get(id).cloned()));
    if let Some(p) = p {
        open_playlist(p);
    }
}

pub fn do_search(q: String) {
    let q = q.trim().to_string();
    if q.chars().count() < 2 {
        return;
    }
    let (view, push) = st(|s| {
        let typing_on = s.view.name == "search";
        let mut v = s.new_view("search");
        v.kind = "search".into();
        v.q = q.clone();
        v.title = format!("\"{q}\"");
        v.tab = if typing_on { s.view.tab.clone() } else { "all".into() };
        v.tracks = Some(vec![]);
        v.loading = true;
        // typing on in the search box: what the query before found stays on the
        // page, dimmed, until the new answer is here (no loading star in between).
        // It moves over: the page it was on is replaced by this one
        if typing_on && s.view.results.is_some() {
            v.results = s.view.results.take();
            // (the rows on the page point into `tracks`)
            if let Some(found) = s.view.tracks.take() {
                v.tracks = Some(found);
            }
        }
        (v, !typing_on)
    });
    let seq = view.seq;
    go(view, push);
    spawn(load_search(seq, q));
}

/// Asks what `q` finds and gives it to the search page `seq`. (A page that was
/// typed over meanwhile is gone, and its answer with it.)
async fn load_search(seq: u64, q: String) {
    match invoke::<SearchResults>("search_all", json!({ "q": q })).await {
        Ok(r) => {
            st(|s| {
                s.cache_tracks(&r.tracks);
                forget_old_cards(s);
                for c in r.artists.iter().chain(r.albums.iter()) {
                    s.cards.insert(c.uri.clone(), c.clone());
                }
                s.update_view(seq, |v| {
                    v.tracks = Some(r.tracks.clone());
                    v.results = Some(r.clone());
                    v.loading = false;
                    v.error = None;
                });
            });
            render_if(seq);
        }
        Err(e) => fail_view(seq, &e),
    }
}

/// The cards seen in searches and in the history are remembered for `open_card`
/// (a playlist's name and picture). Past 1000 they start over: only the newest
/// ones are on screen anyway.
fn forget_old_cards(s: &mut State) {
    if s.cards.len() > 1000 {
        s.cards.clear();
    }
}

// Biggest font size at which the hero title fits without breaking words.
pub fn fit_hero_title() {
    let Some(title) = query(&main_el(), ".hero-title") else { return };
    let Some(boxed) = title.parent_element() else { return };
    let t: web_sys::HtmlElement = title.unchecked_into();
    let b: web_sys::HtmlElement = boxed.unchecked_into();
    let max_h = b.client_height() - 110;
    let mut size = 150;
    let _ = t.style().set_property("font-size", &format!("{size}px"));
    while size > 40 && (t.scroll_width() > b.client_width() || t.offset_height() > max_h) {
        size -= 4;
        let _ = t.style().set_property("font-size", &format!("{size}px"));
    }
}

/// Spotify's home shelves arrive from the built-in player a little after start.
pub fn set_home(shelves: Vec<Shelf>) {
    let redraw = st(|s| {
        s.home_items.clear();
        for sh in &shelves {
            for it in &sh.items {
                s.home_items.insert(
                    it.id.clone(),
                    Playlist { id: it.id.clone(), name: it.name.clone(), owner: "Spotify".into(), image: Some(it.image.clone()).filter(|i| !i.is_empty()), ..Default::default() },
                );
            }
        }
        s.home = shelves;
        // (the home page, or the "show all" page of one of the shelves)
        s.view.name == "home" || s.view.name == "shelf"
    });
    if redraw {
        render();
    }
    // a pinned playlist that is one of Spotify's has its picture from the shelves
    if !crate::pages::side_pins().is_empty() {
        render_side_thumbs();
    }
}

/// The "show all" page of one of Spotify's shelves on the home page.
pub fn open_shelf(title: String) {
    let view = st(|s| {
        let mut v = s.new_view("shelf");
        v.title = title;
        v
    });
    go(view, true);
}

// ---------- the home page's arrangement ----------

/// Changes how the home page is arranged (`f` gets the arrangement and the
/// sections the page has now), saves it and draws the home page again.
fn change_home(f: impl FnOnce(&mut crate::state::HomeCfg, &[String])) {
    let on_home = st(|s| {
        let present = views::home_ids(s);
        f(&mut s.home_cfg, &present);
        s.home_cfg.save();
        s.view.name == "home"
    });
    if on_home {
        render();
    }
}

/// "Rearrange home": the home page with a bar on every section that moves and
/// hides it, until "done" is pressed or another page is opened.
pub fn edit_home() {
    let on_home = st(|s| {
        s.home_edit = true;
        s.view.name == "home"
    });
    if on_home { render() } else { go_home() }
}

pub fn done_home() {
    st(|s| s.home_edit = false);
    if st(|s| s.view.name == "home") {
        render();
    }
}

pub fn move_home_section(id: &str, up: bool) {
    change_home(|cfg, present| cfg.nudge(present, id, up));
}

pub fn toggle_home_section(id: &str) {
    // without its chips the page could not be switched back from "Playlists"
    if id == "chips" {
        st(|s| s.filter = "all".into());
    }
    change_home(|cfg, present| cfg.toggle_hidden(present, id));
}

/// How many playlists are quick tiles on the home page.
pub fn set_home_tiles(n: u8) {
    change_home(|cfg, _| cfg.tiles = n.min(crate::state::HOME_TILES_MAX));
}

/// Chooses the playlist the banner shows and plays ("": the app picks one again).
pub fn set_home_hero(id: &str) {
    let name = st(|s| s.playlists.iter().find(|p| p.id == id).map(|p| p.name.clone()));
    if !id.is_empty() && name.is_none() {
        return; // not a playlist of the library (any more)
    }
    change_home(|cfg, _| cfg.hero = id.to_string());
    toast(match name {
        Some(n) => format!("the banner plays {n} now ♡"),
        None => "the banner picks its playlist itself again".into(),
    });
}

// ---------- the now-playing side panel ----------

/// Shows or hides the side panel (Spotify's "Now playing view" button) and
/// remembers it for the next start, unless the Layout tab says not to.
pub fn toggle_np_panel() {
    let hidden = el("app").class_list().toggle("no-right").unwrap_or(false);
    toggle(&el("btn-np"), "active", !hidden);
    // brought back by its button, the panel slides in (not at start, where it is
    // simply there)
    toggle(&el("right"), "panel-in", !hidden);
    PANEL_IN.with(|t| *t.borrow_mut() = (!hidden).then(|| gloo_timers::callback::Timeout::new(260, || remove_class(&el("right"), "panel-in"))));
    if store_get("npRemember", true) {
        store_set("npPanel", &!hidden);
    }
}

/// At start, before the first draw: the side panel as it was left.
pub fn restore_np_panel() {
    if store_get("npRemember", true) && !store_get("npPanel", true) {
        add_class(&el("app"), "no-right");
        remove_class(&el("btn-np"), "active");
    }
}

/// The Layout tab's switch: remember the side panel between starts, or always
/// start with it shown.
pub fn set_np_remember(on: bool) {
    store_set("npRemember", &on);
    if on {
        store_set("npPanel", &!has_class(&el("app"), "no-right"));
    } else {
        store_remove("npPanel");
    }
}

// ---------- window modes: the mini player and the pop-up lyrics strip ----------
// Both are the app's one window made small and kept on top of the others (the
// sizing is done by the app's side: `window_mode` in src/main.rs), with `data-mode`
// on <html> telling style.css to show only the strip. Not a second window: each
// one costs 60-100 MB.

/// Makes the window the mini player ("mini"), the lyrics strip ("lyrics") or the
/// usual window again ("normal").
pub fn set_window_mode(mode: &str) {
    let mode: &'static str = match mode {
        "mini" => "mini",
        "lyrics" => "lyrics",
        _ => "normal",
    };
    let Some(from) = st(|s| (s.win_mode != mode).then(|| s.win_mode.clone())) else { return };
    // one change at a time: a second one asked for before the app's side answered
    // the first could be carried out before it, and the window and the page would
    // end up in different modes (the key is simply pressed again)
    if MODE_CHANGING.with(|c| c.replace(true)) {
        return;
    }
    if mode == "normal" {
        // the window first, then the page: the strip stretched over the big window
        // for a moment looks better than the whole page squeezed into the small one
        spawn(async move {
            if let Err(e) = invoke_unit("window_mode", json!({ "mode": mode })).await {
                toast(format!("couldn't bring the window back: {e}"));
            }
            show_window_mode(mode);
            MODE_CHANGING.with(|c| c.set(false));
        });
        return;
    }
    // what is open in the full window has no room in a strip. The full view gives
    // the window back as it found it, before the window is made small
    let mut fullscreen_was = None;
    if from == "normal" {
        crate::menu::close();
        crate::hints::clear();
        crate::palette::close();
        crate::keys::close_cheats();
        crate::stats::close_info();
        toggle_devices(Some(false));
        fullscreen_was = crate::fad::close_for_window();
    }
    show_window_mode(mode);
    spawn(async move {
        if let Some(was) = fullscreen_was {
            crate::bridge::set_fullscreen(was).await;
        }
        if let Err(e) = invoke_unit("window_mode", json!({ "mode": mode })).await {
            toast(format!("couldn't make the window small: {e}"));
            // (however far the window got: it is the usual one again, as the page is)
            let _ = invoke_unit("window_mode", json!({ "mode": "normal" })).await;
            show_window_mode("normal");
        }
        MODE_CHANGING.with(|c| c.set(false));
    });
}

thread_local! {
    /// the app's side is changing the window's mode and has not answered yet
    static MODE_CHANGING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The mini-player button and the "pop-up lyrics" ones: into `mode`, or back to
/// the usual window when the window is in that mode already.
pub fn toggle_window_mode(mode: &str) {
    let now = st(|s| s.win_mode.clone());
    set_window_mode(if now == mode { "normal" } else { mode });
}

/// A dialog that has to be seen brings the usual window back: a strip shows none.
fn leave_small_mode() {
    if st(|s| s.small()) {
        set_window_mode("normal");
    }
}

/// The page's part of a window mode: remembered, written on <html> for style.css,
/// and what the mode shows (or what was not drawn during it) is drawn.
fn show_window_mode(mode: &'static str) {
    st(|s| {
        s.win_mode = mode.into();
        // (the strip's line is found at once, not only when the next one starts)
        s.last_line = -1;
    });
    let small = mode != "normal";
    // (the strip is dragged by its cover: the picture and what is around it)
    let cover = el("np-cover");
    if let Some(root) = document().document_element() {
        if small {
            let _ = root.set_attribute("data-mode", mode);
            let _ = cover.set_attribute("data-tauri-drag-region", "deep");
        } else {
            let _ = root.remove_attribute("data-mode");
            let _ = cover.remove_attribute("data-tauri-drag-region");
        }
    }
    // (nothing of the page that moves is on screen in a strip)
    crate::motion::set_strip(small);
    if !small {
        // the page and the side panel were not drawn while only the strip was shown
        render();
        refresh_next_up();
    }
    resync_lyrics();
}

/// At start the window is always the usual one: a page that was loaded again
/// while the window was a strip (a restored backup, safe mode) gets it back.
pub fn start_window_mode() {
    if crate::bridge::is_demo() {
        return;
    }
    spawn(async {
        let _ = invoke_unit("window_mode", json!({ "mode": "normal" })).await;
    });
}

/// The app's side says how the window stands (maximized, fullscreen, its mode):
/// the maximize button shows what a press of it does now.
pub fn on_window(v: serde_json::Value) {
    let maximized = v["maximized"].as_bool().unwrap_or(false);
    let name = if maximized { "restore" } else { "maximize" };
    let b = el("win-max");
    if attr(&b, "data-icon").as_deref() == Some(name) {
        return;
    }
    set_icon(&b, name);
    let _ = b.set_attribute("title", name);
}

/// Draws the sidebar's buttons that the Layout tab can reorder and hide (library,
/// create, liked songs, queue, recently played and the pages of pages.rs) into
/// `#side-nav`. Called at start, when that list changes and when an extension that
/// has a page is switched.
pub fn render_sidebar() {
    let buttons: Vec<String> = st(|s| {
        crate::pages::sidebar()
            .iter()
            .filter(|e| !e.hidden)
            .filter_map(|e| {
                let (tip, icon) = crate::pages::side_button(s, &e.id)?;
                Some(format!(r#"<button class="side-btn" data-nav="{}" title="{}" data-icon="{}"></button>"#, esc(&e.id), esc(tip), esc(icon)))
            })
            .collect()
    });
    // the first button always stays where it is (#side-first); the others stand in
    // the box that the divider pushes up (#side-top)
    let (first, nav) = (el("side-first"), el("side-nav"));
    first.set_inner_html(buttons.first().map(String::as_str).unwrap_or(""));
    nav.set_inner_html(&buttons.iter().skip(1).map(String::as_str).collect::<String>());
    hydrate(&first);
    hydrate(&nav);
    update_sidebar();
    // (the dot that says "something new" is on the button itself: drawn again with it)
    crate::releases::redraw_dot();
    apply_side_cut();
}

/// The sidebar's buttons that the divider can push away, in the order they stand:
/// all but the first of `render_sidebar`, then the cat. (Not the first button and
/// not the logout ribbon: those two always stay.)
pub const SIDE_BUTTONS: &str = "#side-top .side-btn";

/// How those buttons stand in their box (#side-top) when none is pushed away.
pub struct SideFit {
    /// where the box starts on the page
    pub top: f64,
    /// how tall the box is
    pub full: f64,
    /// the upper edge and the middle of every button, counted from the box's top
    pub tops: Vec<f64>,
    pub mids: Vec<f64>,
}

/// Measures `SideFit`: the box is its whole height for the moment of measuring
/// (nothing is painted meanwhile) and then as it was. `None` while the sidebar is
/// not on screen (the window is a strip).
pub fn measure_side() -> Option<SideFit> {
    let top_box = try_el("side-top")?;
    let was = top_box.dyn_ref::<web_sys::HtmlElement>()?.style().get_property_value("max-height").unwrap_or_default();
    set_style(&top_box, "max-height", "none");
    let r = top_box.get_bounding_client_rect();
    let (tops, mids): (Vec<f64>, Vec<f64>) = doc_query_all(SIDE_BUTTONS)
        .iter()
        .map(|b| {
            let b = b.get_bounding_client_rect();
            (b.top() - r.top(), (b.top() + b.bottom()) / 2.0 - r.top())
        })
        .unzip();
    set_style(&top_box, "max-height", &was);
    (r.height() > 0.0 && !tops.is_empty()).then(|| SideFit { top: r.top(), full: r.height(), tops, mids })
}

/// How tall the box is when its last `shown` buttons show (the box keeps its lower
/// edge and the buttons leave at its upper one): from a little above the first of
/// them down to the box's end.
pub fn side_height(fit: &SideFit, shown: usize) -> f64 {
    let n = fit.tops.len();
    match shown {
        0 => 0.0,
        s if s >= n => fit.full,
        s => fit.full - fit.tops[n - s] + 4.0,
    }
}

/// The divider under the sidebar's buttons is dragged like a slider (events.rs):
/// pulled up, the buttons move up with it and leave under the first one, like a
/// list under its heading, and the playlists get the room. pages::side_shown says
/// how many of them are left to see. While all are (the usual case) nothing is
/// measured or written.
pub fn apply_side_cut() {
    let Some(top_box) = try_el("side-top") else { return };
    let buttons = doc_query_all(SIDE_BUTTONS);
    let shown = crate::pages::side_shown().min(buttons.len());
    if shown == buttons.len() {
        set_style(&top_box, "max-height", "");
    } else if let Some(fit) = measure_side() {
        set_style(&top_box, "max-height", &format!("{:.1}px", side_height(&fit, shown)));
    }
    toggle(&top_box, "empty", shown == 0 && !buttons.is_empty());
    // (a button that left is not there for the keyboard either)
    for (i, b) in buttons.iter().enumerate() {
        toggle(b, "cut", i < buttons.len() - shown);
    }
}

/// Marks the sidebar button of the page on screen, and the thumbnail of the open playlist.
pub fn update_sidebar() {
    let (name, kind, id) = st(|s| (s.view.name.clone(), s.view.kind.clone(), s.view.id.clone()));
    let buttons = doc_query_all(".side-btn[data-nav]");
    // the button named like the page (the library, the queue, the history, the
    // Customize page, a page of pages.rs); Liked Songs is a list page, known by its kind
    let active = if buttons.iter().any(|b| attr(b, "data-nav").as_deref() == Some(name.as_str())) {
        name.as_str()
    } else if kind == "liked" {
        "liked"
    } else {
        ""
    };
    for b in &buttons {
        toggle(b, "active", attr(b, "data-nav").as_deref() == Some(active));
    }
    for b in query_all(&el("side-thumbs"), "[data-playlist]") {
        toggle(&b, "active", !id.is_empty() && attr(&b, "data-playlist").as_deref() == Some(id.as_str()));
    }
    toggle(&el("btn-home"), "on", name == "home");
    toggle(&el("btn-queue"), "active", name == "queue");
    toggle(&el("btn-lyrics"), "active", name == "lyrics");
}

/// The playlist thumbnails of the sidebar: the pinned ones first, then the library
/// in its own order, as many as the Layout tab says.
pub fn render_side_thumbs() {
    let (count, pins) = (crate::pages::side_thumbs(), crate::pages::side_pins());
    let html: String = st(|s| {
        // (a pinned playlist that is not in the library now is looked for among
        // Spotify's shelves; one that is nowhere has no picture to show and is left out)
        let pinned = pins.iter().filter_map(|id| s.playlists.iter().find(|p| p.id == *id).or_else(|| s.home_items.get(id)));
        let rest = s.playlists.iter().filter(|p| !pins.contains(&p.id));
        pinned
            .chain(rest)
            .take(count)
            .map(|p| {
                format!(
                    r#"<button{} data-playlist="{}" title="{}"><img src="{}" alt=""></button>"#,
                    if p.id == s.view.id { r#" class="active""# } else { "" },
                    esc(&p.id),
                    esc(&p.name),
                    views::img(&p.image)
                )
            })
            .collect()
    });
    el("side-thumbs").set_inner_html(&html);
}

/// Pins a playlist to the top of the sidebar's thumbnails, or lets it go again.
pub fn toggle_pin(id: &str) {
    match crate::pages::toggle_pin(id) {
        Some(true) => toast("pinned to the sidebar ♡"),
        Some(false) => toast("unpinned"),
        None => return toast("that is a lot of pins: unpin one first~"),
    }
    render_side_thumbs();
    crate::customize::redraw_tab("layout");
}

// ---------- now playing ----------

/// Shows a picture in one of the two cover boxes (`None`: the "no cover" drawing).
/// The box is left alone when it shows that picture already: putting the same
/// `<img>` in again makes the WebView load and paint it once more (a flicker).
fn set_cover(id: &str, url: Option<&str>) {
    let boxed = el(id);
    let url = url.filter(|u| !u.is_empty());
    let src = url.unwrap_or(views::PLACEHOLDER);
    if query(&boxed, "img").is_some_and(|im| attr(&im, "src").as_deref() == Some(src)) {
        return;
    }
    boxed.set_inner_html(&format!(r#"<img{} src="{}" alt="">"#, if url.is_none() { r#" class="cover-placeholder""# } else { "" }, esc(src)));
    // (a cover that turns goes on turning: the new picture is found at once)
    crate::motion::look_again();
}

/// The liked mark of the song that plays (in the player bar and the side panel).
fn render_now_saved() {
    let (saved, fad) = st(|s| (s.now.as_ref().is_some_and(|t| s.saved.contains(&t.id)), s.fad_open));
    for id in ["right-add", "np-add"] {
        let b = el(id);
        set_icon(&b, if saved { "check-circle" } else { "plus-circle" });
        toggle(&b, "saved", saved);
    }
    if fad {
        crate::fad::draw_saved(saved);
    }
}

/// Draws what plays: covers, names, the liked mark, and which row is the playing one.
/// (The lyrics card is not drawn here: only a new song or its lyrics change it.)
pub fn render_now() {
    let (t, fad) = st(|s| (s.now.clone(), s.fad_open));
    // (the full view shows the same song, while it is open)
    if fad {
        crate::fad::draw_now(t.as_ref());
    }
    set_cover("right-cover", t.as_ref().and_then(|t| t.image_large.as_deref().or(t.image.as_deref())));
    set_cover("np-cover", t.as_ref().and_then(|t| t.image.as_deref()));
    // (with no song these two hold the app's own words: see util::own_words)
    for id in ["right-name", "right-artist"] {
        own_words(&el(id), t.is_none());
    }
    set_text(&el("right-name"), t.as_ref().map(|t| t.name.as_str()).unwrap_or("nothing yet~"));
    el("right-artist").set_inner_html(&t.as_ref().map(views::artist_links).unwrap_or_else(|| "pick a song ♡".into()));
    set_text(&el("np-name"), t.as_ref().map(|t| t.name.as_str()).unwrap_or("—"));
    el("np-artist").set_inner_html(&t.as_ref().map(views::artist_links).unwrap_or_default());
    let has_album = t.as_ref().is_some_and(|t| t.album_uri.is_some());
    for id in ["right-name", "np-name"] {
        toggle(&el(id), "alink", has_album);
    }
    render_device_info();
    document().set_title(&match &t {
        Some(t) => format!("{} · {} ♡", t.name, t.artists),
        None => "Femboy Spotify".into(),
    });
    render_now_saved();
    // the hearts under the song's name (an extension: nothing is there while it is off)
    crate::stats::draw_now_rating();
    render_play_state();
    // highlight the playing row (which rows show that song is asked in one go,
    // without copying the list)
    let rows = query_all(&main_el(), ".trow[data-index]");
    let places: Vec<usize> = rows.iter().map(|r| attr(r, "data-index").and_then(|v| v.parse().ok()).unwrap_or(usize::MAX)).collect();
    let marks: Vec<bool> = st(|s| {
        let (list, now) = (s.view_list(), s.now.as_ref());
        places.iter().map(|i| now.is_some_and(|n| list.get(*i).is_some_and(|x| x.uri == n.uri))).collect()
    });
    for (row, playing) in rows.iter().zip(marks) {
        if has_class(row, "playing") == playing {
            continue;
        }
        toggle(row, "playing", playing);
        if let Some(n) = query(row, ".tnum .n") {
            let num = attr(row, "data-n").unwrap_or_default();
            // (the note, or the drawn equalizer: the same mark the row is drawn with)
            if playing { n.set_inner_html(views::playing_mark()) } else { set_text(&n, &num) }
        }
        // (a drawn equalizer is found by the frames that step it)
        crate::motion::look_again();
    }
}

thread_local! {
    /// what the app's side was last told for the taskbar's buttons: (music plays, language)
    static TASKBAR_TOLD: std::cell::RefCell<Option<(bool, String)>> = const { std::cell::RefCell::new(None) };
}

/// Tells the app's side how the buttons on the window's preview in the Windows
/// taskbar stand (previous, play / pause, next): whether music plays, and their
/// tips in the language that is on. Only when one of the two changed. A click on
/// such a button comes back as the event "taskbar-button" (events.rs). Uses `st`.
pub fn tell_taskbar() {
    let now = (st(|s| s.playing), crate::lang::current());
    if TASKBAR_TOLD.with(|t| t.borrow().as_ref() == Some(&now)) {
        return;
    }
    let playing = now.0;
    TASKBAR_TOLD.with(|t| *t.borrow_mut() = Some(now));
    let tips: Vec<String> = ["previous", "play", "pause", "next"].iter().map(|t| crate::lang::say(t)).collect();
    spawn(async move {
        let _ = invoke_value("taskbar_state", json!({ "playing": playing, "tips": tips })).await;
    });
}

pub fn render_play_state() {
    let (playing, buffering, dj, shuffle, repeat, muted, volume, fad) =
        st(|s| (s.playing, s.buffering, s.dj_on, s.shuffle, s.repeat.clone(), s.muted, s.volume, s.fad_open));
    tell_taskbar();
    set_icon(&el("btn-play"), if playing { "pause" } else { "play" });
    if fad {
        crate::fad::draw_play(playing);
    }
    let panel = el("btn-panel");
    toggle(&panel, "vibing", playing && !buffering);
    toggle(&panel, "dj", dj);
    toggle(&el("btn-shuffle"), "active", shuffle);
    set_icon(&el("btn-repeat"), if repeat == "one" { "repeat-one" } else { "repeat" });
    toggle(&el("btn-repeat"), "active", repeat != "off");
    set_icon(&el("btn-mute"), if muted || volume == 0.0 { "volume-off" } else { "volume" });
    draw_big_play();
    // the now-playing file says whether the song plays (an extension: it looks
    // at its switch first, and writes only what the file does not say yet)
    crate::ext::write_now_playing();
    // the play log looks at the clock when the song starts or stops (a page that
    // is hidden gets its ticks only now and then)
    crate::stats::account();
}

thread_local! {
    /// what `tick` drew last (the page is only touched when something changes)
    static TICK_LAST: std::cell::RefCell<(String, String, String)> = std::cell::RefCell::default();
    /// what the sleep timer's chip says ("": it is hidden)
    static SLEEP_LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// What the sleep timer's chip in the player bar says: the time it has left, or
/// nothing while no timer runs.
fn sleep_left(s: &State) -> String {
    if s.sleep.end_of_track.is_some() {
        "end of song".into()
    } else if s.sleep.until > 0.0 {
        fmt(s.sleep.until - js_sys::Date::now())
    } else {
        String::new()
    }
}

pub fn tick() {
    crate::ext::tick(st(|s| s.position()), document().hidden());
    if document().hidden() {
        return; // minimized: nothing to draw
    }
    let (pos, dur, drag, sleep, fad) = st(|s| (s.position(), s.duration(), s.seek_drag, sleep_left(s), s.fad_open));
    // the full view has a bar and a clock of its own
    if fad {
        crate::fad::tick(pos, dur);
    }
    // the sleep timer counts down next to the song's own time
    if SLEEP_LAST.with(|l| *l.borrow() != sleep) {
        let chip = el("sleep-left");
        // (the little moon is not for the Spotify look, which has no drawings)
        let moon = if sleep.is_empty() || crate::icons::plain() { "" } else { "☾ " };
        set_text(&chip, &format!("{moon}{sleep}"));
        toggle(&chip, "hidden", sleep.is_empty());
        SLEEP_LAST.with(|l| *l.borrow_mut() = sleep);
    }
    let pct = if dur > 0.0 { pos / dur * 100.0 } else { 0.0 };
    let bar = format!("{:.2}%", pct);
    let (left, right) = (fmt(pos), format!("-{}", fmt(dur - pos)));
    let changed = TICK_LAST.with(|l| {
        let mut l = l.borrow_mut();
        let c = (l.0 != bar, l.1 != left, l.2 != right);
        *l = (bar.clone(), left.clone(), right.clone());
        c
    });
    if !drag && changed.0 {
        set_style(&el("seek-fill"), "width", &bar);
        set_style(&el("seek-knob"), "left", &bar);
    }
    if changed.1 {
        set_text(&el("time-pos"), &left);
    }
    if changed.2 {
        set_text(&el("time-left"), &right);
    }
    sync_lyrics(pos);
}

// ---------- playback (Spotify Connect) ----------
// Music plays in the built-in player or the Spotify app on a device; we send
// commands and mirror the state Spotify pushes back ("remote" events).

/// which Spotify context a list page corresponds to
pub fn context_of(v: &View) -> Option<String> {
    match v.kind.as_str() {
        "liked" => Some("liked".into()),
        "playlist" => Some(format!("spotify:playlist:{}", v.id)),
        "album" => Some(v.uri.clone()),
        // search results, history, queue: send the list itself
        _ => None,
    }
}

/// Is the list of the page `v` the one the music was started from, playing or
/// paused? A page with a context of its own (Liked Songs, a playlist, an album)
/// is known by it; a page without one (an artist's songs, a song radio) by the
/// name its list was started under. `index`: the song on screen is one of that
/// list, so music that went on somewhere else since does not count.
pub fn list_current(s: &State, v: &View) -> bool {
    if s.index < 0 {
        return false;
    }
    // (a list that is sorted or searched in is sent as the list itself, under its
    // name: the same choice `play_row` makes)
    match context_of(v).filter(|_| !views::is_reordered(v)) {
        Some(ctx) => s.ctx.as_ref() == Some(&ctx),
        None => s.ctx.is_none() && !v.title.is_empty() && s.context == v.title,
    }
}

/// Does the music play from the list of the page `v` right now? (Its big play
/// button shows "pause" then.)
pub fn list_playing(s: &State, v: &View) -> bool {
    s.playing && list_current(s, v)
}

/// The same two questions for the banner's button, which plays the featured
/// playlist (Liked Songs while the library has no playlist).
pub fn featured_current(s: &State) -> bool {
    let ctx = match views::featured(s) {
        Some(p) => format!("spotify:playlist:{}", p.id),
        None => "liked".to_string(),
    };
    s.index >= 0 && s.ctx.as_ref() == Some(&ctx)
}

pub fn featured_playing(s: &State) -> bool {
    s.playing && featured_current(s)
}

/// The big play buttons on the page (a list's, the banner's) show what a press
/// of them does now: "pause" while their own list plays. Called whenever the
/// music starts or stops; a button that shows the right picture is left alone.
fn draw_big_play() {
    for id in ["list-play", "hero-play"] {
        let Some(b) = try_el(id) else { continue };
        let on = st(|s| if id == "hero-play" { featured_playing(s) } else { list_playing(s, &s.view) });
        let name = views::big_play_icon(on);
        if attr(&b, "data-icon").as_deref() == Some(name) {
            continue;
        }
        set_icon(&b, name);
        let tip = if on { "pause".to_string() } else { attr(&b, "data-play-tip").unwrap_or_else(|| "play".into()) };
        let _ = b.set_attribute("title", &tip);
    }
}

/// the app's own built-in player (Spotify's web player in a hidden window)
pub fn is_builtin(d: &RemoteDevice) -> bool {
    d.name.to_lowercase().starts_with("web player")
}

pub fn device_name(d: &RemoteDevice) -> String {
    if is_builtin(d) { "femboy spotify (this app) ♡".into() } else { d.name.clone() }
}

// Where to start music. Keep going on a device that is playing right now; otherwise
// use our own player. Every app start makes a new web-player device and Spotify can
// keep the previous (dead) one marked active for a while, so an idle "active"
// device is not trusted and a live built-in one wins over it.
fn pick_device(s: &State) -> Option<String> {
    let active = s.devices.iter().find(|d| Some(&d.id) == s.active_device.as_ref());
    if active.is_some() && s.playing {
        return None;
    }
    let builtins: Vec<&RemoteDevice> = s.devices.iter().filter(|d| is_builtin(d)).collect();
    if let Some(b) = builtins.iter().find(|d| Some(&d.id) != s.active_device.as_ref()).or_else(|| builtins.first()) {
        return Some(b.id.clone());
    }
    if active.is_some() {
        return None;
    }
    s.devices.iter().find(|d| d.kind == "computer").or_else(|| s.devices.first()).map(|d| d.id.clone())
}

/// pick_device, but first makes sure our own player is in the device list: Spotify
/// only pushes the list when playback changes, so right after start it can be missing.
async fn choose_device() -> Option<String> {
    for i in 0..4 {
        let need = st(|s| s.player_ready && !s.devices.iter().any(is_builtin));
        if !need {
            break;
        }
        if i > 0 {
            sleep(1500).await;
        }
        match invoke::<RemoteState>("refresh_devices", json!({})).await {
            Ok(r) => st(|s| {
                s.devices = r.devices;
                s.active_device = r.active_device;
            }),
            Err(_) => break,
        }
    }
    st(|s| pick_device(s))
}

pub fn handle_remote_error(e: &str) {
    if e.contains(NO_DEVICE) {
        show_no_device();
    } else {
        toast(format!("oopsie: {e}"));
    }
}

pub fn play_from(tracks: Vec<TrackItem>, i: usize, label: &str, ctx: Option<String>) {
    st(|s| {
        s.cache_tracks(&tracks);
        s.queue = tracks;
        s.context = label.to_string();
        s.ctx = ctx;
    });
    spawn(play_index(i));
}

pub async fn play_index(i: usize) {
    let Some(t) = st(|s| s.queue.get(i).cloned()) else { return };
    // optimistic: show it right away, Spotify confirms a moment later
    st(|s| {
        s.index = i as i64;
        s.playing = true;
        s.buffering = true;
        s.duration_ms = t.duration_ms;
        s.set_pos(0.0);
    });
    set_now(t);
    let device = choose_device().await;
    let (ctx, uris) = st(|s| (s.ctx.clone(), s.queue.iter().map(|x| x.uri.clone()).collect::<Vec<_>>()));
    if let Err(e) = invoke_unit("play", json!({ "context": ctx, "uris": uris, "index": i, "device": device })).await {
        st(|s| {
            s.playing = false;
            s.buffering = false;
        });
        render_play_state();
        handle_remote_error(&e);
    }
}

pub fn control(action: &'static str) {
    spawn(async move {
        if let Err(e) = invoke_unit("control", json!({ "action": action })).await {
            handle_remote_error(&e);
        }
    });
}

pub fn next() {
    if st(|s| s.now.is_some()) {
        control("skip_next");
    }
}

pub fn prev() {
    let (has, pos) = st(|s| (s.now.is_some(), s.position()));
    if !has {
        return;
    }
    if pos > 3000.0 {
        seek_to(0.0);
    } else {
        control("skip_prev");
    }
}

pub fn toggle_play() {
    if !st(|s| s.now.is_some()) {
        // nothing was played yet: start the list on screen, or Liked Songs. (Only the
        // list that will play is copied, and only in this case.)
        let start = st(|s| match s.view.tracks.as_ref().filter(|t| !t.is_empty()) {
            Some(t) => Some((t.clone(), s.view.title.clone(), context_of(&s.view))),
            None => s.liked.as_ref().filter(|l| !l.is_empty()).map(|l| (l.clone(), "Liked Songs".to_string(), Some("liked".to_string()))),
        });
        if let Some((list, label, ctx)) = start {
            play_from(list, 0, &label, ctx);
        }
        return;
    }
    // the active device is a web player from an earlier app start (ours is the other one)
    let (stale, active, playing, index, dj) = st(|s| {
        let stale = s.devices.iter().any(|d| Some(&d.id) == s.active_device.as_ref() && is_builtin(d))
            && s.devices.iter().filter(|d| is_builtin(d)).count() > 1;
        (stale, s.active_device.is_some(), s.playing, s.index, s.dj_on)
    });
    if !active || (stale && !playing) {
        // nothing (alive) active any more: start the song again on a device
        if index >= 0 {
            spawn(play_index(index as usize));
        } else if dj {
            play_dj();
        } else {
            show_no_device();
        }
        return;
    }
    if playing {
        st(|s| {
            let p = s.position();
            s.set_pos(p);
            s.playing = false;
        });
        render_play_state();
        control("pause");
    } else {
        st(|s| {
            s.playing = true;
            let p = s.pos;
            s.set_pos(p);
        });
        render_play_state();
        control("resume");
    }
}

pub fn seek_to(ms: f64) {
    st(|s| s.set_pos(ms));
    spawn(async move {
        if let Err(e) = invoke_unit("seek", json!({ "ms": ms.round() as u64 })).await {
            handle_remote_error(&e);
        }
    });
    tick();
}

pub fn draw_volume(v: f64) {
    set_style(&el("vol-fill"), "width", &format!("{v}%"));
    set_style(&el("vol-knob"), "left", &format!("{v}%"));
    // the volume as a number, next to the bar (an extension: not there when it is off)
    let number = el("vol-pct");
    let shown = crate::ext::on("wheel-volume");
    toggle(&number, "hidden", !shown);
    if shown {
        set_text(&number, &format!("{v:.0}%"));
    }
}

// Our own player is turned up/down right on its page (instant); other devices get a
// Spotify Connect command (goes through Spotify, so it is sent less often).
fn on_builtin(s: &State) -> bool {
    let d = s.devices.iter().find(|x| Some(&x.id) == s.active_device.as_ref()).or_else(|| {
        if s.active_device.is_none() { s.devices.iter().find(|d| is_builtin(d)) } else { None }
    });
    d.is_some_and(is_builtin)
}

pub fn send_volume(v: f64) {
    let builtin = st(|s| {
        s.vol_sent_at = now_ms();
        on_builtin(s)
    });
    let v = v.round() as u16;
    spawn(async move {
        // (the player reports its new level to Spotify by itself, so other apps stay in step)
        let cmd = if builtin { "player_volume" } else { "set_volume" };
        let _ = invoke_unit(cmd, json!({ "volume": v })).await;
    });
}

/// `live`: called while dragging; sends at most every 40 ms (own player) / 200 ms (others)
pub fn set_volume(v: f64, live: bool) {
    let (vol, send) = st(|s| {
        s.volume = v.round().clamp(0.0, 100.0);
        s.muted = false;
        s.vol_touched = now_ms();
        let gap = if on_builtin(s) { 40.0 } else { 200.0 };
        (s.volume, !live || now_ms() - s.vol_sent_at >= gap)
    });
    store_set("volume", &vol);
    draw_volume(vol);
    render_play_state();
    if send {
        send_volume(vol);
    }
}

pub fn set_option(name: &'static str, value: bool) {
    spawn(async move {
        if let Err(e) = invoke_unit("set_option", json!({ "name": name, "value": value })).await {
            handle_remote_error(&e);
        }
    });
}

/// the currently playing track changed (by us or on another device)
pub fn set_now(t: TrackItem) {
    let changed = st(|s| {
        let changed = s.now.as_ref().map(|n| n.uri != t.uri).unwrap_or(true);
        s.now = Some(t.clone());
        s.index = s.queue.iter().position(|x| x.uri == t.uri).map(|i| i as i64).unwrap_or(-1);
        if changed {
            s.lyrics = None;
            s.lyrics_for = None;
            s.lyr = Default::default();
            // (the delay this song's lyrics were given, if any)
            s.lyr_delay = f64::from(crate::lyrics::delay_of(&s.lyr_delays, &t.id));
        }
        changed
    });
    if changed {
        check_sleep_on_track_change(&t.uri);
        crate::ext::track_changed(&t);
        if t.uri.starts_with("spotify:track:") {
            remember(&t);
        }
        if !t.id.is_empty() {
            spawn(load_lyrics(t.clone()));
        } else {
            st(|s| s.lyrics_for = Some(t.id.clone()));
        }
        // "loading lyrics..." (or "no lyrics") for the new song; load_lyrics draws
        // the card again when the words are here
        render_lyrics_card();
    }
    render_now();
    let name = st(|s| s.view.name.clone());
    if changed && (name == "lyrics" || name == "queue") {
        // (the lyrics of a new song start at the top)
        if name == "lyrics" {
            lyrics_to_top();
        }
        render();
    }
}

// ---------- DJ X (Spotify DJ) ----------

fn dj_card(uri: &str, name: &str, artists: &str, duration: f64) -> TrackItem {
    item(Track {
        uri: uri.into(),
        name: name.into(),
        artists: artists.into(),
        duration_ms: duration,
        image: Some(DJ_ART.into()),
        image_large: Some(DJ_ART.into()),
        ..Default::default()
    })
}

// DJ X's voice only plays in the official Spotify app, so DJ X goes there when that
// app is open on this computer (Femboy Spotify still drives it); otherwise our player.
async fn dj_device() -> (Option<String>, bool) {
    if let Ok(here) = invoke::<LocalSpotify>("local_spotify", json!({})).await {
        if here.running && !here.name.is_empty() {
            if let Ok(r) = invoke::<RemoteState>("refresh_devices", json!({})).await {
                st(|s| {
                    s.devices = r.devices;
                    s.active_device = r.active_device;
                });
            }
            let app = st(|s| {
                s.devices.iter().find(|d| !is_builtin(d) && d.name.to_lowercase() == here.name.to_lowercase()).map(|d| d.id.clone())
            });
            if let Some(id) = app {
                return (Some(id), true);
            }
        }
    }
    (choose_device().await, false)
}

pub fn play_dj() {
    st(|s| {
        s.queue.clear();
        s.index = -1;
        s.ctx = None;
        s.context = "DJ X".into();
        s.dj_on = true;
        s.playing = true;
        s.buffering = true;
        s.set_pos(0.0);
    });
    set_now(dj_card("dj:start", "DJ X is warming up ♪", "Spotify DJ", 0.0));
    spawn(async {
        let (id, voice) = dj_device().await;
        toast(if voice { "DJ X is on in your Spotify app, with his voice ♪" } else { "DJ X is on the way ♪" });
        let hint = st(|s| {
            let first = !voice && !s.dj_voice_hint;
            if first {
                s.dj_voice_hint = true;
            }
            first
        });
        if hint {
            later(3600, || toast("DJ X only talks in the Spotify app: open it to hear his voice ♡"));
        }
        if let Err(e) = invoke_unit("play_dj", json!({ "device": id })).await {
            st(|s| {
                s.playing = false;
                s.dj_on = false;
            });
            render_play_state();
            handle_remote_error(&e);
        }
    });
}

// DJ X talking: "spotify:media:000…" = DJ speaking, "spotify:media:<track id>" = DJ introducing that track
fn on_dj_media(uri: String) {
    let id = uri.rsplit(':').next().unwrap_or("").to_string();
    let dur = st(|s| s.duration_ms);
    if id.chars().all(|c| c == '0') {
        set_now(dj_card(&uri, "DJ X is talking ♪", "Spotify DJ", dur));
        return;
    }
    set_now(dj_card(&uri, "DJ X ♪ introducing...", "Spotify DJ", dur));
    spawn(async move {
        let track_uri = format!("spotify:track:{id}");
        let info = match st(|s| s.cache.get(&track_uri).cloned()) {
            Some(t) => Some(t),
            None => invoke::<Option<TrackItem>>("track_info", json!({ "uri": track_uri })).await.ok().flatten(),
        };
        if let Some(info) = info {
            let ok = st(|s| {
                if s.now.as_ref().map(|n| n.uri == uri).unwrap_or(false) {
                    s.now = Some(item(Track {
                        id: String::new(),
                        uri: uri.clone(),
                        name: format!("DJ X ♪ {}", info.name),
                        artists: format!("introducing · {}", info.artists),
                        ..Track::clone(&info)
                    }));
                    true
                } else {
                    false
                }
            });
            if ok {
                render_now();
            }
        }
    });
}

fn on_remote_track(uri: String) {
    if uri.starts_with("spotify:media:") {
        return on_dj_media(uri);
    }
    // (a stand-in row of the queue page that was played says nothing about the song)
    let known = st(|s| s.cache.get(&uri).cloned().or_else(|| s.queue.iter().find(|x| x.uri == uri && !x.is_unknown()).cloned()));
    if let Some(t) = known {
        return set_now(t);
    }
    let dur = st(|s| s.duration_ms);
    set_now(item(Track {
        uri: uri.clone(),
        id: uri.rsplit(':').next().unwrap_or("").into(),
        name: "...".into(),
        duration_ms: dur,
        ..Default::default()
    }));
    spawn(async move {
        if let Ok(Some(info)) = invoke::<Option<TrackItem>>("track_info", json!({ "uri": uri })).await {
            let ok = st(|s| {
                s.trim_cache(1);
                s.cache.insert(uri.clone(), info.clone());
                if s.now.as_ref().map(|n| n.uri == uri).unwrap_or(false) {
                    s.now = Some(info.clone());
                    true
                } else {
                    false
                }
            });
            if ok {
                render_now();
                crate::ext::track_ready(&info);
                lyrics_song_known(&info);
            }
        }
    });
}

pub fn apply_remote(r: RemoteState) {
    let (queue_changed, on_queue, new_track, next_changed) = st(|s| {
        s.devices = r.devices.clone();
        // the queue screen follows what Spotify says comes next
        let key = format!("{:?}|{:?}|{:?}", r.queue_uris, r.queue_uids, r.next_uris);
        s.queue_uris = r.queue_uris.clone();
        s.queue_uids = r.queue_uids.clone();
        s.next_uris = r.next_uris.clone();
        let queue_changed = key != s.queue_key;
        s.queue_key = key;
        // (so do the "next up" blocks, which only show the first of them)
        let next_changed = s.next_uri().map(String::as_str).unwrap_or("") != s.next_up;
        s.dj_on = r.active_device.is_some() && r.context_uri == DJ_URI;
        // (the list the music plays from, also when it was started on another device)
        s.remote_ctx = r.context_uri.clone();
        s.active_device = r.active_device.clone();
        let active = s.devices.iter().find(|d| Some(&d.id) == r.active_device.as_ref());
        s.active_device_name = active.map(device_name).or_else(|| r.active_device_name.clone());
        s.playing = r.playing;
        s.buffering = r.playing && r.buffering;
        // the sleep timer's pause has landed (or another song plays): judge again
        if s.sleep.stopped_on.is_some() && (!r.playing || s.sleep.stopped_on != r.track_uri) {
            s.sleep.stopped_on = None;
        }
        if r.duration_ms > 0.0 {
            s.duration_ms = r.duration_ms;
        }
        s.set_pos(r.position_ms);
        s.shuffle = r.shuffle;
        s.repeat = if r.repeat_track { "one" } else if r.repeat_context { "all" } else { "off" }.into();
        let new_track = r.track_uri.clone().filter(|u| s.now.as_ref().map(|n| &n.uri != u).unwrap_or(true));
        (queue_changed, s.view.name == "queue", new_track, next_changed)
    });
    if queue_changed && on_queue {
        spawn(refresh_queue());
    }
    if next_changed {
        refresh_next_up();
    }
    if let Some(v) = r.volume {
        let take = st(|s| !s.muted && now_ms() - s.vol_touched > 1500.0) && !has_class(&el("vol-bar"), "drag");
        if take {
            st(|s| s.volume = v);
            draw_volume(v);
        }
    }
    if let Some(u) = new_track {
        on_remote_track(u);
    }
    render_device_info();
    render_play_state();
    if !has_class(&el("devices-pop"), "hidden") {
        render_devices();
    }
    // Spotify says the song on screen really plays now (a clicked song is shown a
    // moment before that): the extensions may judge it, once per start. Not the song
    // the sleep timer is pausing: it is judged when the user plays it again
    let held = st(|s| s.sleep.stopped_on.clone());
    if let Some(uri) = r.track_uri.as_deref().filter(|u| r.playing && held.as_deref() != Some(*u)) {
        let confirmed = st(|s| {
            let t = s.now.clone().filter(|n| n.uri == uri && s.confirmed_uri != uri)?;
            s.confirmed_uri = uri.to_string();
            Some(t)
        });
        if let Some(t) = confirmed {
            crate::ext::track_confirmed(&t);
        }
        if uri.starts_with("spotify:episode:") {
            crate::ext::episode_playing(uri);
        }
    }
}

// ---------- devices ----------

/// The picture of a kind of device in the devices pop-up. Each is an art slot
/// (icons.rs): the drawn device once its picture is dropped in, until then the
/// icon the pop-up always showed for it.
pub fn kind_icon(kind: &str) -> &'static str {
    match kind {
        "speaker" | "car" => "device-speaker",
        "tv" | "cast" | "console" => "device-tv",
        // (a watch is a small phone here: it used to show the album picture)
        "phone" | "tablet" | "watch" => "device-phone",
        _ => "device-computer",
    }
}

pub fn render_device_info() {
    let (name, dj, ctx, elsewhere) = st(|s| {
        // (music that plays on a device that is not this app's own player)
        let elsewhere = s.playing && s.active_device.is_some() && !on_builtin(s);
        (s.active_device_name.clone(), s.dj_on, s.context.clone(), elsewhere)
    });
    let what = if dj { "DJ X" } else { "Now playing" };
    let title = match &name {
        Some(n) => format!("{what} • on {n}"),
        None if !ctx.is_empty() => format!("{what} • {ctx}"),
        None => what.into(),
    };
    set_text(&el("right-title"), &title);
    // the button is "on" (its dot) only while the music plays somewhere else, or
    // while its pop-up is open: playing right here is the usual case, not a mode
    let b = el("btn-devices");
    toggle(&b, "active", elsewhere || !has_class(&el("devices-pop"), "hidden"));
    let _ = b.set_attribute("title", &name.map(|n| format!("playing on {n}")).unwrap_or_else(|| "devices".into()));
}

pub fn render_devices() {
    let html = st(|s| {
        if s.devices.is_empty() {
            return format!(
                r#"<p class="dev-empty">the built-in player is waking up (｡•́︿•̀｡)<br>{}</p>"#,
                if s.player_ready { "give it a few seconds" } else { r#"<button class="chip" data-player-login>sign in to it</button>"# }
            );
        }
        // our own player on top
        let mut list: Vec<&RemoteDevice> = s.devices.iter().filter(|d| is_builtin(d)).collect();
        list.extend(s.devices.iter().filter(|d| !is_builtin(d)));
        list.iter()
            .map(|d| {
                format!(
                    r#"<button class="dev {}" data-device="{}">{}<span class="dev-name">{}</span><span class="dev-meta">{}</span></button>"#,
                    if d.active { "active" } else { "" },
                    esc(&d.id),
                    crate::icons::icon(if is_builtin(d) { "heart" } else { kind_icon(&d.kind) }),
                    esc(&device_name(d)),
                    if d.active { (if s.playing { "playing ♪" } else { "connected" }).to_string() } else { esc(&d.kind) }
                )
            })
            .collect()
    });
    el("devices-list").set_inner_html(&html);
}

pub fn toggle_devices(force: Option<bool>) {
    let pop = el("devices-pop");
    let show = force.unwrap_or_else(|| has_class(&pop, "hidden"));
    // (a click anywhere closes it: nothing is done while it is closed already)
    if show == !has_class(&pop, "hidden") {
        return;
    }
    toggle(&pop, "hidden", !show);
    if show {
        render_devices();
    }
    // (the button's dot is on while the pop-up is open)
    render_device_info();
}

pub fn pick_device_from_list(id: String) {
    let (active, index) = st(|s| (s.active_device.clone(), s.index));
    if active.as_deref() == Some(id.as_str()) {
        return toggle_devices(Some(false));
    }
    toggle_devices(Some(false));
    spawn(async move {
        let res = if active.is_some() {
            toast("moving the music ♡");
            invoke_unit("transfer", json!({ "device": id })).await
        } else if index >= 0 {
            let (ctx, uris) = st(|s| (s.ctx.clone(), s.queue.iter().map(|x| x.uri.clone()).collect::<Vec<_>>()));
            invoke_unit("play", json!({ "context": ctx, "uris": uris, "index": index, "device": id })).await
        } else {
            invoke_unit("transfer", json!({ "device": id })).await
        };
        if let Err(e) = res {
            handle_remote_error(&e);
        }
    });
}

// ---------- built-in player ----------
// Spotify's web player runs hidden inside the app and plays the music itself.

pub fn show_no_device() {
    if !st(|s| s.player_ready) {
        return show_player_setup();
    }
    // signed in, but the player hasn't shown up in Spotify Connect yet
    toast("the built-in player is waking up, try again in a few seconds ♡");
}

fn show_player_setup() {
    leave_small_mode();
    remove_class(&el("nodevice"), "hidden");
}

pub fn hide_player_setup() {
    add_class(&el("nodevice"), "hidden");
}

pub fn player_login() {
    hide_player_setup();
    spawn(async {
        match invoke_unit("player_login", json!({})).await {
            Ok(()) => toast("sign in to Spotify in the little window ♡"),
            Err(e) => toast(format!("oopsie: {e}")),
        }
    });
}

pub fn on_player_ready() {
    st(|s| s.player_ready = true);
    hide_player_setup();
    toast("the built-in player is ready, music plays right here now ♡");
}

async fn check_player() {
    match invoke::<bool>("player_status", json!({})).await {
        Ok(ready) => {
            st(|s| s.player_ready = ready);
            if !ready {
                show_player_setup();
            }
        }
        Err(e) => toast(format!("built-in player: {e}")),
    }
}

// ---------- Liked Songs ----------

pub fn save_current() {
    if let Some(t) = st(|s| s.now.clone()) {
        toggle_saved(t, None);
    }
}

/// Save to / remove from Liked Songs. The heart updates at once; Spotify confirms after.
pub fn toggle_saved(t: TrackItem, want: Option<bool>) {
    if t.id.is_empty() || !t.uri.starts_with("spotify:track:") {
        return;
    }
    // (a stand-in row of the queue page has no name yet: it would go into Liked
    // Songs as "...")
    if t.is_unknown() {
        return toast("that song is still loading~");
    }
    let save = want.unwrap_or_else(|| !st(|s| s.saved.contains(&t.id)));
    apply_saved(&t, save);
    spawn(async move {
        match invoke_unit("set_saved", json!({ "id": t.id, "saved": save })).await {
            Ok(()) => toast(if save { "added to Liked Songs ♡" } else { "removed from Liked Songs" }),
            Err(e) => {
                apply_saved(&t, !save);
                toast(format!("couldn't update Liked Songs: {e}"));
            }
        }
    });
}

/// A heart button (`btn`) was pressed for the song `t`: the song is liked or
/// unliked, and one that is liked by it gets a little burst over that button.
pub fn press_like(t: TrackItem, btn: &Element) {
    let likes = t.uri.starts_with("spotify:track:") && !t.id.is_empty() && !t.is_unknown() && !st(|s| s.saved.contains(&t.id));
    // (where the button is, asked first: liking may draw the page again)
    let r = btn.get_bounding_client_rect();
    toggle_saved(t, None);
    if likes && r.width() > 0.0 {
        like_burst(r.left() + r.width() / 2.0, r.top() + r.height() / 2.0);
    }
}

/// The frames of the burst: art/icons/heart-pop-1.png to heart-pop-6.png.
const BURST_FRAMES: usize = 6;

thread_local! {
    /// the burst that plays right now: its picture, and the timer that steps it
    static BURST: std::cell::RefCell<Option<(Element, gloo_timers::callback::Interval)>> = const { std::cell::RefCell::new(None) };
}

/// Plays the burst once around the point (x, y) of the window: a picture laid over
/// the page that shows its six frames in about a third of a second and is gone.
/// Only once all six are dropped in (until then the heart just pops, as it always
/// did), and not in the Spotify look, in Lite mode or for someone who asked for
/// less motion.
fn like_burst(x: f64, y: f64) {
    if crate::icons::plain() || crate::motion::calm() || crate::icons::frames("heart-pop", BURST_FRAMES) != BURST_FRAMES {
        return;
    }
    // (the first burst loads its frames; its own first frames may come a moment late)
    crate::icons::preload_frames("heart-pop", BURST_FRAMES);
    // one at a time: a burst that still plays makes way
    end_burst();
    let Some(body) = document().body() else { return };
    let Ok(pic) = document().create_element("img") else { return };
    pic.set_class_name("heart-pop");
    let _ = pic.set_attribute("alt", "");
    let _ = pic.set_attribute("src", &crate::icons::frame_src("heart-pop", 1));
    set_style(&pic, "left", &format!("{x:.0}px"));
    set_style(&pic, "top", &format!("{y:.0}px"));
    let _ = body.append_child(&pic);
    let mut frame = 1;
    let timer = gloo_timers::callback::Interval::new(58, move || {
        frame += 1;
        if frame > BURST_FRAMES {
            // (the timer goes with the picture: nothing is left running)
            return end_burst();
        }
        BURST.with(|b| {
            if let Some((pic, _)) = b.borrow().as_ref() {
                let _ = pic.set_attribute("src", &crate::icons::frame_src("heart-pop", frame));
            }
        });
    });
    BURST.with(|b| *b.borrow_mut() = Some((pic, timer)));
}

/// Takes the burst's picture off the page and stops its timer.
fn end_burst() {
    if let Some((pic, timer)) = BURST.with(|b| b.borrow_mut().take()) {
        pic.remove();
        drop(timer);
    }
}

fn apply_saved(t: &TrackItem, on: bool) {
    let on_liked = st(|s| {
        if on {
            s.saved.insert(t.id.clone());
            if let Some(l) = s.liked.as_mut() {
                if !l.iter().any(|x| x.id == t.id) {
                    l.insert(0, t.clone());
                }
            }
        } else {
            s.saved.remove(&t.id);
            if let Some(l) = s.liked.as_mut() {
                l.retain(|x| x.id != t.id);
            }
        }
        if s.view.kind == "liked" {
            s.view.tracks = s.liked.clone();
            true
        } else {
            false
        }
    });
    if on_liked {
        render();
    } else {
        refresh_saved_marks();
    }
    // only the liked mark of the playing song: its covers and lyrics stay as they are
    render_now_saved();
}

/// swaps the hearts on the rows on screen (with a little pop)
fn refresh_saved_marks() {
    let buttons = query_all(&main_el(), ".tlike[data-like]");
    let places: Vec<usize> = buttons.iter().map(|b| attr(b, "data-like").and_then(|v| v.parse().ok()).unwrap_or(usize::MAX)).collect();
    // which of those rows are liked, asked in one go (no copy of the list or of the liked set)
    let marks: Vec<Option<bool>> = st(|s| {
        let list = s.view_list();
        places.iter().map(|i| list.get(*i).map(|t| s.saved.contains(&t.id))).collect()
    });
    for (b, on) in buttons.iter().zip(marks) {
        let Some(on) = on else { continue };
        if has_class(b, "on") == on {
            continue;
        }
        toggle(b, "on", on);
        let _ = b.set_attribute("data-tip", views::like_tip(on));
        let _ = b.set_attribute("aria-label", views::like_tip(on));
        if crate::icons::plain() {
            b.set_inner_html(&views::like_mark(on));
        } else if let Some(im) = query(b, "img") {
            let _ = im.set_attribute("src", &format!("art/icons/{}.png", if on { "liked" } else { "add" }));
            remove_class(&im, "pop");
            let _ = im.unchecked_ref::<web_sys::HtmlElement>().offset_width();
            add_class(&im, "pop");
        }
    }
}

// ---------- rows ----------

/// play row i of what's on screen (sorted / filtered lists send the list itself)
pub fn play_row(i: usize) {
    // like Spotify: a song picked from search results or history is followed by
    // songs like it (Spotify's song radio), not by the other, unrelated results
    let Some((t, radio)) = st(|s| Some((s.view_track(i)?, s.view.kind == "search" || s.view.name == "recent"))) else { return };
    // (a queued song that is still being looked up: its row is only a stand-in, and
    // the player bar would show "..." for as long as it plays)
    if t.is_unknown() {
        return toast("that song is still loading~");
    }
    if radio {
        return play_with_radio(t);
    }
    // the list that will play (the one copy the play queue needs) and how it is sent
    let (list, label, ctx) = st(|s| {
        let v = &s.view;
        if v.name == "queue" {
            (s.view_tracks(), if s.context.is_empty() { "queue".to_string() } else { s.context.clone() }, None)
        } else {
            (s.view_tracks(), v.title.clone(), if views::is_reordered(v) { None } else { context_of(v) })
        }
    });
    play_from(list, i, &label, ctx);
}

fn play_with_radio(t: TrackItem) {
    let seq = st(|s| {
        s.radio_seq += 1;
        s.queue = vec![t.clone()];
        s.index = 0;
        s.radio_seq
    });
    // show it right away; the similar songs arrive a moment later
    set_now(t.clone());
    st(|s| {
        s.playing = true;
        s.buffering = true;
    });
    render_play_state();
    spawn(async move {
        let similar: Vec<TrackItem> = invoke::<Vec<TrackItem>>("song_radio", json!({ "id": t.id }))
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|x| x.uri != t.uri)
            .collect();
        if st(|s| s.radio_seq != seq) {
            return; // something else was picked meanwhile
        }
        let mut list = vec![t.clone()];
        list.extend(similar);
        play_from(list, 0, &format!("{} radio", t.name), None);
    });
}

/// Shuffle+ (an extension): plays `tracks` in a truly random order. Spotify's own
/// shuffle keeps songs of one artist apart and favours some; this is a plain
/// Fisher-Yates shuffle, sent as a list of its own (so Spotify's history shows no
/// playlist for it), with Spotify's shuffle switched off.
pub fn shuffle_plus(mut tracks: Vec<TrackItem>, label: &str) {
    // what is in the bin would only be skipped song by song
    st(|s| {
        if crate::trash::in_use(s) {
            tracks.retain(|t| !crate::trash::is_binned(s, t));
        }
    });
    if tracks.is_empty() {
        return toast("no songs here to shuffle~");
    }
    for i in (1..tracks.len()).rev() {
        let j = (js_sys::Math::random() * (i + 1) as f64) as usize;
        tracks.swap(i, j.min(i));
    }
    // (a list without a context is sent as one page of at most 500 songs)
    tracks.truncate(500);
    if st(|s| std::mem::replace(&mut s.shuffle, false)) {
        render_play_state();
        set_option("shuffle", false);
    }
    toast(format!("Shuffle+: {} songs in a new order ✧", tracks.len()));
    play_from(tracks, 0, &format!("{label} (shuffle+)"), None);
}

/// "Shuffle+" in a page's menu, and its key: the songs of the page on screen.
pub fn shuffle_plus_page() {
    if !crate::ext::on("shuffle-plus") {
        return toast("Shuffle+ is switched off: its switch is on the Extensions tab");
    }
    let (tracks, label) = st(|s| (s.view_tracks(), if s.view.title.is_empty() { "songs".to_string() } else { s.view.title.clone() }));
    shuffle_plus(tracks, &label);
}

/// A click on a song row, like Spotify's: a plain click selects that row alone,
/// with Ctrl the row is added to the selection or taken out of it again, with
/// Shift every row from the one clicked before (without Shift) to this one is
/// selected.
pub fn select_row(i: usize, ctrl: bool, shift: bool) {
    st(|s| {
        let v = &mut s.view;
        v.fit_sel();
        let rows: Vec<usize> = if shift {
            let from = v.sel_anchor.unwrap_or(i);
            (from.min(i)..=from.max(i)).collect()
        } else if ctrl {
            let mut rows = v.sel.clone();
            match rows.binary_search(&i) {
                Ok(at) => {
                    rows.remove(at);
                }
                Err(at) => rows.insert(at, i),
            }
            rows
        } else {
            vec![i]
        };
        if !shift || v.sel_anchor.is_none() {
            v.sel_anchor = Some(i);
        }
        v.set_sel(rows);
    });
    mark_selected();
}

/// Ctrl+A: selects every song row of the page (nothing happens on a page without any).
pub fn select_all() {
    let n = st(|s| {
        let v = &mut s.view;
        let n = match (v.name.as_str(), v.tab.as_str()) {
            // the search page shows all its songs on one tab, the first four on another
            ("search", "songs") => v.list().len(),
            ("search", "all") => v.list().len().min(4),
            ("search", _) => 0,
            ("list" | "queue" | "artist" | "recent", _) => v.list().len(),
            _ => 0,
        };
        if n > 0 {
            v.sel_anchor = Some(0);
            v.set_sel((0..n).collect());
        }
        n
    });
    if n > 0 {
        mark_selected();
        // (one song has the ordinary menu of a song)
        if n == 1 {
            toast("1 song selected");
        } else {
            toast(format!("{n} songs selected: right click one for what to do with them"));
        }
    }
}

/// Escape: no row stays selected. Says whether one was.
pub fn clear_selection() -> bool {
    let had = st(|s| {
        let had = !s.view.sel.is_empty();
        s.view.set_sel(Vec::new());
        had
    });
    if had {
        mark_selected();
    }
    had
}

/// Shows the selection on the rows that are on screen (the rows a long list draws
/// later get it from views::RowOpts).
fn mark_selected() {
    let rows = query_all(&main_el(), ".trow[data-index]");
    let places: Vec<usize> = rows.iter().map(|r| attr(r, "data-index").and_then(|v| v.parse().ok()).unwrap_or(usize::MAX)).collect();
    let marks: Vec<bool> = st(|s| places.iter().map(|i| s.view.is_selected(*i)).collect());
    for (row, on) in rows.iter().zip(marks) {
        toggle(row, "selected", on);
    }
}

/// re-draws only the rows (keeps the search box focused while typing)
pub fn refresh_rows() {
    let ok = st(|s| {
        if s.view.tracks.is_none() {
            return false;
        }
        let shown = views::shown_tracks(s, &s.view);
        s.view.shown = Some(shown);
        // (the rows show other songs now: what was selected by row number is let go)
        s.view.fit_sel();
        true
    });
    if ok { draw_rows() } else { render() }
}

/// draws the rows of the list on screen again (same songs, same order)
fn draw_rows() {
    if draw_rows_as_set() {
        fix_list_window();
    }
}

/// The same, with a long list's drawn part left as `view.win` says (`draw_rows`
/// moves it to where the panel is scrolled). False: there were no rows to draw
/// over, and the whole page was drawn instead.
fn draw_rows_as_set() -> bool {
    let main = main_el();
    let Some(boxed) = query(&main, ".tracks") else {
        render();
        return false;
    };
    let html = st(|s| {
        let shown = s.view.shown.take().unwrap_or_default();
        let html = views::rows_html(s, &shown);
        s.view.shown = Some(shown);
        html
    });
    boxed.set_outer_html(&html);
    hydrate(&main);
    true
}

/// Long lists draw only the rows near the screen (a 500-song playlist would otherwise
/// keep 2000+ pictures in memory). Called after drawing and while scrolling: moves
/// the drawn part along when the screen gets near its edge.
pub fn fix_list_window() {
    // (a strip shows no list: there is nothing to measure, and every resize of the
    // strip would draw the hidden list's first rows; it is drawn when the page is back)
    if st(|s| s.small()) {
        return;
    }
    let main = main_el();
    let Some(top) = query(&main, ".tracks .trow-pad.top") else { return };
    // a row's height: from the first drawn row to the one after it (two elements are
    // looked up, not all the hundred rows)
    let measured = query(&main, ".tracks .trow[data-index]")
        .and_then(|a| {
            let b = a.next_element_sibling().filter(|b| b.has_attribute("data-index"))?;
            Some(b.get_bounding_client_rect().top() - a.get_bounding_client_rect().top())
        })
        .unwrap_or(0.0);
    let (len, win, old_h) = st(|s| (s.view.shown.as_ref().map(Vec::len).unwrap_or(0), s.view.win, s.view.row_h));
    if len <= views::WINDOW_FROM {
        return;
    }
    let old_h = if old_h > 0.0 { old_h } else { views::ROW_H };
    let h = if measured > 10.0 { measured } else { old_h };
    let screen = main.get_bounding_client_rect();
    let start = top.get_bounding_client_rect().top();
    let first = ((screen.top() - start) / h).floor().max(0.0) as usize;
    let last = (((screen.bottom() - start) / h).ceil().max(0.0) as usize).min(len);
    let (a, b) = if win.1 == 0 { (0, views::WINDOW_FIRST.min(len)) } else { (win.0, win.1.min(len)) };
    let covered = a <= first.saturating_sub(8) && b >= (last + 8).min(len);
    if covered && (h - old_h).abs() < 0.5 {
        return;
    }
    st(|s| {
        s.view.win = (first.saturating_sub(30), (last + 30).min(len));
        s.view.row_h = h;
    });
    draw_rows();
}

// ---------- jump to the playing song ----------

/// Liked Songs as a context: the app's own word for it, or Spotify's (the user's collection).
fn is_liked_context(ctx: &str) -> bool {
    ctx == "liked" || (ctx.starts_with("spotify:user:") && ctx.ends_with(":collection"))
}

/// Is `v` the page of the list the context names?
fn shows_context(v: &View, ctx: &str) -> bool {
    if is_liked_context(ctx) {
        return v.kind == "liked";
    }
    match ctx.strip_prefix("spotify:playlist:") {
        Some(id) => v.kind == "playlist" && v.id == id,
        None => v.kind == "album" && v.uri == ctx,
    }
}

/// T, or a click on "Now playing" above the big cover: opens the list the music
/// plays from, scrolled to the song that plays.
pub fn jump_to_playing() {
    // (the list is behind the full view: the view makes way for it)
    crate::fad::close();
    let found = st(|s| {
        let uri = s.now.as_ref()?.uri.clone();
        // The list the music was started from here is the one while the song that
        // plays is one of its songs (`index`). Anything else was started on another
        // device, or Spotify went on by itself: then its own word is all there is.
        let ctx = s.ctx.clone().filter(|_| s.index >= 0).unwrap_or_else(|| s.remote_ctx.clone());
        let here = shows_context(&s.view, &ctx);
        Some((uri, ctx, here, s.dj_on))
    });
    let Some((uri, ctx, here, dj)) = found else { return toast("nothing is playing yet~") };
    if dj || ctx == DJ_URI {
        return toast("DJ X picks his songs as he goes: there is no list to jump to");
    }
    let is_list = is_liked_context(&ctx) || ctx.starts_with("spotify:playlist:") || ctx.starts_with("spotify:album:");
    if !here && !is_list {
        // no list is known (search results, a song radio, a sorted list): the song
        // may still be on the page that is open
        if st(|s| s.view.shown.as_ref().is_some_and(|l| l.iter().any(|t| t.uri == uri))) {
            return jump_to_row(&uri);
        }
        return toast("this song was not started from a list that can be opened");
    }
    // (the page that is already open is not opened a second time: open_album would
    // not even try)
    if !here {
        if is_liked_context(&ctx) { open_liked() } else { open_card(ctx) }
    }
    // the jump waits for the page to have its songs: a list that is opened only now
    // is still loading (render_if makes the jump then)
    let seq = st(|s| {
        s.pending_jump = Some((s.view.seq, uri));
        s.view.seq
    });
    jump_if_waiting(seq);
}

/// Makes the jump that waits for the page `seq`, once that page is on screen with
/// its songs.
fn jump_if_waiting(seq: u64) {
    let uri = st(|s| {
        let ready = s.view.seq == seq && !s.view.loading && s.view.tracks.is_some();
        if ready && s.pending_jump.as_ref().is_some_and(|p| p.0 == seq) { s.pending_jump.take().map(|p| p.1) } else { None }
    });
    if let Some(uri) = uri {
        jump_to_row(&uri);
    }
}

/// Scrolls the list on screen to the song `uri`, about a third down the panel, and
/// selects its row.
fn jump_to_row(uri: &str) {
    let found = st(|s| {
        let list = s.view.shown.as_ref()?;
        let (i, len) = (list.iter().position(|t| t.uri == uri)?, list.len());
        // a long list draws only the rows near the screen (fix_list_window): the
        // ones around the song now
        if len > views::WINDOW_FROM {
            s.view.win = (i.saturating_sub(30), (i + 30).min(len));
        }
        Some((i, len > views::WINDOW_FROM))
    });
    let Some((i, long)) = found else { return toast("this song is not in the list") };
    let main = main_el();
    if long && !draw_rows_as_set() {
        return;
    }
    let Some(row) = query(&main, &format!(".tracks .trow[data-index=\"{i}\"]")) else { return };
    // where the row is in what scrolls, measured on screen like fix_list_window does
    let top = row.get_bounding_client_rect().top() - main.get_bounding_client_rect().top() + f64::from(main.scroll_top());
    main.set_scroll_top((top - f64::from(main.client_height()) / 3.0).max(0.0).round() as i32);
    select_row(i, false, false);
}

// ---------- artist, album, radio, cards ----------

pub fn open_artist(uri: String) {
    if uri.is_empty() || st(|s| s.view.name == "artist" && s.view.uri == uri) {
        return;
    }
    let view = st(|s| {
        let mut v = s.new_view("artist");
        v.uri = uri.clone();
        v.loading = true;
        v.tracks = Some(vec![]);
        v
    });
    let seq = view.seq;
    go(view, true);
    spawn(load_artist(seq, uri));
}

/// Asks for the artist `uri` and gives what comes to their page `seq`.
async fn load_artist(seq: u64, uri: String) {
    match invoke::<ArtistPage>("artist_page", json!({ "uri": uri })).await {
        Ok(a) => {
            st(|s| {
                s.cache_tracks(&a.top);
                s.update_view(seq, |v| {
                    v.image = a.image.clone();
                    v.top = a.top.clone();
                    v.albums = a.albums.clone();
                    v.singles = a.singles.clone();
                    v.loading = false;
                    v.error = None;
                    v.title = a.name.clone();
                    v.tracks = Some(a.top.clone());
                });
            });
            render_if(seq);
        }
        Err(e) => fail_view(seq, &e),
    }
}

pub fn open_album(uri: String) {
    if uri.is_empty() || st(|s| s.view.kind == "album" && s.view.uri == uri) {
        return;
    }
    let view = st(|s| {
        let mut v = s.new_view("list");
        v.kind = "album".into();
        v.uri = uri.clone();
        v.loading = true;
        v
    });
    let seq = view.seq;
    go(view, true);
    spawn(load_album(seq, uri));
}

/// Asks for the album `uri` and gives what comes to its page `seq`.
async fn load_album(seq: u64, uri: String) {
    match invoke::<AlbumPage>("album_page", json!({ "uri": uri })).await {
        Ok(al) => {
            let links = al
                .artists
                .iter()
                .map(|a| format!(r#"<span class="alink" data-artist="{}">{}</span>"#, esc(&a.uri), esc(&a.name)))
                .collect::<Vec<_>>()
                .join(", ");
            let sub_html = format!("{links}{}", if al.year > 0 { format!(" · {}", al.year) } else { String::new() });
            st(|s| {
                s.cache_tracks(&al.tracks);
                s.update_view(seq, |v| {
                    v.title = al.name.clone();
                    v.image = al.image.clone();
                    v.sub_html = Some(sub_html.clone());
                    v.sub = al.artists.iter().map(|a| a.name.clone()).collect::<Vec<_>>().join(", ");
                    v.tracks = Some(al.tracks.clone());
                    v.loading = false;
                    v.error = None;
                });
            });
            render_if(seq);
        }
        Err(e) => fail_view(seq, &e),
    }
}

pub fn open_radio(t: TrackItem) {
    let view = st(|s| {
        let mut v = s.new_view("list");
        v.kind = "radio".into();
        // (the song the radio is made from: what "try again" asks for)
        v.id = t.id.clone();
        v.title = format!("{} Radio", t.name);
        v.sub = format!("songs like {} by {}", t.name, t.artists);
        v.image = t.image_large.clone().or_else(|| t.image.clone());
        v.loading = true;
        v
    });
    let seq = view.seq;
    go(view, true);
    spawn(load_radio(seq, t.id.clone()));
}

/// Asks for songs like the song `id` and gives them to the radio page `seq`.
async fn load_radio(seq: u64, id: String) {
    match invoke::<Vec<TrackItem>>("song_radio", json!({ "id": id })).await {
        Ok(tracks) => {
            st(|s| {
                s.cache_tracks(&tracks);
                s.update_view(seq, |v| {
                    v.tracks = Some(tracks.clone());
                    v.loading = false;
                    v.error = None;
                });
            });
            render_if(seq);
        }
        Err(e) => fail_view(seq, &e),
    }
}

pub fn open_card(uri: String) {
    if uri.starts_with("spotify:artist:") {
        return open_artist(uri);
    }
    if uri.starts_with("spotify:album:") {
        return open_album(uri);
    }
    if uri.contains(":collection") {
        return open_liked();
    }
    if let Some(id) = uri.strip_prefix("spotify:playlist:") {
        let p = st(|s| {
            s.playlists.iter().find(|p| p.id == id).cloned().or_else(|| s.home_items.get(id).cloned()).unwrap_or_else(|| {
                let c = s.cards.get(&uri);
                Playlist {
                    id: id.into(),
                    name: c.map(|c| c.name.clone()).unwrap_or_else(|| "playlist".into()),
                    owner: c.map(|c| c.sub.clone()).unwrap_or_default(),
                    image: c.and_then(|c| c.image.clone()),
                    ..Default::default()
                }
            })
        });
        open_playlist(p);
    }
}

// ---------- recently played, queue ----------

pub fn open_recent() {
    let history: Vec<TrackItem> = store_get("history", vec![]);
    let view = st(|s| {
        let mut v = s.new_view("recent");
        v.title = "Recently played".into();
        v.cards = s.recent_cards.clone();
        v.tracks = Some(history);
        v
    });
    let seq = view.seq;
    go(view, true);
    spawn(load_recent(seq));
}

/// Asks Spotify where the user listened lately and gives the cards to the history
/// page `seq` (the songs played here are on it already).
async fn load_recent(seq: u64) {
    match invoke::<Vec<Card>>("recent_spotify", json!({})).await {
        Ok(cards) => {
            st(|s| {
                forget_old_cards(s);
                for c in &cards {
                    s.cards.insert(c.uri.clone(), c.clone());
                }
                s.recent_cards = Some(cards.clone());
                s.update_view(seq, |v| {
                    v.cards = Some(cards.clone());
                    v.error = None;
                });
            });
            render_if(seq);
        }
        Err(e) => fail_view(seq, &e),
    }
}

pub fn open_queue() {
    let view = st(|s| {
        let mut v = s.new_view("queue");
        v.title = "Queue".into();
        v.tracks = Some(vec![]);
        v
    });
    go(view, true);
    spawn(refresh_queue());
}

/// fetches info for queued songs we haven't seen yet, then draws
async fn refresh_queue() {
    let (seq, missing) = st(|s| {
        let missing: Vec<String> = s.queue_uris.iter().chain(s.next_uris.iter()).filter(|u| !s.cache.contains_key(*u)).cloned().collect();
        (s.view.seq, missing)
    });
    if st(|s| s.view.name != "queue") {
        return;
    }
    if !missing.is_empty() {
        if let Ok(list) = invoke::<Vec<TrackItem>>("tracks_info", json!({ "uris": missing })).await {
            st(|s| s.cache_tracks(&list));
        }
    }
    render_if(seq);
}

pub fn clear_queue() {
    spawn(async {
        match invoke_unit("clear_queue", json!({})).await {
            Ok(()) => {
                st(|s| {
                    s.queue_uris.clear();
                    s.queue_uids.clear();
                });
                render();
                toast("queue cleared");
            }
            Err(e) => handle_remote_error(&e),
        }
    });
}

// ---------- next up ----------
// The song that comes next is shown in two places: in the full view, and in the
// side panel while its lyrics card has nothing to show.

/// Has the side panel's lyrics card nothing to show (nothing plays, or the song is
/// known to have no lyrics)? Not while they are still being asked for: the card
/// would shrink and grow again with every song.
fn lyrics_card_empty(s: &State) -> bool {
    match &s.now {
        Some(t) => s.lyrics.is_none() && s.lyrics_for.as_deref() == Some(t.id.as_str()),
        None => true,
    }
}

/// Which of the two places show the song that comes next right now: (the full
/// view, the side panel).
fn next_up_places(s: &State) -> (bool, bool) {
    (s.fad_open && s.fad.next, !s.covered() && lyrics_card_empty(s))
}

/// Draws the "next up" blocks again: called when the first song of what follows
/// changes (apply_remote) and when one of the two places comes or goes. A song that
/// is not known (DJ X, a radio, music started elsewhere, a thinned-out cache) is
/// asked from Spotify first, the way the queue page does. While neither place shows
/// it nothing is asked.
pub fn refresh_next_up() {
    let (uri, known) = st(|s| {
        s.next_up = s.next_uri().cloned().unwrap_or_default();
        let (fad, side) = next_up_places(s);
        let uri = if fad || side { s.next_uri().cloned() } else { None };
        let known = uri.as_ref().and_then(|u| s.cache.get(u).cloned());
        (uri, known)
    });
    draw_next_up(known.as_ref());
    let Some(uri) = uri.filter(|_| known.is_none()) else { return };
    spawn(async move {
        let Ok(list) = invoke::<Vec<TrackItem>>("tracks_info", json!({ "uris": [uri.clone()] })).await else { return };
        // (it may not be what comes next any more: then the newer look draws)
        let found = st(|s| {
            s.cache_tracks(&list);
            if s.next_uri() == Some(&uri) { s.cache.get(&uri).cloned() } else { None }
        });
        if let Some(t) = found {
            draw_next_up(Some(&t));
        }
    });
}

/// Shows `t` as the song that comes next where it is shown now (`None`: nothing
/// is known to follow), and hides the block where it is not.
fn draw_next_up(t: Option<&TrackItem>) {
    let (fad_open, (fad, side)) = st(|s| (s.fad_open, next_up_places(s)));
    if fad_open {
        crate::fad::draw_next(t.filter(|_| fad));
    }
    let block = el("next-up");
    let Some(t) = t.filter(|_| side) else { return add_class(&block, "hidden") };
    remove_class(&block, "hidden");
    // (the same song again: its picture is not put in a second time)
    if attr(&block, "data-uri").as_deref() == Some(t.uri.as_str()) {
        return;
    }
    let _ = block.set_attribute("data-uri", &t.uri);
    block.set_inner_html(&format!(
        r#"<img src="{}" alt="" draggable="false"><span class="next-up-text"><span class="next-up-label">next up</span><span class="next-up-name">{}</span><span class="next-up-artist">{}</span></span>"#,
        views::thumb(&t.image, views::small_thumbs()),
        esc(&t.name),
        esc(&t.artists),
    ));
}

// ---------- follow artists, save albums ----------

async fn load_follows() {
    let artists = invoke::<Vec<String>>("collection_set", json!({ "set": "artist" })).await;
    let coll = invoke::<Vec<String>>("collection_set", json!({ "set": "collection" })).await;
    st(|s| {
        if let Ok(a) = artists {
            s.followed = a.into_iter().collect();
        }
        if let Ok(c) = coll {
            s.saved_albums = c.into_iter().filter(|u| u.starts_with("spotify:album:")).collect();
        }
    });
}

pub fn toggle_follow(uri: String) {
    if uri.is_empty() {
        return;
    }
    let artist = uri.starts_with("spotify:artist:");
    let on = !st(|s| if artist { s.followed.contains(&uri) } else { s.saved_albums.contains(&uri) });
    let apply = move |uri: &str, v: bool| {
        st(|s| {
            let set = if artist { &mut s.followed } else { &mut s.saved_albums };
            if v {
                set.insert(uri.to_string());
            } else {
                set.remove(uri);
            }
        });
        render();
    };
    apply(&uri, on);
    spawn(async move {
        match invoke_unit("set_followed", json!({ "uri": uri, "on": on })).await {
            Ok(()) => toast(match (artist, on) {
                (true, true) => "following ♡",
                (true, false) => "unfollowed",
                (false, true) => "saved to Your Library ♡",
                (false, false) => "removed from Your Library",
            }),
            Err(e) => {
                apply(&uri, !on);
                toast(format!("couldn't update: {e}"));
            }
        }
    });
}

// ---------- your own playlists ----------

/// small pink dialog asking for a name (or a yes/no when `confirm_only`).
/// One at a time: while it is open, another call gets `None` at once (it would
/// otherwise take over the buttons and leave the first caller waiting forever).
pub async fn ask_name(title: &str, value: &str, ok: &str, confirm_only: bool, text: &str) -> Option<String> {
    let boxed = el("askbox");
    if !has_class(&boxed, "hidden") {
        return None;
    }
    let (tx, rx) = futures_channel::oneshot::channel::<Option<String>>();
    let tx = std::rc::Rc::new(std::cell::RefCell::new(Some(tx)));
    set_text(&el("ask-title"), title);
    set_text(&el("ask-text"), text);
    toggle(&el("ask-text"), "hidden", text.is_empty());
    let inp = input("ask-input");
    toggle(&inp, "hidden", confirm_only);
    inp.set_value(value);
    set_text(&el("ask-ok"), ok);
    // deleting gets the red button (and so do "reset everything" and "empty the bin")
    toggle(&el("ask-ok"), "danger", confirm_only && matches!(ok, "delete" | "reset" | "empty"));
    remove_class(&boxed, "hidden");
    if confirm_only {
        // nothing to type in: the keys go to "cancel", the harmless one
        later(30, || {
            let _ = html_el("ask-cancel").focus();
        });
    } else {
        let i = inp.clone();
        later(30, move || {
            let _ = i.focus();
            i.select();
        });
    }
    let done = {
        let tx = tx.clone();
        move |result: Option<String>| {
            add_class(&el("askbox"), "hidden");
            html_el("ask-ok").set_onclick(None);
            html_el("ask-cancel").set_onclick(None);
            html_el("askbox").set_onkeydown(None);
            if let Some(tx) = tx.borrow_mut().take() {
                let _ = tx.send(result);
            }
        }
    };
    let ok_cb = {
        let done = done.clone();
        Closure::<dyn Fn()>::new(move || {
            let v = input("ask-input").value().trim().to_string();
            done(if confirm_only { Some(String::new()) } else if v.is_empty() { None } else { Some(v) });
        })
    };
    let cancel_cb = {
        let done = done.clone();
        Closure::<dyn Fn()>::new(move || done(None))
    };
    // Enter and Escape anywhere in the dialog (a yes/no has no text field to catch
    // them), by the key's place on the keyboard
    let key_cb = {
        let done = done.clone();
        let tabbed = std::cell::Cell::new(false);
        Closure::<dyn Fn(web_sys::KeyboardEvent)>::new(move |e: web_sys::KeyboardEvent| match e.code().as_str() {
            "Tab" => tabbed.set(true),
            "Enter" | "NumpadEnter" => {
                // someone who walked to "cancel" with Tab means cancel: the button takes it
                if tabbed.get() && event_element(&e).is_some_and(|t| t.id() == "ask-cancel") {
                    return;
                }
                // not also a press of the button that has the focus; and a key still
                // held from the click that opened the dialog answers nothing
                e.prevent_default();
                // (the dialog's answer is not also a key for the app's own key
                // handler, which would find the dialog gone and look the key up)
                e.stop_propagation();
                if !e.repeat() {
                    html_el("ask-ok").click();
                }
            }
            "Escape" => {
                e.stop_propagation();
                done(None);
            }
            // Space presses the button that has the focus: kept away from the app's own
            // key handler, which would start or stop the music instead
            "Space" => e.stop_propagation(),
            _ => {}
        })
    };
    html_el("ask-ok").set_onclick(Some(ok_cb.as_ref().unchecked_ref()));
    html_el("ask-cancel").set_onclick(Some(cancel_cb.as_ref().unchecked_ref()));
    html_el("askbox").set_onkeydown(Some(key_cb.as_ref().unchecked_ref()));
    let result = rx.await.unwrap_or(None);
    drop((ok_cb, cancel_cb, key_cb));
    result
}

async fn reload_playlists() {
    if let Ok(p) = invoke::<Vec<Playlist>>("playlists", json!({})).await {
        st(|s| s.playlists = p);
        render_side_thumbs();
        load_playlist_index().await;
    }
}

/// Which of the playlists that can be edited hold which song. The app's side
/// keeps that list (it reads every playlist anyway when it lists them); here it is
/// turned round, song by song, for the "Add to playlist" menu and the playlist tags.
/// Asked for after the playlists were listed.
async fn load_playlist_index() {
    let Ok(index) = invoke::<std::collections::HashMap<String, Vec<String>>>("playlist_index", json!({})).await else { return };
    st(|s| {
        s.in_playlists.clear();
        for (playlist, uris) in index {
            for uri in uris {
                note_in_playlist(s, uri, &playlist);
            }
        }
    });
}

/// The song `uri` is in the playlist `id` (now).
fn note_in_playlist(s: &mut State, uri: String, id: &str) {
    let ids = s.in_playlists.entry(uri).or_default();
    if !ids.iter().any(|x| x == id) {
        ids.push(id.to_string());
    }
}

/// The playlist tags on the rows say something else now (they are an extension:
/// nothing is drawn again while it is off).
fn redraw_tags() {
    if st(|s| crate::ext::is_on(s, "playlist-tags") && s.view.tracks.is_some()) {
        render();
    }
}

/// A playlist was just made: the library learns of it and its page opens.
async fn open_new_playlist(id: String, name: String) {
    reload_playlists().await;
    // (Spotify can be a moment late with a new playlist's name: the library is told
    // the name it was just given, so no nameless playlist is shown meanwhile)
    let p = st(|s| {
        let found = s.playlists.iter_mut().find(|p| p.id == id)?;
        if found.name.is_empty() {
            found.name = name.clone();
        }
        Some(found.clone())
    })
    .unwrap_or(Playlist { id, name, owner: "you".into(), editable: true, ..Default::default() });
    render_side_thumbs();
    open_playlist(p);
}

pub fn create_playlist() {
    spawn(async {
        let n = st(|s| s.playlists.iter().filter(|p| p.owner == "you").count() + 1);
        let Some(name) = ask_name("new playlist ♡", &format!("My Playlist #{n}"), "create", false, "").await else { return };
        match invoke::<String>("playlist_create", json!({ "name": name })).await {
            Ok(id) => {
                toast(format!("made {name} ♡"));
                open_new_playlist(id, name).await;
            }
            Err(e) => toast(format!("couldn't make the playlist: {e}")),
        }
    });
}

/// "Make a copy" in a playlist's menu: a new playlist of the user's own with
/// everything the playlist holds. The app's side reads the playlist itself: the
/// page's list is not the whole of it (a song that is in it twice shows once).
pub fn copy_playlist(id: String, name: String) {
    spawn(async move {
        let text = "A new playlist of your own with the same songs, in the same order.";
        let Some(new_name) = ask_name("copy playlist", &format!("{name} (copy)"), "copy", false, text).await else { return };
        toast("copying the playlist...");
        match invoke::<String>("playlist_copy", json!({ "playlist": id, "name": new_name })).await {
            Ok(new_id) => {
                toast(format!("made {new_name} ♡"));
                open_new_playlist(new_id, new_name).await;
            }
            Err(e) => {
                // (it may have been made without all its songs: the library shows it then)
                reload_playlists().await;
                toast(format!("couldn't copy the playlist: {e}"));
            }
        }
    });
}

/// The uris of these songs, each one once, in their order.
fn unique_uris(tracks: &[TrackItem]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    tracks.iter().filter(|t| t.uri.starts_with("spotify:track:") && seen.insert(t.uri.as_str())).map(|t| t.uri.clone()).collect()
}

/// "Save as playlist" in a page's menu: a new playlist with the songs the page
/// shows, in the order it shows them (a sorted list, an album, the queue, search
/// results, a song radio, an artist's popular songs).
pub fn save_as_playlist() {
    let (uris, title) = st(|s| (unique_uris(s.view_list()), s.view.title.clone()));
    if uris.is_empty() {
        return toast("no songs here to save~");
    }
    spawn(async move {
        let text = format!("A new playlist with the {} this page shows, in this order. Songs only, at most 2000.", count_songs(uris.len()));
        let default = if title.is_empty() { "My Playlist".to_string() } else { title };
        let Some(name) = ask_name("save as playlist", &default, "save", false, &text).await else { return };
        let id = match invoke::<String>("playlist_create", json!({ "name": name })).await {
            Ok(id) => id,
            Err(e) => return toast(format!("couldn't make the playlist: {e}")),
        };
        match invoke_unit("playlist_add_many", json!({ "playlist": id, "uris": uris })).await {
            Ok(()) => toast(format!("saved as {name} ♡")),
            Err(e) => toast(format!("{name} was made, but the songs did not get in: {e}")),
        }
        open_new_playlist(id, name).await;
    });
}

/// "3 songs", "1 song".
fn count_songs(n: usize) -> String {
    if n == 1 { "1 song".to_string() } else { format!("{n} songs") }
}

/// "Remove duplicates" in the menu of a playlist that can be edited. The page
/// cannot count them (its list shows every song once): the app's side counts on
/// the playlist itself, and it alone decides which entries go: the later copies.
pub fn remove_duplicates(id: String, name: String) {
    let seq = st(|s| s.view.seq);
    spawn(async move {
        let n = match invoke::<usize>("playlist_duplicates", json!({ "playlist": id })).await {
            Ok(n) => n,
            Err(e) => return toast(format!("couldn't look for duplicates: {e}")),
        };
        if n == 0 {
            return toast("no duplicates ♡");
        }
        let what = if n == 1 { "1 duplicate".to_string() } else { format!("{n} duplicates") };
        let text = format!("{name} keeps the first copy of every song; the later copies are taken out.");
        if ask_name(&format!("remove {what}?"), "", "remove", true, &text).await.is_none() {
            return;
        }
        match invoke::<usize>("playlist_dedupe", json!({ "playlist": id })).await {
            Ok(0) => toast("no duplicates ♡"),
            Ok(removed) => {
                st(|s| {
                    if let Some(p) = s.playlists.iter_mut().find(|p| p.id == id) {
                        p.total = (p.total - removed as f64).max(0.0);
                    }
                });
                toast(if removed == 1 { "removed 1 duplicate ♡".to_string() } else { format!("removed {removed} duplicates ♡") });
                // the playlist's page (if it is still the open one) is loaded again
                if st(|s| s.view.seq == seq && s.view.kind == "playlist" && s.view.id == id) {
                    load_playlist_tracks(seq, id).await;
                }
            }
            Err(e) => toast(format!("couldn't remove the duplicates: {e}")),
        }
    });
}

/// "Add all to playlist…" in a page's menu: the songs the page shows.
pub fn add_page_to_playlist(p: Playlist) {
    let tracks = st(|s| s.view_tracks());
    add_many_to_playlist(p, tracks);
}

/// Adds songs to the end of a playlist, in their order. The ones it holds already
/// are left out (after asking): nothing gets into a playlist twice unnoticed.
pub fn add_many_to_playlist(p: Playlist, tracks: Vec<TrackItem>) {
    let uris = unique_uris(&tracks);
    if uris.is_empty() {
        return toast("no songs to add~");
    }
    spawn(async move {
        let (new, held): (Vec<String>, Vec<String>) = st(|s| uris.into_iter().partition(|u| !s.in_playlists.get(u).is_some_and(|ids| ids.contains(&p.id))));
        if new.is_empty() {
            return toast(format!("{} has all of these songs already ♡", p.name));
        }
        if !held.is_empty() {
            let title = format!("{} already in {}", if held.len() == 1 { "1 song is".to_string() } else { format!("{} songs are", held.len()) }, p.name);
            let text = format!("Only the other {} will be added.", count_songs(new.len()));
            if ask_name(&title, "", "add", true, &text).await.is_none() {
                return;
            }
        }
        match invoke_unit("playlist_add_many", json!({ "playlist": p.id, "uris": new })).await {
            Ok(()) => {
                let on_page = st(|s| {
                    if let Some(x) = s.playlists.iter_mut().find(|x| x.id == p.id) {
                        x.total += new.len() as f64;
                    }
                    for uri in &new {
                        note_in_playlist(s, uri.clone(), &p.id);
                    }
                    (s.view.kind == "playlist" && s.view.id == p.id).then_some(s.view.seq)
                });
                toast(format!("added {} to {} ♡", count_songs(new.len()), p.name));
                match on_page {
                    // the playlist's own page shows them
                    Some(seq) => load_playlist_tracks(seq, p.id).await,
                    None => redraw_tags(),
                }
            }
            Err(e) => toast(format!("couldn't add them: {e}")),
        }
    });
}

pub fn rename_playlist(p: Playlist) {
    spawn(async move {
        let Some(name) = ask_name("rename playlist", &p.name, "rename", false, "").await else { return };
        if name == p.name {
            return;
        }
        match invoke_unit("playlist_rename", json!({ "playlist": p.id, "name": name })).await {
            Ok(()) => {
                st(|s| {
                    if s.view.kind == "playlist" && s.view.id == p.id {
                        s.view.title = name.clone();
                    }
                });
                reload_playlists().await;
                render();
                toast("renamed ♡");
            }
            Err(e) => toast(format!("couldn't rename: {e}")),
        }
    });
}

pub fn remove_playlist(p: Playlist) {
    spawn(async move {
        let own = p.owner == "you";
        let ok = ask_name(
            &if own { format!("delete {}?", p.name) } else { format!("remove {}?", p.name) },
            "",
            if own { "delete" } else { "remove" },
            true,
            if own { "It disappears from Your Library." } else { "It leaves Your Library; you can follow it again later." },
        )
        .await;
        if ok.is_none() {
            return;
        }
        match invoke_unit("playlist_unfollow", json!({ "playlist": p.id })).await {
            Ok(()) => {
                // a playlist that is gone is not kept among the sidebar's pins, nor
                // as the one the home page's banner waits for at every start
                crate::pages::forget_pin(&p.id);
                st(|s| {
                    if s.home_cfg.hero == p.id {
                        s.home_cfg.hero.clear();
                        s.home_cfg.save();
                    }
                });
                reload_playlists().await;
                toast(if own { "deleted" } else { "removed from Your Library" });
                go_home();
            }
            Err(e) => toast(format!("couldn't remove it: {e}")),
        }
    });
}

pub fn add_all_to_queue(tracks: Vec<TrackItem>) {
    spawn(async move {
        let list: Vec<TrackItem> = tracks.into_iter().take(50).collect();
        toast(format!("adding {} songs to the queue...", list.len()));
        for t in &list {
            if let Err(e) = invoke_unit("add_to_queue", json!({ "uri": t.uri })).await {
                return handle_remote_error(&e);
            }
        }
        toast("added to queue ♪");
    });
}

pub fn add_to_playlist(p: Playlist, t: TrackItem) {
    spawn(async move {
        // a song the playlist holds already goes in a second time only when that is wanted
        if st(|s| s.in_playlists.get(&t.uri).is_some_and(|ids| ids.contains(&p.id))) {
            let text = format!("{} is in this playlist already. Add it a second time?", t.name);
            if ask_name(&format!("already in {}", p.name), "", "add again", true, &text).await.is_none() {
                return;
            }
        }
        match invoke_unit("playlist_add", json!({ "playlist": p.id, "uri": t.uri })).await {
            Ok(()) => {
                let redraw = st(|s| {
                    if let Some(x) = s.playlists.iter_mut().find(|x| x.id == p.id) {
                        x.total += 1.0;
                    }
                    note_in_playlist(s, t.uri.clone(), &p.id);
                    if s.view.kind == "playlist" && s.view.id == p.id {
                        // (a playlist's page shows a song once, however often it is in it)
                        if let Some(list) = s.view.tracks.as_mut().filter(|l| !l.iter().any(|x| x.uri == t.uri)) {
                            list.push(t.clone());
                            return true;
                        }
                    }
                    false
                });
                if redraw {
                    render();
                } else {
                    redraw_tags();
                }
                toast(format!("added to {} ♡", p.name));
            }
            Err(e) => toast(format!("couldn't add it: {e}")),
        }
    });
}

/// `here`: the playlist's id, its title and the `seq` of its page, as they were
/// when the song's menu was opened.
pub fn remove_from_playlist(t: TrackItem, here: (String, String, u64)) {
    let (id, title, seq) = here;
    spawn(async move {
        match invoke_unit("playlist_remove", json!({ "playlist": id, "uri": t.uri })).await {
            Ok(()) => {
                st(|s| {
                    let mut removed = 0.0;
                    s.update_view(seq, |v| {
                        if let Some(list) = v.tracks.as_mut() {
                            list.retain(|x| x.uri != t.uri);
                        }
                    });
                    if let Some(p) = s.playlists.iter_mut().find(|x| x.id == id) {
                        removed += 1.0;
                        p.total = (p.total - removed).max(0.0);
                    }
                    // (every copy of the song went: the playlist no longer holds it)
                    if let Some(ids) = s.in_playlists.get_mut(&t.uri) {
                        ids.retain(|x| *x != id);
                    }
                });
                render_if(seq);
                toast(format!("removed from {title}"));
            }
            Err(e) => toast(format!("couldn't remove it: {e}")),
        }
    });
}

pub fn add_to_queue(t: TrackItem) {
    spawn(async move {
        match invoke_unit("add_to_queue", json!({ "uri": t.uri })).await {
            Ok(()) => {
                st(|s| s.cache_tracks(std::slice::from_ref(&t)));
                toast("added to queue ♪");
            }
            Err(e) => handle_remote_error(&e),
        }
    });
}

/// "Quick queue" (an extension): the button on a row adds its song to the queue.
pub fn queue_row(i: usize) {
    if let Some(t) = st(|s| s.view_track(i)) {
        add_to_queue(t);
    }
}

/// "Play next": the songs go to the front of the queue, in their order, so the
/// first of them plays right after the current song. The app's side sends the
/// device its whole queue again for that; a device that does not take it gets the
/// songs the usual way, at the end of the queue.
pub fn play_next(tracks: Vec<TrackItem>) {
    spawn(async move {
        // (the app's side takes that many at once, like "Add to queue" does)
        let list: Vec<TrackItem> = tracks.into_iter().filter(|t| t.uri.starts_with("spotify:track:")).take(50).collect();
        if list.is_empty() {
            return;
        }
        let uris: Vec<&str> = list.iter().map(|t| t.uri.as_str()).collect();
        let said = if list.len() == 1 { format!("{} plays next ♪", list[0].name) } else { format!("{} songs play next ♪", list.len()) };
        match invoke_unit("play_next", json!({ "uris": uris })).await {
            Ok(()) => {
                st(|s| s.cache_tracks(&list));
                toast(said);
            }
            Err(e) if e.contains(NO_DEVICE) => handle_remote_error(&e),
            Err(e) => {
                toast(format!("couldn't put it first ({e}): adding to the end of the queue instead"));
                for t in &list {
                    if let Err(e) = invoke_unit("add_to_queue", json!({ "uri": t.uri })).await {
                        return handle_remote_error(&e);
                    }
                }
                st(|s| s.cache_tracks(&list));
                toast("added to queue ♪");
            }
        }
    });
}

/// The remove button of a queued song on the queue page. `uid`: the id the device
/// gave that queue entry (the button carries it). The entry's song is looked up by
/// that id; an entry the device gave no id is found by the button's row. The app's
/// side gets the id and the song, never a place in the queue.
pub fn queue_remove(uid: &str, btn: &Element) {
    let row = closest(btn, ".trow[data-index]").and_then(|r| attr(&r, "data-index")).and_then(|i| i.parse::<usize>().ok());
    let uri = st(|s| {
        // (by the row: the song drawn there must still be at that place in the
        // queue, which may have changed before the page was drawn again)
        let at = if uid.is_empty() {
            row.filter(|i| {
                let drawn = s.view_list().get(*i).map(|t| &t.uri);
                s.queue_uids.get(*i).is_none_or(|u| u.is_empty()) && s.queue_uris.get(*i) == drawn
            })
        } else {
            s.queue_uids.iter().position(|u| u == uid)
        };
        s.queue_uris.get(at?).cloned()
    });
    let Some(uri) = uri else { return toast("that song is not in the queue any more") };
    let uid = uid.to_string();
    spawn(async move {
        // (the page is drawn again when the device says what its queue is now)
        match invoke_unit("queue_remove", json!({ "uid": uid, "uri": uri })).await {
            Ok(()) => toast("removed from the queue"),
            Err(e) if e.contains(NO_DEVICE) => handle_remote_error(&e),
            Err(e) => toast(format!("couldn't remove it from the queue: {e}")),
        }
    });
}

/// More songs than this are saved to Liked Songs at once only after asking.
const SAVE_MANY_ASK: usize = 50;

/// Saves many songs to Liked Songs, or removes them (a selection's menu). The
/// hearts change at once; Spotify is told song by song.
pub fn set_saved_many(tracks: Vec<TrackItem>, save: bool) {
    let tracks: Vec<TrackItem> = tracks.into_iter().filter(|t| !t.id.is_empty() && t.uri.starts_with("spotify:track:") && !t.is_unknown()).collect();
    // (only the ones that change)
    let tracks: Vec<TrackItem> = st(|s| tracks.into_iter().filter(|t| s.saved.contains(&t.id) != save).collect());
    if tracks.is_empty() {
        return toast(if save { "they are all in Liked Songs already ♡" } else { "none of them is in Liked Songs" });
    }
    spawn(async move {
        // Taking several songs out of Liked Songs at once is asked about first (Ctrl+A
        // and one click would otherwise empty it), and so is saving a great many.
        if !save || tracks.len() > SAVE_MANY_ASK {
            let (title, ok, text) = if save {
                (format!("save {}?", count_songs(tracks.len())), "save", "They are added to Liked Songs one by one: this takes a moment.")
            } else {
                (format!("remove {}?", count_songs(tracks.len())), "remove", "They are taken out of Liked Songs. Saving them again later puts them at the top, as newly liked.")
            };
            if ask_name(&title, "", ok, true, text).await.is_none() {
                return;
            }
        }
        mark_saved_many(&tracks, save);
        let mut failed = Vec::new();
        for t in &tracks {
            if invoke_unit("set_saved", json!({ "id": t.id, "saved": save })).await.is_err() {
                failed.push(t.clone());
            }
        }
        let done = count_songs(tracks.len() - failed.len());
        if failed.is_empty() {
            toast(if save { format!("added {done} to Liked Songs ♡") } else { format!("removed {done} from Liked Songs") });
        } else {
            // the ones Spotify did not take go back to what they were
            mark_saved_many(&failed, !save);
            toast(format!("couldn't update {} in Liked Songs", count_songs(failed.len())));
        }
    });
}

/// Shows these songs as liked (or not): in the state, on the rows and on the song that plays.
fn mark_saved_many(tracks: &[TrackItem], on: bool) {
    let on_liked = st(|s| {
        for t in tracks {
            if on {
                s.saved.insert(t.id.clone());
            } else {
                s.saved.remove(&t.id);
            }
        }
        if let Some(l) = s.liked.as_mut() {
            if on {
                // (the newest liked song is the first of the list)
                for t in tracks.iter().rev() {
                    if !l.iter().any(|x| x.id == t.id) {
                        l.insert(0, t.clone());
                    }
                }
            } else {
                l.retain(|x| !tracks.iter().any(|t| t.id == x.id));
            }
        }
        if s.view.kind == "liked" {
            s.view.tracks = s.liked.clone();
            true
        } else {
            false
        }
    });
    if on_liked {
        render();
    } else {
        refresh_saved_marks();
    }
    render_now_saved();
}

// ---------- sleep timer: pause after some minutes, or when this song ends ----------

pub fn sleep_label() -> String {
    st(|s| {
        if s.sleep.end_of_track.is_some() {
            return "end of song".into();
        }
        let left = ((s.sleep.until - js_sys::Date::now()) / 60000.0).round().max(0.0) as i64;
        if left > 0 { format!("{left} min left") } else { "less than a minute".into() }
    })
}

pub fn sleep_active() -> bool {
    st(|s| s.sleep.until > 0.0 || s.sleep.end_of_track.is_some())
}

pub fn clear_sleep() {
    st(|s| s.sleep = Default::default());
}

pub fn set_sleep(min: Option<u32>) {
    clear_sleep();
    let Some(min) = min else {
        st(|s| s.sleep.end_of_track = s.now.as_ref().map(|t| t.uri.clone()));
        toast("music stops when this song ends ☾");
        return;
    };
    let timer = gloo_timers::callback::Timeout::new(min * 60000, || {
        clear_sleep();
        if st(|s| s.playing) {
            control("pause");
        }
        // (the buddy goes to sleep with it)
        crate::motion::set_asleep();
        toast("sleep timer: good night ☾");
    });
    st(|s| {
        s.sleep.until = js_sys::Date::now() + f64::from(min) * 60000.0;
        s.sleep.timer = Some(timer);
    });
    toast(if min >= 60 { format!("music stops in {} hour ☾", min / 60) } else { format!("music stops in {min} minutes ☾") });
}

// "end of song": pause as soon as the next one starts
fn check_sleep_on_track_change(uri: &str) {
    let stop = st(|s| s.sleep.end_of_track.as_deref().is_some_and(|u| u != uri));
    if stop {
        clear_sleep();
        st(|s| s.sleep.stopped_on = Some(uri.to_string()));
        control("pause");
        // (the buddy goes to sleep with it)
        crate::motion::set_asleep();
        toast("sleep timer: good night ☾");
    }
}

// ---------- lyrics ----------

async fn load_lyrics(t: TrackItem) {
    let answer = invoke::<Option<LyricsData>>("lyrics", json!({ "id": t.id })).await;
    // (an answer that failed is not "Spotify has none": nobody else is asked then)
    let spotify_has_none = matches!(&answer, Ok(found) if found.as_ref().is_none_or(|d| d.lines.is_empty()));
    let mut data = answer.ok().flatten().filter(|d| !d.lines.is_empty());
    if spotify_has_none {
        data = lrclib_lyrics(&t.id).await;
    }
    show_lyrics(&t.id, data);
}

/// Asks LRCLIB for the lyrics of the song that plays (`id`), which Spotify has
/// none for. An extension: nothing is sent anywhere while its switch is off.
async fn lrclib_lyrics(id: &str) -> Option<LyricsData> {
    // the song as it is known now: one that was started elsewhere is "..." with
    // no artist until its facts arrive, and LRCLIB is asked by name
    let t = st(|s| if crate::ext::is_on(s, "lrclib") { s.now.clone().filter(|n| n.id == id) } else { None })?;
    if !t.uri.starts_with("spotify:track:") || t.name.is_empty() || t.name == "..." || t.artists.is_empty() {
        return None;
    }
    let ask = json!({ "title": t.name, "artist": t.artists, "album": t.album, "duration_s": (t.duration_ms / 1000.0).round() as u32 });
    invoke::<Option<LyricsData>>("lyrics_lrclib", ask).await.ok().flatten().filter(|d| !d.lines.is_empty())
}

/// The lyrics of the song `id` arrived (`None`: it has none). Nothing is done when
/// another song plays by now.
fn show_lyrics(id: &str, data: Option<LyricsData>) {
    let on_page = st(|s| {
        if s.now.as_ref().is_none_or(|n| n.id != id) {
            return None;
        }
        s.lyr = data.as_ref().map(crate::state::LyricsMeta::of).unwrap_or_default();
        s.lyrics = data.map(|d| d.lines);
        s.lyrics_for = Some(id.to_string());
        Some(s.view.name == "lyrics")
    });
    let Some(on_page) = on_page else { return };
    render_lyrics_card();
    // (their colours are of use to "cover colours" when the cover gave none)
    crate::ext::lyrics_ready();
    if on_page {
        // (once more: the page may still have been gliding to a line of the song before)
        lyrics_to_top();
        render();
    }
}

/// The lyrics page starts at its top: for a new song, and for its lyrics when they
/// arrive. At once, which also ends a glide to a line that is still under way.
fn lyrics_to_top() {
    let opts = web_sys::ScrollToOptions::new();
    opts.set_top(0.0);
    opts.set_behavior(web_sys::ScrollBehavior::Instant);
    main_el().scroll_to_with_scroll_to_options(&opts);
}

/// LRCLIB is asked for the song that plays, when it is known to have no lyrics
/// (and the extension is on: `lrclib_lyrics` looks). For the moments it could not
/// be asked before: its switch went on, or the song's name arrived only now.
pub fn lrclib_retry() {
    let Some(id) = st(|s| s.now.as_ref().filter(|t| s.lyrics.is_none() && s.lyrics_for.as_deref() == Some(t.id.as_str())).map(|t| t.id.clone())) else {
        return;
    };
    spawn(async move {
        if let Some(data) = lrclib_lyrics(&id).await {
            show_lyrics(&id, Some(data));
        }
    });
}

/// The facts of a song that was started elsewhere arrived (it was "..." until now).
fn lyrics_song_known(t: &TrackItem) {
    if !t.id.is_empty() {
        lrclib_retry();
    }
    // the lyrics page names the song
    if st(|s| s.view.name == "lyrics") {
        render();
    }
}

pub fn render_lyrics_card() {
    let (html, plain_text, rtl, empty, one_line) = st(|s| {
        // (the full view and the lyrics strip show one line of these lyrics)
        let one_line = s.fad_open || s.win_mode == "lyrics";
        let Some(t) = &s.now else { return (String::new(), false, false, true, one_line) };
        s.last_line = -1;
        // lines without their time are plain text: none of them is ever "the one sung now"
        let timed = crate::lyrics::timed(s);
        let html = match &s.lyrics {
            None => format!(
                r#"<p class="none" data-t>{}</p>"#,
                if s.lyrics_for.as_deref() == Some(t.id.as_str()) { "no lyrics for this one~" } else { "loading lyrics..." }
            ),
            Some(lines) if timed => lines.iter().enumerate().map(|(i, l)| format!(r#"<p data-line="{i}">{}</p>"#, esc(&l.words))).collect(),
            Some(lines) => lines.iter().map(|l| format!("<p>{}</p>", esc(&l.words))).collect(),
        };
        (html, s.lyrics.is_some() && !timed, s.lyrics.is_some() && s.lyr.rtl, lyrics_card_empty(s), one_line)
    });
    let lines = el("lyrics-lines");
    lines.set_inner_html(&html);
    toggle(&lines, "unsynced", plain_text);
    if rtl {
        let _ = lines.set_attribute("dir", "rtl");
    } else {
        // (said outright: in a Hebrew interface the page itself runs from the right)
        let _ = lines.set_attribute("dir", "ltr");
    }
    // a card with nothing to show shrinks to its title, and the song that comes
    // next is shown under it instead
    toggle(&el("lyrics-card"), "empty", empty);
    refresh_next_up();
    tint_lyrics_card();
    // another song, or its lyrics arrived: no line of it is sung yet (the next
    // tick finds the one that is)
    if one_line {
        draw_line(-1);
    }
}

/// The side card in the colours Spotify gives the song's lyrics, when the lyrics
/// page's "song colours" is on and the lyrics came with some; else in the
/// palette's own (nothing is left on the card then).
pub fn tint_lyrics_card() {
    let colours = st(|s| {
        if !s.lyr_cfg.colors || s.lyrics.is_none() {
            return None;
        }
        let bg = s.lyr.bg.clone()?;
        // (a colour that is missing is read off the background: white on dark, dark on light)
        let on_bg = || if crate::color::parse(&bg).is_some_and(|c| crate::color::luminance(c) > 0.4) { "#1a1a1a" } else { "#ffffff" }.to_string();
        Some((s.lyr.text.clone().unwrap_or_else(on_bg), s.lyr.highlight.clone().unwrap_or_else(on_bg), bg))
    });
    let card = html_el("lyrics-card");
    toggle(&card, "tinted", colours.is_some());
    let style = card.style();
    match colours {
        Some((text, highlight, bg)) => {
            let _ = style.set_property("background", &bg);
            let _ = style.set_property("--lyr-text", &text);
            let _ = style.set_property("--lyr-hi", &highlight);
        }
        None => {
            for name in ["background", "--lyr-text", "--lyr-hi"] {
                let _ = style.remove_property(name);
            }
        }
    }
}

/// Works out again which line is sung now and marks it, whatever was marked before
/// (the page was drawn anew, or the song's lyrics were shifted).
pub fn resync_lyrics() {
    let (pos, one_line) = st(|s| {
        s.last_line = -1;
        (s.position(), s.fad_open || s.win_mode == "lyrics")
    });
    // (while no line is sung yet `sync_lyrics` has nothing new to say: the full view
    // and the lyrics strip are told so here)
    if one_line {
        draw_line(-1);
    }
    sync_lyrics(pos);
}

/// The full view and the lyrics strip show one line, not the list: line `idx` of
/// the lyrics (-1: none is sung yet), and the strip the one after it too. Lyrics
/// without times never have a line that is sung: the full view shows none, the
/// strip the song's name.
fn draw_line(idx: i64) {
    let (fad, strip, now, next) = st(|s| {
        let timed = crate::lyrics::timed(s);
        let line = |i: i64| {
            let l = s.lyrics.as_ref().filter(|_| timed && i >= 0)?.get(i as usize)?;
            // (a line without words is a pause in the singing)
            Some(if l.words.trim().is_empty() { "♪".to_string() } else { l.words.clone() })
        };
        let title = s.now.as_ref().map(|t| t.name.clone()).unwrap_or_else(|| "nothing plays yet~".into());
        let (now, next) = match line(idx) {
            Some(words) => (words, line(idx + 1).unwrap_or_default()),
            // before the first line: the song's name, and the line that comes first
            None if timed => (title, line(0).unwrap_or_default()),
            None => (title, s.now.as_ref().map(|t| t.artists.clone()).unwrap_or_default()),
        };
        (s.fad_open.then(|| line(idx).unwrap_or_default()), s.win_mode == "lyrics", now, next)
    });
    if let Some(words) = fad {
        crate::fad::draw_line(&words);
    }
    if strip {
        set_text(&el("strip-now"), &now);
        set_text(&el("strip-next"), &next);
    }
}

fn sync_lyrics(pos: f64) {
    let found = st(|s| {
        let lines = s.lyrics.as_ref()?;
        if !crate::lyrics::timed(s) {
            return None; // not time-synced
        }
        // (150 ms ahead, so a line is marked as its first word is sung; and by as
        // much as the user shifted this song's lyrics)
        let at = pos + 150.0 + s.lyr_delay;
        let mut idx = -1i64;
        for (i, l) in lines.iter().enumerate() {
            if l.start_ms <= at {
                idx = i as i64;
            } else {
                break;
            }
        }
        if idx == s.last_line {
            return None;
        }
        s.last_line = idx;
        Some((idx, s.covered(), s.fad_open || s.win_mode == "lyrics"))
    });
    let Some((idx, covered, one_line)) = found else { return };
    if one_line {
        draw_line(idx);
    }
    // the lists of lines are behind the full view, or not in a strip's window:
    // they are marked again when they are back (`resync_lyrics`)
    if covered {
        return;
    }
    let main = main_el();
    for (root, is_view) in [(try_el("lyrics-lines"), false), (try_el("lyrics-view"), true)] {
        let Some(root) = root else { continue };
        for p in query_all(&root, "p[data-line]") {
            let i: i64 = attr(&p, "data-line").and_then(|v| v.parse().ok()).unwrap_or(-2);
            toggle(&p, "now", i == idx);
            toggle(&p, "past", i < idx);
        }
        // "pretty lyrics" (its class is on the page only while it is on): the
        // interludes that are over stand filled, and the frames find the new line
        if is_view && has_class(&root, "pretty") {
            crate::motion::lyrics_line(&root, idx);
        }
        if let Some(line) = query(&root, &format!("p[data-line=\"{idx}\"]")) {
            // The line sits about a third down what scrolls (the page, or the side card).
            // Measured on screen: the line's own "offset top" counts from whatever box
            // happens to be its positioned parent, and that is not the scroller.
            let (scroller, k): (&Element, f64) = if is_view { (&main, 0.35) } else { (&root, 0.3) };
            let top = scroller.scroll_top() as f64
                + (line.get_bounding_client_rect().top() - scroller.get_bounding_client_rect().top())
                - scroller.client_height() as f64 * k;
            let opts = web_sys::ScrollToOptions::new();
            opts.set_top(top);
            opts.set_behavior(web_sys::ScrollBehavior::Smooth);
            scroller.scroll_to_with_scroll_to_options(&opts);
        }
    }
}

// ---------- featured banner ----------

pub fn play_featured() {
    let pl = st(|s| views::featured_playlist(s));
    spawn(async move {
        let Some(pl) = pl else {
            let liked = match st(|s| s.liked.clone()) {
                Some(l) => l,
                None => match invoke::<Vec<TrackItem>>("liked", json!({})).await {
                    Ok(l) => {
                        st(|s| s.liked = Some(l.clone()));
                        l
                    }
                    Err(e) => return toast(e),
                },
            };
            return play_from(liked, 0, "Liked Songs", Some("liked".into()));
        };
        toast(format!("playing {} ♡", pl.name));
        match invoke::<Vec<TrackItem>>("playlist_tracks", json!({ "id": pl.id })).await {
            Ok(tracks) if !tracks.is_empty() => {
                let start = if st(|s| s.shuffle) { (js_sys::Math::random() * tracks.len() as f64) as usize } else { 0 };
                play_from(tracks, start, &pl.name, Some(format!("spotify:playlist:{}", pl.id)));
            }
            Ok(_) => {}
            Err(e) => toast(e),
        }
    });
}

// ---------- auto-update (GitHub Releases) ----------

thread_local! {
    static UPDATE_CHECKED: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

/// A check when the window comes back into view, unless one ran in the last 10 minutes.
pub fn check_for_update_soon() {
    if js_sys::Date::now() - UPDATE_CHECKED.with(|c| c.get()) > 10.0 * 60_000.0 {
        spawn(check_for_update());
    }
}

pub async fn check_for_update() {
    UPDATE_CHECKED.with(|c| c.set(js_sys::Date::now()));
    // offline or no release yet: stay quiet
    let Ok(Some(info)) = invoke::<Option<UpdateInfo>>("check_update", json!({})).await else { return };
    let is_new = st(|s| {
        let is_new = s.update.as_ref().map(|u| u.version != info.version).unwrap_or(true);
        s.update = Some(info.clone());
        is_new
    });
    remove_class(&el("bell-dot"), "hidden");
    if is_new {
        // said once per version and run: with its own card, asking whether to update
        // now (at start this is what greets the user). When something else is in the
        // way (another card, the window as a strip) a toast points at the bell.
        let strip = document().document_element().is_some_and(|r| r.has_attribute("data-mode"));
        if !strip && doc_query_all(".overlay:not(.hidden)").is_empty() {
            show_update();
        } else {
            toast(format!("femboy spotify {} is out ♡ click the bell", info.version));
        }
    }
}

pub fn show_update() {
    let Some(u) = st(|s| s.update.clone()) else { return };
    leave_small_mode();
    let text = if crate::icons::plain() {
        format!("Version {} is out (you have {}). Update now? It takes about a minute, and the app restarts by itself.", u.version, u.current)
    } else {
        format!(
            "femboy spotify {} is out~ want to update now? it takes about a minute, and the app comes right back by itself ♡ (you have {})",
            u.version, u.current
        )
    };
    set_text(&el("update-text"), &text);
    set_text(&el("update-notes"), u.notes.as_deref().unwrap_or(""));
    toggle(&el("update-notes"), "hidden", u.notes.as_deref().unwrap_or("").is_empty());
    remove_class(&el("update"), "hidden");
}

pub fn install_update() {
    let b = el("update-go");
    let _ = b.set_attribute("disabled", "");
    set_text(&b, "downloading...");
    spawn(async {
        // the app restarts when this succeeds
        if let Err(e) = invoke_unit("install_update", json!({})).await {
            toast(format!("update failed: {e}"));
            let b = el("update-go");
            let _ = b.remove_attribute("disabled");
            set_text(&b, "update & restart");
        }
    });
}

// ---------- the Customize page, the banner ----------

/// Opens the Customize page (see customize.rs) on the tab used last.
pub fn open_customize() {
    if st(|s| s.view.name == "customize") {
        return;
    }
    crate::customize::forget_drafts();
    let view = st(|s| {
        s.pending_banner = None;
        let mut v = s.new_view("customize");
        v.tab = crate::customize::start_tab();
        v
    });
    go(view, true);
}

/// Opens the Customize page on `tab`, also when the page is already open on another.
pub fn open_customize_tab(tab: &str) {
    store_set("customizeTab", &tab);
    let there = st(|s| {
        let there = s.view.name == "customize";
        if there {
            s.view.tab = tab.into();
        }
        there
    });
    if there { render() } else { open_customize() }
}

/// Draws the Themes tab again after the banner changed. Not while its title is being
/// typed: drawing would take the cursor out of the field.
fn redraw_banner_controls() {
    let typing = document().active_element().is_some_and(|a| a.id() == "banner-title");
    if !typing && st(|s| s.view.name == "customize") {
        render();
    }
}

/// The custom banner picture is 0.3-1 MB of text (a data URL). It is handed to the
/// page once, as the CSS variable `--banner` that `.hero-art` paints, instead of
/// being written into the home page's HTML on every draw. The small store flag
/// "bannerOn" tells the pages whether there is one. Called at start (before the
/// first draw) and whenever the saved banner changes.
pub fn apply_banner() {
    // (a picture made by `downscale` is plain base64; anything else must at least
    // not end the `url('...')` it is put in)
    let pic = store_get::<Option<String>>("banner", None).filter(|p| !p.contains(['\'', '\\', '\n']));
    if let Some(root) = document().document_element() {
        let style = root.unchecked_ref::<web_sys::HtmlElement>().style();
        let _ = match &pic {
            Some(p) => style.set_property("--banner", &format!("url('{p}')")),
            None => style.remove_property("--banner").map(|_| ()),
        };
    }
    if pic.is_some() {
        store_set("bannerOn", &true);
    } else {
        store_remove("bannerOn");
    }
}

pub fn reset_banner() {
    store_remove("banner");
    store_remove("bannerTitle");
    apply_banner();
    st(|s| s.pending_banner = None);
    crate::customize::forget_drafts();
    toast("banner reset ♡");
    redraw_banner_controls();
}

pub fn save_banner() {
    if let Some(title) = crate::customize::typed_title() {
        store_set("bannerTitle", &title);
    }
    let fits = match st(|s| s.pending_banner.take()) {
        Some(b) => {
            let fits = store_set("banner", &b);
            apply_banner();
            fits
        }
        None => true,
    };
    crate::customize::forget_drafts();
    toast(if fits { "banner saved ♡" } else { "that picture is too big, try a smaller one~" });
    redraw_banner_controls();
}

/// Shrinks a picked picture to at most `max_w` wide, as a JPEG data URL.
pub async fn downscale(file: web_sys::File, max_w: f64) -> Option<String> {
    let reader = web_sys::FileReader::new().ok()?;
    let p = js_sys::Promise::new(&mut |resolve, reject| {
        reader.set_onload(Some(&resolve));
        reader.set_onerror(Some(&reject));
    });
    reader.read_as_data_url(&file).ok()?;
    wasm_bindgen_futures::JsFuture::from(p).await.ok()?;
    let data = reader.result().ok()?.as_string()?;
    let im = web_sys::HtmlImageElement::new().ok()?;
    let p = js_sys::Promise::new(&mut |resolve, reject| {
        im.set_onload(Some(&resolve));
        im.set_onerror(Some(&reject));
    });
    im.set_src(&data);
    wasm_bindgen_futures::JsFuture::from(p).await.ok()?;
    let scale = (max_w / f64::from(im.natural_width())).min(1.0);
    let w = (f64::from(im.natural_width()) * scale).round() as u32;
    let h = (f64::from(im.natural_height()) * scale).round() as u32;
    let canvas: web_sys::HtmlCanvasElement = document().create_element("canvas").ok()?.unchecked_into();
    canvas.set_width(w);
    canvas.set_height(h);
    let ctx: web_sys::CanvasRenderingContext2d = canvas.get_context("2d").ok()??.unchecked_into();
    ctx.draw_image_with_html_image_element_and_dw_and_dh(&im, 0.0, 0.0, f64::from(w), f64::from(h)).ok()?;
    canvas.to_data_url_with_type_and_encoder_options("image/jpeg", &wasm_bindgen::JsValue::from_f64(0.86)).ok()
}

// ---------- sign-in / startup ----------

pub fn logout() {
    spawn(async {
        if ask_name("log out? ♡", "", "log out", true, "you can sign in again any time").await.is_none() {
            return;
        }
        if let Err(e) = invoke_unit("logout", json!({})).await {
            toast(e);
        }
        let _ = window().location().reload();
    });
}

pub fn login() {
    let b = el("btn-login");
    let _ = b.set_attribute("disabled", "");
    set_text(&b, "waiting for Spotify...");
    add_class(&el("login-error"), "hidden");
    set_text(&el("login-text"), "sign in in the Spotify window that just opened ♡");
    spawn(async {
        match invoke_unit("login", json!({})).await {
            Ok(()) => {
                add_class(&el("login"), "hidden");
                after_login().await;
            }
            Err(e) => {
                let log = invoke::<String>("log_file", json!({})).await.unwrap_or_default();
                let boxed = el("login-error");
                let text = if log.is_empty() { format!("sign-in failed: {e}") } else { format!("sign-in failed: {e}\n\nlog: {log}") };
                set_text(&boxed, &text);
                set_style(&boxed, "white-space", "pre-wrap");
                remove_class(&boxed, "hidden");
                set_text(&el("login-text"), "something went wrong (｡•́︿•̀｡) you can try again:");
            }
        }
        let b = el("btn-login");
        let _ = b.remove_attribute("disabled");
        set_text(&b, "sign in with Spotify");
    });
}

async fn after_login() {
    spawn(check_player());
    spawn(load_follows());
    load_library().await;
}

async fn load_library() {
    spawn(async {
        match invoke::<Me>("me", json!({})).await {
            Ok(me) => {
                let src = me.avatar.clone().filter(|a| !a.is_empty()).unwrap_or_else(|| NO_ARTIST.into());
                let _ = el("avatar-img").set_attribute("src", &src);
                st(|s| s.me = Some(me));
            }
            Err(_) => {}
        }
    });
    match invoke::<Vec<Playlist>>("playlists", json!({})).await {
        Ok(p) => st(|s| s.playlists = p),
        Err(e) => toast(format!("couldn't load playlists: {e}")),
    }
    // the answer is here (or will not come): an empty library is not "loading" any more
    st(|s| s.library_loaded = true);
    render_side_thumbs();
    if st(|s| s.view.name == "home") {
        render();
    }
    // (the Layout tab lists the playlists: opened before they arrived, it has none)
    crate::customize::redraw_tab("layout");
    // which playlist holds which song: the app's side worked it out while it listed them
    spawn(load_playlist_index());
    spawn(async {
        if let Ok(list) = invoke::<Vec<TrackItem>>("liked", json!({})).await {
            st(|s| {
                s.cache_tracks(&list);
                for t in &list {
                    s.saved.insert(t.id.clone());
                }
                s.liked = Some(list);
            });
        }
    });
    spawn(async {
        if let Ok(r) = invoke::<RemoteState>("remote_state", json!({})).await {
            apply_remote(r);
        }
    });
    spawn(async {
        if let Ok(Some(h)) = invoke::<Option<Vec<Shelf>>>("spotify_home", json!({})).await {
            set_home(h);
        }
    });
}

/// Logs in with the saved login. If Spotify can't be reached yet (e.g. right after
/// Windows starts, before the network is up) keeps trying instead of asking to sign
/// in again: the saved login is fine.
pub async fn connect_saved() {
    let mut attempt = 0u32;
    loop {
        match invoke_value("init", json!({})).await {
            Ok(v) => {
                if v.as_bool().unwrap_or(false) {
                    if attempt > 0 {
                        toast("connected to Spotify ♡");
                    }
                    after_login().await;
                } else {
                    // (the window may have been made a strip while Spotify was waited for)
                    leave_small_mode();
                    remove_class(&el("login"), "hidden");
                }
                return;
            }
            Err(_) => {
                if attempt == 0 {
                    toast("waiting for the internet to reach Spotify...");
                }
                attempt += 1;
                sleep((5000 * attempt).min(30000)).await;
            }
        }
    }
}
