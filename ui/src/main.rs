//! ♡ Femboy Spotify's interface ♡ — Rust compiled to WebAssembly, running in the
//! app's WebView. It draws the pages and talks to the app's Rust side (src/) through
//! Tauri commands and events.

mod app;
mod backup;
mod bookmarks;
mod bridge;
mod color;
mod css_safe;
mod customize;
mod demo;
mod events;
mod ext;
mod fad;
mod hints;
mod icons;
mod keys;
mod lang;
mod lang_he;
mod lang_ru;
mod lyrics;
mod menu;
mod motion;
mod pages;
mod palette;
mod pet;
mod prefs;
mod releases;
mod snippets;
mod spot_icons;
mod state;
mod stats;
mod theme;
mod tips;
mod trash;
mod types;
mod util;
mod views;
mod whatsnew;

use wasm_bindgen::{JsCast, closure::Closure};

use crate::state::st;
use crate::util::*;

fn main() {
    console_error_panic_hook::set_once();
    // the theme first, so the page never flashes the wrong one
    theme::apply(false);
    theme::watch_system();
    // the snippets that are switched on, on top of the theme (not in safe mode)
    snippets::apply();

    tips::setup();
    // the language (after the tips: a tip is translated once it is where it is shown from)
    lang::start();
    icons::hydrate_page();
    icons::preload();
    theme::apply(false);
    menu::setup();
    palette::setup();
    events::setup();

    let resize = Closure::<dyn FnMut()>::new(app::fit_hero_title);
    let _ = window().add_event_listener_with_callback("resize", resize.as_ref().unchecked_ref());
    resize.forget();

    // the window is the usual one at every start (never the mini player it may
    // have been when the page was loaded again)
    app::start_window_mode();
    // the sidebar's buttons in the user's order, and the side panel as it was left
    app::render_sidebar();
    app::restore_np_panel();
    let _ = el("avatar-img").set_attribute("src", views::NO_ARTIST);
    app::draw_volume(st(|s| s.volume));
    app::render_play_state();
    // the custom banner picture, before the home page is drawn for the first time
    app::apply_banner();
    app::render();
    app::render_now();
    // what the extensions that are on keep: the bin, the bookmarks, the shy mark
    ext::start();
    // the play log: a play that is open when the app closes is written down
    stats::start();
    // new releases: the dot on its sidebar button, from what was found last time
    releases::start();
    // the custom CSS is a file in the app's store: read once the page is drawn
    spawn(snippets::load_user_css());
    // a backup was restored (or everything reset) just before this start: say so
    backup::after_reload();
    // after an update: what is new, once per version
    whatsnew::greet();
    gloo_timers::callback::Interval::new(250, app::tick).forget();
    motion::start();
    spawn(app::check_for_update());
    // new versions: every 30 minutes, and when you come back to the window (the app
    // often stays open for days, in the tray of autostart)
    gloo_timers::callback::Interval::new(30 * 60 * 1000, || spawn(app::check_for_update())).forget();
    let back = Closure::<dyn FnMut()>::new(app::check_for_update_soon);
    let _ = window().add_event_listener_with_callback("focus", back.as_ref().unchecked_ref());
    back.forget();
    spawn(app::connect_saved());

    // demo page with "?shot": a song is already playing (for the README screenshot)
    if bridge::is_demo() && demo::has_flag("shot") {
        later(400, || {
            let tracks: Vec<types::TrackItem> = serde_json::from_value(demo::tracks()).unwrap_or_default();
            app::play_from(tracks, 1, "Boykisser Mix", None);
        });
    }
}
