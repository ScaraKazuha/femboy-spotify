//! Extensions: small extras built into the app, each behind a switch on the
//! Customize page (what Spicetify does with JavaScript files, done in Rust here).
//!
//! An extension is a row in `EXTS` plus code in the hooks below, which the rest of
//! the app calls at fixed moments. One that is off must cost nothing: every hook
//! checks its switch first, and nothing is set up before `toggled` says it is on.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use serde_json::json;

use crate::app;
use crate::bridge::invoke;
use crate::icons;
use crate::menu;
use crate::state::{State, View, st};
use crate::types::Track;
use crate::util::{el, fmt, now_ms, query_all, spawn, store_get, store_set, toast, toggle};

pub struct Ext {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub icon: &'static str,
    pub default_on: bool,
    /// experimental: listed apart, under "Labs"
    pub labs: bool,
    /// it sends data to a site that is not Spotify (said so under its switch)
    pub network: bool,
}

pub const EXTS: &[Ext] = &[
    Ext {
        id: "skip-explicit",
        name: "Skip explicit songs",
        desc: "songs marked E are skipped as soon as they start",
        icon: "skip-explicit",
        default_on: false,
        labs: false,
        network: false,
    },
    Ext {
        id: "skip-episodes",
        name: "Skip podcast episodes",
        desc: "a podcast episode that comes up is skipped as soon as it starts",
        icon: "skip-episodes",
        default_on: false,
        labs: false,
        network: false,
    },
    Ext {
        id: "trash-bin",
        name: "Trash bin",
        desc: "\"Throw in the bin\" in a song's menu: that song, or every song of an artist, is skipped whenever it comes up. The Trash bin page lists them",
        icon: "trash",
        default_on: true,
        labs: false,
        network: false,
    },
    Ext {
        id: "shuffle-plus",
        name: "Shuffle+",
        desc: "\"Shuffle+\" in a page's ••• menu plays its songs in a truly random order (up to 500 of them, as a queue of their own)",
        icon: "shuffle-true",
        default_on: true,
        labs: false,
        network: false,
    },
    Ext {
        id: "loop",
        name: "A-B loop",
        desc: "right click the seek bar (or press [ and ]) to mark a stretch of the song that plays over and over",
        icon: "loop-ab",
        default_on: true,
        labs: false,
        network: false,
    },
    Ext {
        id: "bookmarks",
        name: "Bookmarks",
        desc: "keep pages, songs and moments of a song to come back to: \"Bookmark\" is in their menus, the Bookmarks page lists them",
        icon: "bookmarks",
        default_on: true,
        labs: false,
        network: false,
    },
    Ext {
        id: "wheel-volume",
        name: "Volume number and mouse wheel",
        desc: "the volume as a number next to its bar (double click to type one); the wheel turns the volume and winds the song on their bars",
        icon: "volume",
        default_on: true,
        labs: false,
        network: false,
    },
    Ext {
        id: "shy-mode",
        name: "Shy mode: do not remember what I play",
        desc: "songs are not added to the history this app keeps on this computer. Spotify itself still sees what you play",
        icon: "shy",
        default_on: false,
        labs: false,
        network: false,
    },
    Ext {
        id: "discord",
        name: "Discord status",
        desc: "your Discord profile shows the song that plays here, with its cover: \"Listening to Femboy Spotify\". Works while Discord runs on this computer; nothing is shown in shy mode or while the music is paused",
        icon: "discord",
        default_on: false,
        labs: false,
        network: true,
    },
    Ext {
        id: "global-keys",
        name: "Global hotkeys",
        desc: "work while a game or another program is in front: Ctrl+Alt+Space or Ctrl+Alt+P play / pause, Ctrl+Alt+→ next, Ctrl+Alt+← previous, Ctrl+Alt+↑ / ↓ volume, Ctrl+Alt+L like the song. Their keys are changed on the Shortcuts tab",
        icon: "global-keys",
        default_on: false,
        labs: false,
        network: false,
    },
    Ext {
        id: "now-playing-file",
        name: "Now-playing file for OBS",
        desc: "what plays is written into now-playing.txt (\"Artist - Title\") and now-playing.json in Documents\\Femboy Spotify, for a stream overlay to read",
        icon: "export",
        default_on: false,
        labs: false,
        network: false,
    },
    Ext {
        id: "quick-queue",
        name: "Quick queue",
        desc: "every song row gets a button that adds the song to the queue with one click",
        icon: "queue",
        default_on: false,
        labs: false,
        network: false,
    },
    Ext {
        id: "popularity-meter",
        name: "Popularity meter",
        desc: "a narrow column of five marks says how popular a song is on Spotify (its own 0 to 100; play counts are not available to this app)",
        icon: "popularity",
        default_on: false,
        labs: false,
        network: false,
    },
    Ext {
        id: "ratings",
        name: "Heart ratings",
        desc: "every song row gets five hearts to click (again for half a heart, once more to clear); the song that plays has them in the side panel. Lists can be sorted by \"Your rating\"",
        icon: "heart",
        default_on: false,
        labs: false,
        network: false,
    },
    Ext {
        id: "playlist-tags",
        name: "Playlist tags",
        desc: "under a song's artists: small tags with the names of your own playlists it is in",
        icon: "library",
        default_on: false,
        labs: true,
        network: false,
    },
    Ext {
        id: "hint-keys",
        name: "Hint keys",
        desc: "F puts a two-letter tag on every button on screen: type a tag to click it, without the mouse",
        icon: "hint-keys",
        default_on: false,
        labs: true,
        network: false,
    },
    Ext {
        id: "cover-colours",
        name: "Cover colours",
        desc: "the accent colour follows the album cover of the song that plays",
        icon: "palette",
        default_on: false,
        labs: true,
        network: false,
    },
    Ext {
        id: "lite",
        name: "Lite mode",
        desc: "for a slower computer: the cat ears and the banner's sparkles are hidden and no longer moved",
        icon: "labs",
        default_on: false,
        labs: true,
        network: false,
    },
    Ext {
        id: "pet",
        name: "Cursor pet",
        desc: "a little buddy follows the pointer around the window at its own calm pace, and falls asleep when the pointer rests (not in the Spotify look, in Lite mode or in the mini player)",
        icon: "cat",
        default_on: false,
        labs: true,
        network: false,
    },
    Ext {
        id: "pretty-lyrics",
        name: "Pretty lyrics",
        desc: "on the lyrics page: the cover drifts behind the lines as a soft blur, the line that is sung fills up from left to right, and a long pause shows three hearts filling",
        icon: "pretty-lyrics",
        default_on: false,
        labs: true,
        network: false,
    },
    Ext {
        id: "romanize",
        name: "Romanize lyrics",
        desc: "Korean (Hangul) and Japanese kana lines get their reading in Latin letters underneath, worked out on this computer. Kanji and Chinese are not covered",
        icon: "romanize",
        default_on: false,
        labs: true,
        network: false,
    },
    Ext {
        id: "lrclib",
        name: "Find missing lyrics on LRCLIB",
        desc: "when Spotify has no lyrics for a song, its title, artist, album and length are sent to lrclib.net to look for some there",
        icon: "lrclib",
        default_on: false,
        labs: true,
        network: true,
    },
    Ext {
        id: "listenbrainz",
        name: "Scrobble to ListenBrainz",
        desc: "every finished song (its artist, title, album and length, and when you heard it) is sent to listenbrainz.org, to the account whose token you save under this switch. Not in shy mode",
        icon: "listenbrainz",
        default_on: false,
        labs: true,
        network: true,
    },
];

/// Where an extension with `network` sends data (shown as "sends data to ...").
pub fn sends_to(id: &str) -> &'static str {
    match id {
        "lrclib" => "lrclib.net",
        "listenbrainz" => "listenbrainz.org",
        "discord" => "Discord, through the Discord app on this computer",
        _ => "another site",
    }
}

/// Is the extension on? Uses `st`: never call it inside an `st` closure (use `is_on`).
pub fn on(id: &str) -> bool {
    st(|s| is_on(s, id))
}

/// The same for code that already holds the state (the pages' HTML).
pub fn is_on(s: &State, id: &str) -> bool {
    s.ext.contains(id)
}

/// Which extensions are on at start: the user's own choices (store key "ext"),
/// else each one's default.
pub fn load() -> std::collections::HashSet<String> {
    let chosen: HashMap<String, bool> = store_get("ext", HashMap::new());
    EXTS.iter().filter(|e| chosen.get(e.id).copied().unwrap_or(e.default_on)).map(|e| e.id.to_string()).collect()
}

/// Switches an extension, remembers the choice and draws the page again.
pub fn set(id: &str, on: bool) {
    if !EXTS.iter().any(|e| e.id == id) {
        return;
    }
    st(|s| {
        if on {
            s.ext.insert(id.to_string());
        } else {
            s.ext.remove(id);
        }
    });
    let mut chosen: HashMap<String, bool> = store_get("ext", HashMap::new());
    chosen.insert(id.to_string(), on);
    store_set("ext", &chosen);
    toggled(id, on);
    app::render();
}

// ---------- hooks ----------

/// DJ X's cards ("dj:start", "spotify:media:...") carry a real song's facts but are
/// not songs: they are never judged or skipped.
fn is_song(t: &Track) -> bool {
    t.uri.starts_with("spotify:track:")
}

/// At start, once the page is drawn: what the extensions that are on keep is read
/// or set up. (The listeners of the ones that have some are bound in events::setup.)
pub fn start() {
    let (bin, bookmarks, shy, ratings, pet) =
        st(|s| (is_on(s, "trash-bin"), is_on(s, "bookmarks"), is_on(s, "shy-mode"), is_on(s, "ratings"), is_on(s, "pet")));
    if pet {
        crate::pet::set(true);
    }
    if on("global-keys") {
        global_keys(true);
    }
    if bin {
        crate::trash::load();
    }
    if bookmarks {
        crate::bookmarks::load();
    }
    if shy {
        shy_mark(true);
    }
    if ratings {
        crate::stats::load_ratings();
    }
}

/// The extension "Global hotkeys" on or off: the app's side registers the keys with
/// Windows (or lets them go). A key another program holds already is named, once.
pub fn global_keys(on: bool) {
    crate::util::spawn(async move {
        // (switched off: no key at all)
        let keys = if on { crate::keys::global_list() } else { Vec::new() };
        let taken: Vec<String> = invoke("global_keys", json!({ "keys": keys })).await.unwrap_or_default();
        if !taken.is_empty() {
            let names: Vec<&str> = taken.iter().filter_map(|id| crate::keys::find(id)).map(|a| a.label).collect();
            crate::util::toast(format!("another program holds the key for: {}", names.join(", ").to_lowercase()));
        }
    });
}

/// A global hotkey was pressed (the app's side says which shortcut action it is for).
pub fn global_key(action: &str) {
    if let Some(a) = crate::keys::find(action).filter(|_| on("global-keys")) {
        (a.run)();
    }
}

/// The song on screen changed. Display-only work (colours, files, a new play-log
/// entry). The app shows a clicked song BEFORE it sends the play command, so a skip
/// sent from here would skip the old song and let the unwanted one play: never skip here.
pub fn track_changed(t: &Track) {
    // the marks of an A-B loop go with the song they were set in (whatever comes now)
    loop_clear();
    // the play log: the play before ends (whatever comes now), a song starts a new one
    crate::stats::song_changed(t);
    if !is_song(t) {
        return;
    }
    if on("cover-colours") {
        follow_cover(t);
    }
    write_now_playing();
}

/// The facts of a song started elsewhere arrived (until then it was a placeholder
/// named "..." with no flags and no artists).
pub fn track_ready(t: &Track) {
    if !is_song(t) {
        return;
    }
    // the placeholder had no cover (track_changed found nothing to look at): the
    // song's own colour comes now
    if on("cover-colours") {
        follow_cover(t);
    }
    // (the file said "..." until now)
    write_now_playing();
    // (and the play log knows the song by its real name)
    crate::stats::song_known(t);
    // Spotify said it plays before we knew its flags: decide now
    if st(|s| s.confirmed_uri == t.uri) {
        judge(t);
    }
}

/// How long a bookmarked moment waits for its song to start (ms).
const SEEK_WAIT_MS: f64 = 10_000.0;

/// Spotify really plays this song now (started by a click, by the queue or from
/// another device). Every decision to skip a song is taken here.
pub fn track_confirmed(t: &Track) {
    if !is_song(t) {
        return;
    }
    // a bookmarked moment was opened and this is its song starting: on to the moment
    // (one that waited too long is let go)
    let moment = st(|s| {
        let (uri, pos, asked) = s.pending_seek.clone()?;
        let waited_too_long = now_ms() - asked > SEEK_WAIT_MS;
        if uri != t.uri && !waited_too_long {
            return None; // (its own song is still to come)
        }
        s.pending_seek = None;
        (uri == t.uri && !waited_too_long).then_some(pos)
    });
    if let Some(pos) = moment {
        app::seek_to(pos);
    }
    // (a song that was a stand-in row when it came up may have its facts by now)
    crate::stats::song_known(t);
    JUDGED.with(|j| j.borrow_mut().clear());
    judge(t);
}

/// A podcast episode plays (called on every state Spotify sends while it does).
/// DJ X talking is not one (that is "spotify:media:") and never comes here.
pub fn episode_playing(uri: &str) {
    // (`auto_skip` skips what Spotify confirmed, and each episode once)
    if st(|s| is_on(s, "skip-episodes") && s.confirmed_uri == uri) {
        auto_skip("podcast episode");
    }
}

/// Four times a second, also while the window is hidden. `pos`: ms into the song.
pub fn tick(pos: f64, _hidden: bool) {
    // the play log: the time since the last tick was listened to, if the song played
    crate::stats::account();
    // a song got to play: the next run of skips starts counting again
    if pos >= 10_000.0 && SKIPS.with(|c| c.get()) > 0 {
        SKIPS.with(|c| c.set(0));
    }
    // the A-B loop: past its end, back to its start. At most once a second: the
    // place Spotify reports may still be the old one for a moment after the seek
    let looped = st(|s| if s.playing && !s.seek_drag { s.loop_a.zip(s.loop_b) } else { None });
    if let Some((a, b)) = looped {
        if pos >= b && now_ms() - LOOPED_AT.with(|l| l.get()) >= 1000.0 {
            LOOPED_AT.with(|l| l.set(now_ms()));
            app::seek_to(a);
        }
    }
}

/// Extra entries for a song's menu. `index`: its row on screen (-1: the playing song).
pub fn track_menu(t: &Track, index: i64, items: &mut Vec<menu::Item>) {
    let (bin, bookmarks) = st(|s| (is_on(s, "trash-bin"), is_on(s, "bookmarks")));
    let before = items.len();
    if bin {
        crate::trash::menu_items(t, items);
    }
    if bookmarks {
        crate::bookmarks::track_items(t, index, items);
    }
    // (they stand between two lines, above "Share")
    if items.len() > before {
        items.push(menu::Item::Sep);
    }
}

/// Extra entries for the "•••" menu of the page `v`. `v` is the light copy of the
/// page (state::View::light): its facts and `tracks` are there (an artist's top
/// songs, the search results' songs and the queue rows are in `tracks` too), but
/// `shown`, `results`, `top`, `albums`, `singles` and `cards` are empty.
pub fn list_menu(v: &View, items: &mut Vec<menu::Item>) {
    let (shuffle, bookmarks) = st(|s| (is_on(s, "shuffle-plus"), is_on(s, "bookmarks")));
    let mut extra = Vec::new();
    if shuffle && v.tracks.as_ref().is_some_and(|t| !t.is_empty()) {
        // (the songs are taken from the page when the entry is chosen: the menu keeps no copy)
        let entry = menu::item("shuffle-true", if icons::plain() { "Shuffle+" } else { "Shuffle+ ✧" }, app::shuffle_plus_page);
        extra.push(menu::with_tip(entry, "a truly random order, as a queue of its own: Spotify's history will not show this page for it"));
    }
    if bookmarks {
        crate::bookmarks::list_items(v, &mut extra);
    }
    if !extra.is_empty() {
        items.push(menu::Item::Sep);
        items.extend(extra);
    }
}

/// An extension was switched: set up or take down what it keeps.
pub fn toggled(id: &str, on: bool) {
    // what the bin and the bookmarks hold is read when they are first needed
    if id == "trash-bin" && on {
        crate::trash::load();
    }
    if id == "bookmarks" && on {
        crate::bookmarks::load();
    }
    // the seek bar's right-click menu comes and goes; a loop that runs ends
    if id == "loop" {
        crate::events::set_loop(on);
        if !on {
            loop_clear();
        }
    }
    if id == "shy-mode" {
        shy_mark(on);
        // the play that is open is not written down either
        if on {
            crate::stats::forget_open();
        }
    }
    if id == "ratings" {
        if on {
            // what is stored is read when it is first needed
            crate::stats::load_ratings();
        } else {
            // a list that was sorted by the ratings is in its own order again
            st(|s| {
                if s.view.sort_key == "rating" {
                    s.view.sort_key.clear();
                    s.view.sort_desc = false;
                }
            });
        }
        // the hearts of the song that plays come and go with the switch
        crate::stats::draw_now_rating();
    }
    // the Discord status comes or goes at once; shy mode takes it away too
    if id == "discord" || id == "shy-mode" {
        discord_update(id == "discord" && on);
    }
    if id == "now-playing-file" {
        // (switched on: the song that plays is written at once, whatever was written before)
        NP_SENT.with(|l| l.borrow_mut().clear());
        write_now_playing();
    }
    if id == "cover-colours" {
        match st(|s| s.now.clone()).filter(|t| on && is_song(t)) {
            // the song that plays gives its colour at once
            Some(t) => follow_cover(&t),
            // off (or nothing plays): back to the palette's own accent
            None => crate::theme::set_cover(None),
        }
    }
    // told at once: the motion code keeps its own copy of this switch (asking the
    // state on every frame, or only when the window comes back, would be too
    // often or too late)
    if id == "lite" {
        crate::motion::set_lite(on);
    }
    // Windows is asked for the keys, or gives them back
    if id == "global-keys" {
        global_keys(on);
    }
    // the cursor pet comes with its listener and goes with it
    if id == "pet" {
        crate::pet::set(on);
    }
    // (the same for "pretty lyrics"; the lyrics page itself is drawn again by `set`)
    if id == "pretty-lyrics" {
        crate::motion::set_pretty(on);
    }
    // switched on while a song without lyrics plays: LRCLIB is asked for it now
    if id == "lrclib" && on {
        app::lrclib_retry();
    }
    // the wheel's listeners and the number next to the volume bar come and go
    if id == "wheel-volume" {
        crate::events::set_wheel(on);
        app::draw_volume(st(|s| if s.muted { 0.0 } else { s.volume }));
    }
    // tags that are on screen go with their switch
    if id == "hint-keys" && !on {
        crate::hints::clear();
    }
    // an extension's page comes and goes with it: so does its sidebar button
    if crate::pages::PAGES.iter().any(|p| p.ext == Some(id)) {
        app::render_sidebar();
    }
}

// ---------- cover colours ----------

thread_local! {
    /// "cover colours are not available here" was said (once is enough)
    static COVER_TOLD: Cell<bool> = const { Cell::new(false) };
    /// the song whose cover could not be read (""; none): the colour Spotify gives
    /// its lyrics is taken in its place, once the lyrics are here
    static COVER_FAILED: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Takes the accent colour from the song's cover: one small picture is loaded and
/// looked at per song, nothing runs in between. When the picture cannot be read
/// (it did not load, or its site does not let a page look at its pixels) the
/// colour of the song's lyrics is taken, if they came with one (`lyrics_colour`).
fn follow_cover(t: &Track) {
    COVER_FAILED.with(|f| f.borrow_mut().clear());
    let Some(url) = t.image.as_deref().filter(|u| !u.is_empty()).map(crate::views::small_cover) else { return };
    let uri = t.uri.clone();
    crate::util::spawn(async move {
        let colour = cover_colour(&url).await;
        // the answer of a song that was skipped meanwhile, or after the switch
        // went off, is of no use
        if st(|s| s.now.as_ref().is_none_or(|n| n.uri != uri)) || !on("cover-colours") {
            return;
        }
        match colour {
            Some(c) => crate::theme::set_cover(Some(crate::color::pastel(c))),
            None => {
                COVER_FAILED.with(|f| *f.borrow_mut() = uri);
                lyrics_colour();
            }
        }
    });
}

/// The cover of the song that plays gave no colour: the background Spotify gives
/// its lyrics is used. Nothing is done while the lyrics are still on their way
/// (`lyrics_ready` comes back here). When they have no colour either, the colours
/// stay as they are and a toast says so once.
fn lyrics_colour() {
    let colour = st(|s| {
        // (the switch may have gone off while the lyrics were on their way)
        let t = s.now.as_ref().filter(|t| is_on(s, "cover-colours") && COVER_FAILED.with(|f| *f.borrow() == t.uri))?;
        // (None: not that song, or its lyrics are not here yet)
        (s.lyrics_for.as_deref() == Some(t.id.as_str())).then(|| s.lyr.bg.as_deref().and_then(crate::color::parse))
    });
    let Some(colour) = colour else { return };
    COVER_FAILED.with(|f| f.borrow_mut().clear());
    match colour {
        Some(c) => crate::theme::set_cover(Some(crate::color::pastel(c))),
        None if !COVER_TOLD.with(|c| c.replace(true)) => toast("cover colours are not available here"),
        None => {}
    }
}

/// The lyrics of the song that plays arrived, or it is known to have none.
pub fn lyrics_ready() {
    // (only "cover colours" waits for them, and only when the cover gave nothing)
    if COVER_FAILED.with(|f| !f.borrow().is_empty()) {
        lyrics_colour();
    }
}

/// The colour of a picture: it is drawn 16 x 16 on a canvas that is never shown
/// and its 256 pixels are averaged. Colourful pixels count more than grey ones, so
/// a cover that is mostly black or white still gives the colour it has.
async fn cover_colour(url: &str) -> Option<crate::color::Rgb> {
    use wasm_bindgen::JsCast;
    const SIDE: u32 = 16;
    let im = web_sys::HtmlImageElement::new().ok()?;
    // asks the picture's site for leave to read the pixels (without it the canvas
    // refuses: a SecurityError, which ends here as `None`)
    im.set_cross_origin(Some("anonymous"));
    let loaded = js_sys::Promise::new(&mut |resolve, reject| {
        im.set_onload(Some(&resolve));
        im.set_onerror(Some(&reject));
    });
    im.set_src(url);
    wasm_bindgen_futures::JsFuture::from(loaded).await.ok()?;
    let canvas: web_sys::HtmlCanvasElement = crate::util::document().create_element("canvas").ok()?.unchecked_into();
    canvas.set_width(SIDE);
    canvas.set_height(SIDE);
    let ctx: web_sys::CanvasRenderingContext2d = canvas.get_context("2d").ok()??.unchecked_into();
    ctx.draw_image_with_html_image_element_and_dw_and_dh(&im, 0.0, 0.0, f64::from(SIDE), f64::from(SIDE)).ok()?;
    let px = ctx.get_image_data(0.0, 0.0, f64::from(SIDE), f64::from(SIDE)).ok()?.data();
    let (mut r, mut g, mut b, mut total) = (0.0, 0.0, 0.0, 0.0);
    for p in px.chunks_exact(4) {
        let (max, min) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
        // (see-through pixels count for nothing)
        let weight = f64::from(p[3]) / 255.0 * (0.05 + f64::from(max - min) / 255.0);
        r += f64::from(p[0]) * weight;
        g += f64::from(p[1]) * weight;
        b += f64::from(p[2]) * weight;
        total += weight;
    }
    if total <= 0.0 {
        return None;
    }
    Some(crate::color::Rgb((r / total).round() as u8, (g / total).round() as u8, (b / total).round() as u8))
}

// ---------- skipping songs ----------

/// skips in a row before giving up (an album of only unwanted songs must not loop)
const MAX_SKIPS: u32 = 5;

thread_local! {
    /// the song `auto_skip` last skipped, so one start of a song is skipped once
    static JUDGED: RefCell<String> = const { RefCell::new(String::new()) };
    static SKIPS: Cell<u32> = const { Cell::new(0) };
}

/// Should the song that plays be skipped? Asked when Spotify confirms it, and once
/// more from `track_ready` when its flags came later.
fn judge(t: &Track) {
    let why = st(|s| {
        if t.explicit && is_on(s, "skip-explicit") {
            Some("explicit")
        } else if crate::trash::in_use(s) && crate::trash::is_binned(s, t) {
            Some("in the bin")
        } else {
            None
        }
    });
    if let Some(why) = why {
        auto_skip(why);
    }
}

/// The bin changed. A song that plays right now and is in it (it, or its artist,
/// was just binned) is skipped, as it would have been when it started.
pub fn judge_playing() {
    let binned = st(|s| {
        let playing = s.now.as_ref().filter(|t| s.playing && is_song(t) && s.confirmed_uri == t.uri);
        playing.is_some_and(|t| crate::trash::in_use(s) && crate::trash::is_binned(s, t))
    });
    if binned {
        auto_skip("in the bin");
    }
}

/// Skips the song Spotify plays right now and says why. After `MAX_SKIPS` in a row
/// it lets the song play (and says so once); the count starts again in `tick` once
/// a song has played for 10 seconds.
pub fn auto_skip(why: &str) {
    let uri = st(|s| s.confirmed_uri.clone());
    if uri.is_empty() || JUDGED.with(|j| *j.borrow() == uri) {
        return;
    }
    JUDGED.with(|j| *j.borrow_mut() = uri);
    let n = SKIPS.with(|c| c.replace(c.get() + 1)) + 1;
    if n > MAX_SKIPS {
        if n == MAX_SKIPS + 1 {
            toast(format!("skipped {MAX_SKIPS} songs in a row: letting this one play ♡"));
        }
        return;
    }
    app::control("skip_next");
    toast(format!("skipped: {why} ♪"));
}

// ---------- A-B loop ----------

/// The shortest loop (ms). Spotify takes a moment to seek, and the song's place is
/// looked at four times a second: anything shorter would not be a loop.
const LOOP_MIN_MS: f64 = 2000.0;
const LOOP_OFF: &str = "the A-B loop is switched off: its switch is on the Extensions tab";

thread_local! {
    /// when the loop last went back to its start
    static LOOPED_AT: Cell<f64> = const { Cell::new(0.0) };
}

/// Sets where the loop starts (or, with `end`, where it ends): `pos` ms into the
/// song that plays. The loop runs once it has both.
pub fn loop_set(end: bool, pos: f64) {
    let said = st(|s| {
        if s.now.is_none() || s.duration() <= 0.0 {
            return None;
        }
        let pos = pos.clamp(0.0, s.duration());
        if end {
            // (kept clear of the song's end: the seek back must reach Spotify while
            // this song still plays, not land in the next one)
            let pos = pos.min(s.duration() - 1500.0);
            if pos < s.loop_a.unwrap_or(0.0) + LOOP_MIN_MS {
                return Some("a loop ends at least 2 seconds after its start~".to_string());
            }
            s.loop_b = Some(pos);
        } else {
            s.loop_a = Some(pos);
            // an end that is now too close, or behind the start, is set again
            if s.loop_b.is_some_and(|b| b < pos + LOOP_MIN_MS) {
                s.loop_b = None;
            }
        }
        Some(match (s.loop_a, s.loop_b) {
            (Some(a), Some(b)) => format!("looping {} to {} ↻", fmt(a), fmt(b)),
            (Some(a), None) => format!("the loop starts at {}: now mark where it ends", fmt(a)),
            (_, Some(b)) => format!("the loop ends at {}: now mark where it starts", fmt(b)),
            (None, None) => String::new(),
        })
    });
    match said {
        Some(text) => toast(text),
        None => return toast("nothing is playing yet~"),
    }
    draw_loop();
}

/// Takes the loop away (also when there is none: then nothing is touched).
pub fn loop_clear() {
    let had = st(|s| s.loop_a.take().is_some() | s.loop_b.take().is_some());
    if had {
        draw_loop();
    }
}

/// The keys [ and ]: the loop starts (or ends) where the song is now.
pub fn loop_here(end: bool) {
    if !on("loop") {
        return toast(LOOP_OFF);
    }
    let pos = st(|s| s.position());
    loop_set(end, pos);
}

/// The key that clears the loop, and "Clear loop" in the seek bar's menu.
pub fn loop_clear_said() {
    if !on("loop") {
        return toast(LOOP_OFF);
    }
    loop_clear();
    toast("loop cleared");
}

/// The seek bar's right-click menu, at the pointer. `pos`: the place in the song
/// (ms) the pointer is on.
pub fn loop_menu(x: f64, y: f64, pos: f64) {
    let marked = st(|s| s.loop_a.is_some() || s.loop_b.is_some());
    menu::show(
        vec![
            menu::item("loop-a", "Loop starts here", move || loop_set(false, pos)),
            menu::item("loop-b", "Loop ends here", move || loop_set(true, pos)),
            if marked { menu::item("", "Clear loop", loop_clear_said) } else { menu::disabled("", "Clear loop") },
            menu::Item::Sep,
            menu::disabled("", "loops are accurate to about half a second"),
        ],
        menu::At::Point(x, y),
        None,
    );
}

/// Draws the loop on the seek bar: a little flag where it starts and where it ends,
/// and a tint on the stretch between them. Nothing is in the bar while no mark is set.
fn draw_loop() {
    let bar = el("seek-bar");
    for old in query_all(&bar, ".loop-mark, .loop-span") {
        old.remove();
    }
    let (a, b, dur) = st(|s| (s.loop_a, s.loop_b, s.duration()));
    if dur <= 0.0 || (a.is_none() && b.is_none()) {
        return;
    }
    let pct = |ms: f64| (ms / dur * 100.0).clamp(0.0, 100.0);
    let mut html = String::new();
    if let (Some(a), Some(b)) = (a, b) {
        html.push_str(&format!(r#"<div class="loop-span" style="left:{:.2}%;width:{:.2}%"></div>"#, pct(a), pct(b) - pct(a)));
    }
    for (ms, which) in [(a, "a"), (b, "b")] {
        let Some(ms) = ms else { continue };
        // a drawn flag when one is dropped in (art/icons/loop-a.png, loop-b.png)
        let name = format!("loop-{which}");
        let pic = if !icons::plain() && icons::has_art(&name) { format!(r#"<img src="art/icons/{name}.png" alt="" draggable="false">"#) } else { String::new() };
        html.push_str(&format!(r#"<div class="loop-mark {which}{}" style="left:{:.2}%">{pic}</div>"#, if pic.is_empty() { "" } else { " art" }, pct(ms)));
    }
    // (under the knob, over the part of the bar that is filled)
    let _ = el("seek-fill").insert_adjacent_html("afterend", &html);
}

// ---------- shy mode ----------

/// The little mark on the avatar while what plays is not remembered.
fn shy_mark(on: bool) {
    toggle(&el("btn-avatar"), "shy", on);
}

// ---------- the Discord status ----------

thread_local! {
    /// what the Discord app was last told ("": no status, or nothing was told yet)
    static DISCORD_SENT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The extension "Discord status": the song that plays is shown on the user's
/// Discord profile ("Listening to Femboy Spotify"), through the Discord app on this
/// computer. No status while nothing plays, in shy mode, or with the switch off.
/// Called when a song changes, starts or stops, and when the switch or shy mode is
/// used (`say`: a failure is said, as after the switch was just switched on).
pub fn discord_update(say: bool) {
    let (song, key) = st(|s| {
        let showing = is_on(s, "discord") && !is_on(s, "shy-mode") && s.playing;
        let Some(t) = s.now.as_ref().filter(|t| showing && is_song(t)) else { return (None, String::new()) };
        // when the song began, by the clock (Discord draws its time bar from this);
        // counted in steps of three seconds, so a status is not sent again for a wobble
        let start = js_sys::Date::now() - s.position();
        let key = format!("{} {}", t.uri, (start / 3000.0).round());
        let cover = t.image_large.as_ref().or(t.image.as_ref());
        let song = json!({ "title": t.name, "artist": t.artists, "album": t.album, "image": cover, "start": start, "end": start + t.duration_ms });
        (Some(song), key)
    });
    if DISCORD_SENT.with(|l| l.replace(key.clone())) == key {
        return;
    }
    spawn(async move {
        let sent = invoke::<()>("discord_presence", json!({ "song": song })).await;
        if let (Err(e), true) = (sent, say) {
            toast(format!("no Discord status yet: {e}. It shows once Discord runs"));
        }
    });
}

// ---------- the now-playing file ----------

thread_local! {
    /// what was last handed over to be written (the JSON says everything the text does)
    static NP_SENT: RefCell<String> = const { RefCell::new(String::new()) };
    /// what waits to be written while a write is on its way: (text, json)
    static NP_NEXT: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
    static NP_WRITING: Cell<bool> = const { Cell::new(false) };
    /// the folder was said, a failure was said (once each is enough)
    static NP_TOLD: Cell<(bool, bool)> = const { Cell::new((false, false)) };
}

/// The longest name the now-playing files hold, in characters (four bytes each at
/// most: the line stays under the 1 KB the app's side takes).
const NP_MAX_CHARS: usize = 250;

/// Writes the song that plays into the now-playing files (the app's side makes
/// them: now-playing.txt and now-playing.json in Documents\Femboy Spotify). Called
/// when the song changes and when it starts or stops playing; nothing is done
/// while the switch is off or when the files say it already.
pub fn write_now_playing() {
    // (the Discord status changes at the same moments: a song changes, starts or stops)
    discord_update(false);
    let Some((text, json)) = st(|s| {
        if !is_on(s, "now-playing-file") {
            return None;
        }
        let t = s.now.as_ref().filter(|t| is_song(t))?;
        // (the app's side takes one line of at most 1 KB and 8 KB of facts: a name
        // that goes on and on is cut, so the files are written all the same)
        let short = |text: &str| -> String { text.chars().take(NP_MAX_CHARS).collect() };
        // (one line, whatever the names hold)
        let line = if t.artists.is_empty() { t.name.clone() } else { format!("{} - {}", t.artists, t.name) };
        let line: String = line.chars().take(NP_MAX_CHARS).map(|c| if c.is_control() { ' ' } else { c }).collect();
        let facts = json!({
            "title": short(&t.name),
            "artist": short(&t.artists),
            "album": short(&t.album),
            "cover": t.image_large.as_ref().or(t.image.as_ref()).filter(|u| u.len() <= 1024),
            "duration_ms": t.duration_ms,
            "playing": s.playing,
        });
        Some((line, facts.to_string()))
    }) else {
        return;
    };
    if NP_SENT.with(|l| *l.borrow() == json) {
        return;
    }
    NP_SENT.with(|l| *l.borrow_mut() = json.clone());
    NP_NEXT.with(|n| *n.borrow_mut() = Some((text, json)));
    // one write at a time, the newest last: two on their way could land in either order
    if NP_WRITING.with(|w| w.replace(true)) {
        return;
    }
    spawn(async {
        while let Some((text, json)) = NP_NEXT.with(|n| n.borrow_mut().take()) {
            let (told, failed) = NP_TOLD.with(|t| t.get());
            match invoke::<String>("now_playing_write", json!({ "text": text, "json": json })).await {
                Ok(dir) if !told => {
                    NP_TOLD.with(|t| t.set((true, failed)));
                    toast(format!("the now-playing files are in {dir} ♡"));
                }
                Ok(_) => {}
                Err(e) if !failed => {
                    NP_TOLD.with(|t| t.set((told, true)));
                    toast(format!("couldn't write the now-playing file: {e}"));
                }
                Err(_) => {}
            }
        }
        NP_WRITING.with(|w| w.set(false));
    });
}
