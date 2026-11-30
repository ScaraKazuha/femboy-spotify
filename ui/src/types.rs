//! Data the app's Rust side sends over (same shapes as src/api.rs, src/remote.rs).
//! Every field has a default so older saved history and the demo stay readable.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ArtistRef {
    pub name: String,
    pub uri: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub artists: String,
    pub album: String,
    pub duration_ms: f64,
    pub image: Option<String>,
    pub image_large: Option<String>,
    pub artist_list: Vec<ArtistRef>,
    pub album_uri: Option<String>,
    pub added_at: Option<f64>,
    pub explicit: bool,
    /// Spotify's own 0..=100
    pub popularity: i32,
    pub has_lyrics: bool,
    /// the album's release year (0 = unknown)
    pub year: i32,
    /// its place on the disc, and which disc
    pub number: i32,
    pub disc: i32,
}

/// A song as the lists keep it (Liked Songs, the queue, a page's rows, the cache).
/// Every list is a `Vec<TrackItem>` and its songs are made with `item`, so only
/// these two lines change if songs are ever shared between the lists (`Rc<Track>`)
/// instead of copied. Code reads a song's fields or clones the item; it never
/// changes a song inside a list.
pub type TrackItem = Track;

pub fn item(t: Track) -> TrackItem {
    t
}

impl Track {
    /// A song of which only the uri is known so far: a row named "..." until the
    /// app has looked it up (a queued song the cache does not hold yet).
    pub fn unknown(uri: &str) -> Track {
        Track { uri: uri.to_string(), id: uri.rsplit(':').next().unwrap_or("").into(), name: "...".into(), ..Default::default() }
    }

    /// Is this such a stand-in? It is never kept as what is known of the song: a
    /// song that is in the cache is not asked for again.
    pub fn is_unknown(&self) -> bool {
        self.name == "..." && self.artists.is_empty() && self.album.is_empty()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub total: f64,
    pub image: Option<String>,
    pub editable: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Me {
    pub name: String,
    pub avatar: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricLine {
    pub start_ms: f64,
    pub words: String,
}

/// The lyrics of a song as the app's side sends them (Spotify's, or LRCLIB's).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricsData {
    pub lines: Vec<LyricLine>,
    /// every line has its time in the song
    pub synced: bool,
    pub provider: String,
    /// written right to left
    pub rtl: bool,
    /// Spotify's colours for these lyrics, "#rrggbb": the card, the lines, the line that is sung
    pub bg: Option<String>,
    pub text: Option<String>,
    pub highlight: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub uri: String,
    pub kind: String,
    pub name: String,
    pub sub: String,
    pub image: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchResults {
    pub tracks: Vec<TrackItem>,
    pub artists: Vec<Card>,
    pub albums: Vec<Card>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AlbumCard {
    pub uri: String,
    pub name: String,
    pub year: i32,
    pub image: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtistPage {
    pub uri: String,
    pub name: String,
    pub image: Option<String>,
    pub top: Vec<TrackItem>,
    pub albums: Vec<AlbumCard>,
    pub singles: Vec<AlbumCard>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AlbumPage {
    pub uri: String,
    pub name: String,
    pub artists: Vec<ArtistRef>,
    pub year: i32,
    pub image: Option<String>,
    pub tracks: Vec<TrackItem>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShelfItem {
    pub id: String,
    pub name: String,
    pub sub: String,
    pub image: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub title: String,
    pub items: Vec<ShelfItem>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteDevice {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub volume: f64,
    pub active: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteState {
    pub devices: Vec<RemoteDevice>,
    pub active_device: Option<String>,
    pub active_device_name: Option<String>,
    pub track_uri: Option<String>,
    pub context_uri: String,
    pub playing: bool,
    pub buffering: bool,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub shuffle: bool,
    pub repeat_context: bool,
    pub repeat_track: bool,
    pub volume: Option<f64>,
    pub next_uris: Vec<String>,
    pub queue_uris: Vec<String>,
    /// the id the device gave each queued song, in the same order ("" for none)
    pub queue_uids: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateInfo {
    pub current: String,
    pub version: String,
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalSpotify {
    pub name: String,
    pub running: bool,
}

/// What "Song info" lists of a song beyond what its row has (src/api.rs).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackDetails {
    pub popularity: i32,
    pub explicit: bool,
    pub has_lyrics: bool,
    pub number: i32,
    pub disc: i32,
    /// "2024-05-17", "2024-05" or "2024" ("": Spotify has none)
    pub release_date: String,
    pub label: String,
    pub isrc: String,
    pub duration_ms: f64,
}

/// One new album or single of an artist you follow.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReleaseCard {
    pub uri: String,
    pub name: String,
    pub artist: String,
    pub artist_uri: String,
    /// album | single
    pub kind: String,
    /// the day it came out (that day's midnight, UTC, in ms since 1970)
    pub date_ms: f64,
    /// false: Spotify does not have the day
    pub precise: bool,
    pub image: Option<String>,
    /// when the app first saw it (the sidebar's dot goes by this)
    pub first_seen_ms: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Releases {
    pub cards: Vec<ReleaseCard>,
    /// when Spotify was last asked (0: never)
    pub fetched_ms: f64,
    /// that time the asking stopped early: some releases are missing
    pub partial: bool,
}
