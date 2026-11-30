//! A pretend backend for the page in a plain browser (`trunk serve`, the README
//! screenshot): demo playlists and songs, and a pretend Spotify Connect device.
//! `?shot` starts a song, `?update` shows an update, `?noplayer` the player setup,
//! `?explicit=all` marks every song explicit (to try what skips them), `?songs=2000`
//! makes the library that long (to try long lists and to measure memory). Its songs
//! have lyrics with their times, except "heart.exe" (lyrics without times) and "pink
//! sky" (none).
//!
//! It keeps its own playlists and play queue while the page is open, and the app's
//! store (kv_*) in localStorage under "kv:<name>".

use std::cell::{Cell, RefCell};

use serde_json::{Value, json};

use crate::bridge::Listener;
use crate::util::{later, now_ms, sleep, store_raw, store_remove, store_set_raw, window};
use crate::views::DJ_URI;

fn search() -> String {
    window().location().search().unwrap_or_default()
}

pub fn has_flag(flag: &str) -> bool {
    search().contains(flag)
}

pub fn cover(seed: usize, label: &str) -> String {
    let pal = [
        ("#ffc6de", "#c9b2f5"),
        ("#bfe3ff", "#ffc2dc"),
        ("#ffe0c2", "#ff9fc6"),
        ("#d6c5ff", "#9fc9ff"),
        ("#ffd6ea", "#fff0b8"),
        ("#c9f1e4", "#d8c4ff"),
    ][seed % 6];
    let shapes = [
        r##"<path d="M50 74S24 58 20 44c-3-10 3-20 13-20 7 0 12 4 17 10 5-6 10-10 17-10 10 0 16 10 13 20-4 14-30 30-30 30z" fill="#fff" opacity=".9"/>"##,
        r##"<path d="M50 14c3 22 9 30 36 36-27 6-33 14-36 36-3-22-9-30-36-36 27-6 33-14 36-36z" fill="#fff" opacity=".9"/>"##,
        r##"<circle cx="50" cy="52" r="24" fill="#fff" opacity=".85"/><path d="M34 34 30 16l14 10M66 34l4-18-14 10" fill="#fff" opacity=".85"/>"##,
    ][seed % 3];
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient></defs><rect width="100" height="100" fill="url(#g)"/>{shapes}<text x="50" y="94" font-family="sans-serif" font-size="9" text-anchor="middle" fill="#6d3462" opacity=".7">{label}</text></svg>"##,
        pal.0, pal.1
    );
    format!("data:image/svg+xml,{}", String::from(js_sys::encode_uri_component(&svg)))
}

const PLAYLISTS: [&str; 14] = [
    "Boykisser Mix", "DJ", "Meme Mix", "onokami Mix", "Spit It Out", "LEGACY Radio", "Shluzov Mix", "Daily Mix 1",
    "pink noise", "sleepy girl hours", "gym but cute", "night drive ✧", "hyperpop", "study ♡",
];

/// name, artists, length (ms), year, popularity, explicit
const TRACKS: [(&str, &str, u32, i32, i32, bool); 8] = [
    ("MURDER EVERY 1 U KNOW!", "femtanyl, takihasdied", 101000, 2023, 81, true),
    ("strawberry milk", "pastel kid", 184000, 2025, 64, false),
    ("heart.exe", "glitchbunny", 152000, 2024, 47, false),
    ("pink sky", "lavender", 201000, 2019, 72, false),
    ("catboy summer", "meowmix", 176000, 2022, 55, false),
    ("sugar rush", "candycore", 143000, 2021, 38, false),
    ("blåhaj", "shark gang", 165000, 2020, 90, false),
    ("skirt season", "thigh highs", 199000, 2026, 23, false),
];

thread_local! {
    /// the playlists, each with the uris of its songs
    static LISTS: RefCell<Vec<(Value, Vec<String>)>> = RefCell::new(seed_lists());
    static NEW_LISTS: Cell<u32> = const { Cell::new(0) };
}

fn seed_lists() -> Vec<(Value, Vec<String>)> {
    let all: Vec<String> = (0..TRACKS.len()).map(|i| format!("spotify:track:t{i}")).collect();
    PLAYLISTS
        .iter()
        .enumerate()
        .map(|(i, name)| {
            // the first eight are Spotify's mixes; the rest are the user's own, which
            // can be edited (songs added and removed, duplicates taken out)
            let own = i >= OWN_FROM;
            let mut uris = all.clone();
            match i {
                // one of the user's playlists holds a song twice (the listing shows
                // it once, like Spotify's does)
                OWN_FROM => uris.push(all[1].clone()),
                // and two of them hold only some of the songs
                12 => uris.truncate(5),
                13 => uris.truncate(3),
                _ => {}
            }
            (json!({ "id": format!("pl{i}"), "name": name, "owner": "cutie", "image": cover(i, ""), "editable": own }), uris)
        })
        .collect()
}

/// The first of the demo's playlists that is the user's own.
const OWN_FROM: usize = 8;

fn with_lists<R>(f: impl FnOnce(&mut Vec<(Value, Vec<String>)>) -> R) -> R {
    LISTS.with(|l| f(&mut l.borrow_mut()))
}

/// Runs `f` on the playlist `id`'s songs (nothing happens for an unknown id).
fn edit_list(id: &str, f: impl FnOnce(&mut Value, &mut Vec<String>)) {
    with_lists(|l| {
        if let Some((p, uris)) = l.iter_mut().find(|(p, _)| p["id"] == id) {
            f(p, uris);
        }
    });
}

fn playlists() -> Value {
    with_lists(|l| {
        l.iter()
            .map(|(p, uris)| {
                let mut p = p.clone();
                p["total"] = json!(uris.len());
                p
            })
            .collect()
    })
}

/// The songs of a playlist. Like the app's own listing, a song that is in the
/// playlist twice shows once. Ids the demo does not keep (Spotify's mixes) get every song.
fn playlist_tracks(id: &str) -> Value {
    let Some(uris) = with_lists(|l| l.iter().find(|(p, _)| p["id"] == id).map(|(_, u)| u.clone())) else { return tracks() };
    let mut all = track_list();
    uris.iter().filter_map(|u| all.iter().position(|t| t["uri"] == u.as_str()).map(|i| all.remove(i))).collect()
}

/// Everything the playlist `id` holds, copies included (every song for an id the
/// demo does not keep).
fn list_uris(id: &str) -> Vec<String> {
    with_lists(|l| l.iter().find(|(p, _)| p["id"] == id).map(|(_, u)| u.clone()))
        .unwrap_or_else(|| track_list().iter().filter_map(|t| t["uri"].as_str().map(String::from)).collect())
}

/// The places of the songs that are a later copy of one before them (what the
/// app's side works out on the real playlist).
fn later_copies(uris: &[String]) -> Vec<usize> {
    let mut seen = std::collections::HashSet::new();
    uris.iter().enumerate().filter(|(_, u)| !seen.insert(u.as_str())).map(|(n, _)| n).collect()
}

/// Makes a new playlist of the user's own, first in the library, and returns its id.
fn new_list(name: &str, uris: Vec<String>) -> String {
    let n = NEW_LISTS.with(|c| c.replace(c.get() + 1)) + 1;
    let id = format!("new{n}");
    with_lists(|l| l.insert(0, (json!({ "id": id, "name": name, "owner": "you", "editable": true }), uris)));
    id
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// How many songs the demo has: its eight, or the number in `?songs=`.
fn song_count() -> usize {
    let n = search().trim_start_matches('?').split('&').find_map(|p| p.strip_prefix("songs=")?.parse().ok());
    n.unwrap_or(TRACKS.len()).clamp(1, 5000)
}

pub fn tracks() -> Value {
    let all_explicit = has_flag("explicit=all");
    (0..song_count())
        .map(|i| {
            let (name, artists, d, year, popularity, explicit) = TRACKS[i % TRACKS.len()];
            let list: Vec<Value> = artists
                .split(", ")
                .map(|a| json!({ "name": a, "uri": format!("spotify:artist:{}", a.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect::<String>()) }))
                .collect();
            // the songs `?songs=` adds are the same eight again, numbered; their covers
            // are short addresses like Spotify's (a drawn cover is 1 KB of text per song)
            let extra = i >= TRACKS.len();
            let name = if extra { format!("{name} #{}", i + 1) } else { name.to_string() };
            let pic = if extra { format!("art/icons/{}.png", ["liked-cover", "no-cover", "create"][i % 3]) } else { cover(i + 2, "") };
            json!({
                "id": format!("t{i}"), "uri": format!("spotify:track:t{i}"), "name": name, "artists": artists,
                "artist_list": list, "album": format!("cute album vol. {}", i % 3 + 1), "album_uri": format!("spotify:album:a{}", i % 3 + 1),
                "duration_ms": d, "image": pic, "image_large": pic,
                "explicit": explicit || all_explicit, "popularity": popularity, "year": year,
                "has_lyrics": true, "number": i + 1, "disc": 1,
            })
        })
        .collect()
}

/// The demo's lyrics: (when the line starts in ms, its words). Two pauses of more
/// than five seconds, a line in Hangul and one in kana are in there to try "pretty
/// lyrics" and "romanize" on.
const LYRICS: [(u32, &str); 15] = [
    (0, "this is a demo, no real lyrics here"),
    (4000, "log in with Spotify to hear the music"),
    (8000, "pink pink pink ♡"),
    (12000, "la la la~"),
    (21000, "사랑해 너를 ♡"),
    (25000, "ありがとう、キャンディ"),
    (29000, "strawberry milk in a paper cup"),
    (33000, "cat ears on, volume up"),
    (37000, "every pixel painted pink"),
    (41000, "we dance until the battery dies"),
    (49000, "la la la, la la la~"),
    (53000, "one more time for the back row"),
    (57000, "pink pink pink ♡"),
    (61000, "good night, sleep tight"),
    (65000, "(the demo has no more words)"),
];

/// The lyrics of the demo song `id` ("t0", "t1"...). Most songs have them with
/// their times; of every eight songs the third ("heart.exe") has them without, and
/// the fourth ("pink sky") has none.
fn lyrics(id: &str) -> Value {
    let n: usize = id.trim_start_matches('t').parse().unwrap_or(0);
    let synced = match n % TRACKS.len() {
        2 => false,
        3 => return Value::Null,
        _ => true,
    };
    let lines: Vec<Value> = LYRICS.iter().map(|(ms, words)| json!({ "start_ms": if synced { *ms } else { 0 }, "words": words })).collect();
    json!({ "lines": lines, "synced": synced, "provider": "demo", "rtl": false, "bg": "#8d4b7c", "text": "#1b0f18", "highlight": "#ffffff" })
}

fn track_list() -> Vec<Value> {
    tracks().as_array().cloned().unwrap_or_default()
}

// ---------- the app's store, kept in localStorage here ----------

const KV_NAMES: [&str; 5] = ["trash", "bookmarks", "ratings", "usercss", "plays"];

fn kv_key(name: &str) -> Result<String, String> {
    if KV_NAMES.contains(&name) { Ok(format!("kv:{name}")) } else { Err(format!("unknown store name {name}")) }
}

fn kv_set(name: &str, value: &str) -> Result<(), String> {
    let key = kv_key(name)?;
    if name == "plays" && !value.is_empty() {
        return Err("the play log only takes new lines".into());
    }
    if value.is_empty() {
        store_remove(&key);
    } else if !store_set_raw(&key, value) {
        return Err(format!("{name} is too big to save"));
    }
    Ok(())
}

pub fn kv_append(name: &str, line: &str) -> Result<(), String> {
    if name != "plays" {
        return Err(format!("{name} does not take lines"));
    }
    if line.is_empty() || line.len() > 2048 || line.contains(['\n', '\r']) {
        return Err("not a line for the play log".into());
    }
    let key = kv_key(name)?;
    let text = format!("{}{line}\n", store_raw(&key).unwrap_or_default());
    if store_set_raw(&key, &text) { Ok(()) } else { Err("the play log is full".into()) }
}

/// What "Song info" asks for: the demo makes up a date, a label and an ISRC that
/// stay the same for a song.
fn track_details(uri: &str) -> Result<Value, String> {
    let all = track_list();
    let Some(n) = all.iter().position(|t| t["uri"] == uri) else { return Err("the demo does not know that song".into()) };
    let t = &all[n];
    Ok(json!({
        "popularity": t["popularity"], "explicit": t["explicit"], "has_lyrics": n % TRACKS.len() != 3, "number": t["number"], "disc": 1,
        "release_date": format!("{}-{:02}-{:02}", t["year"], n % 12 + 1, n * 7 % 28 + 1),
        "label": (["Pastel Records", "Catboy Tapes", "Strawberry Sound"][n % 3]),
        "isrc": format!("QZDEM{}{:05}", t["year"].as_i64().unwrap_or(0) % 100, n + 1),
        "duration_ms": t["duration_ms"],
    }))
}

/// The demo's new releases, from the last `days` days: one from today, two from
/// this week, two older ones, and one Spotify only has the year of (never listed
/// under "today"). They were "found" a day before they came out, so the sidebar's
/// dot shows once and stays away after the page was looked at.
fn new_releases(days: f64) -> Value {
    use crate::util::DAY_MS;
    let (now, today) = (js_sys::Date::now(), crate::util::today_day());
    let year_start = js_sys::Date::utc(f64::from(js_sys::Date::new_0().get_full_year()), 0.0);
    // (how many days ago, its name, who it is by, its kind)
    let all = [
        (0.0, "skirt season (deluxe)", "thigh highs", "album"),
        (2.0, "catboy winter", "meowmix", "single"),
        (5.0, "sugar rush II", "candycore", "album"),
        (24.0, "blåhaj (acoustic)", "shark gang", "single"),
        (40.0, "pink sky, slowed", "lavender", "single"),
    ];
    let mut cards: Vec<Value> = all
        .iter()
        .enumerate()
        .filter(|(_, (age, ..))| *age <= days)
        .map(|(i, (age, name, artist, kind))| {
            let date_ms = (today - age) * DAY_MS;
            json!({
                "uri": format!("spotify:album:a{}", i % 3 + 1), "name": name, "artist": artist, "artist_uri": format!("spotify:artist:{}", artist.replace(' ', "")),
                "kind": kind, "date_ms": date_ms, "precise": true, "image": cover(i + 1, ""), "first_seen_ms": date_ms - DAY_MS,
            })
        })
        .collect();
    if days >= 3.0 {
        cards.push(json!({
            "uri": "spotify:album:a2", "name": "heart.exe (demo tape)", "artist": "glitchbunny", "artist_uri": "spotify:artist:glitchbunny",
            "kind": "album", "date_ms": year_start, "precise": false, "image": cover(4, ""), "first_seen_ms": now - 3.0 * DAY_MS,
        }));
    }
    json!({ "cards": cards, "fetched_ms": now - 3_600_000.0, "partial": false })
}

thread_local! {
    /// a ListenBrainz token was "saved" (the demo keeps no token anywhere)
    static TOKEN_SAVED: Cell<bool> = const { Cell::new(false) };
}

fn matching(q: &str) -> Value {
    let q = q.to_lowercase();
    track_list()
        .into_iter()
        .filter(|t| format!("{}{}", t["name"].as_str().unwrap_or(""), t["artists"].as_str().unwrap_or("")).to_lowercase().contains(&q))
        .collect()
}

#[derive(Default)]
struct Remote {
    active: Option<String>,
    /// the list that plays, and where in it we are (-1: before its first song)
    uris: Vec<String>,
    index: i64,
    /// songs put in the queue by hand: they play before the rest of the list. Each
    /// has a made-up id of its own (id, uri), as a real device gives them
    queue: Vec<(String, String)>,
    /// how many ids were made up so far
    queued: u32,
    uri: Option<String>,
    context: String,
    playing: bool,
    pos: f64,
    at: f64,
    volume: f64,
    shuffle: bool,
    repeat_context: bool,
    repeat_track: bool,
}

thread_local! {
    static REMOTE: RefCell<Remote> = RefCell::new(Remote { volume: 66.0, ..Default::default() });
    static LISTENERS: RefCell<Vec<(String, Listener)>> = const { RefCell::new(Vec::new()) };
}

pub fn listen(event: &str, cb: Listener) {
    LISTENERS.with(|l| l.borrow_mut().push((event.to_string(), cb)));
}

fn emit(event: &'static str, payload: Value) {
    later(250, move || {
        let cbs: Vec<Listener> = LISTENERS.with(|l| l.borrow().iter().filter(|(e, _)| e == event).map(|(_, c)| c.clone()).collect());
        for cb in cbs {
            cb(payload.clone());
        }
    });
}

fn devices(r: &Remote) -> Vec<Value> {
    [("laptop", "Demo Laptop", "computer"), ("phone", "Demo Phone", "phone")]
        .iter()
        .map(|(id, name, kind)| json!({ "id": id, "name": name, "kind": kind, "volume": r.volume, "active": r.active.as_deref() == Some(*id) }))
        .collect()
}

fn pos(r: &Remote) -> f64 {
    r.pos + if r.playing { now_ms() - r.at } else { 0.0 }
}

fn state() -> Value {
    REMOTE.with(|r| {
        let r = r.borrow();
        let devs = devices(&r);
        let dev_name = devs.iter().find(|d| d["active"] == true).map(|d| d["name"].clone()).unwrap_or(Value::Null);
        let dur = track_list().into_iter().find(|t| Some(t["uri"].as_str().unwrap_or("")) == r.uri.as_deref()).map(|t| t["duration_ms"].clone()).unwrap_or(json!(0));
        // what comes next: the queue, then the rest of the list
        let rest = r.uris.iter().skip((r.index + 1).max(0) as usize);
        let queue: Vec<&String> = r.queue.iter().map(|q| &q.1).collect();
        let uids: Vec<&String> = r.queue.iter().map(|q| &q.0).collect();
        let next: Vec<&String> = queue.iter().copied().chain(rest).take(50).collect();
        json!({
            "devices": devs, "active_device": r.active, "active_device_name": dev_name,
            "track_uri": if r.active.is_some() { json!(r.uri) } else { Value::Null },
            "context_uri": r.context, "playing": r.playing && r.active.is_some(), "buffering": false,
            "position_ms": pos(&r).round(), "duration_ms": dur,
            "shuffle": r.shuffle, "repeat_context": r.repeat_context, "repeat_track": r.repeat_track,
            "volume": if r.active.is_some() { json!(r.volume) } else { Value::Null },
            "queue_uris": queue, "queue_uids": uids, "next_uris": next,
        })
    })
}

fn emit_state() {
    emit("remote", state());
}

fn with_remote<R>(f: impl FnOnce(&mut Remote) -> R) -> R {
    REMOTE.with(|r| f(&mut r.borrow_mut()))
}

impl Remote {
    /// A queue entry for `uri`, with an id no other entry has.
    fn queued(&mut self, uri: String) -> (String, String) {
        self.queued += 1;
        (format!("q{}", self.queued), uri)
    }
}

pub async fn invoke(cmd: &str, a: Value) -> Result<Value, String> {
    sleep(120).await;
    let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
    Ok(match cmd {
        "init" => json!(true),
        "player_status" => json!(!has_flag("noplayer")),
        "player_login" => {
            emit("player", json!(true));
            Value::Null
        }
        "me" => json!({ "name": "cutie", "avatar": cover(4, "") }),
        "playlists" => playlists(),
        "liked" | "recent" => tracks(),
        "playlist_tracks" => playlist_tracks(&s("id")),
        "playlist_create" => json!(new_list(&s("name"), vec![])),
        // a copy holds everything the playlist does, the repeated song twice too
        "playlist_copy" => json!(new_list(&s("name"), list_uris(&s("playlist")))),
        // which songs the playlists that can be edited hold
        "playlist_index" => with_lists(|l| {
            let own = l.iter().filter(|(p, _)| p["editable"] == true);
            Value::Object(own.map(|(p, uris)| (p["id"].as_str().unwrap_or("").to_string(), json!(uris))).collect())
        }),
        "playlist_add_many" => {
            edit_list(&s("playlist"), |_, uris| uris.extend(strings(&a["uris"])));
            Value::Null
        }
        "playlist_duplicates" => json!(later_copies(&list_uris(&s("playlist"))).len()),
        // (like the app's side: only the playlist's id comes from the page)
        "playlist_dedupe" => {
            let mut removed = 0;
            edit_list(&s("playlist"), |_, uris| {
                for n in later_copies(uris).into_iter().rev() {
                    uris.remove(n);
                    removed += 1;
                }
            });
            json!(removed)
        }
        "playlist_rename" => {
            edit_list(&s("playlist"), |p, _| p["name"] = json!(s("name")));
            Value::Null
        }
        "playlist_unfollow" => {
            with_lists(|l| l.retain(|(p, _)| p["id"] != s("playlist").as_str()));
            Value::Null
        }
        "playlist_add" => {
            edit_list(&s("playlist"), |_, uris| uris.push(s("uri")));
            Value::Null
        }
        "playlist_remove" => {
            edit_list(&s("playlist"), |_, uris| uris.retain(|u| *u != s("uri")));
            Value::Null
        }
        "kv_get" => store_raw(&kv_key(&s("name"))?).map(Value::String).unwrap_or(Value::Null),
        "kv_set" => {
            kv_set(&s("name"), &s("value"))?;
            Value::Null
        }
        "kv_append" => {
            kv_append(&s("name"), &s("line"))?;
            Value::Null
        }
        "track_details" => track_details(&s("uri"))?,
        // (every mode gives the same: the demo has nobody to ask)
        "new_releases" => new_releases(a["days"].as_f64().unwrap_or(30.0)),
        // only whether a token was typed is remembered, and only while the page is open
        "scrobble_token_set" => {
            TOKEN_SAVED.with(|t| t.set(!s("token").trim().is_empty()));
            Value::Null
        }
        "scrobble_token_present" => json!(TOKEN_SAVED.with(|t| t.get())),
        "scrobble_submit" => Value::Null,
        // (no file is written here: the app answers with where it put the backup)
        "export_config" => json!("C:\\Users\\cutie\\Documents\\femboy-spotify-backup-demo.json"),
        // (nor here: the folder the now-playing files would be in)
        "now_playing_write" => json!("C:\\Users\\cutie\\Documents\\Femboy Spotify"),
        // the name and picture of an artist: the demo knows the ones its songs have
        "card_info" => {
            let uri = s("uri");
            let artist = track_list().into_iter().flat_map(|t| t["artist_list"].as_array().cloned().unwrap_or_default()).find(|a| a["uri"] == uri.as_str());
            match artist {
                Some(a) => json!({ "uri": uri, "kind": "artist", "name": a["name"], "sub": "artist", "image": cover(5, "") }),
                None => Value::Null,
            }
        }
        "reveal_log" => Value::Null,
        // (a browser tab is not resized: the page shows the mini player or the
        // lyrics strip in the tab as it is)
        "window_mode" => Value::Null,
        "global_keys" => json!([]),
        "discord_presence" => Value::Null,
        "add_to_queue" => {
            let ok = with_remote(|r| {
                if r.active.is_some() {
                    let entry = r.queued(s("uri"));
                    r.queue.push(entry);
                }
                r.active.is_some()
            });
            if !ok {
                return Err(crate::app::NO_DEVICE.into());
            }
            emit_state();
            Value::Null
        }
        // in front of everything queued before, in the given order
        "play_next" => {
            let ok = with_remote(|r| {
                if r.active.is_some() {
                    let entries: Vec<(String, String)> = strings(&a["uris"]).into_iter().map(|u| r.queued(u)).collect();
                    r.queue.splice(0..0, entries);
                }
                r.active.is_some()
            });
            if !ok {
                return Err(crate::app::NO_DEVICE.into());
            }
            emit_state();
            Value::Null
        }
        // the entry with that id (without one: the first entry of that song)
        "queue_remove" => {
            let (uid, uri) = (s("uid"), s("uri"));
            let found = with_remote(|r| {
                let at = r.queue.iter().position(|q| q.1 == uri && (uid.is_empty() || q.0 == uid))?;
                Some(r.queue.remove(at))
            });
            if found.is_none() {
                return Err("that song is not in the queue any more".into());
            }
            emit_state();
            Value::Null
        }
        "clear_queue" => {
            with_remote(|r| r.queue.clear());
            emit_state();
            Value::Null
        }
        "search" => matching(&s("q")),
        "lyrics" => lyrics(&s("id")),
        // (LRCLIB is never asked from the demo: it has nothing for anyone)
        "lyrics_lrclib" => Value::Null,
        "remote_state" | "refresh_devices" => state(),
        "artist_page" => {
            let t = track_list();
            json!({
                "uri": s("uri"), "name": "pastel kid", "image": cover(5, ""), "top": (t[..5]),
                "albums": ([1, 2].iter().map(|n| json!({ "uri": format!("spotify:album:a{n}"), "name": format!("cute album vol. {n}"), "year": 2026 - n, "image": cover(*n, "") })).collect::<Vec<_>>()),
                "singles": [{ "uri": "spotify:album:s1", "name": "strawberry milk", "year": 2026, "image": cover(3, "") }],
            })
        }
        "album_page" => json!({
            "uri": s("uri"), "name": "cute album vol. 1", "artists": [{ "name": "pastel kid", "uri": "spotify:artist:demo" }],
            "year": 2025, "image": cover(1, ""), "tracks": (track_list()[..4]),
        }),
        "song_radio" => {
            let mut t = track_list();
            t.reverse();
            json!(t)
        }
        "local_spotify" => json!({ "name": "DEMO-PC", "running": false }),
        "autostart_get" => json!(true),
        "collection_set" => json!([]),
        "tracks_info" => {
            let want: Vec<String> = a["uris"].as_array().map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            track_list().into_iter().filter(|t| want.iter().any(|u| t["uri"] == u.as_str())).collect()
        }
        "recent_spotify" => playlists()
            .as_array()
            .map(|p| p.iter().take(6).map(|p| json!({ "uri": format!("spotify:playlist:{}", p["id"].as_str().unwrap_or("")), "kind": "playlist", "name": p["name"], "sub": "playlist", "image": p["image"] })).collect())
            .unwrap_or(json!([])),
        "search_all" => json!({
            "tracks": matching(&s("q")),
            "artists": [{ "uri": "spotify:artist:pastelkid", "kind": "artist", "name": "pastel kid", "sub": "artist", "image": cover(5, "") }],
            "albums": [{ "uri": "spotify:album:a1", "kind": "album", "name": "cute album vol. 1", "sub": "pastel kid", "image": cover(1, "") }],
        }),
        "spotify_home" => {
            let shelf = |title: &str, names: &[&str], sub: &str, id: &str, seed: usize| {
                json!({ "title": title, "items": (names.iter().enumerate().map(|(i, n)| json!({ "id": format!("{id}{i}"), "name": n, "sub": sub, "image": cover(i + seed, n) })).collect::<Vec<_>>()) })
            };
            json!([
                shelf("Made For cutie", &["Daily Mix 1", "Daily Mix 2", "Release Radar", "Discover Weekly", "Daily Mix 3"], "cute songs, mixed for you", "mix", 3),
                shelf("Your top mixes", &["Hyperpop Mix", "Pastel Mix", "Night Mix"], "Spotify", "top", 1),
            ])
        }
        "check_update" => {
            if has_flag("update") {
                json!({ "current": "0.3.0", "version": "0.4.0", "notes": "- demo update notes\n- even more pink ♡" })
            } else {
                Value::Null
            }
        }
        "play_dj" => {
            with_remote(|r| {
                r.active = a["device"].as_str().map(String::from).or(r.active.clone()).or(Some("laptop".into()));
                r.context = DJ_URI.into();
                r.uris = track_list().iter().map(|t| t["uri"].as_str().unwrap_or("").to_string()).collect();
                r.index = -1;
                r.uri = Some("spotify:media:0000000000000000000000".into());
                r.playing = true;
                r.pos = 0.0;
                r.at = now_ms();
            });
            emit_state();
            later(2500, || {
                with_remote(|r| r.uri = Some("spotify:media:t3".into()));
                emit_state();
            });
            later(5000, || {
                with_remote(|r| {
                    r.uri = Some("spotify:track:t3".into());
                    r.index = 3;
                });
                emit_state();
            });
            Value::Null
        }
        "track_info" => {
            let uri = s("uri");
            track_list().into_iter().find(|t| t["uri"] == uri.as_str()).unwrap_or(Value::Null)
        }
        "play" => {
            with_remote(|r| {
                r.active = a["device"].as_str().map(String::from).or(r.active.clone()).or(Some("laptop".into()));
                r.uris = a["uris"].as_array().map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                r.context = String::new();
                r.index = a["index"].as_i64().unwrap_or(0);
                r.uri = r.uris.get(r.index as usize).cloned();
                r.playing = true;
                r.pos = 0.0;
                r.at = now_ms();
            });
            emit_state();
            Value::Null
        }
        "control" => {
            let action = s("action");
            let ok = with_remote(|r| {
                if r.active.is_none() {
                    return false;
                }
                r.pos = pos(r);
                r.at = now_ms();
                match action.as_str() {
                    "pause" => r.playing = false,
                    "resume" => r.playing = true,
                    // queued songs go first; the list keeps its place meanwhile
                    "skip_next" if !r.queue.is_empty() => {
                        r.uri = Some(r.queue.remove(0).1);
                        r.pos = 0.0;
                    }
                    "skip_next" | "skip_prev" if !r.uris.is_empty() => {
                        let n = r.uris.len() as i64;
                        let i = r.index + if action == "skip_next" { 1 } else { -1 };
                        r.index = ((i % n) + n) % n;
                        r.uri = Some(r.uris[r.index as usize].clone());
                        r.pos = 0.0;
                    }
                    _ => {}
                }
                true
            });
            if !ok {
                return Err(crate::app::NO_DEVICE.into());
            }
            emit_state();
            Value::Null
        }
        "seek" => {
            with_remote(|r| {
                r.pos = a["ms"].as_f64().unwrap_or(0.0);
                r.at = now_ms();
            });
            emit_state();
            Value::Null
        }
        "set_option" => {
            let v = a["value"].as_bool().unwrap_or(false);
            with_remote(|r| match s("name").as_str() {
                "shuffle" => r.shuffle = v,
                "repeat_context" => r.repeat_context = v,
                "repeat_track" => r.repeat_track = v,
                _ => {}
            });
            emit_state();
            Value::Null
        }
        "set_volume" | "player_volume" => {
            with_remote(|r| r.volume = a["volume"].as_f64().unwrap_or(r.volume));
            Value::Null
        }
        "transfer" => {
            with_remote(|r| r.active = a["device"].as_str().map(String::from));
            emit_state();
            Value::Null
        }
        _ => Value::Null,
    })
}
