//! Everything the interface remembers while it runs.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::types::*;
use crate::util::{now_ms, store_get, store_set};

/// How many pages "back" remembers, and "forward". (A page holds its list of songs.)
pub const HISTORY_MAX: usize = 30;
/// How many songs the cache may hold before it is thinned out (see `trim_cache`).
const CACHE_MAX: usize = 4000;

/// What the main panel shows. `seq` identifies one opened page, so an answer that
/// arrives late only updates the page it was asked for.
#[derive(Clone, Default)]
pub struct View {
    pub seq: u64,
    /// home | library | list | artist | search | recent | queue | lyrics | customize |
    /// shelf (all of one Spotify shelf, named by `title`) | the id of a page in pages.rs
    pub name: String,
    /// list kinds: liked | playlist | album | radio | search
    pub kind: String,
    pub id: String,
    pub uri: String,
    pub title: String,
    pub sub: String,
    pub sub_html: Option<String>,
    pub image: Option<String>,
    /// None until loaded
    pub tracks: Option<Vec<TrackItem>>,
    /// what the rows show (filtered / sorted); rows' data-index points into this
    pub shown: Option<Vec<TrackItem>>,
    pub loading: bool,
    pub filter_text: String,
    pub sort_key: String,
    /// the sort order was chosen a second time: it runs the other way round
    pub sort_desc: bool,
    // search
    pub q: String,
    pub tab: String,
    pub results: Option<SearchResults>,
    // artist
    pub top: Vec<TrackItem>,
    pub albums: Vec<AlbumCard>,
    pub singles: Vec<AlbumCard>,
    // recent
    pub cards: Option<Vec<Card>>,
    pub error: Option<String>,
    // long lists: rows drawn (first, end), measured row height
    pub win: (usize, usize),
    pub row_h: f64,
    /// the selected rows (their data-index), in rising order
    pub sel: Vec<usize>,
    /// the row a Shift+click selects from (the one that was clicked last without Shift)
    pub sel_anchor: Option<usize>,
    /// the songs those rows showed when they were selected, in the same order (see `fit_sel`)
    pub sel_uris: Vec<String>,
    /// how far the page was scrolled when it was left, to land there again on back / forward
    pub scroll: f64,
}

impl View {
    pub fn new(name: &str) -> Self {
        View { name: name.into(), ..Default::default() }
    }

    /// A copy of the page to look at outside the state (a menu is built from one).
    /// It has the page's facts and its `tracks`, but not the lists a second copy
    /// would only cost memory for: `shown`, the search results, an artist's lists,
    /// the history cards. (Every field is named here on purpose: a new one has to be
    /// put on one side or the other.)
    pub fn light(&self) -> View {
        View {
            seq: self.seq,
            name: self.name.clone(),
            kind: self.kind.clone(),
            id: self.id.clone(),
            uri: self.uri.clone(),
            title: self.title.clone(),
            sub: self.sub.clone(),
            sub_html: self.sub_html.clone(),
            image: self.image.clone(),
            tracks: self.tracks.clone(),
            loading: self.loading,
            filter_text: self.filter_text.clone(),
            sort_key: self.sort_key.clone(),
            sort_desc: self.sort_desc,
            q: self.q.clone(),
            tab: self.tab.clone(),
            error: self.error.clone(),
            win: self.win,
            row_h: self.row_h,
            scroll: self.scroll,
            // left out:
            shown: None,
            // (the selection too: it is by row number, and the rows are not in the copy)
            sel: Vec::new(),
            sel_anchor: None,
            sel_uris: Vec::new(),
            results: None,
            top: Vec::new(),
            albums: Vec::new(),
            singles: Vec::new(),
            cards: None,
        }
    }

    /// The songs behind the rows on screen (the same as `State::view_list`).
    pub fn list(&self) -> &[TrackItem] {
        self.shown.as_deref().or(self.tracks.as_deref()).unwrap_or(&[])
    }

    /// Selects exactly these rows (`rows` in rising order, each one once).
    pub fn set_sel(&mut self, rows: Vec<usize>) {
        let list = self.shown.as_deref().or(self.tracks.as_deref()).unwrap_or(&[]);
        // (a row that is not there cannot be selected)
        let rows: Vec<usize> = rows.into_iter().filter(|i| *i < list.len()).collect();
        self.sel_uris = rows.iter().map(|i| list[*i].uri.clone()).collect();
        self.sel = rows;
        if self.sel.is_empty() {
            self.sel_anchor = None;
        }
    }

    /// The selection is kept by row number, and the rows can change under it: the
    /// list is sorted or searched, a song is added or removed, the queue moves on.
    /// It is let go unless every selected row still shows the song it was selected
    /// for. Called whenever the rows are worked out again and before the selection
    /// is used, so nothing is ever done to a song that was not selected.
    pub fn fit_sel(&mut self) {
        if self.sel.is_empty() && self.sel_anchor.is_none() {
            return;
        }
        let list = self.shown.as_deref().or(self.tracks.as_deref()).unwrap_or(&[]);
        let fits = self.sel.len() == self.sel_uris.len() && self.sel.iter().zip(&self.sel_uris).all(|(i, uri)| list.get(*i).is_some_and(|t| t.uri == *uri));
        if !fits {
            self.sel.clear();
            self.sel_uris.clear();
            self.sel_anchor = None;
        }
    }

    pub fn is_selected(&self, row: usize) -> bool {
        self.sel.binary_search(&row).is_ok()
    }
}

/// The most playlists the home page shows as quick tiles.
pub const HOME_TILES_MAX: u8 = 12;
/// How many it shows until the Layout tab says otherwise. With the three tiles that
/// are always there (Liked Songs, DJ X, Recently played) that is two full rows of four.
pub const HOME_TILES_DEFAULT: u8 = 5;
/// How many section ids the home arrangement remembers. Spotify's shelves come and
/// go under new titles; past this, the ones that are not on the page now are let go.
const HOME_IDS_MAX: usize = 80;

/// How the home page is arranged (store key "home"). Its sections are named
/// hero | chips | tiles | playlists | shelf:<title of a Spotify shelf>.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeCfg {
    /// the sections in the order they are drawn; one that is not listed keeps its
    /// usual place, after the listed ones
    pub order: Vec<String>,
    pub hidden: Vec<String>,
    /// how many playlists are quick tiles (0 to `HOME_TILES_MAX`)
    pub tiles: u8,
    /// the id of the playlist the banner shows and plays ("": the app picks one)
    pub hero: String,
}

impl Default for HomeCfg {
    fn default() -> Self {
        HomeCfg { order: vec![], hidden: vec![], tiles: HOME_TILES_DEFAULT, hero: String::new() }
    }
}

impl HomeCfg {
    pub fn load() -> Self {
        let mut cfg: HomeCfg = store_get("home", HomeCfg::default());
        cfg.tiles = cfg.tiles.min(HOME_TILES_MAX);
        cfg
    }

    pub fn save(&self) {
        store_set("home", self);
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.iter().any(|h| h == id)
    }

    /// `ids` (the sections there are now, in their usual order) in the order the
    /// home page draws them.
    pub fn sorted(&self, mut ids: Vec<String>) -> Vec<String> {
        // (a stable sort: the sections the order does not name stay as they came)
        ids.sort_by_key(|id| self.order.iter().position(|o| o == id).unwrap_or(usize::MAX));
        ids
    }

    /// Moves the section `id` one place up or down among `present` (the sections
    /// there are now). A section that is not here now (a shelf Spotify did not send
    /// this time) keeps its place in the saved order.
    pub fn nudge(&mut self, present: &[String], id: &str, up: bool) {
        let shown = self.sorted(present.to_vec());
        let Some(from) = shown.iter().position(|x| x == id) else { return };
        let to = if up { from.checked_sub(1) } else { Some(from + 1).filter(|t| *t < shown.len()) };
        let Some(to) = to else { return };
        // the saved order learns every section on the page, as they stand on it...
        for sec in &shown {
            if !self.order.contains(sec) {
                self.order.push(sec.clone());
            }
        }
        // ...and the two neighbours change places in it
        let place = |order: &[String], sec: &String| order.iter().position(|o| o == sec);
        if let (Some(a), Some(b)) = (place(&self.order, &shown[from]), place(&self.order, &shown[to])) {
            self.order.swap(a, b);
        }
        if self.order.len() > HOME_IDS_MAX {
            self.order.retain(|o| present.contains(o));
        }
    }

    /// Hides the section `id`, or shows it again.
    pub fn toggle_hidden(&mut self, present: &[String], id: &str) {
        if self.is_hidden(id) {
            self.hidden.retain(|h| h != id);
        } else {
            self.hidden.push(id.to_string());
        }
        if self.hidden.len() > HOME_IDS_MAX {
            self.hidden.retain(|h| present.contains(h));
        }
    }
}

/// What is known about the lyrics in `State::lyrics` (all empty while there are none).
#[derive(Clone, Debug, Default)]
pub struct LyricsMeta {
    /// every line has its time in the song
    pub synced: bool,
    /// who the words come from ("Musixmatch", "LRCLIB"...)
    pub provider: String,
    /// written right to left
    pub rtl: bool,
    /// Spotify's colours for these lyrics, each read as a colour and written again
    /// as "#rrggbb": the card, the lines, the line that is sung
    pub bg: Option<String>,
    pub text: Option<String>,
    pub highlight: Option<String>,
}

impl LyricsMeta {
    pub fn of(d: &LyricsData) -> Self {
        let colour = |c: &Option<String>| c.as_deref().and_then(crate::color::parse).map(crate::color::hex);
        LyricsMeta {
            synced: d.synced,
            provider: d.provider.chars().filter(|c| !c.is_control()).take(40).collect(),
            rtl: d.rtl,
            bg: colour(&d.bg),
            text: colour(&d.text),
            highlight: colour(&d.highlight),
        }
    }
}

#[derive(Default)]
pub struct Sleep {
    pub until: f64,
    pub end_of_track: Option<String>,
    pub timer: Option<gloo_timers::callback::Timeout>,
    /// the song the "end of song" timer paused on, until Spotify says it stopped:
    /// it is not judged (and skipped) meanwhile, or the skip would start the music again
    pub stopped_on: Option<String>,
}

pub struct State {
    pub me: Option<Me>,
    pub playlists: Vec<Playlist>,
    pub liked: Option<Vec<TrackItem>>,
    pub view: View,
    pub back: Vec<View>,
    pub forward: Vec<View>,
    pub next_seq: u64,
    /// home chips: all | playlists
    pub filter: String,
    // what plays
    pub queue: Vec<TrackItem>,
    pub index: i64,
    /// label of what plays ("Liked Songs", "<song> radio"...)
    pub context: String,
    /// Spotify context sent with play
    pub ctx: Option<String>,
    /// the context Spotify itself says the music plays from ("" when it says none):
    /// the only one known for music that was started on another device
    pub remote_ctx: String,
    pub playing: bool,
    pub buffering: bool,
    pub pos: f64,
    pub pos_at: f64,
    pub duration_ms: f64,
    pub volume: f64,
    pub muted: bool,
    pub shuffle: bool,
    /// off | all | one
    pub repeat: String,
    pub now: Option<TrackItem>,
    pub lyrics: Option<Vec<LyricLine>>,
    pub lyrics_for: Option<String>,
    pub last_line: i64,
    /// what is known about `lyrics`: synced or not, who they are from, their colours
    pub lyr: LyricsMeta,
    /// how the lyrics page is set (the store key "lyrics")
    pub lyr_cfg: crate::lyrics::LyricsCfg,
    /// the songs whose lyrics the user shifted (the store key "lyricsDelay")...
    pub lyr_delays: crate::lyrics::Delays,
    /// ...and the shift of the song that plays (ms; more = the words come earlier)
    pub lyr_delay: f64,
    pub saved: HashSet<String>,
    pub cache: HashMap<String, TrackItem>,
    // Spotify Connect
    pub devices: Vec<RemoteDevice>,
    pub active_device: Option<String>,
    pub active_device_name: Option<String>,
    pub queue_uris: Vec<String>,
    /// the device's id for each queued song, in the same order ("" for none): what
    /// tells two copies of a queued song apart when one of them is removed
    pub queue_uids: Vec<String>,
    pub next_uris: Vec<String>,
    pub queue_key: String,
    pub player_ready: bool,
    pub dj_on: bool,
    pub dj_voice_hint: bool,
    // library extras
    pub home: Vec<Shelf>,
    pub home_items: HashMap<String, Playlist>,
    pub cards: HashMap<String, Card>,
    pub recent_cards: Option<Vec<Card>>,
    pub followed: HashSet<String>,
    pub saved_albums: HashSet<String>,
    // misc
    pub update: Option<UpdateInfo>,
    pub seek_drag: bool,
    pub vol_touched: f64,
    pub vol_sent_at: f64,
    pub sleep: Sleep,
    pub pending_banner: Option<String>,
    pub radio_seq: u64,
    // customization
    /// ids of the extensions that are on (see ext.rs)
    pub ext: HashSet<String>,
    /// started with ?safe or Ctrl+Shift+U: custom CSS, snippets and custom palettes stay off
    pub safe_mode: bool,
    /// the song Spotify last confirmed as playing (the one on screen may be a click ahead)
    pub confirmed_uri: String,
    /// ids of the built-in snippets that are on (see snippets.rs)
    pub snippets_on: HashSet<String>,
    /// how the home page is arranged (the store key "home", kept here so the store
    /// is not read on every draw)
    pub home_cfg: HomeCfg,
    /// the home page is being rearranged: every section shows its move / hide bar
    pub home_edit: bool,
    /// the playlists were asked for and the answer (or an error) came: until then an
    /// empty library is "loading", after it "no playlists yet"
    pub library_loaded: bool,
    /// which action a key runs (combo -> action id, see keys.rs): worked out at start
    /// and when a shortcut is changed, so a key press never reads the store
    pub keymap: HashMap<String, &'static str>,
    /// "jump to the playing song" opened a list that is still loading: (the page's
    /// seq, the song's uri). The jump is made when that page has its songs.
    pub pending_jump: Option<(u64, String)>,
    // what the playback extensions keep (see ext.rs, trash.rs, bookmarks.rs)
    /// the trash bin: uris of songs that are skipped...
    pub trash_tracks: HashSet<String>,
    /// ...and of artists whose songs are (uri -> name; "" until the name is known)
    pub trash_artists: HashMap<String, String>,
    /// the A-B loop of the song that plays: where it starts and ends (ms)
    pub loop_a: Option<f64>,
    pub loop_b: Option<f64>,
    pub bookmarks: Vec<crate::bookmarks::Bookmark>,
    /// a bookmarked moment was opened: (the song's uri, where to seek once Spotify
    /// plays it, when it was asked). Let go after use, or after 10 seconds.
    pub pending_seek: Option<(String, f64, f64)>,
    // the big views and the window's modes (see fad.rs, and "window modes" in app.rs)
    /// the full view (the now-playing display over the whole window) is open
    pub fad_open: bool,
    /// what the full view shows (the store key "fad", kept here so a tick never
    /// reads the store)
    pub fad: crate::fad::FadCfg,
    /// how the window is used: normal | mini (the mini player) | lyrics (the pop-up
    /// lyrics strip). Also `data-mode` on <html> while it is not normal.
    pub win_mode: String,
    /// the song that comes next, as the "next up" blocks last looked it up ("": none)
    pub next_up: String,
    /// which of the playlists you can edit hold a song (song uri -> playlist ids),
    /// from the app's index: "Add to playlist" ticks them and asks before a song
    /// goes into one twice
    pub in_playlists: HashMap<String, Vec<String>>,
    /// the heart ratings (song uri -> 1 to 10 half hearts), from the app's store
    /// under "ratings": read when the extension is on (see stats.rs)
    pub ratings: HashMap<String, u8>,
}

impl State {
    fn new() -> Self {
        State {
            me: None,
            playlists: vec![],
            liked: None,
            view: View { seq: 1, ..View::new("home") },
            back: vec![],
            forward: vec![],
            next_seq: 2,
            filter: "all".into(),
            queue: vec![],
            index: -1,
            context: String::new(),
            ctx: None,
            remote_ctx: String::new(),
            playing: false,
            buffering: false,
            pos: 0.0,
            pos_at: now_ms(),
            duration_ms: 0.0,
            volume: store_get("volume", 70.0),
            muted: false,
            shuffle: store_get("shuffle", false),
            repeat: store_get("repeat", "off".to_string()),
            now: None,
            lyrics: None,
            lyrics_for: None,
            last_line: -1,
            lyr: LyricsMeta::default(),
            lyr_cfg: crate::lyrics::LyricsCfg::load(),
            lyr_delays: crate::lyrics::load_delays(),
            lyr_delay: 0.0,
            saved: HashSet::new(),
            cache: HashMap::new(),
            devices: vec![],
            active_device: None,
            active_device_name: None,
            queue_uris: vec![],
            queue_uids: vec![],
            next_uris: vec![],
            queue_key: String::new(),
            player_ready: false,
            dj_on: false,
            dj_voice_hint: false,
            home: vec![],
            home_items: HashMap::new(),
            cards: HashMap::new(),
            recent_cards: None,
            followed: HashSet::new(),
            saved_albums: HashSet::new(),
            update: None,
            seek_drag: false,
            vol_touched: 0.0,
            vol_sent_at: 0.0,
            sleep: Sleep::default(),
            pending_banner: None,
            radio_seq: 0,
            ext: crate::ext::load(),
            safe_mode: crate::customize::safe_wanted(),
            confirmed_uri: String::new(),
            snippets_on: crate::snippets::load(),
            home_cfg: HomeCfg::load(),
            home_edit: false,
            library_loaded: false,
            keymap: crate::keys::load(),
            pending_jump: None,
            trash_tracks: HashSet::new(),
            trash_artists: HashMap::new(),
            loop_a: None,
            loop_b: None,
            bookmarks: vec![],
            pending_seek: None,
            fad_open: false,
            fad: crate::fad::FadCfg::load(),
            win_mode: "normal".into(),
            next_up: String::new(),
            in_playlists: HashMap::new(),
            ratings: HashMap::new(),
        }
    }

    pub fn new_view(&mut self, name: &str) -> View {
        let seq = self.next_seq;
        self.next_seq += 1;
        View { seq, ..View::new(name) }
    }

    /// The tracks behind the rows on screen, to look at (no copy is made).
    pub fn view_list(&self) -> &[TrackItem] {
        self.view.list()
    }

    /// The songs of the selected rows, top to bottom (a selection that no longer
    /// fits the rows is let go first: see `View::fit_sel`).
    pub fn selected_tracks(&mut self) -> Vec<TrackItem> {
        self.view.fit_sel();
        let list = self.view.list();
        self.view.sel.iter().filter_map(|i| list.get(*i).cloned()).collect()
    }

    /// A copy of them, for what keeps the list (the play queue).
    pub fn view_tracks(&self) -> Vec<TrackItem> {
        self.view_list().to_vec()
    }

    pub fn view_track(&self, i: usize) -> Option<TrackItem> {
        self.view_list().get(i).cloned()
    }

    /// Remembers songs by their uri (the queue page and "what plays now" look them up).
    pub fn cache_tracks(&mut self, list: &[TrackItem]) {
        // (thinned out before the new songs go in, not after: a list that is not on
        // the page yet would be copied in and thrown away at once, and the two
        // together would be the most memory the cache ever takes)
        self.trim_cache(list.len());
        // (a stand-in row, "...", is not what is known of a song: kept here, the
        // song would never be looked up)
        for t in list.iter().filter(|t| !t.is_unknown()) {
            self.cache.insert(t.uri.clone(), t.clone());
        }
    }

    /// When the cache, with `coming` more songs, would pass `CACHE_MAX`, it keeps only
    /// the songs something still shows: the play queue, the song that plays, what
    /// Spotify says comes next and the lists of the open page. A song dropped here is
    /// asked from Spotify again if it comes up.
    pub fn trim_cache(&mut self, coming: usize) {
        if self.cache.len() + coming <= CACHE_MAX {
            return;
        }
        let v = &self.view;
        let lists = [Some(&self.queue), v.tracks.as_ref(), v.shown.as_ref(), Some(&v.top), v.results.as_ref().map(|r| &r.tracks)];
        let mut keep: HashSet<&str> = lists.into_iter().flatten().flatten().map(|t| t.uri.as_str()).collect();
        keep.extend(self.now.iter().map(|t| t.uri.as_str()));
        keep.extend(self.queue_uris.iter().chain(&self.next_uris).map(String::as_str));
        self.cache.retain(|uri, _| keep.contains(uri.as_str()));
    }

    /// Puts the page that is being left on the back stack (or the forward one). It
    /// keeps only what cannot be made again: the rows it showed are worked out when
    /// it is drawn, and Liked Songs has its songs in `self.liked`. Each stack
    /// remembers `HISTORY_MAX` pages; the oldest one goes.
    pub fn park(&mut self, mut v: View, scroll: f64, forward: bool) {
        v.scroll = scroll;
        v.shown = None;
        if v.kind == "liked" && self.liked.is_some() {
            v.tracks = None;
        }
        let stack = if forward { &mut self.forward } else { &mut self.back };
        stack.push(v);
        if stack.len() > HISTORY_MAX {
            stack.remove(0);
        }
    }

    /// The page back / forward returned to gets back what `park` took from it.
    pub fn unpark(&mut self) {
        if self.view.kind == "liked" {
            if let Some(liked) = &self.liked {
                self.view.tracks = Some(liked.clone());
                self.view.loading = false;
                // (a page that could not be loaded when it was left has its songs now)
                self.view.error = None;
            }
        }
    }

    /// Updates the page `seq` wherever it is (on screen, or in back / forward).
    pub fn update_view(&mut self, seq: u64, f: impl Fn(&mut View)) {
        if self.view.seq == seq {
            f(&mut self.view);
        }
        for v in self.back.iter_mut().chain(self.forward.iter_mut()) {
            if v.seq == seq {
                f(v);
            }
        }
    }

    pub fn duration(&self) -> f64 {
        if self.duration_ms > 0.0 {
            self.duration_ms
        } else {
            self.now.as_ref().map(|t| t.duration_ms).unwrap_or(0.0)
        }
    }

    pub fn position(&self) -> f64 {
        let mut p = self.pos;
        if self.playing && !self.buffering {
            p += now_ms() - self.pos_at;
        }
        if self.now.is_some() { p.min(self.duration()) } else { 0.0 }
    }

    pub fn set_pos(&mut self, ms: f64) {
        self.pos = ms;
        self.pos_at = now_ms();
    }

    /// The window is the mini player or the lyrics strip: only the strip is on screen.
    pub fn small(&self) -> bool {
        self.win_mode != "normal"
    }

    /// Nobody sees the main panel and the side panel: the full view lies over them,
    /// or the window is a strip.
    pub fn covered(&self) -> bool {
        self.fad_open || self.small()
    }

    /// The song that comes next: the first one queued by hand, else the first one
    /// of what Spotify says follows.
    pub fn next_uri(&self) -> Option<&String> {
        self.queue_uris.first().or_else(|| self.next_uris.first())
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::new());
}

/// Reads or changes the state. Never call it again from inside `f`.
pub fn st<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn songs(names: &[&str]) -> Vec<TrackItem> {
        names.iter().map(|n| item(Track { uri: format!("spotify:track:{n}"), ..Default::default() })).collect()
    }

    #[test]
    fn a_stand_in_row_is_never_kept_as_what_is_known_of_a_song() {
        // (what `State::cache_tracks` leaves out; a real song may be called "...": it
        // has artists)
        let real = item(Track { uri: "spotify:track:a".into(), name: "...".into(), artists: "someone".into(), ..Default::default() });
        let stand_in = Track::unknown("spotify:track:b");
        assert!(stand_in.is_unknown() && !real.is_unknown());
        assert_eq!((stand_in.id.as_str(), stand_in.uri.as_str()), ("b", "spotify:track:b"));
    }

    #[test]
    fn a_selection_lasts_only_while_its_rows_show_the_same_songs() {
        let mut v = View::new("list");
        v.shown = Some(songs(&["a", "b", "a", "c"]));
        // (rows that are not there are not selected; the same song twice is two rows)
        v.set_sel(vec![0, 2, 9]);
        assert_eq!(v.sel, [0, 2]);
        assert!(v.is_selected(2) && !v.is_selected(1));
        v.fit_sel();
        assert_eq!(v.sel, [0, 2]);
        // the list is sorted: row 2 shows another song now, and nothing stays selected
        v.shown = Some(songs(&["a", "a", "b", "c"]));
        v.sel_anchor = Some(2);
        v.fit_sel();
        assert!(v.sel.is_empty() && v.sel_uris.is_empty() && v.sel_anchor.is_none());
        // a list that got shorter than a selected row
        v.set_sel(vec![3]);
        v.shown = Some(songs(&["a"]));
        v.fit_sel();
        assert!(v.sel.is_empty());
    }

    #[test]
    fn the_home_page_keeps_its_usual_order_until_it_is_rearranged() {
        let cfg = HomeCfg::default();
        // (with Liked Songs, DJ X and Recently played: full rows of four tiles)
        assert_eq!(cfg.tiles, HOME_TILES_DEFAULT);
        assert_eq!((cfg.tiles + 3) % 4, 0);
        let usual = ids(&["hero", "chips", "tiles", "shelf:Made For you", "playlists"]);
        assert_eq!(cfg.sorted(usual.clone()), usual);
    }

    #[test]
    fn a_section_moves_one_place_and_new_shelves_go_last() {
        let mut cfg = HomeCfg::default();
        let now = ids(&["hero", "chips", "tiles", "shelf:A", "playlists"]);
        cfg.nudge(&now, "tiles", true);
        cfg.nudge(&now, "tiles", true);
        let moved = ids(&["tiles", "hero", "chips", "shelf:A", "playlists"]);
        assert_eq!(cfg.sorted(now.clone()), moved);
        // the first one cannot go further up, the last one not further down
        cfg.nudge(&now, "tiles", true);
        cfg.nudge(&now, "playlists", false);
        cfg.nudge(&now, "no such section", true);
        assert_eq!(cfg.sorted(now.clone()), moved);
        // a shelf Spotify sends for the first time goes after everything that was arranged
        let later = ids(&["hero", "chips", "tiles", "shelf:A", "shelf:New", "playlists"]);
        assert_eq!(cfg.sorted(later), ids(&["tiles", "hero", "chips", "shelf:A", "playlists", "shelf:New"]));
    }

    #[test]
    fn a_shelf_that_is_away_keeps_its_place() {
        let mut cfg = HomeCfg::default();
        let all = ids(&["hero", "chips", "tiles", "shelf:A", "shelf:B", "playlists"]);
        cfg.nudge(&all, "shelf:B", true);
        assert_eq!(cfg.sorted(all.clone()), ids(&["hero", "chips", "tiles", "shelf:B", "shelf:A", "playlists"]));
        // shelf:B is not sent this time; the rest is rearranged without it
        let fewer = ids(&["hero", "chips", "tiles", "shelf:A", "playlists"]);
        cfg.nudge(&fewer, "playlists", true);
        assert_eq!(cfg.sorted(fewer), ids(&["hero", "chips", "tiles", "playlists", "shelf:A"]));
        // and it comes back where it was put: before shelf:A
        let back = cfg.sorted(all);
        let at = |id: &str| back.iter().position(|x| x == id).unwrap();
        assert!(at("shelf:B") < at("shelf:A"), "{back:?}");
    }

    #[test]
    fn hiding_a_section_twice_shows_it_again() {
        let mut cfg = HomeCfg::default();
        let now = ids(&["hero", "chips"]);
        cfg.toggle_hidden(&now, "hero");
        assert!(cfg.is_hidden("hero") && !cfg.is_hidden("chips"));
        cfg.toggle_hidden(&now, "hero");
        assert!(!cfg.is_hidden("hero"));
    }

    #[test]
    fn a_saved_arrangement_with_parts_missing_still_reads() {
        let cfg: HomeCfg = serde_json::from_str(r#"{"hero":"abc"}"#).unwrap();
        assert_eq!((cfg.tiles, cfg.hero.as_str(), cfg.order.len()), (HOME_TILES_DEFAULT, "abc", 0));
    }
}
