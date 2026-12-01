//! What you listened to, counted on this computer: the play log, the Stats page
//! made from it, "Song info", the heart ratings, and scrobbling to ListenBrainz.
//!
//! The play log is a file of the app's store that only grows ("plays": one short
//! line per play, see `play_line` and `meta_line`). It is written while music
//! plays and read only when something asks for it: the Stats page, "Song info" or
//! the "Your plays" sort order (`ensure_loaded`). Shy mode stops the log and the
//! scrobbling; ratings are not touched by it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use serde::Deserialize;
use serde_json::json;
use wasm_bindgen::JsCast;
use web_sys::Element;

use crate::app;
use crate::bridge::{invoke, invoke_unit};
use crate::icons::{self, hydrate, icon};
use crate::menu;
use crate::prefs;
use crate::state::{State, st};
use crate::types::{Track, TrackDetails, TrackItem};
use crate::util::*;
use crate::views::{self, section_head};

// ---------- the play log ----------

/// A play that lasted less than this is not written down at all (ms).
const LOG_MS: f64 = 5000.0;
/// A play counts as one from here on; a shorter one is a skip (ms).
pub const PLAY_MS: f64 = 30_000.0;
/// The most time one look at the clock adds to a play (ms). While the page is on
/// screen the clock is looked at four times a second: a longer gap means the
/// computer slept. A page that is hidden (the window is minimized, or in the tray)
/// gets its timers only once a minute, so a gap there may be that long.
const GAP_MS: f64 = 5000.0;
const GAP_HIDDEN_MS: f64 = 65_000.0;
/// The longest name a line of the log holds, in characters, and the longest
/// picture address in bytes (the app's side takes lines up to 2 KB).
const NAME_MAX: usize = 160;
const IMAGE_MAX: usize = 300;

/// What the log knows of a song (a line with "m").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub name: String,
    pub artists: String,
    /// the first artist's uri
    pub artist_uri: String,
    pub image: String,
    pub duration_ms: f64,
}

/// One play (a line with "t").
#[derive(Clone, Debug, PartialEq)]
pub struct Play {
    /// when it started (ms since 1970)
    pub t: f64,
    pub uri: Rc<str>,
    /// how long it was listened to
    pub ms: f64,
    /// the day of the week (0 = Sunday) and the hour it started in, here
    pub weekday: u8,
    pub hour: u8,
}

/// The log once it is read. (A song's uri is kept once and shared by its plays.)
#[derive(Default)]
pub struct PlayLog {
    pub metas: HashMap<Rc<str>, Meta>,
    pub plays: Vec<Play>,
    uris: HashSet<Rc<str>>,
    /// how often each song was played (plays of `PLAY_MS` and more)
    counts: HashMap<Rc<str>, u32>,
}

impl PlayLog {
    fn key(&mut self, uri: &str) -> Rc<str> {
        if let Some(k) = self.uris.get(uri) {
            return k.clone();
        }
        let k: Rc<str> = Rc::from(uri);
        self.uris.insert(k.clone());
        k
    }

    fn add_play(&mut self, t: f64, uri: &str, ms: f64, (weekday, hour): (u8, u8)) {
        let uri = self.key(uri);
        if ms >= PLAY_MS {
            *self.counts.entry(uri.clone()).or_insert(0) += 1;
        }
        self.plays.push(Play { t, uri, ms, weekday, hour });
    }

    fn add_meta(&mut self, uri: &str, meta: Meta) {
        let uri = self.key(uri);
        self.metas.insert(uri, meta);
    }

    /// How often the song was played.
    pub fn count(&self, uri: &str) -> u32 {
        self.counts.get(uri).copied().unwrap_or(0)
    }
}

/// A line of the log as it is read: a play has "t", a song's description has "m".
#[derive(Default, Deserialize)]
#[serde(default)]
struct Line {
    t: Option<f64>,
    u: String,
    ms: f64,
    m: Option<String>,
    n: String,
    a: String,
    au: String,
    i: String,
    d: f64,
}

/// A play as a line of the log: {"t": start ms, "u": uri, "ms": listened ms}.
fn play_line(t: f64, uri: &str, ms: f64) -> String {
    json!({ "t": t.round() as i64, "u": uri, "ms": ms.round() as i64 }).to_string()
}

/// A song's description as a line of the log: {"m": uri, "n": name, "a": artists,
/// "au": first artist uri, "i": image, "d": duration ms}.
fn meta_line(uri: &str, m: &Meta) -> String {
    json!({ "m": uri, "n": m.name, "a": m.artists, "au": m.artist_uri, "i": m.image, "d": m.duration_ms.round() as i64 }).to_string()
}

/// Reads the text of the log. `local` says the weekday and hour a time falls on
/// here. Lines that do not read are left out.
pub fn parse(text: &str, local: impl Fn(f64) -> (u8, u8)) -> PlayLog {
    let mut log = PlayLog::default();
    for line in text.lines() {
        let Ok(l) = serde_json::from_str::<Line>(line) else { continue };
        if let Some(uri) = l.m {
            log.add_meta(&uri, Meta { name: l.n, artists: l.a, artist_uri: l.au, image: l.i, duration_ms: l.d });
        } else if let Some(t) = l.t.filter(|_| !l.u.is_empty()) {
            log.add_play(t, &l.u, l.ms, local(t));
        }
    }
    log
}

/// The weekday (0 = Sunday) and the hour a time falls on here.
fn local_time(t: f64) -> (u8, u8) {
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(t));
    (d.get_day() as u8, d.get_hours() as u8)
}

/// What the log knows of a song from its row. `None` for a stand-in row ("...",
/// shown until the song is looked up): that is never written down.
fn meta_of(t: &Track) -> Option<Meta> {
    if t.is_unknown() {
        return None;
    }
    let short = |text: &str| -> String { text.chars().filter(|c| !c.is_control()).take(NAME_MAX).collect() };
    Some(Meta {
        name: short(&t.name),
        artists: short(&t.artists),
        artist_uri: t.artist_list.first().map(|a| a.uri.clone()).filter(|u| u.len() <= 64).unwrap_or_default(),
        // (the demo's covers are whole pictures written out as text: not in a line)
        image: t.image.clone().filter(|u| u.len() <= IMAGE_MAX).unwrap_or_default(),
        duration_ms: t.duration_ms,
    })
}

/// The play that is being listened to.
struct Open {
    uri: String,
    /// when it started (ms since 1970)
    t: f64,
    /// listened so far
    ms: f64,
    /// (`None` while the song is only a stand-in row)
    meta: Option<Meta>,
    /// for the scrobble
    album: String,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    /// the last look at the clock: (when, did the song play then, was the page hidden then)
    static CLOCK: Cell<(f64, bool, bool)> = const { Cell::new((0.0, false, false)) };
    /// the songs whose description was written in this run of the app
    static DESCRIBED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// the log, once something asked for it
    static LOG: RefCell<Option<PlayLog>> = const { RefCell::new(None) };
    static LOADING: Cell<bool> = const { Cell::new(false) };
    /// plays that ended while the log was on its way: (start, uri, listened, song)
    static WAITING: RefCell<Vec<(f64, String, f64, Option<Meta>)>> = const { RefCell::new(Vec::new()) };
    /// "couldn't scrobble" was said (once a run is enough)
    static SCROBBLE_TOLD: Cell<bool> = const { Cell::new(false) };
}

/// At start: a play that is open when the app closes, or when the page is loaded
/// again, is written down at once. (The app's side says "closing" a moment before
/// it quits: a page whose window is only hidden hears nothing else.)
pub fn start() {
    crate::bridge::listen("closing", |_| close());
    let leave = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(close);
    let _ = window().add_event_listener_with_callback("pagehide", leave.as_ref().unchecked_ref());
    leave.forget();
}

/// The song on screen changed (ext::track_changed, for everything that comes up):
/// the play before ends, and a song starts a new one. Not in shy mode.
pub fn song_changed(t: &Track) {
    close();
    if !t.uri.starts_with("spotify:track:") || crate::ext::on("shy-mode") {
        return;
    }
    let open = Open { uri: t.uri.clone(), t: js_sys::Date::now(), ms: 0.0, meta: meta_of(t), album: t.album.clone() };
    OPEN.with(|o| *o.borrow_mut() = Some(open));
    CLOCK.with(|c| c.set((now_ms(), false, document().hidden())));
}

/// The facts of the song that plays arrived (it was a stand-in row named "..."
/// until now): the open play learns its real name.
pub fn song_known(t: &Track) {
    OPEN.with(|o| {
        if let Some(p) = o.borrow_mut().as_mut().filter(|p| p.uri == t.uri && p.meta.is_none()) {
            p.meta = meta_of(t);
            p.album = t.album.clone();
        }
    });
}

/// A look at the clock (four times a second from ext::tick, and whenever the song
/// starts or stops): the time since the last look goes to the open play, if the
/// song was playing then. It is the time that is counted, not the looks: a seek
/// looks at the clock too and must add nothing.
pub fn account() {
    if OPEN.with(|o| o.borrow().is_none()) {
        return;
    }
    let (now, hidden) = (now_ms(), document().hidden());
    let (playing, repeat_one) = st(|s| {
        let playing = s.playing && !s.buffering && OPEN.with(|o| o.borrow().as_ref().zip(s.now.as_ref()).is_some_and(|(p, n)| p.uri == n.uri));
        (playing, s.repeat == "one")
    });
    let (last, was_playing, was_hidden) = CLOCK.with(|c| c.replace((now, playing, hidden)));
    if !was_playing {
        return;
    }
    let most = if hidden || was_hidden { GAP_HIDDEN_MS } else { GAP_MS };
    let whole = OPEN.with(|o| {
        let mut o = o.borrow_mut();
        let Some(p) = o.as_mut() else { return false };
        p.ms += (now - last).clamp(0.0, most);
        let length = p.meta.as_ref().map(|m| m.duration_ms).unwrap_or(0.0);
        repeat_one && length >= PLAY_MS && p.ms >= length
    });
    // the song was heard for its whole length and plays on (repeat one): that play
    // is done, and another play of the same song starts. Without repeat one the time
    // only gets that far after a rewind, and it is still the same play
    if whole {
        if let Some(p) = OPEN.with(|o| o.borrow_mut().take()) {
            let again = Open { uri: p.uri.clone(), t: js_sys::Date::now(), ms: 0.0, meta: p.meta.clone(), album: p.album.clone() };
            finish(p);
            OPEN.with(|o| *o.borrow_mut() = Some(again));
        }
    }
}

/// The open play ends now: another song comes, the app closes, the page is left.
pub fn close() {
    account();
    if let Some(p) = OPEN.with(|o| o.borrow_mut().take()) {
        finish(p);
    }
}

/// Shy mode was switched on: the play that is open is let go, unwritten.
pub fn forget_open() {
    OPEN.with(|o| o.borrow_mut().take());
}

/// A play that ended is written down: one line added to the log, and before it
/// the song's description when this run has not written it yet.
fn finish(p: Open) {
    if p.ms < LOG_MS {
        return;
    }
    if let Some(meta) = &p.meta {
        if DESCRIBED.with(|d| d.borrow_mut().insert(p.uri.clone())) {
            prefs::kv_append("plays", meta_line(&p.uri, meta));
        }
    }
    prefs::kv_append("plays", play_line(p.t, &p.uri, p.ms));
    scrobble(&p);
    // the log that is read (or being read) learns it too
    let loaded = LOG.with(|l| {
        let mut l = l.borrow_mut();
        let Some(log) = l.as_mut() else { return false };
        if let Some(meta) = &p.meta {
            log.add_meta(&p.uri, meta.clone());
        }
        log.add_play(p.t, &p.uri, p.ms, local_time(p.t));
        true
    });
    if !loaded && LOADING.with(|l| l.get()) {
        WAITING.with(|w| w.borrow_mut().push((p.t, p.uri, p.ms, p.meta)));
    }
}

/// Reads the play log, the first time something needs it; nothing is read at
/// start. True when it is here. When it arrives later, what waited for it is
/// drawn again (`loaded`).
pub fn ensure_loaded() -> bool {
    if LOG.with(|l| l.borrow().is_some()) {
        return true;
    }
    if LOADING.with(|l| l.replace(true)) {
        return false;
    }
    spawn(async {
        let text: String = prefs::kv_get("plays").await;
        let mut log = parse(&text, local_time);
        drop(text);
        // plays that ended meanwhile: the file may or may not have had them yet
        for (t, uri, ms, meta) in WAITING.with(|w| std::mem::take(&mut *w.borrow_mut())) {
            if log.plays.iter().rev().take(50).any(|p| p.t == t.round() && &*p.uri == uri.as_str()) {
                continue;
            }
            if let Some(meta) = meta {
                log.add_meta(&uri, meta);
            }
            log.add_play(t, &uri, ms, local_time(t));
        }
        LOG.with(|l| *l.borrow_mut() = Some(log));
        LOADING.with(|l| l.set(false));
        loaded();
    });
    false
}

/// The log arrived: the Stats page, a list sorted by "Your plays" and the "Song
/// info" card show it.
fn loaded() {
    if st(|s| s.view.name == "stats" || (s.view.name == "list" && s.view.sort_key == "plays")) {
        app::render();
    }
    draw_info();
}

/// How often the song was played, as far as the log is read (0 until it is).
/// (Called while a page is built: it does not touch the state.)
pub fn count(uri: &str) -> u32 {
    LOG.with(|l| l.borrow().as_ref().map_or(0, |log| log.count(uri)))
}

// ---------- scrobbling (extension "listenbrainz") ----------

/// A play that ended goes to ListenBrainz when the song was heard for half its
/// length or for four minutes (ListenBrainz's own rule). Only while the
/// extension is on; in shy mode no play is open, so nothing gets here.
fn scrobble(p: &Open) {
    let Some(meta) = &p.meta else { return };
    let enough = p.ms >= 240_000.0 || (meta.duration_ms > 0.0 && p.ms >= meta.duration_ms / 2.0);
    if !enough || !crate::ext::on("listenbrainz") {
        return;
    }
    let listen = json!({
        "artist": meta.artists,
        "title": meta.name,
        "album": p.album,
        "duration_ms": meta.duration_ms.max(0.0).round() as u64,
        "listened_at": (p.t / 1000.0).floor() as i64,
    });
    spawn(async move {
        if let Err(e) = invoke_unit("scrobble_submit", listen).await {
            if !SCROBBLE_TOLD.with(|t| t.replace(true)) {
                toast(format!("couldn't scrobble to ListenBrainz: {e}"));
            }
        }
    });
}

thread_local! {
    /// is a ListenBrainz token saved? (`None`: the app's side was not asked yet).
    /// The page never holds the token itself.
    static TOKEN: Cell<Option<bool>> = const { Cell::new(None) };
    /// the app's side is being asked (the row may be drawn again meanwhile)
    static TOKEN_ASKED: Cell<bool> = const { Cell::new(false) };
}

fn token_words(saved: Option<bool>) -> &'static str {
    match saved {
        Some(true) => "token saved ♡",
        Some(false) => "no token saved yet: yours is on your ListenBrainz settings page",
        None => "",
    }
}

fn show_token_state() {
    if let Some(line) = try_el("lb-state") {
        set_text(&line, token_words(TOKEN.with(|t| t.get())));
    }
}

/// The token field under the extension's switch (drawn while it is on). What is
/// typed is handed to the app's side once and kept there, in a file next to the
/// login: never in the page's storage, never in a backup.
pub fn token_row() -> String {
    let saved = TOKEN.with(|t| t.get());
    if saved.is_none() && !TOKEN_ASKED.with(|a| a.replace(true)) {
        spawn(async {
            let saved = invoke::<bool>("scrobble_token_present", json!({})).await.unwrap_or(false);
            TOKEN_ASKED.with(|a| a.set(false));
            // (a token that was saved or forgotten meanwhile is the newer news)
            if TOKEN.with(|t| t.get()).is_none() {
                TOKEN.with(|t| t.set(Some(saved)));
            }
            show_token_state();
        });
    }
    format!(
        r#"<div class="cz-token">
      <input type="password" id="lb-token" placeholder="your ListenBrainz user token" maxlength="100" autocomplete="off" spellcheck="false" aria-label="your ListenBrainz user token">
      <button class="chip" data-cz="lb:save">save</button>
      <button class="chip" data-cz="lb:forget">forget</button>
      <span class="cz-note-line" id="lb-state">{}</span>
    </div>"#,
        token_words(saved)
    )
}

/// "save" / "forget" next to the token field.
fn token_click(arg: &str) {
    let field = try_el("lb-token").map(|f| f.unchecked_into::<web_sys::HtmlInputElement>());
    let token = match arg {
        "save" => field.as_ref().map(|f| f.value().trim().to_string()).unwrap_or_default(),
        _ => String::new(),
    };
    if arg == "save" && token.is_empty() {
        return toast("type your token first~");
    }
    // (out of the page as soon as it is on its way)
    if let Some(f) = &field {
        f.set_value("");
    }
    let saved = !token.is_empty();
    spawn(async move {
        match invoke_unit("scrobble_token_set", json!({ "token": token })).await {
            Ok(()) => {
                TOKEN.with(|t| t.set(Some(saved)));
                SCROBBLE_TOLD.with(|t| t.set(false));
                show_token_state();
                toast(if saved { "token saved ♡" } else { "token forgotten" });
            }
            Err(e) => toast(format!("couldn't save the token: {e}")),
        }
    });
}

// ---------- the Stats page ----------

thread_local! {
    /// how many days back the page looks (0: all time)
    static RANGE: Cell<u32> = const { Cell::new(30) };
}

/// How many rows the top lists show.
const TOP_ROWS: usize = 10;

/// What the plays since some day add up to.
#[derive(Default, Debug)]
pub struct Summary {
    /// everything that was listened to, skips too (ms)
    pub ms: f64,
    pub plays: usize,
    pub skips: usize,
    /// how many different songs were played
    pub songs: usize,
    /// the most played songs: (uri, plays, listened ms)
    pub top_songs: Vec<(Rc<str>, u32, f64)>,
    /// the most played artists: (first artist's uri, their name, plays, listened ms)
    pub top_artists: Vec<(String, String, u32, f64)>,
    /// listened ms per day of the week (0 = Sunday) and per hour of the day
    pub weekdays: [f64; 7],
    pub hours: [f64; 24],
}

/// The first of a song's artists as the log has them ("a, b"; a name with a comma
/// in it is cut there).
fn first_artist(artists: &str) -> &str {
    artists.split(", ").next().unwrap_or(artists)
}

/// Adds up the plays that started at `since` or later. A play of `PLAY_MS` and
/// more counts as one; a shorter one is a skip.
pub fn summarize(log: &PlayLog, since: f64) -> Summary {
    let mut sum = Summary::default();
    let mut songs: HashMap<&Rc<str>, (u32, f64)> = HashMap::new();
    for p in log.plays.iter().filter(|p| p.t >= since) {
        sum.ms += p.ms;
        sum.weekdays[usize::from(p.weekday % 7)] += p.ms;
        sum.hours[usize::from(p.hour % 24)] += p.ms;
        if p.ms < PLAY_MS {
            sum.skips += 1;
            continue;
        }
        sum.plays += 1;
        let song = songs.entry(&p.uri).or_insert((0, 0.0));
        song.0 += 1;
        song.1 += p.ms;
    }
    sum.songs = songs.len();
    // by artist: the first artist of every song the log has a description of
    let mut artists: HashMap<&str, (&str, u32, f64)> = HashMap::new();
    for (uri, (plays, ms)) in &songs {
        let Some(m) = log.metas.get(*uri) else { continue };
        let name = first_artist(&m.artists);
        if name.is_empty() {
            continue;
        }
        let who = artists.entry(if m.artist_uri.is_empty() { name } else { m.artist_uri.as_str() }).or_insert((name, 0, 0.0));
        who.1 += plays;
        who.2 += ms;
    }
    // most plays first, then most time, then by uri (so the order never flickers)
    let mut top: Vec<(Rc<str>, u32, f64)> = songs.into_iter().map(|(uri, (plays, ms))| (uri.clone(), plays, ms)).collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.total_cmp(&a.2)).then_with(|| a.0.cmp(&b.0)));
    top.truncate(TOP_ROWS);
    sum.top_songs = top;
    let mut top: Vec<(String, String, u32, f64)> = artists.into_iter().map(|(key, (name, plays, ms))| (key.to_string(), name.to_string(), plays, ms)).collect();
    top.sort_by(|a, b| b.2.cmp(&a.2).then(b.3.total_cmp(&a.3)).then_with(|| a.0.cmp(&b.0)));
    top.truncate(TOP_ROWS);
    sum.top_artists = top;
    sum
}

fn minutes(ms: f64) -> String {
    format!("{} min", (ms / 60_000.0).round())
}

fn count_of(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// A row of a top list: its place, a picture, a name with a line under it, numbers.
fn top_row(place: usize, pic: &str, name_html: &str, desc: &str, numbers: &str) -> String {
    format!(
        r#"<div class="cz-row cz-side st-row"><span class="st-place">{place}</span>{pic}<span class="cz-text"><span class="cz-name">{name_html}</span><span class="cz-desc">{}</span></span><span class="st-num">{}</span></div>"#,
        esc(desc),
        esc(numbers),
    )
}

/// A bar chart of plain boxes: one bar per value, as high as its share of the
/// biggest one. `label` names bar n under it ("" for none) and in its tip.
fn bars(kind: &str, values: &[f64], label: impl Fn(usize) -> (String, String)) -> String {
    let most = values.iter().copied().fold(0.0, f64::max);
    let bars: String = values
        .iter()
        .enumerate()
        .map(|(n, v)| {
            let (under, tip) = label(n);
            let share = if most > 0.0 { v / most * 100.0 } else { 0.0 };
            let tip = format!("{tip}: {}", minutes(*v));
            format!(r#"<div class="st-bar" data-tip="{tip}" aria-label="{tip}"><i style="height:{share:.1}%"></i><span>{under}</span></div>"#)
        })
        .collect();
    format!(r#"<div class="st-bars {kind}">{bars}</div>"#)
}

/// The "Library" section: what Liked Songs is made of.
fn library_html(s: &State) -> String {
    let Some(liked) = s.liked.as_ref().filter(|l| !l.is_empty()) else {
        return format!(r#"{}<p class="cz-hint">{}</p>"#, section_head("Your library"), if s.liked.is_some() { "no liked songs yet~" } else { "your liked songs are still loading..." });
    };
    let total: f64 = liked.iter().map(|t| t.duration_ms).sum();
    let popularity = liked.iter().map(|t| f64::from(t.popularity)).sum::<f64>() / liked.len() as f64;
    // by artist: every artist of a song counts it
    let mut artists: HashMap<&str, (&str, u32)> = HashMap::new();
    for a in liked.iter().flat_map(|t| &t.artist_list) {
        artists.entry(a.uri.as_str()).or_insert((a.name.as_str(), 0)).1 += 1;
    }
    let mut top: Vec<(&str, &str, u32)> = artists.into_iter().map(|(uri, (name, n))| (uri, name, n)).collect();
    top.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(b.0)));
    let rows: String = top
        .iter()
        .take(TOP_ROWS)
        .enumerate()
        .map(|(i, (uri, name, n))| {
            let link = format!(r#"<span class="alink" data-artist="{}">{}</span>"#, esc(uri), esc(name));
            top_row(i + 1, &icon("user"), &link, "", &count_of(*n as usize, "liked song"))
        })
        .collect();
    // by decade (a song without a year is left out)
    let mut decades: Vec<(i32, u32)> = Vec::new();
    for t in liked.iter().filter(|t| t.year > 0) {
        let d = t.year / 10 * 10;
        match decades.iter_mut().find(|x| x.0 == d) {
            Some(x) => x.1 += 1,
            None => decades.push((d, 1)),
        }
    }
    decades.sort();
    let most = decades.iter().map(|d| d.1).max().unwrap_or(1);
    let decades: String = decades
        .iter()
        .map(|(d, n)| format!(r#"<div class="st-line"><span>{d}s</span><div><i style="width:{:.1}%"></i></div><b>{n}</b></div>"#, f64::from(*n) / f64::from(most) * 100.0))
        .collect();
    format!(
        r#"{head}<div class="st-totals">
      <div class="st-total"><b>{n}</b><span>liked songs</span></div>
      <div class="st-total"><b>{time}</b><span>to hear them all</span></div>
      <div class="st-total"><b>{popularity:.0}</b><span>average popularity (of 100)</span></div>
    </div>
    <div class="st-two"><div><h3 class="mini-head">Artists you liked most songs of</h3><div class="cz-list">{rows}</div></div>
    <div><h3 class="mini-head">By decade</h3><div class="st-lines">{decades}</div></div></div>"#,
        head = section_head("Your library"),
        n = liked.len(),
        time = fmt_long(total),
    )
}

/// The ratings as text, to keep or to move: they are in the app's store, not in
/// the settings backup. (Only while the extension is on.)
fn ratings_html(s: &State) -> String {
    if !crate::ext::is_on(s, "ratings") {
        return String::new();
    }
    format!(
        r#"{head}<div class="cz-form">
      <p class="cz-hint">{n} rated. Ratings are kept on this computer and are not part of the settings backup: copy them here to keep them or to move them.</p>
      <label class="field">paste ratings that were copied here: every song in them gets that rating
        <textarea id="ratings-import" rows="4" spellcheck="false" autocomplete="off" placeholder="{{&quot;spotify:track:…&quot;: 8}}"></textarea>
      </label>
      <div class="custom-actions">
        <button class="chip icon-chip" data-cz="stats:copy-ratings">{export}copy ratings</button>
        <button class="chip icon-chip" data-cz="stats:import-ratings">{import}import ratings</button>
      </div>
    </div>"#,
        head = section_head("Ratings"),
        n = count_of(s.ratings.len(), "song"),
        export = icon("export"),
        import = icon("import"),
    )
}

/// The page. (Built while the state is held: it reads the log, never `st`.)
pub fn html(s: &State) -> String {
    let head = |meta: &str| {
        format!(
            r#"<div class="list-head"><div class="list-cover recent-art">{}</div><div>
      <div class="list-kind">counted on this computer</div>
      <h1 class="list-title" data-t>Stats</h1>
      <div class="list-meta">{meta}</div>
    </div></div>"#,
            icon("stats"),
        )
    };
    if !ensure_loaded() {
        return format!("{}{}", head("what played in Femboy Spotify"), views::loading_html("counting your plays..."));
    }
    let range = RANGE.with(|r| r.get());
    let chips: String = [(7, "7 days"), (30, "30 days"), (0, "all time")]
        .iter()
        .map(|(days, label)| format!(r#"<button class="chip {}" data-cz="stats-range:{days}">{label}</button>"#, if range == *days { "active" } else { "" }))
        .collect();
    let since = if range == 0 { 0.0 } else { js_sys::Date::now() - f64::from(range) * DAY_MS };
    let small = views::small_thumbs();
    let (first, body) = LOG.with(|l| {
        let l = l.borrow();
        let Some(log) = l.as_ref() else { return (None, String::new()) };
        let first = log.plays.iter().map(|p| p.t).fold(f64::INFINITY, f64::min);
        if log.plays.is_empty() {
            let shy = if crate::ext::is_on(s, "shy-mode") { " (shy mode is on: nothing is counted)" } else { "" };
            return (None, views::empty_html(&format!("no plays yet~ what you listen to here is counted from now on{shy}")));
        }
        let sum = summarize(log, since);
        if sum.plays + sum.skips == 0 {
            return (Some(first), r#"<p class="cz-hint">nothing was played in these days~</p>"#.to_string());
        }
        let songs: String = sum
            .top_songs
            .iter()
            .enumerate()
            .map(|(i, (uri, plays, ms))| {
                // (what the log says of the song, else what the app knows of it)
                let (meta, known) = (log.metas.get(uri), s.cache.get(&**uri));
                let name = meta.map(|m| m.name.as_str()).or(known.map(|t| t.name.as_str())).unwrap_or(uri);
                let artists = meta.map(|m| m.artists.as_str()).or(known.map(|t| t.artists.as_str())).unwrap_or("");
                let cover = meta.map(|m| m.image.as_str()).filter(|i| !i.is_empty()).or(known.and_then(|t| t.image.as_deref())).unwrap_or(views::PLACEHOLDER);
                let cover = if small { views::small_cover(cover) } else { cover.to_string() };
                let pic = format!(r#"<img class="cz-pin" src="{}" alt="" loading="lazy">"#, esc(&cover));
                top_row(i + 1, &pic, &esc(name), artists, &format!("{} · {}", count_of(*plays as usize, "play"), minutes(*ms)))
            })
            .collect();
        let artists: String = sum
            .top_artists
            .iter()
            .enumerate()
            .map(|(i, (key, name, plays, ms))| {
                let name = if key.starts_with("spotify:artist:") { format!(r#"<span class="alink" data-artist="{}">{}</span>"#, esc(key), esc(name)) } else { esc(name) };
                top_row(i + 1, &icon("user"), &name, "", &format!("{} · {}", count_of(*plays as usize, "play"), minutes(*ms)))
            })
            .collect();
        // (the log counts from Sunday. The week starts on Monday here, and on Sunday
        // in Hebrew, where it also runs from the right: rtl.css)
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let start = usize::from(!crate::lang::rtl());
        let week: Vec<f64> = (0..7).map(|n| sum.weekdays[(n + start) % 7]).collect();
        let weekdays = bars("week", &week, |n| (DAYS[(n + start) % 7].to_string(), DAYS[(n + start) % 7].to_string()));
        let hours = bars("hours", &sum.hours, |n| (if n % 6 == 0 { format!("{n}:00") } else { String::new() }, format!("{n}:00 to {n}:59")));
        let body = format!(
            r#"<div class="st-totals">
      <div class="st-total"><b>{min:.0}</b><span>minutes</span></div>
      <div class="st-total"><b>{plays}</b><span>plays</span></div>
      <div class="st-total"><b>{skips}</b><span>skips</span></div>
      <div class="st-total"><b>{n_songs}</b><span>different songs</span></div>
    </div>
    <div class="st-two"><div>{songs_head}<div class="cz-list">{songs}</div></div>
    <div>{artists_head}<div class="cz-list">{artists}</div></div></div>
    {when_head}<div class="st-two st-charts"><div><h3 class="mini-head">Listening by weekday</h3>{weekdays}</div>
    <div><h3 class="mini-head">By hour</h3>{hours}</div></div>"#,
            min = sum.ms / 60_000.0,
            plays = sum.plays,
            skips = sum.skips,
            n_songs = sum.songs,
            songs_head = section_head("Top songs"),
            songs = if songs.is_empty() { r#"<p class="cz-hint">only skips so far: a play counts after 30 seconds</p>"#.to_string() } else { songs },
            artists_head = section_head("Top artists"),
            when_head = section_head("When you listen"),
        );
        (Some(first), body)
    });
    // honest about what this is: counted here, not Spotify's own top list
    let since_text = match first {
        Some(first) => format!("counted in Femboy Spotify since {}: what played here, not Spotify's own top list", esc(&date_text(first))),
        None => "what played in Femboy Spotify, not Spotify's own top list".to_string(),
    };
    format!(r#"{}<div class="chips">{chips}</div>{body}{}{}"#, head(&since_text), library_html(s), ratings_html(s))
}

// ---------- Song info ----------

thread_local! {
    /// the song the card is about, and what Spotify said of it (`None`: on its way)
    static INFO: RefCell<Option<(TrackItem, Option<Result<TrackDetails, String>>)>> = const { RefCell::new(None) };
}

/// "Song info" in a song's menu: a card with what Spotify says of the song and
/// what this app knows of it.
pub fn open_info(t: TrackItem) {
    let uri = t.uri.clone();
    INFO.with(|i| *i.borrow_mut() = Some((t, None)));
    ensure_loaded();
    draw_info();
    remove_class(&el("info"), "hidden");
    if let Some(close) = query(&el("info"), "[data-cz]") {
        let _ = close.unchecked_ref::<web_sys::HtmlElement>().focus();
    }
    spawn(async move {
        let got = invoke::<TrackDetails>("track_details", json!({ "uri": uri })).await;
        // (the card may be about another song by now, or closed)
        let ours = INFO.with(|i| match i.borrow_mut().as_mut() {
            Some((t, details)) if t.uri == uri => {
                *details = Some(got);
                true
            }
            _ => false,
        });
        if ours {
            draw_info();
        }
    });
}

pub fn close_info() {
    INFO.with(|i| i.borrow_mut().take());
    add_class(&el("info"), "hidden");
}

/// Fills the card (nothing happens while it is closed).
fn draw_info() {
    let Some((t, details)) = INFO.with(|i| i.borrow().clone()) else { return };
    // what the app itself knows of the song
    let (liked, playlists, rating) = st(|s| {
        let liked = s.liked.as_ref().and_then(|l| l.iter().find(|x| x.uri == t.uri)).map(|x| ago(x.added_at));
        let ids = s.in_playlists.get(&t.uri).map(Vec::as_slice).unwrap_or(&[]);
        let playlists: Vec<String> = s.playlists.iter().filter(|p| ids.contains(&p.id)).map(|p| p.name.clone()).collect();
        let rating = crate::ext::is_on(s, "ratings").then(|| s.ratings.get(&t.uri).copied().unwrap_or(0));
        (liked, playlists, rating)
    });
    let plays = LOG.with(|l| {
        let l = l.borrow();
        let log = l.as_ref()?;
        let mine = || log.plays.iter().filter(|p| &*p.uri == t.uri.as_str());
        let first = mine().map(|p| p.t).fold(f64::INFINITY, f64::min);
        let last = mine().map(|p| p.t).fold(0.0, f64::max);
        Some(match (log.count(&t.uri), mine().count()) {
            (_, 0) => "never, as far as this app counted".to_string(),
            (0, _) => "only skipped so far".to_string(),
            (n, _) => format!("{n} (first {}, last {})", date_text(first), ago(Some(last))),
        })
    });
    // from Spotify: on their way, here, or not to be had
    let asked = |f: &dyn Fn(&TrackDetails) -> String| match &details {
        None => "…".to_string(),
        Some(Ok(d)) => Some(f(d)).filter(|v| !v.is_empty()).unwrap_or_else(|| "Spotify does not say".into()),
        Some(Err(_)) => "couldn't ask Spotify".to_string(),
    };
    let known = details.as_ref().and_then(|d| d.as_ref().ok());
    let yes_no = |v: bool| if v { "yes" } else { "no" }.to_string();
    let popularity = known.map_or(t.popularity, |d| d.popularity);
    let (number, disc) = known.map_or((t.number, t.disc), |d| (d.number, d.disc));
    let mut facts: Vec<(&str, String)> = vec![
        ("Popularity", format!("{popularity} of 100")),
        ("Released", asked(&|d| d.release_date.clone())),
        ("Label", asked(&|d| d.label.clone())),
        ("ISRC", asked(&|d| d.isrc.clone())),
        ("Length", fmt(known.map_or(t.duration_ms, |d| d.duration_ms))),
    ];
    if number > 0 {
        facts.push(("On its album", if disc > 1 { format!("song {number} of disc {disc}") } else { format!("song {number}") }));
    }
    facts.push(("Explicit", yes_no(known.map_or(t.explicit, |d| d.explicit))));
    facts.push(("Lyrics on Spotify", yes_no(known.map_or(t.has_lyrics, |d| d.has_lyrics))));
    facts.push(("Your plays", plays.unwrap_or_else(|| "…".into())));
    facts.push(("Liked", liked.map(|when| if when.is_empty() { "yes".to_string() } else { when }).unwrap_or_else(|| "not in Liked Songs".into())));
    facts.push(("In your playlists", if playlists.is_empty() { "none of the ones you can edit".into() } else { playlists.join(", ") }));
    if let Some(r) = rating {
        facts.push(("Your rating", if r == 0 { "not rated".into() } else { format!("{} of 5", rating_text(r)) }));
    }
    // (a label's name and the names of playlists are names: never translated, lang.rs)
    let named = |name: &str, value: &str| matches!(name, "Label" | "ISRC" | "In your playlists") && !matches!(value, "…" | "Spotify does not say" | "couldn't ask Spotify" | "none of the ones you can edit");
    let facts: String = facts.iter().map(|(name, value)| format!("<dt>{name}</dt><dd{}>{}</dd>", if named(name, value) { " data-raw" } else { "" }, esc(value))).collect();
    let sub = if t.album.is_empty() { esc(&t.artists) } else { format!("{} · {}", esc(&t.artists), esc(&t.album)) };
    let card = format!(
        r#"<div class="info-head"><img src="{cover}" alt=""><div><div class="list-kind">song info</div><h2>{name}</h2><div class="info-sub">{sub}</div></div></div>
    <dl class="info-facts">{facts}</dl>
    <p class="hint">BPM, key and energy are not offered by Spotify to third-party apps.</p>
    <div class="custom-actions"><button class="chip" data-cz="info:close">close</button></div>"#,
        cover = views::img(&t.image),
        name = esc(&t.name),
    );
    let Some(boxed) = query(&el("info"), ".card") else { return };
    // (the keyboard stays on "close" when the card is filled again)
    let had_focus = document().active_element().is_some_and(|a| boxed.contains(Some(&a)));
    boxed.set_inner_html(&card);
    hydrate(&boxed);
    if had_focus {
        if let Some(close) = query(&boxed, "[data-cz]") {
            let _ = close.unchecked_ref::<web_sys::HtmlElement>().focus();
        }
    }
}

// ---------- heart ratings (extension "ratings") ----------

/// How many songs can be rated.
const RATED_MAX: usize = 20_000;
/// The longest text the import field takes.
const IMPORT_MAX: usize = 4 * 1024 * 1024;

thread_local! {
    /// the stored ratings: 0 = not asked for, 1 = on their way, 2 = here
    static RATINGS_LOADED: Cell<u8> = const { Cell::new(0) };
    /// a rating was changed before the stored ones arrived: saved once they are here
    static RATINGS_UNSAVED: Cell<bool> = const { Cell::new(false) };
    /// what the side panel's hearts were last drawn as ("": hidden)
    static NOW_DRAWN: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Reads the stored ratings, once (at start, or when the extension is switched on).
pub fn load_ratings() {
    if RATINGS_LOADED.with(|l| l.get()) != 0 {
        return;
    }
    RATINGS_LOADED.with(|l| l.set(1));
    spawn(async {
        match prefs::kv_load::<HashMap<String, u8>>("ratings").await {
            Ok(stored) => {
                st(|s| {
                    for (uri, r) in stored {
                        // (a rating given meanwhile stays)
                        if (1..=10).contains(&r) {
                            s.ratings.entry(uri).or_insert(r);
                        }
                    }
                });
                RATINGS_LOADED.with(|l| l.set(2));
                if RATINGS_UNSAVED.with(|u| u.replace(false)) {
                    save_ratings();
                }
                ratings_changed();
            }
            Err(e) => {
                // nothing is saved over ratings that could not be read
                RATINGS_LOADED.with(|l| l.set(0));
                toast(format!("couldn't read your ratings: {e}"));
            }
        }
    });
}

fn save_ratings() {
    let loaded = RATINGS_LOADED.with(|l| l.get());
    if loaded != 2 {
        RATINGS_UNSAVED.with(|u| u.set(true));
        if loaded == 0 {
            load_ratings();
        }
        return;
    }
    let stored = st(|s| s.ratings.clone());
    if stored.is_empty() {
        prefs::kv_set("ratings", &());
    } else {
        prefs::kv_set("ratings", &stored);
    }
}

/// Many ratings changed at once (they were read, or imported), or the extension
/// was switched: the page and the side panel show them.
pub fn ratings_changed() {
    if st(|s| matches!(s.view.name.as_str(), "list" | "search" | "artist" | "recent" | "queue" | "stats")) {
        app::render();
    }
    draw_now_rating();
}

/// What a click on mark `mark` (1 to 5) makes of the rating `now` (0 to 10 half
/// hearts): that many whole hearts; clicked again, half a heart less; and a third
/// time, no rating.
pub fn next_rating(now: u8, mark: u8) -> u8 {
    let whole = mark.clamp(1, 5) * 2;
    if now == whole {
        whole - 1
    } else if now == whole - 1 {
        0
    } else {
        whole
    }
}

/// "3.5" for 7 half hearts.
fn rating_text(r: u8) -> String {
    if r % 2 == 0 { (r / 2).to_string() } else { format!("{}.5", r / 2) }
}

/// The five marks of a rating: drawn hearts when they are dropped in
/// (art/icons/rate-0.png, rate-half.png, rate-1.png), else the hearts of
/// style.css (stars in the Spotify look). `row`: the row's number, or "now" for
/// the song that plays.
fn marks_html(value: u8, row: &str) -> String {
    let art = !icons::plain() && icons::has_art("rate-1");
    (1..=5u8)
        .map(|n| {
            let state = if value >= n * 2 { "on" } else if value == n * 2 - 1 { "half" } else { "" };
            let pic = if art {
                let file = match state {
                    "on" => "rate-1",
                    "half" => "rate-half",
                    _ => "rate-0",
                };
                format!(r#"<img src="art/icons/{file}.png" alt="" draggable="false">"#)
            } else {
                String::new()
            };
            let drawn = if art { " art" } else { "" };
            format!(r#"<button class="rmark {state}{drawn}" data-cz="rate:{row}:{n}" aria-label="rate {n} of 5">{pic}</button>"#)
        })
        .collect()
}

fn rate_tip(value: u8) -> String {
    if value == 0 { "not rated yet".to_string() } else { format!("your rating: {} of 5", rating_text(value)) }
}

/// The rating cell of a song row (views::tracks_html draws it while the extension is on).
pub fn rate_html(s: &State, t: &Track, row: usize) -> String {
    let value = s.ratings.get(&t.uri).copied().unwrap_or(0);
    format!(r#"<div class="trate" data-tip="{}">{}</div>"#, rate_tip(value), marks_html(value, &row.to_string()))
}

/// The hearts under the name of the song that plays, in the side panel: there
/// while the extension is on and a song plays. (Called whenever the song is drawn;
/// the panel is only touched when the hearts change.)
pub fn draw_now_rating() {
    let value = st(|s| {
        let t = s.now.as_ref().filter(|t| crate::ext::is_on(s, "ratings") && t.uri.starts_with("spotify:track:"))?;
        Some(s.ratings.get(&t.uri).copied().unwrap_or(0))
    });
    let html = value.map(|v| marks_html(v, "now")).unwrap_or_default();
    if NOW_DRAWN.with(|d| *d.borrow() == html) {
        return;
    }
    let cell = el("right-rate");
    cell.set_inner_html(&html);
    toggle(&cell, "hidden", value.is_none());
    if let Some(v) = value {
        let _ = cell.set_attribute("data-tip", &rate_tip(v));
    }
    NOW_DRAWN.with(|d| *d.borrow_mut() = html);
}

/// The song a rating control is about: row `row` of the page, or "now".
fn rated_uri(s: &State, row: &str) -> Option<String> {
    let t = if row == "now" { s.now.as_ref() } else { s.view_list().get(row.parse::<usize>().ok()?) };
    t.filter(|t| t.uri.starts_with("spotify:track:") && !t.is_unknown()).map(|t| t.uri.clone())
}

/// A click on a mark (`data-cz="rate:<row>:<n>"`, `el` is the mark).
fn rate_click(arg: &str, el: &Element) {
    let Some((row, mark)) = arg.split_once(':').and_then(|(row, n)| Some((row, n.parse::<u8>().ok().filter(|n| (1..=5).contains(n))?))) else { return };
    let set = st(|s| {
        let uri = rated_uri(s, row)?;
        let now = s.ratings.get(&uri).copied().unwrap_or(0);
        let next = next_rating(now, mark);
        if next == 0 {
            s.ratings.remove(&uri);
        } else if now == 0 && s.ratings.len() >= RATED_MAX {
            return Some(Err(()));
        } else {
            s.ratings.insert(uri.clone(), next);
        }
        Some(Ok((uri, next)))
    });
    let (uri, value) = match set {
        Some(Ok(set)) => set,
        Some(Err(())) => return toast("that is a lot of ratings: no room for more~"),
        None => return,
    };
    save_ratings();
    // every place that shows the song gets its new hearts: its rows, the side panel
    let clicked = el.parent_element();
    for cell in doc_query_all(".trate") {
        let Some(cz) = query(&cell, ".rmark").and_then(|m| attr(&m, "data-cz")) else { continue };
        let Some(row) = cz.strip_prefix("rate:").and_then(|rest| rest.split_once(':')).map(|(row, _)| row.to_string()) else { continue };
        if st(|s| rated_uri(s, &row)).as_deref() != Some(uri.as_str()) {
            continue;
        }
        cell.set_inner_html(&marks_html(value, &row));
        let _ = cell.set_attribute("data-tip", &rate_tip(value));
        // the mark that was clicked pops, once
        if clicked.as_ref() == Some(&cell) {
            if let Some(m) = query(&cell, &format!(".rmark:nth-child({mark})")) {
                add_class(&m, "pop");
                let _ = m.unchecked_ref::<web_sys::HtmlElement>().focus();
            }
        }
        if row == "now" {
            NOW_DRAWN.with(|d| *d.borrow_mut() = marks_html(value, "now"));
        }
    }
}

/// The ratings as text: { song uri: 1 to 10 }.
fn ratings_text() -> String {
    let sorted: std::collections::BTreeMap<String, u8> = st(|s| s.ratings.iter().map(|(u, r)| (u.clone(), *r)).collect());
    serde_json::to_string(&sorted).unwrap_or_default()
}

/// Reads pasted ratings: a JSON object of song uris and numbers from 1 to 10.
/// Anything else in it is left out. `None`: the text is not such an object.
pub fn read_ratings(text: &str) -> Option<Vec<(String, u8)>> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let found = v.as_object()?.iter().filter_map(|(uri, r)| {
        let id = uri.strip_prefix("spotify:track:")?;
        let fits = (1..=22).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric());
        let r = r.as_u64().filter(|r| (1..=10).contains(r))?;
        fits.then(|| (uri.clone(), r as u8))
    });
    Some(found.collect())
}

fn import_ratings() {
    let Some(field) = try_el("ratings-import").map(|f| f.unchecked_into::<web_sys::HtmlTextAreaElement>()) else { return };
    let text = field.value();
    if text.trim().is_empty() {
        return toast("paste ratings first~");
    }
    if text.len() > IMPORT_MAX {
        return toast("that is too long for ratings (｡•́︿•̀｡)");
    }
    let Some(found) = read_ratings(&text) else { return toast("that text is not a list of ratings (｡•́︿•̀｡)") };
    if found.is_empty() {
        return toast("no ratings in that text");
    }
    let n = st(|s| {
        let mut n = 0;
        for (uri, r) in found {
            if s.ratings.len() >= RATED_MAX && !s.ratings.contains_key(&uri) {
                break;
            }
            s.ratings.insert(uri, r);
            n += 1;
        }
        n
    });
    toast(format!("imported {} ♡", count_of(n, "rating")));
    save_ratings();
    ratings_changed();
}

/// A click on one of this file's controls (`data-cz`; `el` is the control).
pub fn click(action: &str, arg: &str, el: &Element) {
    match (action, arg) {
        ("rate", _) => rate_click(arg, el),
        ("stats-range", days) => {
            RANGE.with(|r| r.set(days.parse().unwrap_or(0)));
            app::render();
        }
        ("stats", "copy-ratings") => menu::copy(ratings_text(), "ratings"),
        ("stats", "import-ratings") => import_ratings(),
        ("info", "close") => close_info(),
        ("lb", _) => token_click(arg),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (a clock for the tests: every play on a Wednesday at 20 h)
    fn wed(_: f64) -> (u8, u8) {
        (3, 20)
    }

    const LOG_TEXT: &str = r#"{"m":"spotify:track:a","n":"old name","a":"x"}
{"t":1000,"u":"spotify:track:a","ms":40000}
not json at all
{"m":"spotify:track:b","n":"song b","a":"artist one, guest","au":"spotify:artist:1","i":"pic","d":180000}
{"t":2000,"u":"spotify:track:b","ms":200000}
{"m":"spotify:track:a","n":"song a","a":"artist one","au":"spotify:artist:1","d":90000}
{"t":3000,"u":"spotify:track:a","ms":90000}
{"t":4000,"u":"spotify:track:c","ms":8000}
{"t":5000,"ms":1}
[1,2]
"#;

    #[test]
    fn the_log_is_read_line_by_line() {
        let log = parse(LOG_TEXT, wed);
        assert_eq!(log.plays.len(), 4);
        // the newest description of a song is the one that counts
        assert_eq!(log.metas["spotify:track:a"].name, "song a");
        let b = &log.metas["spotify:track:b"];
        assert_eq!((b.artists.as_str(), b.artist_uri.as_str(), b.image.as_str(), b.duration_ms), ("artist one, guest", "spotify:artist:1", "pic", 180_000.0));
        // a play counts from 30 seconds on
        assert_eq!((log.count("spotify:track:a"), log.count("spotify:track:b"), log.count("spotify:track:c"), log.count("x")), (2, 1, 0, 0));
        assert_eq!((log.plays[0].weekday, log.plays[0].hour), (3, 20));
        // a song's uri is kept once
        assert!(Rc::ptr_eq(&log.plays[0].uri, &log.plays[2].uri));
        assert!(parse("", wed).plays.is_empty());
    }

    #[test]
    fn what_is_written_is_read_again() {
        let meta = Meta { name: "a \"name\"".into(), artists: "x, y".into(), artist_uri: "spotify:artist:1".into(), image: "https://i/1".into(), duration_ms: 1234.4 };
        let text = format!("{}\n{}\n", meta_line("spotify:track:a", &meta), play_line(1_700_000_000_123.4, "spotify:track:a", 31_000.6));
        assert!(text.lines().all(|l| l.len() < 2048));
        let log = parse(&text, wed);
        assert_eq!(log.metas["spotify:track:a"], Meta { duration_ms: 1234.0, ..meta });
        assert_eq!((log.plays[0].t, log.plays[0].ms), (1_700_000_000_123.0, 31_001.0));
    }

    #[test]
    fn plays_add_up_and_skips_are_counted_apart() {
        let log = parse(LOG_TEXT, wed);
        let all = summarize(&log, 0.0);
        assert_eq!((all.plays, all.skips, all.songs), (3, 1, 2));
        assert_eq!(all.ms, 338_000.0);
        // most plays first
        let songs: Vec<(&str, u32, f64)> = all.top_songs.iter().map(|(u, n, ms)| (&**u, *n, *ms)).collect();
        assert_eq!(songs, [("spotify:track:a", 2, 130_000.0), ("spotify:track:b", 1, 200_000.0)]);
        // both songs are by the same first artist
        assert_eq!(all.top_artists, [("spotify:artist:1".to_string(), "artist one".to_string(), 3, 330_000.0)]);
        assert_eq!((all.weekdays[3], all.hours[20], all.weekdays[0]), (338_000.0, 338_000.0, 0.0));
        // only what started since then
        let late = summarize(&log, 3000.0);
        assert_eq!((late.plays, late.skips, late.songs, late.ms), (1, 1, 1, 98_000.0));
        let none = summarize(&log, 9000.0);
        assert!(none.plays + none.skips == 0 && none.top_songs.is_empty());
    }

    #[test]
    fn a_stand_in_row_is_never_written_down() {
        assert!(meta_of(&Track::unknown("spotify:track:a")).is_none());
        let t = Track { uri: "spotify:track:a".into(), name: "x".repeat(500), artists: "someone".into(), image: Some("y".repeat(2000)), duration_ms: 5.0, ..Default::default() };
        let m = meta_of(&t).unwrap();
        assert_eq!((m.name.len(), m.image.as_str(), m.artist_uri.as_str()), (NAME_MAX, "", ""));
        assert!(meta_line(&t.uri, &m).len() < 2048);
    }

    #[test]
    fn a_heart_is_clicked_whole_then_half_then_away() {
        assert_eq!(next_rating(0, 3), 6);
        assert_eq!(next_rating(6, 3), 5);
        assert_eq!(next_rating(5, 3), 0);
        // another mark is just that many hearts
        assert_eq!(next_rating(6, 5), 10);
        assert_eq!(next_rating(5, 1), 2);
        assert_eq!(next_rating(2, 1), 1);
        assert_eq!(next_rating(1, 1), 0);
        assert_eq!((rating_text(7), rating_text(10), rating_text(1)), ("3.5".to_string(), "5".to_string(), "0.5".to_string()));
    }

    #[test]
    fn pasted_ratings_are_checked() {
        let text = r#"{"spotify:track:1234567890123456789012": 7, "spotify:track:t1": 10, "spotify:track:zero": 0, "spotify:track:much": 11,
            "spotify:track:half": 2.5, "spotify:album:1234567890123456789012": 5, "spotify:track:a b": 3, "x": "y"}"#;
        let mut found = read_ratings(text).unwrap();
        found.sort();
        assert_eq!(found, [("spotify:track:1234567890123456789012".to_string(), 7), ("spotify:track:t1".to_string(), 10)]);
        assert_eq!(read_ratings("{}"), Some(vec![]));
        assert_eq!(read_ratings("[1]"), None);
        assert_eq!(read_ratings("hello"), None);
    }
}
