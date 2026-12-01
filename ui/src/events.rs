//! Clicks, keys and drags: what every button on the page does.

use std::cell::{Cell, RefCell};

use gloo_timers::callback::Timeout;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{Element, Event, HtmlElement, KeyboardEvent, MouseEvent, PointerEvent};

use crate::app::*;
use crate::bridge::{self, invoke_unit, listen, listen_as};
use crate::customize;
use crate::hints;
use crate::keys;
use crate::menu::{self, At};
use crate::palette;
use crate::state::st;
use crate::util::*;

fn on(target: &web_sys::EventTarget, event: &str, f: impl FnMut(Event) + 'static) {
    let c = Closure::<dyn FnMut(Event)>::new(f);
    let _ = target.add_event_listener_with_callback(event, c.as_ref().unchecked_ref());
    c.forget();
}

fn click(id: &str, f: impl FnMut(Event) + 'static) {
    on(&el(id), "click", f);
}

fn num(e: &Element, name: &str) -> Option<usize> {
    attr(e, name)?.parse().ok()
}

fn mouse(e: &Event) -> (f64, f64) {
    let m: &MouseEvent = e.unchecked_ref();
    (f64::from(m.client_x()), f64::from(m.client_y()))
}

// ---------- drag bars (seek / volume) ----------

/// Where along a bar the pointer of a mouse event is: 0 at its start, 1 at its end.
fn bar_ratio(bar: &Element, e: &Event) -> f64 {
    let r = bar.get_bounding_client_rect();
    let x = f64::from(e.unchecked_ref::<MouseEvent>().client_x());
    let ratio = ((x - r.left()) / r.width()).clamp(0.0, 1.0);
    // (in Hebrew the volume bar is turned round and fills from the right: rtl.css.
    // The seek bar is not: a song runs from the left in every language)
    if bar.id() == "vol-bar" && crate::lang::rtl() { 1.0 - ratio } else { ratio }
}

fn bind_bar(id: &str, on_move: impl Fn(f64) + 'static, on_done: impl Fn(f64) + 'static) {
    let bar = el(id);
    let on_move = std::rc::Rc::new(on_move);
    let on_done = std::rc::Rc::new(on_done);
    let ratio = bar_ratio;
    let dragging = std::rc::Rc::new(std::cell::Cell::new(false));
    {
        let (bar2, m, d) = (bar.clone(), on_move.clone(), dragging.clone());
        on(&bar, "pointerdown", move |e| {
            let p: &PointerEvent = e.unchecked_ref();
            // only the main button drags: a right click (the seek bar's menu) or the
            // wheel's button must not start a drag that seeks when it is let go
            if p.button() != 0 {
                return;
            }
            let _ = bar2.set_pointer_capture(p.pointer_id());
            add_class(&bar2, "drag");
            d.set(true);
            m(ratio(&bar2, &e));
        });
    }
    {
        let (bar2, m, d) = (bar.clone(), on_move.clone(), dragging.clone());
        on(&bar, "pointermove", move |e| {
            if d.get() {
                m(ratio(&bar2, &e));
            }
        });
    }
    {
        let (bar2, d) = (bar.clone(), dragging.clone());
        on(&bar, "pointerup", move |e| {
            if !d.replace(false) {
                return;
            }
            remove_class(&bar2, "drag");
            on_done(ratio(&bar2, &e));
        });
    }
}

fn bind_bars() {
    bind_bar(
        "seek-bar",
        |r| {
            let Some(dur) = st(|s| s.now.as_ref().map(|t| t.duration_ms)) else { return };
            st(|s| s.seek_drag = true);
            set_style(&el("seek-fill"), "width", &format!("{}%", r * 100.0));
            set_style(&el("seek-knob"), "left", &format!("{}%", r * 100.0));
            set_text(&el("time-pos"), &fmt(r * dur));
        },
        |r| {
            st(|s| s.seek_drag = false);
            if let Some(dur) = st(|s| s.now.as_ref().map(|t| t.duration_ms)) {
                seek_to(r * dur);
            }
        },
    );
    bind_bar("vol-bar", |r| set_volume(r * 100.0, true), |r| set_volume(r * 100.0, false));
}

// ---------- the sidebar's divider (a slider) ----------

/// The line between the sidebar's buttons and the playlists is dragged like a
/// slider: it follows the pointer, and the buttons move up with it and leave under
/// the first one (which always stays), like a list under its heading, so the
/// playlists get their room. Let go, it glides to the nearest whole button; a
/// double click brings every button back. (Its listeners are on the line itself:
/// nothing runs until it is touched.)
fn bind_side_sep() {
    /// What a drag remembers: how the buttons stand, how far the pointer is from
    /// the box's lower edge, and how tall the box is now.
    struct Drag {
        fit: SideFit,
        grab: f64,
        height: f64,
    }
    let (Some(sep), Some(top_box)) = (try_el("side-sep"), try_el("side-top")) else { return };
    let drag: std::rc::Rc<RefCell<Option<Drag>>> = std::rc::Rc::default();
    {
        let (sep2, top_box, drag) = (sep.clone(), top_box.clone(), drag.clone());
        on(&sep, "pointerdown", move |e| {
            let p: &PointerEvent = e.unchecked_ref();
            if p.button() != 0 {
                return;
            }
            let Some(fit) = measure_side() else { return };
            e.prevent_default();
            // every button is there to come back into view while the line moves
            for b in doc_query_all(SIDE_BUTTONS) {
                remove_class(&b, "cut");
            }
            remove_class(&top_box, "empty");
            // the box keeps the height it has, in pixels, and follows the pointer
            // from there (no gliding while it is held)
            let height = top_box.get_bounding_client_rect().height().min(fit.full);
            add_class(&top_box, "drag");
            set_style(&top_box, "max-height", &format!("{height:.1}px"));
            let _ = sep2.set_pointer_capture(p.pointer_id());
            add_class(&sep2, "drag");
            let grab = mouse(&e).1 - (fit.top + height);
            *drag.borrow_mut() = Some(Drag { fit, grab, height });
        });
    }
    {
        let (top_box, drag) = (top_box.clone(), drag.clone());
        on(&sep, "pointermove", move |e| {
            let mut drag = drag.borrow_mut();
            let Some(d) = drag.as_mut() else { return };
            let height = (mouse(&e).1 - d.grab - d.fit.top).clamp(0.0, d.fit.full);
            if (height - d.height).abs() >= 0.5 {
                d.height = height;
                set_style(&top_box, "max-height", &format!("{height:.1}px"));
            }
        });
    }
    for done in ["pointerup", "pointercancel"] {
        let (sep2, top_box, drag) = (sep.clone(), top_box.clone(), drag.clone());
        on(&sep, done, move |_| {
            let Some(d) = drag.borrow_mut().take() else { return };
            remove_class(&sep2, "drag");
            remove_class(&top_box, "drag");
            // the box shows its lower `height` pixels: a button stays when its
            // middle is among them
            let all = d.fit.mids.len();
            let shown = d.fit.mids.iter().filter(|m| **m >= d.fit.full - d.height).count();
            crate::pages::set_side_shown(if shown >= all { None } else { Some(shown) });
            // the line glides there (style.css), and the buttons that left are put away
            set_style(&top_box, "max-height", &format!("{:.1}px", side_height(&d.fit, shown)));
            toggle(&top_box, "empty", shown == 0);
            for (i, b) in doc_query_all(SIDE_BUTTONS).iter().enumerate() {
                toggle(b, "cut", i < all - shown);
            }
            if shown >= all {
                // (all of them again: the box is its own height once more)
                later(260, apply_side_cut);
            }
        });
    }
    {
        let top_box = top_box.clone();
        on(&sep, "dblclick", move |_| {
            if crate::pages::side_shown() == usize::MAX {
                return;
            }
            crate::pages::set_side_shown(None);
            let Some(fit) = measure_side() else { return apply_side_cut() };
            for b in doc_query_all(SIDE_BUTTONS) {
                remove_class(&b, "cut");
            }
            remove_class(&top_box, "empty");
            set_style(&top_box, "max-height", &format!("{:.1}px", fit.full));
            later(260, apply_side_cut);
        });
    }
}

// ---------- the main panel (event delegation) ----------

/// What a click in the main panel can land on (the hint keys tag these too).
pub(crate) const CLICKABLE: &str = "[data-artist],[data-album],[data-like],[data-more],[data-play],[data-card],[data-tab],[data-filter],[data-open],[data-shelf],[data-playlist],[data-index],[data-line],#hero-play,#hero-edit,#list-play,#list-shuffle,#list-more,#list-sort,#album-save,#artist-follow,#queue-clear,#create-playlist,.list-find";

fn main_click(e: Event) {
    let Some(target) = event_element(&e) else { return };
    // a [data-cz] control has its own listener (bind_customize); inside a song row
    // it must not select the row as well
    if closest(&target, "[data-cz]").is_some() {
        return;
    }
    let Some(el) = closest(&target, CLICKABLE) else { return };
    let id = el.id();
    let has = |n: &str| el.has_attribute(n);
    let val = |n: &str| attr(&el, n).unwrap_or_default();
    if has_class(&el, "list-find") {
        add_class(&el, "open");
        if let Some(i) = query(&el, "input") {
            let _ = i.unchecked_ref::<HtmlElement>().focus();
        }
        return;
    }
    if !val("data-artist").is_empty() {
        return open_artist(val("data-artist"));
    }
    if !val("data-album").is_empty() {
        return open_album(val("data-album"));
    }
    if has("data-play") {
        if let Some(i) = num(&el, "data-play") {
            play_row(i);
        }
        return;
    }
    if !val("data-card").is_empty() {
        return open_card(val("data-card"));
    }
    if !val("data-tab").is_empty() {
        let tab = val("data-tab");
        let customize = st(|s| {
            // (another tab shows other rows of the list, or none: rows that are no
            // longer on screen do not stay selected)
            if s.view.tab != tab {
                s.view.set_sel(Vec::new());
            }
            s.view.tab = tab.clone();
            s.view.name == "customize"
        });
        if customize {
            store_set("customizeTab", &tab);
        }
        return render();
    }
    match id.as_str() {
        "list-more" => return menu::open_list_menu(el),
        "list-sort" => return menu::open_sort_menu(el),
        "album-save" | "artist-follow" => return toggle_follow(st(|s| s.view.uri.clone())),
        "queue-clear" => return clear_queue(),
        "create-playlist" => return create_playlist(),
        _ => {}
    }
    if has("data-like") {
        if let Some(t) = num(&el, "data-like").and_then(|i| st(|s| s.view_track(i))) {
            press_like(t, &el);
        }
        return;
    }
    if has("data-more") {
        let i = num(&el, "data-more").unwrap_or(usize::MAX);
        let t = st(|s| s.view_track(i));
        return menu::open_track_menu(t, At::Under(el), i as i64, None);
    }
    if !val("data-filter").is_empty() {
        let f = val("data-filter");
        st(|s| s.filter = f);
        return render();
    }
    match val("data-open").as_str() {
        "liked" => return open_liked(),
        "dj" => return play_dj(),
        "recent" => return open_recent(),
        _ => {}
    }
    if !val("data-shelf").is_empty() {
        return open_shelf(val("data-shelf"));
    }
    if !val("data-playlist").is_empty() {
        return open_playlist_by_id(&val("data-playlist"));
    }
    if has("data-line") {
        // (only lines that have their time carry `data-line`. Lyrics the user shifted
        // are sung that much off their times: the song goes to where the line is sung)
        let ms = num(&el, "data-line").and_then(|i| st(|s| s.lyrics.as_ref().and_then(|l| l.get(i).map(|x| x.start_ms - s.lyr_delay))));
        if let Some(ms) = ms {
            seek_to(ms.max(0.0));
        }
        return;
    }
    // like Spotify: one click selects a song, a double click (or its ▶) plays it;
    // with Ctrl or Shift held the click adds to what is selected
    if has("data-index") {
        if let Some(i) = num(&el, "data-index") {
            let m: &MouseEvent = e.unchecked_ref();
            select_row(i, m.ctrl_key(), m.shift_key());
        }
        return;
    }
    match id.as_str() {
        // the banner's picture and title, the home page's order, the featured playlist
        "hero-edit" => menu::open_hero_menu(el),
        // (a press while its playlist is the one in the player pauses it, or lets it
        // go on: it does not start the playlist over)
        "hero-play" => {
            if st(|s| featured_current(s)) { toggle_play() } else { play_featured() }
        }
        "list-play" | "list-shuffle" => {
            let (n, shuffle_now) = st(|s| (s.view.shown.as_ref().or(s.view.tracks.as_ref()).map_or(0, Vec::len), s.shuffle));
            if n == 0 {
                return;
            }
            let shuffle = id == "list-shuffle";
            // the big play button of the list that is in the player already pauses
            // it, or lets it go on, instead of starting it over
            if !shuffle && st(|s| list_current(s, &s.view)) {
                return toggle_play();
            }
            if shuffle != shuffle_now {
                set_option("shuffle", shuffle);
            }
            let start = if shuffle { (js_sys::Math::random() * n as f64) as usize } else { 0 };
            play_row(start);
        }
        _ => {}
    }
}

thread_local! {
    /// scrolling the main panel: 0 = quiet, 1 = the rows were just looked at,
    /// 2 = and the panel has scrolled again since
    static SCROLLING: Cell<u8> = const { Cell::new(0) };
}

/// The main panel scrolled. A wheel or a dragged scrollbar says so on every frame;
/// the rows of a long list are looked at (app::fix_list_window measures the page)
/// at once for the first of them and then at most every 50 ms, the last time after
/// the scrolling has stopped.
fn main_scrolled() {
    if SCROLLING.with(|s| s.get()) != 0 {
        return SCROLLING.with(|s| s.set(2));
    }
    SCROLLING.with(|s| s.set(1));
    fix_list_window();
    later(50, || {
        if SCROLLING.with(|s| s.replace(0)) == 2 {
            main_scrolled();
        }
    });
}

fn bind_main() {
    let main = main_el();
    on(&main, "click", main_click);
    on(&main, "dblclick", |e| {
        let Some(t) = event_element(&e) else { return };
        if let Some(row) = closest(&t, ".trow[data-index]") {
            if closest(&t, "button,.alink").is_none() {
                if let Some(i) = num(&row, "data-index") {
                    play_row(i);
                }
            }
        }
    });
    on(&main, "input", |e| {
        let Some(t) = event_element(&e) else { return };
        if t.id() != "list-find" {
            return;
        }
        let v = t.unchecked_ref::<web_sys::HtmlInputElement>().value();
        st(|s| s.view.filter_text = v);
        refresh_rows();
    });
    // a row of the Shortcuts tab that waits for its new key gives up when the
    // keyboard leaves it (a click somewhere else, another window)
    on(&main, "focusout", |e| {
        if let Some(t) = event_element(&e) {
            keys::left_row(&t);
        }
    });
    on(&main, "keydown", |e| {
        let Some(t) = event_element(&e) else { return };
        if t.id() == "list-find" && e.unchecked_ref::<KeyboardEvent>().code() == "Escape" {
            st(|s| s.view.filter_text.clear());
            render();
        }
    });
    // long lists draw the rows near the screen as it scrolls
    let opts = web_sys::AddEventListenerOptions::new();
    opts.set_passive(true);
    let scroll = Closure::<dyn FnMut()>::new(main_scrolled);
    let _ = main.add_event_listener_with_callback_and_add_event_listener_options("scroll", scroll.as_ref().unchecked_ref(), &opts);
    scroll.forget();
    on(&window(), "resize", |_| fix_list_window());
    on(&main, "contextmenu", |e| {
        let Some(row) = event_element(&e).and_then(|t| closest(&t, ".trow[data-index]")) else { return };
        e.prevent_default();
        let i = num(&row, "data-index").unwrap_or(usize::MAX);
        let (x, y) = mouse(&e);
        menu::open_track_menu(st(|s| s.view_track(i)), At::Point(x, y), i as i64, None);
    });
}

// ---------- sidebar, top bar, player bar ----------

thread_local! {
    static SEARCH_TIMER: RefCell<Option<Timeout>> = const { RefCell::new(None) };
}

fn bind_chrome() {
    // the sidebar: one listener for its buttons (app::render_sidebar draws some of
    // them again when the Layout tab changes them) and the playlist thumbnails
    if let Some(sidebar) = document().query_selector(".sidebar").ok().flatten() {
        on(&sidebar, "click", |e| {
            let Some(t) = event_element(&e) else { return };
            if let Some(b) = closest(&t, "#side-thumbs [data-playlist]") {
                return open_playlist_by_id(&attr(&b, "data-playlist").unwrap_or_default());
            }
            let Some(btn) = closest(&t, ".side-btn[data-nav]") else { return };
            match attr(&btn, "data-nav").unwrap_or_default().as_str() {
                "library" => {
                    let v = st(|s| s.new_view("library"));
                    go(v, true);
                }
                "create" => menu::open_create_menu(btn),
                "liked" => open_liked(),
                "queue" => open_queue(),
                "recent" => open_recent(),
                "customize" => open_customize(),
                "logout" => logout(),
                // a page some part of the app added (pages.rs)
                id => crate::pages::open(id),
            }
        });
    }

    click("btn-theme", |_| menu::open_theme_menu(el("btn-theme")));
    click("btn-lang", |_| menu::open_lang_menu(el("btn-lang")));
    click("btn-home", |_| go_home());
    click("btn-browse", |_| {
        let v = st(|s| s.new_view("library"));
        go(v, true);
    });
    click("btn-back", |_| go_back());
    click("btn-forward", |_| go_forward());
    click("btn-menu", |_| menu::open_app_menu(el("btn-menu")));
    click("btn-bell", |_| if st(|s| s.update.is_some()) { show_update() } else { toast("no new notifications ♡") });
    click("update-later", |_| add_class(&el("update"), "hidden"));
    click("whatsnew-ok", |_| add_class(&el("whatsnew"), "hidden"));
    click("update-go", |_| install_update());
    click("btn-friends", |_| toast("friend activity is coming soon~"));
    click("btn-avatar", |_| {
        toast(match st(|s| s.me.as_ref().map(|m| m.name.clone())) {
            Some(n) => format!("logged in as {n} ♡ (ribbon in the sidebar = log out)"),
            None => "not logged in".into(),
        })
    });

    click("btn-play", |_| toggle_play());
    click("btn-next", |_| next());
    click("btn-prev", |_| prev());
    click("btn-shuffle", |_| {
        let on = st(|s| {
            s.shuffle = !s.shuffle;
            s.shuffle
        });
        render_play_state();
        set_option("shuffle", on);
        toast(if on { "shuffle on ✧" } else { "shuffle off" });
    });
    click("btn-repeat", |_| {
        let r = st(|s| {
            s.repeat = match s.repeat.as_str() {
                "off" => "all",
                "all" => "one",
                _ => "off",
            }
            .into();
            s.repeat.clone()
        });
        render_play_state();
        match r.as_str() {
            "all" => set_option("repeat_context", true),
            "one" => set_option("repeat_track", true),
            _ => {
                set_option("repeat_track", false);
                set_option("repeat_context", false);
            }
        }
        toast(match r.as_str() {
            "all" => "repeat all ↻",
            "one" => "repeat one ♡",
            _ => "repeat off",
        });
    });
    click("btn-mute", |_| {
        let (muted, vol) = st(|s| (s.muted, s.volume));
        if muted {
            set_volume(vol, false);
        } else {
            st(|s| s.muted = true);
            send_volume(0.0);
            draw_volume(0.0);
            render_play_state();
        }
    });
    // the hearts of the song that plays (a like gets its little burst over the button)
    for id in ["right-add", "np-add"] {
        click(id, move |_| {
            if let Some(t) = st(|s| s.now.clone()) {
                press_like(t, &el(id));
            }
        });
    }
    click("right-title", |_| jump_to_playing());
    // the cheat sheet: a click beside its card closes it
    click("cheats", |e| {
        if event_element(&e).is_some_and(|t| t.id() == "cheats") {
            keys::close_cheats();
        }
    });
    // "Song info": the same
    click("info", |e| {
        if event_element(&e).is_some_and(|t| t.id() == "info") {
            crate::stats::close_info();
        }
    });
    // now playing: artist names open the artist, the song name opens its album,
    // right click gives the same song menu as in lists
    for id in ["np-artist", "right-artist"] {
        click(id, |e| {
            if let Some(a) = event_element(&e).and_then(|t| closest(&t, "[data-artist]")) {
                open_artist(attr(&a, "data-artist").unwrap_or_default());
            }
        });
    }
    for id in ["np-name", "right-name"] {
        click(id, |_| {
            if let Some(u) = st(|s| s.now.as_ref().and_then(|t| t.album_uri.clone())) {
                open_album(u);
            }
        });
    }
    for sel in [".np", ".right-meta"] {
        if let Some(target) = document().query_selector(sel).ok().flatten() {
            on(&target, "contextmenu", |e| {
                e.prevent_default();
                let (x, y) = mouse(&e);
                menu::open_track_menu(st(|s| s.now.clone()), At::Point(x, y), -1, None);
            });
        }
    }
    let lyrics_view = || {
        let v = st(|s| s.new_view("lyrics"));
        go(v, true);
    };
    click("btn-lyrics", move |_| if st(|s| s.view.name == "lyrics") { go_back() } else { lyrics_view() });
    click("lyrics-open", move |_| lyrics_view());
    click("btn-queue", |_| if st(|s| s.view.name == "queue") { go_back() } else { open_queue() });
    click("btn-devices", |_| toggle_devices(None));
    // the now-playing side panel (Spotify's "Now playing view" button)
    click("btn-np", |_| toggle_np_panel());
    // the headphones buddy is the DJ X button: start DJ, or let the DJ switch it up
    click("btn-panel", |_| {
        let (dj, playing) = st(|s| (s.dj_on, s.playing));
        if !dj {
            return play_dj();
        }
        if !playing {
            return toggle_play();
        }
        toast("DJ X is switching up the vibe ♪");
        spawn(async {
            if let Err(e) = invoke_unit("dj_switch", serde_json::json!({})).await {
                handle_remote_error(&e);
            }
        });
    });
    // the mini player: the window becomes a small strip that stays on top
    click("btn-mini", |_| toggle_window_mode("mini"));
    click("mode-restore", |_| set_window_mode("normal"));
    click("mode-close", |_| if bridge::has_window() { bridge::window_call("close") } else { toast("bye bye~ ♡") });
    // the full view: what plays, over the whole window (fad.rs). Its own buttons
    // are data-cz controls; a double click beside them closes it (not one on a
    // button: two quick presses of "next" are two skips)
    click("btn-full", |_| crate::fad::open_or_close());
    on(&el("fad"), "dblclick", |e| {
        if event_element(&e).is_some_and(|t| closest(&t, "button").is_none()) {
            crate::fad::close();
        }
    });
    // the side panel's "next up" (shown while the lyrics card has nothing to show)
    click("next-up", |_| {
        if st(|s| s.view.name != "queue") {
            open_queue();
        }
    });
    click("win-min", |_| bridge::window_call("minimize"));
    click("win-max", |_| bridge::window_call("toggleMaximize"));
    click("win-close", |_| if bridge::has_window() { bridge::window_call("close") } else { toast("bye bye~ ♡") });

    // devices pop-up
    on(&el("devices-list"), "click", |e| {
        let Some(t) = event_element(&e) else { return };
        if closest(&t, "[data-player-login]").is_some() {
            toggle_devices(Some(false));
            return player_login();
        }
        if let Some(b) = closest(&t, "[data-device]") {
            pick_device_from_list(attr(&b, "data-device").unwrap_or_default());
        }
    });
    on(&document(), "click", |e| {
        let Some(t) = event_element(&e) else { return };
        if closest(&t, "#devices-pop").is_none() && closest(&t, "#btn-devices").is_none() {
            toggle_devices(Some(false));
        }
    });
    click("nodevice-ok", |_| player_login());
    click("nodevice-later", |_| hide_player_setup());

    // search: as you type (a little after), or right away on Enter
    on(&el("search"), "input", |_| {
        let q = input("search").value();
        let t = Timeout::new(450, move || do_search(q));
        SEARCH_TIMER.with(|s| *s.borrow_mut() = Some(t));
    });
    // (Escape leaves the field: the app's key handler does that for every field)
    on(&el("search"), "keydown", |e| {
        if matches!(e.unchecked_ref::<KeyboardEvent>().code().as_str(), "Enter" | "NumpadEnter") {
            SEARCH_TIMER.with(|s| s.borrow_mut().take());
            do_search(input("search").value());
        }
    });

    click("btn-login", |_| login());
}

// ---------- Customize controls (data-cz="action:arg"), wherever they are drawn ----------

fn bind_customize() {
    let doc = document();
    on(&doc, "click", |e| {
        let Some(el) = event_element(&e).and_then(|t| closest(&t, "[data-cz]")) else { return };
        let cz = attr(&el, "data-cz").unwrap_or_default();
        let (action, arg) = cz.split_once(':').unwrap_or((cz.as_str(), ""));
        customize::click(action, arg, &el);
    });
    on(&doc, "change", |e| {
        if let Some(el) = event_element(&e) {
            customize::changed(&el);
        }
    });
    on(&doc, "input", |e| {
        if let Some(el) = event_element(&e) {
            customize::input(&el);
        }
    });
}

// ---------- keyboard and mouse side buttons ----------

/// Escape while a dialog is open: the same as its "later" / "cancel" button. The
/// sign-in card has no such button and stays.
fn escape_overlay(open: &Element) {
    match open.id().as_str() {
        "cheats" => keys::close_cheats(),
        "palette" => palette::close(),
        "info" => crate::stats::close_info(),
        "update" => add_class(open, "hidden"),
        "nodevice" => hide_player_setup(),
        "askbox" => html_el("ask-cancel").click(),
        _ => {}
    }
}

/// Is something being typed into this element (a field, a list to choose from, a
/// text that can be edited in place)?
fn is_field(t: &Element) -> bool {
    matches!(t.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT") || t.dyn_ref::<HtmlElement>().is_some_and(|h| h.is_content_editable())
}

/// Every key press of the app goes through here, in this order. What a key does
/// is looked up by its place on the keyboard (keys.rs), so it is the same key on
/// a Russian layout.
fn on_key(e: Event) {
    let k: &KeyboardEvent = e.unchecked_ref();
    let code = k.code();
    // safe mode on / off: works while typing and in every dialog
    if k.ctrl_key() && k.shift_key() && code == "KeyU" {
        e.prevent_default();
        return customize::toggle_safe_mode();
    }
    // the Shortcuts tab waits for an action's new key and gets Delete: the action
    // has its usual key again (the one way to give Esc back to "close")
    if code == "Delete" && keys::capturing() {
        e.prevent_default();
        if !k.repeat() {
            keys::captured("Delete");
        }
        return;
    }
    // (a modifier by itself, or a key no shortcut can use)
    let Some(combo) = keys::combo_of(k) else { return };
    // a key that is held down neither answers the Shortcuts tab nor types the
    // letter of a hint tag again (holding F would type "FF" and click a tag)
    if k.repeat() && (keys::capturing() || hints::active()) {
        e.prevent_default();
        return;
    }
    // the Shortcuts tab waits for an action's new key: this is it
    if keys::capturing() {
        e.prevent_default();
        return keys::captured(&combo);
    }
    // hint keys are on screen: the key is a letter of a tag, or takes them away
    if hints::active() {
        e.prevent_default();
        return hints::key(&code);
    }
    let action = st(|s| s.keymap.get(&combo).copied());
    // a dialog is open: only Escape does something (Space on its focused button
    // must not also start the music, nor N skip a song behind it). A dialog marked
    // data-keys="pass" lets the shortcuts through.
    // (When two are open, the one drawn on top is the one that is later in the page.)
    if let Some(open) = doc_query_all(r#".overlay:not(.hidden):not([data-keys="pass"])"#).pop() {
        // (the palette's and the cheat sheet's own keys also close them again; not
        // while the key that opened them is still held down, and in the palette's
        // field only when the key cannot type a character there)
        let types = event_element(&e).filter(is_field).is_some() && !k.ctrl_key() && !k.alt_key();
        let own_key = !k.repeat() && !types && matches!((open.id().as_str(), action), ("palette", Some("palette")) | ("cheats", Some("cheats")));
        if code == "Escape" || own_key {
            e.prevent_default();
            escape_overlay(&open);
        }
        return;
    }
    // a menu is open: the keys are its own
    if menu::is_open() {
        return menu::key(k);
    }
    // typing: no shortcuts, but Escape leaves the field and the palette still opens
    if let Some(field) = event_element(&e).filter(is_field) {
        if code == "Escape" {
            let _ = field.unchecked_ref::<HtmlElement>().blur();
        } else if action == Some("palette") && (k.ctrl_key() || k.alt_key()) {
            // (only a key that cannot type a character: a palette moved to ";" or
            // "P" must still let those be typed)
            e.prevent_default();
            if !k.repeat() {
                palette::open();
            }
        }
        return;
    }
    // every key that does something is the app's alone (Ctrl+A would otherwise
    // select the page's text, Space scroll the panel)
    if let Some(a) = action.and_then(keys::find) {
        e.prevent_default();
        // a key that is held down goes on seeking, scrolling or turning the volume,
        // but it does not skip song after song or like and unlike one
        if !k.repeat() || keys::REPEATS.contains(&a.id) {
            (a.run)();
        }
    }
}

// ---------- the mouse wheel on the volume and the seek bar (extension "wheel-volume") ----------

/// How long the wheel has to rest before what it chose is sent. One command per
/// notch would be answered out of order, and the bar would jump back and forth.
const WHEEL_REST_MS: u32 = 150;

type Listener = Closure<dyn FnMut(Event)>;

thread_local! {
    /// the listeners (volume, seek, the number's double click), kept while the
    /// extension is on so they can be taken off again
    static WHEEL: RefCell<Option<[Listener; 3]>> = const { RefCell::new(None) };
    /// where the wheel has turned the volume to, and the timer that sends it
    static WHEEL_VOLUME: RefCell<Option<(f64, Timeout)>> = const { RefCell::new(None) };
    /// the same for the place in the song (ms)
    static WHEEL_SEEK: RefCell<Option<(f64, Timeout)>> = const { RefCell::new(None) };
}

/// Which way the wheel turned: 1 away from the user (up), -1 towards them, 0 not at all.
fn wheel_turn(e: &Event) -> f64 {
    // (read by name: no WheelEvent in web-sys for this. With Shift held some
    // browsers report the turn as a sideways one)
    let delta = |axis: &str| js_get(e, axis).as_f64().unwrap_or(0.0);
    let d = if delta("deltaY") != 0.0 { delta("deltaY") } else { delta("deltaX") };
    if d < 0.0 {
        1.0
    } else if d > 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// The wheel over the volume: 5 a notch, 1 with Shift. Drawn at once, sent once
/// the wheel rests.
fn wheel_volume(e: Event) {
    let turn = wheel_turn(&e);
    if turn == 0.0 {
        return;
    }
    e.prevent_default();
    let step = if e.unchecked_ref::<MouseEvent>().shift_key() { 1.0 } else { 5.0 };
    // from where the wheel has got to, not from the volume that was sent last
    let from = WHEEL_VOLUME.with(|w| w.borrow().as_ref().map(|x| x.0)).unwrap_or_else(|| st(|s| if s.muted { 0.0 } else { s.volume }));
    let target = (from + turn * step).clamp(0.0, 100.0);
    // (what Spotify says the volume is waits meanwhile, as it does while the bar is dragged)
    st(|s| s.vol_touched = now_ms());
    draw_volume(target);
    let timer = Timeout::new(WHEEL_REST_MS, || {
        if let Some((v, _)) = WHEEL_VOLUME.with(|w| w.borrow_mut().take()) {
            set_volume(v, false);
        }
    });
    WHEEL_VOLUME.with(|w| *w.borrow_mut() = Some((target, timer)));
}

/// The wheel over the seek bar: 5 seconds a notch, sent once the wheel rests.
fn wheel_seek(e: Event) {
    let turn = wheel_turn(&e);
    let Some(dur) = st(|s| s.now.as_ref().map(|_| s.duration())) else { return };
    if turn == 0.0 || dur <= 0.0 {
        return;
    }
    e.prevent_default();
    let from = WHEEL_SEEK.with(|w| w.borrow().as_ref().map(|x| x.0)).unwrap_or_else(|| st(|s| s.position()));
    let target = (from + turn * 5000.0).min(dur - 1000.0).max(0.0);
    // shown at once: the bar and the clock go on from there
    st(|s| s.set_pos(target));
    tick();
    let timer = Timeout::new(WHEEL_REST_MS, || {
        if let Some((ms, _)) = WHEEL_SEEK.with(|w| w.borrow_mut().take()) {
            seek_to(ms);
        }
    });
    WHEEL_SEEK.with(|w| *w.borrow_mut() = Some((target, timer)));
}

/// A double click on the volume's number: type an exact one.
fn type_volume(_: Event) {
    spawn(async {
        let now = st(|s| if s.muted { 0.0 } else { s.volume });
        let Some(text) = ask_name("volume", &format!("{now:.0}"), "set", false, "a number from 0 to 100").await else { return };
        match text.trim_end_matches('%').trim().parse::<f64>() {
            Ok(v) if v.is_finite() => set_volume(v.clamp(0.0, 100.0), false),
            _ => toast("that is not a number from 0 to 100~"),
        }
    });
}

/// Puts the wheel's listeners on the volume and seek bars, or takes them off
/// again (the extension "wheel-volume" was switched; also called at start).
pub fn set_wheel(on: bool) {
    let volume = ["vol-bar", "vol-pct", "btn-mute"];
    WHEEL.with(|w| {
        let mut w = w.borrow_mut();
        if on && w.is_none() {
            let c = [Listener::new(wheel_volume), Listener::new(wheel_seek), Listener::new(type_volume)];
            for id in volume {
                let _ = el(id).add_event_listener_with_callback("wheel", c[0].as_ref().unchecked_ref());
            }
            let _ = el("seek-bar").add_event_listener_with_callback("wheel", c[1].as_ref().unchecked_ref());
            let _ = el("vol-pct").add_event_listener_with_callback("dblclick", c[2].as_ref().unchecked_ref());
            *w = Some(c);
        } else if !on {
            let Some(c) = w.take() else { return };
            for id in volume {
                let _ = el(id).remove_event_listener_with_callback("wheel", c[0].as_ref().unchecked_ref());
            }
            let _ = el("seek-bar").remove_event_listener_with_callback("wheel", c[1].as_ref().unchecked_ref());
            let _ = el("vol-pct").remove_event_listener_with_callback("dblclick", c[2].as_ref().unchecked_ref());
        }
    });
    if !on {
        // (a turn that was not sent yet is let go with the listeners)
        WHEEL_VOLUME.with(|w| w.borrow_mut().take());
        WHEEL_SEEK.with(|w| w.borrow_mut().take());
    }
}

// ---------- the seek bar's right-click menu (extension "loop") ----------

thread_local! {
    /// the listener, kept while the extension is on so it can be taken off again
    static LOOP_MENU: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

/// A right click on the seek bar: the A-B loop's menu, for the place in the song
/// the pointer is on (worked out the way a drag of the bar does).
fn loop_menu(e: Event) {
    e.prevent_default();
    let Some(dur) = st(|s| s.now.as_ref().map(|_| s.duration())).filter(|d| *d > 0.0) else { return };
    let (x, y) = mouse(&e);
    crate::ext::loop_menu(x, y, bar_ratio(&el("seek-bar"), &e) * dur);
}

/// Puts the right-click menu on the seek bar, or takes it off again (the extension
/// "loop" was switched; also called at start).
pub fn set_loop(on: bool) {
    LOOP_MENU.with(|l| {
        let mut l = l.borrow_mut();
        if on && l.is_none() {
            let c = Listener::new(loop_menu);
            let _ = el("seek-bar").add_event_listener_with_callback("contextmenu", c.as_ref().unchecked_ref());
            *l = Some(c);
        } else if !on {
            let Some(c) = l.take() else { return };
            let _ = el("seek-bar").remove_event_listener_with_callback("contextmenu", c.as_ref().unchecked_ref());
        }
    });
}

fn bind_keys() {
    on(&document(), "keydown", on_key);
    on(&document(), "mouseup", |e| match e.unchecked_ref::<MouseEvent>().button() {
        3 => go_back(),
        4 => go_forward(),
        _ => {}
    });
}

// ---------- app events ----------

fn bind_app_events() {
    listen_as("remote", apply_remote);
    listen_as("home", set_home);
    listen("player", |_| on_player_ready());
    // a global hotkey (the extension "Global hotkeys"): the name of a shortcut action
    listen("global-key", |v| {
        if let Some(action) = v.as_str() {
            crate::ext::global_key(action);
        }
    });
    // a button on the window's preview in the taskbar (app::tell_taskbar): it does
    // what the player bar's own button does
    listen("taskbar-button", |v| match v.as_str() {
        Some("prev") => prev(),
        Some("play") => toggle_play(),
        Some("next") => next(),
        _ => {}
    });
    // the window was maximized, restored or made a strip
    listen("window", on_window);
    listen("update-progress", |v| {
        let done = v[0].as_f64().unwrap_or(0.0);
        let total = v[1].as_f64().unwrap_or(0.0);
        if total > 0.0 {
            set_text(&el("update-go"), &format!("downloading {}%", (done / total * 100.0).round()));
        }
    });
}

pub fn setup() {
    bind_bars();
    bind_side_sep();
    bind_main();
    bind_chrome();
    bind_customize();
    bind_keys();
    bind_app_events();
    // extensions that are on from the start
    set_wheel(crate::ext::on("wheel-volume"));
    set_loop(crate::ext::on("loop"));
}
