//! Extensions: small extras built into the app, each behind a switch on the
//! Customize page (what Spicetify does with JavaScript files, done in Rust here).
//!
//! An extension is a row in `EXTS` plus code in the hooks below, which the rest of
//! the app calls at fixed moments. One that is off must cost nothing: every hook
//! checks its switch first, and nothing is set up before `toggled` says it is on.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::app;
use crate::menu;
use crate::state::{State, View, st};
use crate::types::Track;
use crate::util::{store_get, store_set, toast};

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

pub const EXTS: &[Ext] = &[Ext {
    id: "skip-explicit",
    name: "Skip explicit songs",
    desc: "songs marked E are skipped as soon as they start",
    icon: "next",
    default_on: false,
    labs: false,
    network: false,
}];

/// Where an extension with `network` sends data (shown as "sends data to ...").
pub fn sends_to(_id: &str) -> &'static str {
    "another site"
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

/// The song on screen changed. Display-only work (colours, files, a new play-log
/// entry). The app shows a clicked song BEFORE it sends the play command, so a skip
/// sent from here would skip the old song and let the unwanted one play: never skip here.
pub fn track_changed(t: &Track) {
    if !is_song(t) {
        return;
    }
    // (extensions put their display work here)
}

/// The facts of a song started elsewhere arrived (until then it was a placeholder
/// named "..." with no flags and no artists).
pub fn track_ready(t: &Track) {
    if !is_song(t) {
        return;
    }
    // Spotify said it plays before we knew its flags: decide now
    if st(|s| s.confirmed_uri == t.uri) {
        judge(t);
    }
}

/// Spotify really plays this song now (started by a click, by the queue or from
/// another device). Every decision to skip a song is taken here.
pub fn track_confirmed(t: &Track) {
    if !is_song(t) {
        return;
    }
    JUDGED.with(|j| j.borrow_mut().clear());
    judge(t);
}

/// A podcast episode plays (called on every state Spotify sends while it does).
pub fn episode_playing(_uri: &str) {}

/// Four times a second, also while the window is hidden. `pos`: ms into the song.
pub fn tick(pos: f64, _hidden: bool) {
    // a song got to play: the next run of skips starts counting again
    if pos >= 10_000.0 && SKIPS.with(|c| c.get()) > 0 {
        SKIPS.with(|c| c.set(0));
    }
}

/// Extra entries for a song's menu. `index`: its row on screen (-1: the playing song).
pub fn track_menu(_t: &Track, _index: i64, _items: &mut Vec<menu::Item>) {}

/// Extra entries for the "•••" menu of the page `v`. `v` is the light copy of the
/// page (state::View::light): its facts and `tracks` are there (an artist's top
/// songs, the search results' songs and the queue rows are in `tracks` too), but
/// `shown`, `results`, `top`, `albums`, `singles` and `cards` are empty.
pub fn list_menu(_v: &View, _items: &mut Vec<menu::Item>) {}

/// An extension was switched: set up or take down what it keeps.
pub fn toggled(_id: &str, _on: bool) {}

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
    if t.explicit && on("skip-explicit") {
        auto_skip("explicit");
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
