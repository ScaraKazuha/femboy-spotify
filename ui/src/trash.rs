//! The trash bin (Spicetify's trashbin): songs and artists that are skipped whenever
//! they come up, and the page that lists them.
//!
//! The bin itself is in the state (`trash_tracks`, `trash_artists`) and in the app's
//! store under the name "trash". The skipping is done in ext.rs, when Spotify says
//! a song really plays.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use wasm_bindgen::JsCast;

use crate::app;
use crate::bridge::invoke;
use crate::icons::icon;
use crate::menu;
use crate::prefs;
use crate::state::{State, st};
use crate::types::{Card, Track, TrackItem};
use crate::util::*;
use crate::views::{section_head, small_cover};

/// The bin as the store keeps it. (An artist's name is kept with them: it is taken
/// from the song they were binned from, because Spotify has no cheap way to ask the
/// names of many artists at once.)
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    tracks: Vec<String>,
    artists: HashMap<String, String>,
}

/// How many songs and how many artists the bin takes (a pasted list can be any size).
const MAX_BINNED: usize = 20_000;
/// The longest text the import field takes.
const MAX_IMPORT: usize = 4 * 1024 * 1024;
/// How many rows of each kind the page draws.
const MAX_ROWS: usize = 500;
/// How many songs, and how many artists, the page asks the names of in one go.
const SONGS_AT_ONCE: usize = 100;
const ARTISTS_AT_ONCE: usize = 3;

thread_local! {
    /// the stored bin: 0 = not asked for, 1 = on its way, 2 = here
    static LOADED: Cell<u8> = const { Cell::new(0) };
    /// the bin was changed before the stored one arrived: it is saved once it is here
    static UNSAVED: Cell<bool> = const { Cell::new(false) };
    /// what the page asked the name of, and when (each one at most once in `ASK_AGAIN_MS`)
    static ASKED: RefCell<HashMap<String, f64>> = RefCell::new(HashMap::new());
    static ASKING: Cell<bool> = const { Cell::new(false) };
}

/// How long the page waits before it asks for the same name again (ms). A name it
/// got may be gone again later: the app only remembers the songs something shows.
const ASK_AGAIN_MS: f64 = 60_000.0;
/// The breath between two rounds of asking for artists' names (ms).
const ASK_PAUSE_MS: u32 = 300;

/// Reads the stored bin, once (at start, or when the extension is switched on).
pub fn load() {
    if LOADED.with(|l| l.get()) != 0 {
        return;
    }
    LOADED.with(|l| l.set(1));
    spawn(async {
        match prefs::kv_load::<Stored>("trash").await {
            Ok(stored) => {
                st(|s| {
                    s.trash_tracks.extend(stored.tracks);
                    for (uri, name) in stored.artists {
                        s.trash_artists.entry(uri).or_insert(name);
                    }
                });
                LOADED.with(|l| l.set(2));
                if UNSAVED.with(|u| u.replace(false)) {
                    save();
                }
                redraw();
            }
            Err(e) => {
                // nothing is saved over a bin that could not be read
                LOADED.with(|l| l.set(0));
                toast(format!("couldn't read the trash bin: {e}"));
            }
        }
    });
}

fn save() {
    let loaded = LOADED.with(|l| l.get());
    if loaded != 2 {
        UNSAVED.with(|u| u.set(true));
        // (the stored bin could not be read before: it is tried again, and what was
        // changed meanwhile is saved together with it once it is here)
        if loaded == 0 {
            load();
        }
        return;
    }
    let stored = st(|s| {
        let mut tracks: Vec<String> = s.trash_tracks.iter().cloned().collect();
        tracks.sort();
        Stored { tracks, artists: s.trash_artists.clone() }
    });
    if stored.tracks.is_empty() && stored.artists.is_empty() {
        prefs::kv_set("trash", &());
    } else {
        prefs::kv_set("trash", &stored);
    }
}

/// Is the song in the bin, or one of its artists?
pub fn is_binned(s: &State, t: &Track) -> bool {
    s.trash_tracks.contains(&t.uri) || (!s.trash_artists.is_empty() && t.artist_list.iter().any(|a| s.trash_artists.contains_key(&a.uri)))
}

/// Is anything in the bin? (The lists ask once before they look at every row.)
pub fn in_use(s: &State) -> bool {
    crate::ext::is_on(s, "trash-bin") && !(s.trash_tracks.is_empty() && s.trash_artists.is_empty())
}

/// The bin changed: it is saved, the page shows it, and a song that plays right
/// now and has just been binned is skipped.
fn changed() {
    save();
    redraw();
    crate::ext::judge_playing();
}

/// Shows the bin as it is now: the Trash page and an artist's page (its chip) are
/// drawn again, any other page only has its rows dimmed or lit up in place.
fn redraw() {
    match st(|s| s.view.name.clone()).as_str() {
        "trash" => return draw_page(),
        "artist" => return app::render(),
        _ => {}
    }
    let rows = query_all(&main_el(), ".trow[data-index]");
    if rows.is_empty() {
        return;
    }
    let places: Vec<usize> = rows.iter().map(|r| attr(r, "data-index").and_then(|v| v.parse().ok()).unwrap_or(usize::MAX)).collect();
    let marks: Vec<bool> = st(|s| {
        let (used, list) = (in_use(s), s.view_list());
        places.iter().map(|i| used && list.get(*i).is_some_and(|t| is_binned(s, t))).collect()
    });
    for (row, binned) in rows.iter().zip(marks) {
        toggle(row, "trashed", binned);
    }
}

fn toggle_track(t: &Track) {
    let binned = st(|s| {
        if s.trash_tracks.remove(&t.uri) {
            return Some(false);
        }
        if s.trash_tracks.len() >= MAX_BINNED {
            return None;
        }
        s.trash_tracks.insert(t.uri.clone());
        // (the Trash page shows its name from here)
        if !s.cache.contains_key(&t.uri) {
            s.cache_tracks(std::slice::from_ref(t));
        }
        Some(true)
    });
    match binned {
        Some(true) => toast(format!("{} is in the bin: it will be skipped", t.name)),
        Some(false) => toast(format!("{} is out of the bin ♡", t.name)),
        None => return toast("the bin is full: take something out first~"),
    }
    changed();
}

/// Throws many songs in the bin at once (a selection's menu). The ones that are in
/// it already stay; the bin takes songs until it is full.
pub fn bin_tracks(tracks: &[Track]) {
    let (added, full) = st(|s| {
        let mut added = 0;
        for t in tracks.iter().filter(|t| t.uri.starts_with("spotify:track:")) {
            if s.trash_tracks.contains(&t.uri) {
                continue;
            }
            if s.trash_tracks.len() >= MAX_BINNED {
                return (added, true);
            }
            s.trash_tracks.insert(t.uri.clone());
            // (the Trash page shows its name from here)
            if !s.cache.contains_key(&t.uri) {
                s.cache_tracks(std::slice::from_ref(t));
            }
            added += 1;
        }
        (added, false)
    });
    match (added, full) {
        (0, true) => return toast("the bin is full: take something out first~"),
        (0, false) => return toast("they are all in the bin already"),
        (n, true) => toast(format!("{n} songs are in the bin now, then it was full")),
        (1, false) => toast("1 song is in the bin: it will be skipped"),
        (n, false) => toast(format!("{n} songs are in the bin: they will be skipped")),
    }
    changed();
}

fn toggle_artist(uri: &str, name: &str) {
    if !uri.starts_with("spotify:artist:") {
        return;
    }
    let binned = st(|s| {
        if s.trash_artists.remove(uri).is_some() {
            return Some(false);
        }
        if s.trash_artists.len() >= MAX_BINNED {
            return None;
        }
        s.trash_artists.insert(uri.to_string(), name.to_string());
        Some(true)
    });
    let who = if name.is_empty() { "this artist" } else { name };
    match binned {
        Some(true) => toast(format!("{who} is in the bin: their songs will be skipped")),
        Some(false) => toast(format!("{who} is out of the bin ♡")),
        None => return toast("the bin is full: take something out first~"),
    }
    changed();
}

/// The bin's entries in a song's menu.
pub fn menu_items(t: &Track, items: &mut Vec<menu::Item>) {
    let (binned, artists) = st(|s| {
        let artists: Vec<(String, String, bool)> = t
            .artist_list
            .iter()
            .filter(|a| a.uri.starts_with("spotify:artist:"))
            .map(|a| (a.uri.clone(), a.name.clone(), s.trash_artists.contains_key(&a.uri)))
            .collect();
        (s.trash_tracks.contains(&t.uri), artists)
    });
    {
        let t = t.clone();
        let (pic, label) = if binned { ("trash-on", "Take out of the bin") } else { ("trash", "Throw in the bin") };
        items.push(menu::item(pic, label, move || toggle_track(&t)));
    }
    match artists.as_slice() {
        [] => {}
        [(uri, name, binned)] => {
            let (uri, name) = (uri.clone(), name.clone());
            let label = if *binned { "Play this artist again" } else { "Never play this artist" };
            items.push(menu::item("ban-artist", label, move || toggle_artist(&uri, &name)));
        }
        // (the ones that are in the bin are ticked: choosing one again takes them out)
        _ => items.push(menu::sub("ban-artist", "Never play this artist", move || {
            artists
                .iter()
                .map(|(uri, name, binned)| {
                    let (uri, name2) = (uri.clone(), name.clone());
                    menu::with_on(menu::item("", name.clone(), move || toggle_artist(&uri, &name2)), *binned)
                })
                .collect()
        })),
    }
}

/// The chip next to "Follow" on an artist's page.
pub fn artist_chip(s: &State, uri: &str) -> String {
    let binned = s.trash_artists.contains_key(uri);
    format!(
        r#"<button class="chip icon-chip bin-btn {}" data-cz="bin-artist:{}" title="{}">{}{}</button>"#,
        if binned { "active" } else { "" },
        esc(uri),
        if binned { "their songs are skipped: press to play them again" } else { "skip every song of this artist" },
        icon("ban-artist"),
        if binned { "Never played" } else { "Never play" },
    )
}

// ---------- the Trash page ----------

fn row(pic: &str, name: &str, desc: &str, uri: &str) -> String {
    format!(
        r#"<div class="cz-row cz-side">{pic}<span class="cz-text"><span class="cz-name" data-raw>{}</span><span class="cz-desc">{}</span></span>
      <button class="chip" data-cz="trash-restore:{}">restore</button></div>"#,
        esc(name),
        esc(desc),
        esc(uri),
    )
}

/// Rows, at most `MAX_ROWS` of them, and a line that says how many are not drawn.
fn rows(list: Vec<String>, none: &str) -> String {
    if list.is_empty() {
        return format!(r#"<p class="cz-hint">{none}</p>"#);
    }
    let more = list.len().saturating_sub(MAX_ROWS);
    let tail = if more > 0 { format!(r#"<p class="cz-hint">and {more} more: "copy as text" has them all</p>"#) } else { String::new() };
    format!(r#"<div class="cz-list">{}</div>{tail}"#, list.into_iter().take(MAX_ROWS).collect::<String>())
}

/// The page: what is in the bin, with a way back for each, and the bin as text.
pub fn html(s: &State) -> String {
    let small = crate::views::small_thumbs();
    // by name; what is only known by its uri so far goes last
    let mut songs: Vec<(&String, Option<&TrackItem>)> = s.trash_tracks.iter().map(|u| (u, s.cache.get(u))).collect();
    songs.sort_by_cached_key(|(uri, t)| (t.is_none(), t.map(|t| t.name.to_lowercase()).unwrap_or_default(), (*uri).clone()));
    let songs: Vec<String> = songs
        .into_iter()
        .map(|(uri, t)| match t {
            Some(t) => {
                let cover = crate::views::img(&t.image);
                let pic = format!(r#"<img class="cz-pin" src="{}" alt="" loading="lazy">"#, if small { small_cover(&cover) } else { cover });
                row(&pic, &t.name, &t.artists, uri)
            }
            None => row(&icon("disc"), uri, "", uri),
        })
        .collect();
    let mut artists: Vec<(&String, &String)> = s.trash_artists.iter().collect();
    artists.sort_by_cached_key(|(uri, name)| (name.is_empty(), name.to_lowercase(), (*uri).clone()));
    let artists: Vec<String> =
        artists.into_iter().map(|(uri, name)| row(&icon("user"), if name.is_empty() { uri } else { name }, "every song of theirs", uri)).collect();
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    format!(
        r#"<div class="list-head"><div class="list-cover recent-art">{bin}</div><div>
      <div class="list-kind">skipped when they come up</div>
      <h1 class="list-title" data-t>Trash bin</h1>
      <div class="list-meta">{n_songs} · {n_artists}</div>
    </div></div>
    <div class="list-actions">
      <button class="chip icon-chip" data-cz="trash:copy">{export}copy as text</button>
      <button class="chip icon-chip" data-cz="trash:empty">{clear}empty the bin</button>
    </div>
    {songs_head}{songs}
    {artists_head}{artists}
    {import_head}<div class="cz-form">
      <label class="field">paste a bin that was copied here, or a list made for another tool: every song and artist in it is added
        <textarea id="trash-import" rows="5" spellcheck="false" autocomplete="off" placeholder="{{&quot;songs&quot;: {{&quot;spotify:track:…&quot;: true}}, &quot;artists&quot;: {{}}}}"></textarea>
      </label>
      <div class="custom-actions"><button class="chip icon-chip" data-cz="trash:import">{import}import</button></div>
    </div>"#,
        bin = icon("trash"),
        n_songs = count(s.trash_tracks.len(), "song"),
        n_artists = count(s.trash_artists.len(), "artist"),
        export = icon("export"),
        clear = icon("clear-queue"),
        songs_head = section_head("Songs"),
        songs = rows(songs, "no songs in the bin: \"Throw in the bin\" is in a song's menu"),
        artists_head = section_head("Artists"),
        artists = rows(artists, "no artists in the bin: \"Never play this artist\" is in a song's menu and on an artist's page"),
        import_head = section_head("Import"),
        import = icon("import"),
    )
}

/// The Trash page was drawn: the songs it could only show as a uri are asked from
/// Spotify, and so are a few of the artists that were imported without a name.
/// When the answers are here the page is drawn again, which asks for the next few;
/// on any other page nothing is asked.
pub fn page_drawn() {
    if ASKING.with(|a| a.get()) {
        return;
    }
    let now = now_ms();
    let (songs, artists) = st(|s| {
        // (the page of a bin that is switched off only says so)
        if s.view.name != "trash" || !crate::ext::is_on(s, "trash-bin") {
            return (Vec::new(), Vec::new());
        }
        ASKED.with(|asked| {
            let mut asked = asked.borrow_mut();
            asked.retain(|_, at| now - *at < ASK_AGAIN_MS);
            let nameless: Vec<&String> = s.trash_tracks.iter().filter(|u| !s.cache.contains_key(*u)).collect();
            let named = s.trash_tracks.len() - nameless.len();
            let songs = to_ask(nameless, named, &asked, SONGS_AT_ONCE);
            let nameless: Vec<&String> = s.trash_artists.iter().filter(|(_, name)| name.is_empty()).map(|(u, _)| u).collect();
            let named = s.trash_artists.len() - nameless.len();
            (songs, to_ask(nameless, named, &asked, ARTISTS_AT_ONCE))
        })
    });
    if songs.is_empty() && artists.is_empty() {
        return;
    }
    ASKED.with(|a| a.borrow_mut().extend(songs.iter().chain(&artists).map(|u| (u.clone(), now))));
    ASKING.with(|a| a.set(true));
    spawn(async move {
        let mut got = false;
        if !songs.is_empty() {
            if let Ok(list) = invoke::<Vec<TrackItem>>("tracks_info", json!({ "uris": songs })).await {
                got = !list.is_empty();
                st(|s| s.cache_tracks(&list));
            }
        }
        // (a long list of artists is asked for at an easy pace)
        if !artists.is_empty() {
            sleep(ASK_PAUSE_MS).await;
        }
        let mut named = false;
        for uri in artists {
            let Ok(Some(card)) = invoke::<Option<Card>>("card_info", json!({ "uri": uri })).await else { continue };
            named |= st(|s| match s.trash_artists.get_mut(&uri) {
                Some(name) if name.is_empty() && !card.name.is_empty() => {
                    *name = card.name.clone();
                    true
                }
                _ => false,
            });
        }
        if named {
            save();
        }
        ASKING.with(|a| a.set(false));
        if !st(|s| s.view.name == "trash") {
            return;
        }
        if !(got || named) {
            // nothing new to show: on to the next few, without drawing the page again
            return page_drawn();
        }
        // (not under a list that is being pasted into the import field: the names
        // show the next time the page is drawn)
        let typing = document().active_element().is_some_and(|a| a.id() == "trash-import");
        if !typing {
            draw_page();
        }
    });
}

/// Of the rows that have no name yet, the next few to ask Spotify for. Only rows the
/// page draws are asked for: it draws `MAX_ROWS` rows of a kind, the `named` ones
/// first and then these in the order of their uris (see `html`), so a pasted list of
/// thousands does not send thousands of questions. What was asked a moment ago (and
/// is still on its way, or not known to Spotify) is left out.
fn to_ask(mut nameless: Vec<&String>, named: usize, asked: &HashMap<String, f64>, at_once: usize) -> Vec<String> {
    nameless.sort_unstable();
    nameless.truncate(MAX_ROWS.saturating_sub(named));
    nameless.into_iter().filter(|u| !asked.contains_key(*u)).take(at_once).cloned().collect()
}

fn import_field() -> Option<web_sys::HtmlTextAreaElement> {
    try_el("trash-import").map(|t| t.unchecked_into())
}

/// Draws the Trash page again. A list that was pasted into the import field and is
/// not imported yet stays in it.
fn draw_page() {
    let draft = import_field().map(|f| f.value()).unwrap_or_default();
    app::render();
    if !draft.is_empty() {
        if let Some(field) = import_field() {
            field.set_value(&draft);
        }
    }
}

/// A click on one of the bin's controls (`data-cz`).
pub fn click(action: &str, arg: &str) {
    match (action, arg) {
        ("bin-artist", uri) => {
            // (the page is the artist's own: its title is their name)
            let name = st(|s| if s.view.uri == uri { s.view.title.clone() } else { String::new() });
            toggle_artist(uri, &name);
        }
        ("trash-restore", uri) => {
            let was = st(|s| s.trash_tracks.remove(uri) || s.trash_artists.remove(uri).is_some());
            if was {
                toast("back out of the bin ♡");
                changed();
            }
        }
        ("trash", "copy") => menu::copy(export_text(), "bin"),
        ("trash", "empty") => empty(),
        ("trash", "import") => {
            let text = import_field().map(|f| f.value()).unwrap_or_default();
            import(&text);
        }
        _ => {}
    }
}

fn empty() {
    spawn(async {
        let (songs, artists) = st(|s| (s.trash_tracks.len(), s.trash_artists.len()));
        if songs + artists == 0 {
            return toast("the bin is empty already~");
        }
        let text = format!("{songs} songs and {artists} artists are played again when they come up.");
        if app::ask_name("empty the bin?", "", "empty", true, &text).await.is_none() {
            return;
        }
        st(|s| {
            s.trash_tracks.clear();
            s.trash_artists.clear();
        });
        toast("the bin is empty ♡");
        changed();
    });
}

/// The bin as text: { "songs": { uri: true }, "artists": { uri: name } }.
fn export_text() -> String {
    st(|s| {
        let songs: serde_json::Map<String, Value> = s.trash_tracks.iter().map(|u| (u.clone(), Value::Bool(true))).collect();
        let artists: serde_json::Map<String, Value> = s.trash_artists.iter().map(|(u, name)| (u.clone(), Value::String(name.clone()))).collect();
        json!({ "songs": songs, "artists": artists }).to_string()
    })
}

/// What kind of uri a text is: `Some(true)` a song's, `Some(false)` an artist's.
/// `exact`: the id has to be the 22 letters and digits Spotify's ids have (a pasted
/// list is full of other texts); a bin this app wrote is taken at its word, and the
/// demo's songs have short ids.
fn uri_kind(text: &str, exact: bool) -> Option<bool> {
    let (id, song) = match text.strip_prefix("spotify:track:") {
        Some(id) => (id, true),
        None => (text.strip_prefix("spotify:artist:")?, false),
    };
    let fits = if exact { id.len() == 22 } else { (1..=22).contains(&id.len()) };
    (fits && id.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(song)
}

/// The songs and the artists (with their names) a text names, in the order found.
#[derive(Default, Debug, PartialEq)]
pub struct Found {
    pub songs: Vec<String>,
    pub artists: Vec<(String, String)>,
}

impl Found {
    fn add(&mut self, text: &str, name: &str, exact: bool) {
        match uri_kind(text, exact) {
            Some(true) if !self.songs.iter().any(|u| u == text) => self.songs.push(text.to_string()),
            Some(false) if !self.artists.iter().any(|(u, _)| u == text) => {
                // (a name is one short line)
                let name: String = name.chars().filter(|c| !c.is_control()).take(200).collect();
                self.artists.push((text.to_string(), name));
            }
            _ => {}
        }
    }

    /// Every text and every name of a field, all the way down.
    fn walk(&mut self, v: &Value) {
        match v {
            Value::String(text) => self.add(text, "", true),
            Value::Array(list) => list.iter().for_each(|x| self.walk(x)),
            Value::Object(fields) => {
                for (key, x) in fields {
                    self.add(key, "", true);
                    self.walk(x);
                }
            }
            _ => {}
        }
    }
}

/// Reads a pasted text. Any JSON will do: every text and every field name in it that
/// looks like a song's or an artist's uri is taken, so lists made for other tools
/// can be pasted. A bin copied from this app also has the artists' names.
/// `None`: the text is not JSON.
pub fn read_import(text: &str) -> Option<Found> {
    let v: Value = serde_json::from_str(text).ok()?;
    let mut found = Found::default();
    // this app's own bin first (its names win over the bare uris found below)
    for key in v["songs"].as_object().into_iter().flat_map(|o| o.keys()) {
        if uri_kind(key, false) == Some(true) {
            found.add(key, "", false);
        }
    }
    for (key, name) in v["artists"].as_object().into_iter().flatten() {
        if uri_kind(key, false) == Some(false) {
            found.add(key, name.as_str().unwrap_or(""), false);
        }
    }
    found.walk(&v);
    Some(found)
}

fn import(text: &str) {
    if text.trim().is_empty() {
        return toast("paste a list first~");
    }
    if text.len() > MAX_IMPORT {
        return toast("that is too long for a bin (｡•́︿•̀｡)");
    }
    let Some(found) = read_import(text) else { return toast("that text is not JSON (｡•́︿•̀｡)") };
    if found.songs.is_empty() && found.artists.is_empty() {
        return toast("no songs or artists in that text");
    }
    let (songs, artists) = st(|s| {
        let (mut songs, mut artists) = (0, 0);
        for uri in found.songs {
            if s.trash_tracks.len() < MAX_BINNED && s.trash_tracks.insert(uri) {
                songs += 1;
            }
        }
        for (uri, name) in found.artists {
            if s.trash_artists.len() < MAX_BINNED && !s.trash_artists.contains_key(&uri) {
                s.trash_artists.insert(uri, name);
                artists += 1;
            }
        }
        (songs, artists)
    });
    if songs + artists == 0 {
        return toast("everything in that text is in the bin already");
    }
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    toast(format!("imported {} and {} ♡", count(songs, "song"), count(artists, "artist")));
    // (the list is in the bin now: the field is empty again)
    if let Some(field) = import_field() {
        field.set_value("");
    }
    changed();
}

#[cfg(test)]
mod tests {
    use super::*;

    const SONG: &str = "spotify:track:1234567890123456789012";
    const ARTIST: &str = "spotify:artist:abcdefghijABCDEFGHIJ12";

    #[test]
    fn any_json_gives_its_songs_and_artists() {
        let found = read_import(&format!(r#"{{"x":["{SONG}"]}}"#)).unwrap();
        assert_eq!((found.songs.as_slice(), found.artists.len()), ([SONG.to_string()].as_slice(), 0));
        // field names count too (other tools keep a bin as { uri: true }), a uri is
        // taken once, and what only looks a little like one is left out
        let text = format!(
            r#"[{{"{SONG}": true, "{ARTIST}": true}}, "{SONG}", "spotify:track:short", "spotify:album:1234567890123456789012", "x{SONG}", 7, null]"#
        );
        let found = read_import(&text).unwrap();
        assert_eq!(found.songs, [SONG]);
        assert_eq!(found.artists, [(ARTIST.to_string(), String::new())]);
        assert_eq!(read_import("not json"), None);
        assert_eq!(read_import("{}"), Some(Found::default()));
    }

    #[test]
    fn only_rows_the_page_draws_are_asked_for() {
        let uris: Vec<String> = (0..MAX_ROWS + 50).map(|i| format!("spotify:track:{i:022}")).collect();
        let nameless: Vec<&String> = uris.iter().rev().collect();
        let mut asked = HashMap::new();
        // the first few, in the order of their uris
        assert_eq!(to_ask(nameless.clone(), 0, &asked, 3), uris[..3]);
        // what was asked a moment ago is left out
        asked.insert(uris[0].clone(), 0.0);
        assert_eq!(to_ask(nameless.clone(), 0, &asked, 2), uris[1..3]);
        // the rows with a name come first: only the room they leave is asked for
        assert_eq!(to_ask(nameless.clone(), MAX_ROWS - 2, &asked, 100), uris[1..2]);
        assert!(to_ask(nameless.clone(), MAX_ROWS, &asked, 100).is_empty());
        // and never more than the page draws, however long the list
        asked.clear();
        assert_eq!(to_ask(nameless, 0, &asked, usize::MAX).len(), MAX_ROWS);
    }

    #[test]
    fn a_bin_copied_here_comes_back_with_its_names() {
        // (the demo's ids are short: this app's own bin is taken at its word)
        let text = format!(r#"{{"songs":{{"spotify:track:t1":true,"{SONG}":true}},"artists":{{"spotify:artist:pastelkid":"pastel kid","{ARTIST}":""}}}}"#);
        let found = read_import(&text).unwrap();
        assert_eq!(found.songs.len(), 2);
        assert!(found.songs.contains(&"spotify:track:t1".to_string()));
        assert!(found.artists.contains(&("spotify:artist:pastelkid".to_string(), "pastel kid".to_string())));
        assert!(found.artists.contains(&(ARTIST.to_string(), String::new())));
        // a short id anywhere else is not a uri, nor is one with other signs in it
        let found = read_import(r#"{"songs":{"spotify:track:a b":true,"spotify:artist:x":true},"other":["spotify:track:t1"]}"#).unwrap();
        assert_eq!(found, Found::default());
    }
}
