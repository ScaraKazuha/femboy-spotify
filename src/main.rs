//! ♡ femboy spotify ♡ — the desktop app (Tauri window, pink web UI in `ui/`).
//!
//! Music plays in the official Spotify app on any of the user's devices; this app
//! is a pretty remote for it (Spotify Connect), see `remote.rs`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use femboy_spotify::{
    api::{self, AlbumPage, Api, ArtistPage, Card, LyricsData, Me, Playlist, Releases, SearchResults, Track, TrackDetails, encode_query},
    auth::{self, Login},
    lyrics_extra,
    remote::{Remote, RemoteState},
    scrobble,
    webplayer::{CALM_SCRIPT as PLAYER_CALM, HOME as PLAYER_HOME, LOGIN as PLAYER_LOGIN},
};
use librespot::core::session::Session;
use tauri::{
    AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent, webview::PageLoadEvent,
};
use tokio::sync::RwLock;

#[cfg(windows)]
mod taskbar;

/// Everything that exists only after a successful login.
struct Core {
    api: Api,
    remote: Remote,
    session: Session,
    /// which songs each playlist you can edit holds (playlist id -> song uris): made
    /// new every time the playlists are listed and kept right by the commands that
    /// change a playlist. The page asks for it to mark "already in this playlist".
    playlist_uris: std::sync::Mutex<HashMap<String, Vec<String>>>,
}

impl Core {
    /// A playlist was changed: the same change is made to what the index says it
    /// holds (a playlist the index does not keep is left alone).
    fn patch_index(&self, playlist: &str, f: impl FnOnce(&mut Vec<String>)) {
        if let Some(uris) = self.playlist_uris.lock().unwrap().get_mut(playlist) {
            f(uris);
        }
    }
}

#[derive(Default)]
struct AppState {
    core: RwLock<Option<Arc<Core>>>,
    /// Spotify's own home shelves (Daily Mixes, Release Radar...), read from the built-in player.
    home: std::sync::Mutex<Option<Vec<Shelf>>>,
    /// pieces of the shelves message while it arrives through the page title
    home_parts: std::sync::Mutex<Vec<Option<String>>>,
    /// a sign-in in progress: its OAuth state and where to send the code
    login_wait: std::sync::Mutex<Option<(String, tokio::sync::oneshot::Sender<Result<String, String>>)>>,
    /// how the main window is used ("mini": the mini player, "lyrics": the lyrics
    /// strip, anything else: the usual window), and how the window stood before it
    /// was made a strip (see `window_mode`)
    win_mode: std::sync::Mutex<(String, Option<SavedWindow>)>,
}

/// How the main window stood before it became a strip: put back when it is the
/// usual window again.
#[derive(Clone, Copy)]
struct SavedWindow {
    size: tauri::PhysicalSize<u32>,
    position: tauri::PhysicalPosition<i32>,
    maximized: bool,
    fullscreen: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Shelf {
    title: String,
    items: Vec<ShelfItem>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct ShelfItem {
    id: String,
    name: String,
    #[serde(default)]
    sub: String,
    #[serde(default)]
    image: String,
}

type CmdResult<T> = Result<T, String>;

/// Turns an error into a message for the UI and appends it to the log file.
fn err(e: impl std::fmt::Display) -> String {
    let msg = format!("{e:#}");
    log_line(&format!("error: {msg}"));
    msg
}

fn log_line(line: &str) {
    auth::log(line);
}

#[tauri::command]
fn log_file() -> String {
    auth::log_path().display().to_string()
}

impl AppState {
    async fn core(&self) -> CmdResult<Arc<Core>> {
        self.core
            .read()
            .await
            .clone()
            .ok_or_else(|| "not logged in".to_string())
    }

    async fn start(&self, app: &AppHandle, login: Login) -> CmdResult<()> {
        let app = app.clone();
        let remote = Remote::start(login.session.clone(), move |st: RemoteState| {
            let _ = app.emit("remote", st);
        })
        .await
        .map_err(err)?;
        *self.core.write().await = Some(Arc::new(Core {
            api: Api::new(&login),
            remote,
            session: login.session,
            playlist_uris: Default::default(),
        }));
        Ok(())
    }
}

// ---------- login ----------

/// Tries the saved login. `true` when we're in.
#[tauri::command]
async fn init(app: AppHandle, state: State<'_, AppState>) -> CmdResult<bool> {
    if state.core.read().await.is_some() {
        return Ok(true);
    }
    match auth::connect_cached().await.map_err(err)? {
        Some(login) => {
            state.start(&app, login).await?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// One sign-in for everything: Spotify's sign-in page opens in the app's own window
/// (the built-in player's), which also logs the built-in player in; its redirect is
/// caught in that window (see `oauth_redirect`) and traded for the app's login.
#[tauri::command]
async fn login(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let start = auth::oauth_start();
    let (tx, rx) = tokio::sync::oneshot::channel();
    *state.login_wait.lock().unwrap() = Some((start.state.clone(), tx));
    log_line("login: showing Spotify sign-in in the app window");
    let w = player_window(&app).map_err(err)?;
    w.navigate(start.url.parse().map_err(err)?).map_err(err)?;
    w.set_size(tauri::LogicalSize::new(520.0, 760.0)).map_err(err)?;
    w.center().map_err(err)?;
    w.set_skip_taskbar(false).map_err(err)?;
    w.show().map_err(err)?;
    let _ = w.set_focus();

    let code = tokio::time::timeout(std::time::Duration::from_secs(900), rx)
        .await
        .map_err(|_| "sign-in timed out".to_string())?
        .map_err(|_| "sign-in was cancelled".to_string())??;

    // back to the web player (now signed in too), hidden again
    let _ = w.hide();
    let _ = w.set_skip_taskbar(true);
    let _ = w.navigate(PLAYER_HOME.parse().unwrap());
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.set_focus();
    }
    let login = auth::oauth_finish(&code, &start.verifier).await.map_err(err)?;
    log_line("login: signed in, joining Spotify Connect");
    state.start(&app, login).await?;
    let _ = app.emit("player", true);
    Ok(())
}

/// The sign-in window reached our redirect address: hand the code (or the error)
/// to the waiting `login`. Returns true when the url was ours.
fn oauth_redirect(app: &AppHandle, url: &tauri::Url) -> bool {
    if !url.as_str().starts_with(auth::OAUTH_REDIRECT) {
        return false;
    }
    let q: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
    let state = app.state::<AppState>();
    if let Some((expected, tx)) = state.login_wait.lock().unwrap().take() {
        let result = match (q.get("code"), q.get("state")) {
            (Some(code), Some(s)) if *s == expected => Ok(code.clone()),
            _ => Err(format!(
                "Spotify sign-in failed: {}",
                q.get("error").map(String::as_str).unwrap_or("unexpected answer")
            )),
        };
        let _ = tx.send(result);
    }
    true
}

#[tauri::command]
async fn logout(state: State<'_, AppState>) -> CmdResult<()> {
    state.core.write().await.take();
    // (the new releases found for this account are not shown to whoever signs in next)
    api::forget_releases();
    auth::logout().map_err(err)
}

// ---------- library ----------

#[tauri::command]
async fn me(state: State<'_, AppState>) -> CmdResult<Me> {
    state.core().await?.api.me().await.map_err(err)
}

#[tauri::command]
async fn liked(state: State<'_, AppState>) -> CmdResult<Vec<Track>> {
    state.core().await?.api.liked().await.map_err(err)
}

#[tauri::command]
async fn playlists(state: State<'_, AppState>) -> CmdResult<Vec<Playlist>> {
    let core = state.core().await?;
    let (list, index) = core.api.playlists_full().await.map_err(err)?;
    *core.playlist_uris.lock().unwrap() = index;
    Ok(list)
}

/// Which songs each playlist you can edit holds, as of the last `playlists` call
/// and the changes made here since.
#[tauri::command]
async fn playlist_index(state: State<'_, AppState>) -> CmdResult<HashMap<String, Vec<String>>> {
    Ok(state.core().await?.playlist_uris.lock().unwrap().clone())
}

#[tauri::command]
async fn playlist_tracks(state: State<'_, AppState>, id: String) -> CmdResult<Vec<Track>> {
    state.core().await?.api.playlist_tracks(&id).await.map_err(err)
}

#[tauri::command]
async fn search(state: State<'_, AppState>, q: String) -> CmdResult<Vec<Track>> {
    state.core().await?.api.search(&q).await.map_err(err)
}

#[tauri::command]
async fn track_info(state: State<'_, AppState>, uri: String) -> CmdResult<Option<Track>> {
    state.core().await?.api.track(&uri).await.map_err(err)
}

/// What "Song info" lists of a song: popularity, release date, label, ISRC...
#[tauri::command]
async fn track_details(state: State<'_, AppState>, uri: String) -> CmdResult<TrackDetails> {
    state.core().await?.api.track_details(&uri).await.map_err(err)
}

/// The new albums and singles of the artists you follow, from the last `days` days
/// (see `Api::new_releases`). `mode`: "cache" = what was found last time, without
/// asking Spotify (works before the login is there, for the account whose login is
/// saved: another account's releases are never the answer); "normal" = that too while it
/// is younger than six hours, else Spotify is asked; "force" = Spotify is asked now.
/// While Spotify is asked the page gets "releases-progress" events { done, total }.
#[tauri::command]
async fn new_releases(app: AppHandle, state: State<'_, AppState>, days: u32, mode: String) -> CmdResult<Releases> {
    let days = days.clamp(1, 365);
    match mode.as_str() {
        "cache" => {
            // whose releases may be shown: the account that is signed in, or (before
            // the login is there) the one whose login is saved
            let signed_in = state.core.read().await.as_ref().map(|core| core.session.username());
            let user = signed_in.or_else(auth::saved_user).unwrap_or_default();
            Ok(api::cached_releases(days, &user))
        }
        "normal" | "force" => {
            let core = state.core().await?;
            let told = move |done: usize, total: usize| {
                let _ = app.emit_to("main", "releases-progress", serde_json::json!({ "done": done, "total": total }));
            };
            core.api.new_releases(days, mode == "force", told).await.map_err(err)
        }
        _ => Err(format!("unknown mode {mode}")),
    }
}

#[tauri::command]
async fn save_track(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    state.core().await?.api.save_track(&id).await.map_err(err)
}

/// Adds to (`saved`) or removes from Liked Songs.
#[tauri::command]
async fn set_saved(state: State<'_, AppState>, id: String, saved: bool) -> CmdResult<()> {
    state.core().await?.api.set_saved(&id, saved).await.map_err(err)
}

#[tauri::command]
async fn artist_page(state: State<'_, AppState>, uri: String) -> CmdResult<ArtistPage> {
    state.core().await?.api.artist(&uri).await.map_err(err)
}

#[tauri::command]
async fn album_page(state: State<'_, AppState>, uri: String) -> CmdResult<AlbumPage> {
    state.core().await?.api.album(&uri).await.map_err(err)
}

/// Song radio: tracks of the station seeded by one song.
#[tauri::command]
async fn song_radio(state: State<'_, AppState>, id: String) -> CmdResult<Vec<Track>> {
    state
        .core()
        .await?
        .api
        .context_tracks(&format!("spotify:station:track:{id}"), 100)
        .await
        .map_err(err)
}

#[tauri::command]
async fn playlist_add(state: State<'_, AppState>, playlist: String, uri: String) -> CmdResult<()> {
    let core = state.core().await?;
    core.api.playlist_add(&playlist, &uri).await.map_err(err)?;
    core.patch_index(&playlist, |uris| uris.push(uri));
    Ok(())
}

/// The most songs one call adds to a playlist (the page's lists stop there too).
const ADD_MANY_MAX: usize = 2000;

/// Adds songs to the end of a playlist, in the given order.
#[tauri::command]
async fn playlist_add_many(state: State<'_, AppState>, playlist: String, uris: Vec<String>) -> CmdResult<()> {
    let uris: Vec<String> = uris.into_iter().filter(|u| u.starts_with("spotify:track:")).take(ADD_MANY_MAX).collect();
    if uris.is_empty() {
        return Err("no songs to add".into());
    }
    let core = state.core().await?;
    core.api.playlist_add_many(&playlist, &uris).await.map_err(err)?;
    core.patch_index(&playlist, |list| list.extend(uris));
    Ok(())
}

#[tauri::command]
async fn playlist_remove(state: State<'_, AppState>, playlist: String, uri: String) -> CmdResult<()> {
    let core = state.core().await?;
    core.api.playlist_remove(&playlist, &uri).await.map_err(err)?;
    core.patch_index(&playlist, |uris| uris.retain(|u| *u != uri));
    Ok(())
}

/// How many songs of a playlist are in it more than once (counted on the playlist
/// as Spotify keeps it: the page's list shows every song once).
#[tauri::command]
async fn playlist_duplicates(state: State<'_, AppState>, playlist: String) -> CmdResult<usize> {
    state.core().await?.api.playlist_duplicates(&playlist).await.map_err(err)
}

/// Removes the later copies of every song from a playlist. It takes the playlist's
/// id and nothing else: which entries go is worked out here. Returns how many went.
#[tauri::command]
async fn playlist_dedupe(state: State<'_, AppState>, playlist: String) -> CmdResult<usize> {
    let core = state.core().await?;
    let removed = core.api.playlist_dedupe(&playlist).await.map_err(err)?;
    core.patch_index(&playlist, |uris| {
        let mut seen = std::collections::HashSet::new();
        uris.retain(|u| seen.insert(u.clone()));
    });
    Ok(removed)
}

/// Makes a new playlist `name` with everything `playlist` holds. Returns its id.
#[tauri::command]
async fn playlist_copy(state: State<'_, AppState>, playlist: String, name: String) -> CmdResult<String> {
    let core = state.core().await?;
    let (id, uris) = core.api.playlist_copy(&playlist, name.trim()).await.map_err(err)?;
    let songs = uris.into_iter().filter(|u| u.starts_with("spotify:track:")).collect();
    core.playlist_uris.lock().unwrap().insert(id.clone(), songs);
    Ok(id)
}

/// Where you listened lately, from Spotify (playlists, albums, artists).
#[tauri::command]
async fn recent_spotify(state: State<'_, AppState>) -> CmdResult<Vec<Card>> {
    state.core().await?.api.recent().await.map_err(err)
}

/// The name and picture of one artist, album or playlist (`None`: Spotify does not
/// know it). The Trash page asks for artists that were imported as a bare uri.
#[tauri::command]
async fn card_info(state: State<'_, AppState>, uri: String) -> CmdResult<Option<Card>> {
    Ok(state.core().await?.api.card(&uri).await)
}

#[tauri::command]
async fn search_all(state: State<'_, AppState>, q: String) -> CmdResult<SearchResults> {
    state.core().await?.api.search_all(&q).await.map_err(err)
}

/// "artist" = followed artists, "collection" = Liked Songs + saved albums.
#[tauri::command]
async fn collection_set(state: State<'_, AppState>, set: String) -> CmdResult<Vec<String>> {
    if set != "artist" && set != "collection" {
        return Err(format!("unknown set {set}"));
    }
    state.core().await?.api.collection_set(&set).await.map_err(err)
}

/// Follow / unfollow an artist, save / remove an album.
#[tauri::command]
async fn set_followed(state: State<'_, AppState>, uri: String, on: bool) -> CmdResult<()> {
    let set = if uri.starts_with("spotify:artist:") {
        "artist"
    } else if uri.starts_with("spotify:album:") {
        "collection"
    } else {
        return Err(format!("can't save {uri}"));
    };
    state.core().await?.api.collection_write(set, &uri, on).await.map_err(err)
}

#[tauri::command]
async fn playlist_create(state: State<'_, AppState>, name: String) -> CmdResult<String> {
    let core = state.core().await?;
    let id = core.api.playlist_create(name.trim()).await.map_err(err)?;
    // (a new playlist is yours and empty: the index knows it from the start)
    core.playlist_uris.lock().unwrap().insert(id.clone(), Vec::new());
    Ok(id)
}

#[tauri::command]
async fn playlist_rename(state: State<'_, AppState>, playlist: String, name: String) -> CmdResult<()> {
    state.core().await?.api.playlist_rename(&playlist, name.trim()).await.map_err(err)
}

#[tauri::command]
async fn playlist_unfollow(state: State<'_, AppState>, playlist: String) -> CmdResult<()> {
    let core = state.core().await?;
    core.api.playlist_unfollow(&playlist).await.map_err(err)?;
    core.playlist_uris.lock().unwrap().remove(&playlist);
    Ok(())
}

#[tauri::command]
async fn tracks_info(state: State<'_, AppState>, uris: Vec<String>) -> CmdResult<Vec<Track>> {
    state.core().await?.api.tracks_by_uri(&uris).await.map_err(err)
}

#[derive(serde::Serialize)]
struct LocalSpotify {
    /// the Spotify app names its Connect device after the computer
    name: String,
    running: bool,
}

/// Is the official Spotify app open on this computer? (DJ X only talks there.)
/// Async: asking Windows for its process list takes a moment, and the window's own
/// thread must not wait for it.
#[tauri::command(async)]
fn local_spotify() -> LocalSpotify {
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    #[cfg(windows)]
    let running = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq Spotify.exe", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("spotify.exe"))
            .unwrap_or(false)
    };
    #[cfg(not(windows))]
    let running = false;
    LocalSpotify { name, running }
}

/// DJ X "switch it up": skip to the DJ's next block.
#[tauri::command]
async fn dj_switch(state: State<'_, AppState>) -> CmdResult<()> {
    state.core().await?.remote.dj_switch().await.map_err(err)
}

#[tauri::command]
async fn clear_queue(state: State<'_, AppState>) -> CmdResult<()> {
    state.core().await?.remote.clear_queue().await.map_err(err)
}

#[tauri::command]
async fn add_to_queue(state: State<'_, AppState>, uri: String) -> CmdResult<()> {
    state.core().await?.remote.add_to_queue(&uri).await.map_err(err)
}

/// The most songs "play next" puts in front of the queue at once.
const PLAY_NEXT_MAX: usize = 50;

/// Puts songs at the front of the queue, in the given order: the first of them
/// plays right after the current song.
#[tauri::command]
async fn play_next(state: State<'_, AppState>, uris: Vec<String>) -> CmdResult<()> {
    let uris: Vec<String> = uris.into_iter().filter(|u| u.starts_with("spotify:track:")).take(PLAY_NEXT_MAX).collect();
    state.core().await?.remote.play_next(&uris).await.map_err(err)
}

/// Takes one queued song out of the queue: the entry the device knows by `uid`
/// (see `Remote::queue_remove`). The page sends no place in the queue.
#[tauri::command]
async fn queue_remove(state: State<'_, AppState>, uid: String, uri: String) -> CmdResult<()> {
    state.core().await?.remote.queue_remove(&uid, &uri).await.map_err(err)
}

#[tauri::command]
async fn lyrics(state: State<'_, AppState>, id: String) -> CmdResult<Option<LyricsData>> {
    state.core().await?.api.lyrics(&id).await.map_err(err)
}

/// Lyrics from lrclib.net for a song Spotify has none for. The page calls this only
/// while the "Find missing lyrics on LRCLIB" extension is on: the title, artist,
/// album and length (in seconds) are sent to that site.
// (the page names the arguments as they are written here)
#[tauri::command(rename_all = "snake_case")]
async fn lyrics_lrclib(title: String, artist: String, album: String, duration_s: u32) -> CmdResult<Option<LyricsData>> {
    lyrics_extra::lrclib(&title, &artist, &album, duration_s).await.map_err(err)
}

// ---------- scrobbling to ListenBrainz (see scrobble.rs) ----------

/// Saves the ListenBrainz token the user typed (an empty one deletes it). It is
/// kept in a file next to the login and never handed back to the page.
#[tauri::command(async)]
fn scrobble_token_set(token: String) -> CmdResult<()> {
    // (worded here, not with `err`: nothing about a token goes into the log)
    scrobble::token_set(&token).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async)]
fn scrobble_token_present() -> bool {
    scrobble::token_present()
}

/// Sends one finished song to listenbrainz.org. The page calls this only while the
/// "Scrobble to ListenBrainz" extension is on. `listened_at`: when the song
/// started, in seconds since 1970.
// (the page names the arguments as they are written here)
#[tauri::command(rename_all = "snake_case")]
async fn scrobble_submit(artist: String, title: String, album: String, duration_ms: u64, listened_at: i64) -> CmdResult<()> {
    /// one listen on its way: counted down again however the sending ends
    struct OnItsWay;
    impl Drop for OnItsWay {
        fn drop(&mut self) {
            SCROBBLES_ON_THEIR_WAY.fetch_sub(1, Ordering::SeqCst);
        }
    }
    SCROBBLES_ON_THEIR_WAY.fetch_add(1, Ordering::SeqCst);
    let _on_its_way = OnItsWay;
    scrobble::submit(&artist, &title, &album, duration_ms, listened_at).await.map_err(err)
}

/// Listens that are being sent to listenbrainz.org right now. Closing the app waits
/// for them: the song that played when the window was closed is sent only then.
static SCROBBLES_ON_THEIR_WAY: AtomicUsize = AtomicUsize::new(0);
/// ...but no longer than this (a listen makes a new connection, and gives up after 8 s).
const SCROBBLE_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Waits until no listen is on its way any more, `longest` at most.
fn wait_for_scrobbles(longest: std::time::Duration) {
    let until = std::time::Instant::now() + longest;
    while SCROBBLES_ON_THEIR_WAY.load(Ordering::SeqCst) > 0 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

// ---------- remote playback (Spotify Connect) ----------

#[tauri::command]
async fn remote_state(state: State<'_, AppState>) -> CmdResult<RemoteState> {
    Ok(state.core().await?.remote.state())
}

/// Fetches the device list from Spotify now instead of waiting for a push.
#[tauri::command]
async fn refresh_devices(state: State<'_, AppState>) -> CmdResult<RemoteState> {
    state.core().await?.remote.refresh().await.map_err(err)
}

/// `context`: "liked", "search:<query>", a spotify: URI, or null to send `uris` as the queue.
#[tauri::command]
async fn play(
    state: State<'_, AppState>,
    context: Option<String>,
    uris: Vec<String>,
    index: usize,
    device: Option<String>,
) -> CmdResult<()> {
    let core = state.core().await?;
    let context = context.map(|c| {
        if c == "liked" {
            format!("spotify:user:{}:collection", core.session.username())
        } else if let Some(q) = c.strip_prefix("search:") {
            format!("spotify:search:{}", encode_query(q))
        } else {
            c
        }
    });
    core.remote
        .play(context, &uris, index, device.as_deref())
        .await
        .map_err(err)
}

/// Starts Spotify DJ ("DJ X") on the active (or given) device.
#[tauri::command]
async fn play_dj(state: State<'_, AppState>, device: Option<String>) -> CmdResult<()> {
    state
        .core()
        .await?
        .remote
        .play_context(femboy_spotify::remote::DJ_URI, device.as_deref())
        .await
        .map_err(err)
}

/// pause, resume, skip_next, skip_prev
#[tauri::command]
async fn control(state: State<'_, AppState>, action: String) -> CmdResult<()> {
    let endpoint = match action.as_str() {
        "pause" | "resume" | "skip_next" | "skip_prev" => action.as_str(),
        _ => return Err(format!("unknown action {action}")),
    };
    state.core().await?.remote.simple(endpoint).await.map_err(err)
}

#[tauri::command]
async fn seek(state: State<'_, AppState>, ms: u64) -> CmdResult<()> {
    state.core().await?.remote.seek(ms).await.map_err(err)
}

/// shuffle, repeat_context, repeat_track
#[tauri::command]
async fn set_option(state: State<'_, AppState>, name: String, value: bool) -> CmdResult<()> {
    let endpoint = match name.as_str() {
        "shuffle" => "set_shuffling_context",
        "repeat_context" => "set_repeating_context",
        "repeat_track" => "set_repeating_track",
        _ => return Err(format!("unknown option {name}")),
    };
    state.core().await?.remote.set_option(endpoint, value).await.map_err(err)
}

#[tauri::command]
async fn set_volume(state: State<'_, AppState>, volume: u16) -> CmdResult<()> {
    state.core().await?.remote.set_volume(volume).await.map_err(err)
}

#[tauri::command]
async fn transfer(state: State<'_, AppState>, device: String) -> CmdResult<()> {
    state.core().await?.remote.transfer(&device).await.map_err(err)
}

// ---------- built-in player ----------
//
// Spotify refuses audio keys to librespot, so the app carries Spotify's own web
// player in a hidden window instead. WebView2 has Edge's DRM, so it plays fine, and
// it shows up as a Spotify Connect device ("Web Player (Microsoft Edge)") that the
// remote above drives like any other. The page gets no IPC: capabilities only cover
// the "main" window.

const PLAYER: &str = "player";

/// Runs in the player window. On Spotify's home page it reads the playlist shelves
/// ("Made For you", "Your top mixes", ...) from the page and hands them to the app
/// through the page title in small pieces ("femboy-home:<i>/<n>:<piece>"), so the
/// web page never needs access to the app's commands.
const HOME_SCRAPER: &str = r#"
(() => {
  if (location.hostname !== 'open.spotify.com' || window.__femboyHome) return;
  window.__femboyHome = true;
  const clean = (s) => (s || '').replace(/\s+/g, ' ').trim();
  const scrape = () => {
    const shelves = [];
    for (const s of document.querySelectorAll('section[data-testid=component-shelf]')) {
      const h2 = clean(s.querySelector('h2') && s.querySelector('h2').textContent);
      const aria = clean(s.getAttribute('aria-label'));
      const title = aria && aria.length <= h2.length + 12 ? aria : h2;
      const items = [];
      for (const c of s.querySelectorAll('[data-encore-id=card]')) {
        const a = c.querySelector('a[href^="/playlist/"]');
        if (!a) continue;
        const t = c.querySelector('[data-encore-id=cardTitle]');
        const st = c.querySelector('[data-encore-id=cardSubtitle]');
        const img = c.querySelector('img');
        items.push({ id: a.getAttribute('href').split('/')[2] || '', name: clean(t && t.textContent), sub: clean(st && st.textContent), image: (img && img.src) || '' });
      }
      if (title && items.length) shelves.push({ title, items: items.slice(0, 16) });
    }
    return shelves.slice(0, 10);
  };
  let last = '', sent = '';
  const send = (json) => {
    const size = 2500, n = Math.ceil(json.length / size), orig = document.title;
    for (let i = 0; i < n; i++) setTimeout(() => { document.title = `femboy-home:${i}/${n}:` + json.slice(i * size, (i + 1) * size); }, i * 150);
    setTimeout(() => { if (document.title.startsWith('femboy-home:')) document.title = orig; }, n * 150 + 50);
  };
  // A look every 2.5 s until the shelves are in and have stayed the same for half a
  // minute (the page fills in its shelves and pictures bit by bit), then one look
  // every 10 minutes. A look that finds them changed goes back to 2.5 s until the
  // new ones are in.
  let timer = 0, slow = false, calm = 0;
  const pace = (s) => {
    slow = s;
    calm = 0;
    clearInterval(timer);
    timer = setInterval(tick, s ? 600000 : 2500);
  };
  const tick = () => {
    // the shelves are on the home page only ("/", or "/intl-xx/" where Spotify adds a language)
    if (!/^\/(intl-[a-z-]+\/?)?$/i.test(location.pathname)) return;
    const shelves = scrape();
    const json = JSON.stringify(shelves);
    // send once the page has settled (same result twice in a row)
    if (shelves.length && json === last && json !== sent) { sent = json; send(json); }
    last = json;
    if (json !== sent) {
      if (slow) pace(false);
      calm = 0;
    } else if (!slow && ++calm >= 12) {
      pace(true);
    }
  };
  pace(false);
})();
"#;

/// Takes one piece of the shelves message; stores and announces the shelves once complete.
fn home_piece(app: &AppHandle, title: &str) {
    let Some(rest) = title.strip_prefix("femboy-home:") else { return };
    let Some((pos, piece)) = rest.split_once(':') else { return };
    let Some((i, n)) = pos.split_once('/') else { return };
    let (Ok(i), Ok(n)) = (i.parse::<usize>(), n.parse::<usize>()) else { return };
    if n == 0 || n > 64 || i >= n {
        return;
    }
    let state = app.state::<AppState>();
    let json = {
        let mut parts = state.home_parts.lock().unwrap();
        if parts.len() != n {
            *parts = vec![None; n];
        }
        parts[i] = Some(piece.to_string());
        if parts.iter().any(Option::is_none) {
            return;
        }
        std::mem::take(&mut *parts).into_iter().flatten().collect::<String>()
    };
    let Ok(shelves) = serde_json::from_str::<Vec<Shelf>>(&json) else {
        log_line("home: could not read Spotify's shelves");
        return;
    };
    let shelves = clean_shelves(shelves);
    log_line(&format!("home: {} shelves from Spotify", shelves.len()));
    *state.home.lock().unwrap() = Some(shelves.clone());
    let _ = app.emit("home", shelves);
}

/// The page is a web page, so only keep well-formed playlist ids and Spotify CDN images.
fn clean_shelves(shelves: Vec<Shelf>) -> Vec<Shelf> {
    let cut = |s: String, n: usize| s.chars().take(n).collect::<String>();
    let spotify_image = |u: &str| {
        tauri::Url::parse(u).is_ok_and(|u| {
            u.scheme() == "https"
                && u.host_str().is_some_and(|h| h.ends_with(".spotifycdn.com") || h.ends_with(".scdn.co"))
        })
    };
    shelves
        .into_iter()
        .take(10)
        .map(|s| Shelf {
            title: cut(s.title, 80),
            items: s
                .items
                .into_iter()
                .filter(|it| it.id.len() == 22 && it.id.chars().all(|c| c.is_ascii_alphanumeric()))
                .take(16)
                .map(|it| ShelfItem {
                    image: if spotify_image(&it.image) { it.image } else { String::new() },
                    id: it.id,
                    name: cut(it.name, 100),
                    sub: cut(it.sub, 140),
                })
                .collect(),
        })
        .filter(|s| !s.title.is_empty() && !s.items.is_empty())
        .collect()
}

/// Spotify's home shelves, if the built-in player has shown them yet.
#[tauri::command]
fn spotify_home(state: State<'_, AppState>) -> Option<Vec<Shelf>> {
    state.home.lock().unwrap().clone()
}

/// Sites the sign-in window may visit (Spotify and its "continue with" providers).
fn player_may_visit(url: &tauri::Url) -> bool {
    femboy_spotify::webplayer::may_visit(url.as_str())
}

fn player_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(PLAYER) {
        return Ok(w);
    }
    let w = WebviewWindowBuilder::new(app, PLAYER, WebviewUrl::External(PLAYER_HOME.parse().unwrap()))
        .title("Femboy Spotify ♡ sign in to the built-in player")
        // big while hidden so Spotify's home shows full shelves; sign-in shrinks it
        .inner_size(1280.0, 900.0)
        .center()
        .visible(false)
        .skip_taskbar(true)
        // its own WebView2 environment, drawing without the graphics card (see webplayer.rs)
        .data_directory(femboy_spotify::webplayer::player_data_dir())
        .additional_browser_args(femboy_spotify::webplayer::PLAYER_ARGS)
        .initialization_script(HOME_SCRAPER)
        .initialization_script(PLAYER_CALM)
        .on_document_title_changed(|w, title| home_piece(w.app_handle(), &title))
        .on_navigation({
            let app = app.clone();
            // our sign-in redirect is caught here and never loaded
            move |url| !oauth_redirect(&app, url) && player_may_visit(url)
        })
        .on_page_load(|w, p| {
            if p.event() != PageLoadEvent::Finished
                || p.url().host_str() != Some("open.spotify.com")
            {
                return;
            }
            // cookies can't be read on the UI thread (it would deadlock on Windows)
            tauri::async_runtime::spawn(async move {
                if player_signed_in(&w) && w.is_visible().unwrap_or(false) {
                    log_line("player: signed in");
                    let _ = w.hide();
                    let _ = w.set_skip_taskbar(true);
                    let _ = w.app_handle().emit("player", true);
                    if let Some(main) = w.app_handle().get_webview_window("main") {
                        let _ = main.set_focus();
                    }
                }
            });
        })
        .build()?;
    set_big_icon(&w);
    Ok(w)
}

/// Spotify's web login cookie.
fn player_signed_in(w: &WebviewWindow) -> bool {
    w.cookies_for_url("https://open.spotify.com/".parse().unwrap())
        .map(|c| c.iter().any(|c| c.name() == "sp_dc"))
        .unwrap_or(false)
}

/// `true` when the built-in player is signed in (async: reading cookies must not block the UI thread).
#[tauri::command]
async fn player_status(app: AppHandle) -> CmdResult<bool> {
    let w = player_window(&app).map_err(err)?;
    Ok(player_signed_in(&w))
}

/// Sets the built-in player's volume (0..=100) right on its page. Instant, unlike a
/// Spotify Connect volume command, which goes through Spotify's servers and which the
/// web player often undoes when the volume goes up.
#[tauri::command]
fn player_volume(app: AppHandle, volume: u16) -> CmdResult<()> {
    let w = app.get_webview_window(PLAYER).ok_or("no built-in player")?;
    w.eval(femboy_spotify::webplayer::volume_script(volume)).map_err(err)
}

/// Shows the player window on Spotify's sign-in page; it hides itself once signed in.
#[tauri::command]
async fn player_login(app: AppHandle) -> CmdResult<()> {
    let w = player_window(&app).map_err(err)?;
    log_line("player: showing sign-in");
    w.navigate(PLAYER_LOGIN.parse().unwrap()).map_err(err)?;
    w.set_size(tauri::LogicalSize::new(520.0, 760.0)).map_err(err)?;
    w.center().map_err(err)?;
    w.set_skip_taskbar(false).map_err(err)?;
    w.show().map_err(err)?;
    w.set_focus().map_err(err)
}

// ---------- window modes: the mini player and the lyrics strip ----------
//
// Not more windows (each webview costs 60-100 MB): the main window itself is made a
// small strip that stays on top, and the page shows only its player bar in it
// (`data-mode` in ui/style.css). All the sizing is done here, so the page needs no
// permission to resize or pin the window.

/// The sizes the page is laid out for, in logical pixels: the usual window, the
/// mini player, the lyrics strip.
const DESIGN: (f64, f64) = (1480.0, 880.0);
const MINI: (f64, f64) = (460.0, 124.0);
const LYRICS: (f64, f64) = (620.0, 190.0);
/// The smallest a strip can be dragged to, and the smallest the usual window can
/// (the same as in tauri.conf.json).
const STRIP_MIN: (f64, f64) = (300.0, 90.0);
const WINDOW_MIN: (f64, f64) = (760.0, 460.0);
/// How far from the screen's corner a strip is put.
const STRIP_MARGIN: f64 = 24.0;

/// The size of the strip a window mode asks for (`None`: the usual window).
fn strip_size(mode: &str) -> Option<(f64, f64)> {
    match mode {
        "mini" => Some(MINI),
        "lyrics" => Some(LYRICS),
        _ => None,
    }
}

/// The main window's mode right now.
fn current_mode(app: &AppHandle) -> String {
    app.state::<AppState>().win_mode.lock().unwrap_or_else(|e| e.into_inner()).0.clone()
}

/// Where a strip of `size` goes: the bottom-right corner of the work area (the
/// screen without the taskbar) at `area_pos` / `area_size`, a margin away from its
/// edges. Everything in physical pixels.
fn strip_position(area_pos: (i32, i32), area_size: (u32, u32), size: (f64, f64), margin: f64) -> (i32, i32) {
    let x = f64::from(area_pos.0) + f64::from(area_size.0) - size.0 - margin;
    let y = f64::from(area_pos.1) + f64::from(area_size.1) - size.1 - margin;
    // (a work area smaller than the strip: the strip starts at its corner)
    (x.round().max(f64::from(area_pos.0)) as i32, y.round().max(f64::from(area_pos.1)) as i32)
}

/// Makes the main window the mini player ("mini"), the lyrics strip ("lyrics") or
/// the usual window again ("normal"). A strip is small, stays on top of the other
/// windows and starts in the bottom-right corner of its screen; going back puts
/// the window where and how it was.
///
/// The mode is never held locked while the window is asked or told something: the
/// window's own thread reads it on every resize (`fit_zoom`). What is held instead
/// is `MODE_CHANGE`, which nothing else takes: two changes asked for in one breath
/// run one after the other, never mixed.
#[tauri::command]
async fn window_mode(app: AppHandle, state: State<'_, AppState>, mode: String) -> CmdResult<()> {
    if !matches!(mode.as_str(), "normal" | "mini" | "lyrics") {
        return Err(format!("unknown window mode {mode}"));
    }
    let _one_at_a_time = MODE_CHANGE.lock().unwrap_or_else(|e| e.into_inner());
    let w = app.get_webview_window("main").ok_or("no main window")?;
    let was_strip = strip_size(&current_mode(&app)).is_some();
    match strip_size(&mode) {
        Some(size) => {
            if !was_strip {
                // out of fullscreen and maximized first: what is remembered next is
                // the window's own size and place
                let (fullscreen, maximized) = (w.is_fullscreen().map_err(err)?, w.is_maximized().map_err(err)?);
                if fullscreen {
                    w.set_fullscreen(false).map_err(err)?;
                }
                if maximized {
                    w.unmaximize().map_err(err)?;
                }
                let saved = SavedWindow { size: w.inner_size().map_err(err)?, position: w.outer_position().map_err(err)?, maximized, fullscreen };
                state.win_mode.lock().unwrap_or_else(|e| e.into_inner()).1 = Some(saved);
            }
            // (the mode first: the resize that follows zooms the page for it)
            state.win_mode.lock().unwrap_or_else(|e| e.into_inner()).0 = mode.clone();
            // a double click on what the strip is dragged by must not maximize it
            w.set_maximizable(false).map_err(err)?;
            w.set_min_size(Some(tauri::LogicalSize::new(STRIP_MIN.0, STRIP_MIN.1))).map_err(err)?;
            w.set_size(tauri::LogicalSize::new(size.0, size.1)).map_err(err)?;
            w.set_always_on_top(true).map_err(err)?;
            if let Ok(Some(monitor)) = w.current_monitor() {
                let (scale, area) = (monitor.scale_factor(), monitor.work_area());
                let (x, y) = strip_position(
                    (area.position.x, area.position.y),
                    (area.size.width, area.size.height),
                    (size.0 * scale, size.1 * scale),
                    STRIP_MARGIN * scale,
                );
                w.set_position(tauri::PhysicalPosition::new(x, y)).map_err(err)?;
            }
        }
        None => {
            let saved = {
                let mut m = state.win_mode.lock().unwrap_or_else(|e| e.into_inner());
                m.0 = mode.clone();
                m.1.take()
            };
            // The usual window already (the page asks for it at every start): it is
            // left alone. Even giving it its smallest size again would do harm: that
            // sets the window's size anew, which takes a maximized window out of
            // "maximized" while it stays as big as the screen.
            if was_strip || saved.is_some() {
                w.set_always_on_top(false).map_err(err)?;
                w.set_maximizable(true).map_err(err)?;
                w.set_min_size(Some(tauri::LogicalSize::new(WINDOW_MIN.0, WINDOW_MIN.1))).map_err(err)?;
            }
            if let Some(s) = saved {
                // Its place first, then its size. The strip sits in a corner of the
                // screen: made big there, the window reaches over to a second screen,
                // and when that one is scaled differently Windows makes the window
                // over for it and back again, which left it a pixel bigger (measured:
                // 2220x1320 came back as 2221x1321 next to a screen at 100 %).
                w.set_position(s.position).map_err(err)?;
                w.set_size(s.size).map_err(err)?;
                // (should Windows still have made it another size, it is asked once more)
                if w.inner_size().is_ok_and(|now| now != s.size) {
                    log_line(&format!("window: came back as {:?} instead of {:?}: sized again", w.inner_size().ok(), s.size));
                    w.set_size(s.size).map_err(err)?;
                }
                if s.maximized {
                    w.maximize().map_err(err)?;
                }
                if s.fullscreen {
                    w.set_fullscreen(true).map_err(err)?;
                }
            }
        }
    }
    let window = w.as_ref().window();
    fit_zoom(&window);
    // (the page that asked may be a new one: it is told how the window stands)
    tell_window(&window, true);
    Ok(())
}

/// held while `window_mode` changes the window (see there)
static MODE_CHANGE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What the page is told about the window (the event "window").
#[derive(Clone, PartialEq, serde::Serialize)]
struct WindowStand {
    maximized: bool,
    fullscreen: bool,
    mode: String,
}

/// what the page was told last
static WINDOW_TOLD: std::sync::Mutex<Option<WindowStand>> = std::sync::Mutex::new(None);

/// Tells the page how the window stands, so its maximize button can show "restore"
/// while the window is maximized. A resize arrives for every pixel the window is
/// dragged: the page is only told when something changed (or when `anyway`).
fn tell_window(window: &tauri::Window, anyway: bool) {
    let mode = current_mode(window.app_handle());
    let stand = WindowStand {
        maximized: window.is_maximized().unwrap_or(false),
        fullscreen: window.is_fullscreen().unwrap_or(false),
        mode: if strip_size(&mode).is_some() { mode } else { "normal".into() },
    };
    {
        let mut told = WINDOW_TOLD.lock().unwrap_or_else(|e| e.into_inner());
        if !anyway && told.as_ref() == Some(&stand) {
            return;
        }
        *told = Some(stand.clone());
    }
    let _ = window.app_handle().emit_to("main", "window", stand);
}

/// The pink UI is laid out for a 1480×880 window. Zoom the page (like the browser's
/// Ctrl+wheel) so that whole layout fits the current window: bigger on big screens,
/// smaller when the window is made small. Everything scales together, icons and
/// text included, so nothing gets cut off or squashed. A strip (the mini player,
/// the lyrics strip) has a layout and a size of its own, and scales the same way
/// when it is dragged bigger or smaller.
fn fit_zoom(window: &tauri::Window) {
    let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) else { return };
    if size.width == 0 || size.height == 0 {
        return; // minimized
    }
    let (design, smallest, biggest) = match strip_size(&current_mode(window.app_handle())) {
        Some(strip) => (strip, 0.6, 2.5),
        None => (DESIGN, 0.5, 1.75),
    };
    let logical = size.to_logical::<f64>(scale);
    let zoom = (logical.width / design.0).min(logical.height / design.1).clamp(smallest, biggest);
    let zoom = (zoom * 100.0).round() / 100.0;
    if let Some(w) = window.app_handle().get_webview_window("main") {
        let _ = w.set_zoom(zoom);
    }
}

/// The main window's page is hidden right now (its window is minimized).
static MAIN_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// WebView2 is not told when its window is minimized, so the page thought it was
/// still on screen and kept drawing (11-13 % of a core for a window nobody sees).
/// Hiding the page itself makes `document.hidden` true: the page stops its
/// animations and WebView2 can let go of what it had drawn. Only ever the main
/// window's page: hiding the player's stops the music.
fn set_main_hidden(app: &AppHandle, hidden: bool) {
    if MAIN_HIDDEN.swap(hidden, std::sync::atomic::Ordering::SeqCst) == hidden {
        return;
    }
    let Some(main) = app.get_webview_window("main") else { return };
    let page: &tauri::Webview = main.as_ref();
    if hidden {
        let _ = page.hide();
    } else {
        let _ = page.show();
        // the keyboard goes back to the page (shortcuts work right after a restore)
        let _ = page.set_focus();
    }
}

/// Tauri only sets the small window icon, so the taskbar shows Windows' blank one.
/// Load the big icon from the exe's own icon resource (id 32512, set by tauri-build).
#[cfg(windows)]
fn set_big_icon(window: &WebviewWindow) {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn LoadImageW(inst: *mut c_void, name: *const u16, kind: u32, cx: i32, cy: i32, flags: u32) -> *mut c_void;
        fn SendMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn GetSystemMetrics(index: i32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }
    const WM_SETICON: u32 = 0x0080;
    const IMAGE_ICON: u32 = 1;
    let Ok(hwnd) = window.hwnd() else { return };
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        // (ICON_BIG, SM_CXICON, SM_CYICON), (ICON_SMALL, SM_CXSMICON, SM_CYSMICON)
        for (kind, cx, cy) in [(1usize, 11, 12), (0, 49, 50)] {
            let icon = LoadImageW(module, 32512 as *const u16, IMAGE_ICON, GetSystemMetrics(cx), GetSystemMetrics(cy), 0);
            if !icon.is_null() {
                SendMessageW(hwnd.0, WM_SETICON, kind, icon as isize);
            }
        }
    }
}

#[cfg(not(windows))]
fn set_big_icon(_window: &WebviewWindow) {}

// ---------- auto-update from GitHub Releases ----------

#[derive(serde::Serialize)]
struct UpdateInfo {
    current: String,
    version: String,
    notes: Option<String>,
}

/// Looks at the latest GitHub release; `Some` when a newer signed version exists.
#[tauri::command]
async fn check_update(app: AppHandle) -> CmdResult<Option<UpdateInfo>> {
    use tauri_plugin_updater::UpdaterExt;
    let update = app.updater().map_err(err)?.check().await.map_err(err)?;
    if let Some(u) = &update {
        log_line(&format!("update: {} -> {} available", u.current_version, u.version));
    }
    Ok(update.map(|u| UpdateInfo {
        current: u.current_version.clone(),
        version: u.version.clone(),
        notes: u.body.clone(),
    }))
}

/// Downloads the update (signature checked), installs it and restarts the app.
#[tauri::command]
async fn install_update(app: AppHandle) -> CmdResult<()> {
    use tauri_plugin_updater::UpdaterExt;
    let Some(update) = app.updater().map_err(err)?.check().await.map_err(err)? else {
        return Err("you already have the newest version ♡".into());
    };
    log_line(&format!("update: installing {}", update.version));
    let progress = app.clone();
    let mut done: u64 = 0;
    update
        .download_and_install(
            move |chunk, total| {
                done += chunk as u64;
                let _ = progress.emit("update-progress", (done, total));
            },
            || {},
        )
        .await
        .map_err(err)?;
    app.restart();
}

// ---------- start with Windows ----------

/// Starting with Windows is on by default (asked for at the start); the user can
/// switch it off in the ••• menu. It lives in the registry (HKCU\…\Run), which also
/// replaces the old Startup-folder shortcut of earlier versions.
fn setup_autostart(app: &AppHandle) {
    use tauri_plugin_autostart::ManagerExt;
    // development builds (cargo's target folder) never touch the real autostart entry
    let exe = std::env::current_exe().unwrap_or_default();
    if exe.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target")) {
        return;
    }
    // keep an existing entry pointing at this copy (e.g. after moving or reinstalling)
    if app.autolaunch().is_enabled().unwrap_or(false) {
        let _ = app.autolaunch().enable();
    }
    if let Some(startup) = dirs::data_dir() {
        let old = startup.join(r"Microsoft\Windows\Start Menu\Programs\Startup\Femboy Spotify.lnk");
        if old.exists() && std::fs::remove_file(&old).is_ok() {
            log_line("autostart: removed the old Startup-folder shortcut");
        }
    }
    let marker = auth::data_dir().join("autostart-default-done");
    if !marker.exists() {
        match app.autolaunch().enable() {
            Ok(()) => log_line("autostart: on (default)"),
            Err(e) => log_line(&format!("autostart: could not turn on: {e}")),
        }
        let _ = std::fs::create_dir_all(auth::data_dir());
        let _ = std::fs::write(marker, b"1");
    }
}

#[tauri::command]
fn autostart_get(app: AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn autostart_set(app: AppHandle, on: bool) -> CmdResult<()> {
    use tauri_plugin_autostart::ManagerExt;
    let al = app.autolaunch();
    if on { al.enable() } else { al.disable() }.map_err(err)
}

// ---------- the page's own store ----------
//
// Things the page keeps that are too big for its localStorage (the play log, custom
// CSS, the trash bin...). Plain files in <data dir>/store, one per name; the page can
// only name the files listed here.

const KV_NAMES: [&str; 5] = ["trash", "bookmarks", "ratings", "usercss", "plays"];
/// the play log: one line per play, added at the end and never rewritten by the page
const KV_LOG: &str = "plays";
const KV_MAX_VALUE: usize = 8 * 1024 * 1024;
const KV_MAX_LINE: usize = 2048;
/// plays kept in the log when it is tidied
const KV_MAX_PLAYS: usize = 20_000;
/// the log is only tidied when it is read; until then it takes lines up to this size
const KV_MAX_LOG: u64 = 64 * 1024 * 1024;

/// one at a time: a line added while the log is being tidied would be lost
static KV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// the log is tidied on its first read in a run
static KV_LOG_TIDY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn kv_path(name: &str) -> CmdResult<std::path::PathBuf> {
    if !KV_NAMES.contains(&name) {
        return Err(format!("unknown store name {name}"));
    }
    let file = if name == KV_LOG { format!("{name}.jsonl") } else { format!("{name}.json") };
    Ok(auth::data_dir().join("store").join(file))
}

/// Writes the whole file through a temp file, so a crash never leaves half of it.
/// `kept`: what must not get lost (the ratings, the bin, the custom CSS...) is on
/// the disk before it gets its name, so a power cut does not leave it empty
/// either. The now-playing files go without that: they are written anew with
/// every song.
fn kv_write(path: &std::path::Path, text: &str, kept: bool) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    if kept {
        file.sync_all()?;
    }
    drop(file);
    std::fs::rename(&tmp, path)
}

/// The play log without what nobody needs any more. Lines are JSON objects: a play
/// has a field "t" (and the song's uri in "u"), a song description has "m" (its uri).
/// Keeps the newest `max_plays` plays and, of the descriptions, the newest one per
/// song that a kept play still points at. Anything else is dropped.
fn compact_plays(text: &str, max_plays: usize) -> String {
    use std::collections::{HashMap, HashSet};
    let lines: Vec<(&str, serde_json::Value)> = text
        .lines()
        .filter_map(|l| Some((l, serde_json::from_str::<serde_json::Value>(l).ok().filter(|v| v.is_object())?)))
        .collect();
    let plays = lines.iter().filter(|(_, v)| v.get("t").is_some()).count();
    let mut skip = plays.saturating_sub(max_plays);
    let mut used: HashSet<&str> = HashSet::new();
    let mut last_meta: HashMap<&str, usize> = HashMap::new();
    let mut keep = vec![false; lines.len()];
    for (i, (_, v)) in lines.iter().enumerate() {
        if v.get("t").is_some() {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            keep[i] = true;
            if let Some(u) = v["u"].as_str() {
                used.insert(u);
            }
        } else if let Some(m) = v["m"].as_str() {
            last_meta.insert(m, i);
        }
    }
    for (uri, i) in last_meta {
        keep[i] = used.contains(uri);
    }
    let mut out = String::with_capacity(text.len());
    for (i, (line, _)) in lines.iter().enumerate() {
        if keep[i] {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// What the page stored under `name` (`None`: nothing yet). The play log comes back
/// as its lines.
#[tauri::command(async)]
fn kv_get(name: String) -> CmdResult<Option<String>> {
    let path = kv_path(&name)?;
    let _lock = KV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(err(e)),
    };
    if name == KV_LOG && !KV_LOG_TIDY.swap(true, std::sync::atomic::Ordering::SeqCst) {
        let tidy = compact_plays(&text, KV_MAX_PLAYS);
        if tidy != text {
            // could not write it back: the page still gets the tidy lines
            if let Err(e) = kv_write(&path, &tidy, true) {
                log_line(&format!("store: could not tidy the play log: {e}"));
            }
            return Ok(Some(tidy));
        }
    }
    Ok(Some(text))
}

/// Stores `value` under `name`; an empty value deletes the file. The play log can
/// only be deleted here (it grows through `kv_append`).
#[tauri::command(async)]
fn kv_set(name: String, value: String) -> CmdResult<()> {
    let path = kv_path(&name)?;
    if name == KV_LOG && !value.is_empty() {
        return Err("the play log only takes new lines".into());
    }
    if value.len() > KV_MAX_VALUE {
        return Err(format!("{name} is too big to save"));
    }
    let _lock = KV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if value.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(err(e)),
            _ => Ok(()),
        };
    }
    kv_write(&path, &value, true).map_err(err)
}

/// Adds one line to the play log.
#[tauri::command(async)]
fn kv_append(name: String, line: String) -> CmdResult<()> {
    use std::io::Write;
    if name != KV_LOG {
        return Err(format!("{name} does not take lines"));
    }
    if line.is_empty() || line.len() > KV_MAX_LINE || line.contains(['\n', '\r']) {
        return Err("not a line for the play log".into());
    }
    let path = kv_path(&name)?;
    let _lock = KV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(err)?;
    if f.metadata().map_err(err)?.len() >= KV_MAX_LOG {
        return Err("the play log is full".into());
    }
    f.write_all(format!("{line}\n").as_bytes()).map_err(err)
}

// ---------- backup file, log file ----------

/// the longest backup the page may hand over (its banner picture and custom CSS fit)
const BACKUP_MAX: usize = 8 * 1024 * 1024;

/// Today's date here (year, month, day), for the name of the backup file.
#[cfg(windows)]
fn today() -> (i64, u32, u32) {
    /// Windows' SYSTEMTIME
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    let mut t = SystemTime::default();
    unsafe { GetLocalTime(&mut t) };
    (i64::from(t.year), u32::from(t.month), u32::from(t.day))
}

/// (elsewhere: the date in UTC)
#[cfg(not(windows))]
fn today() -> (i64, u32, u32) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    api::date_of_day((secs / 86_400) as i64)
}

/// Writes the page's backup (see ui/src/backup.rs) as a file into the Documents
/// folder and gives back where it is. The name is made here: the page only hands
/// over the text, and only a text that reads as a backup is written.
#[tauri::command(async)]
fn export_config(json: String) -> CmdResult<String> {
    if json.len() > BACKUP_MAX {
        return Err("the backup is too big to save".into());
    }
    let is_backup = serde_json::from_str::<serde_json::Value>(&json).is_ok_and(|v| v["app"] == "femboy-spotify");
    if !is_backup {
        return Err("that is not a backup".into());
    }
    let (y, m, d) = today();
    let dir = dirs::document_dir().unwrap_or_else(auth::data_dir);
    std::fs::create_dir_all(&dir).map_err(err)?;
    let path = dir.join(format!("femboy-spotify-backup-{y:04}-{m:02}-{d:02}.json"));
    std::fs::write(&path, json).map_err(err)?;
    Ok(path.display().to_string())
}

// ---------- the now-playing file (for OBS and other tools that read a text file) ----------

const NOW_PLAYING_DIR: &str = "Femboy Spotify";
/// "Artist - Title" is one line of text, and the facts next to it a small JSON object
const NOW_PLAYING_MAX_TEXT: usize = 1024;
const NOW_PLAYING_MAX_JSON: usize = 8 * 1024;

/// Is this what the page may write as the now-playing files: one short line, and a
/// small JSON object?
fn now_playing_ok(text: &str, json: &str) -> CmdResult<()> {
    if text.len() > NOW_PLAYING_MAX_TEXT || text.contains(['\n', '\r']) {
        return Err("that is not a line for the now-playing file".into());
    }
    let object = serde_json::from_str::<serde_json::Value>(json).is_ok_and(|v| v.is_object());
    if json.len() > NOW_PLAYING_MAX_JSON || !object {
        return Err("that is not what the now-playing file holds".into());
    }
    Ok(())
}

/// Writes what plays into Documents/Femboy Spotify: now-playing.txt ("Artist - Title")
/// and now-playing.json (title, artist, album, cover, duration_ms, playing), and gives
/// back the folder. The names are made here: the page only hands over the two texts.
/// Each file is swapped in whole, so a program that reads it never sees half a line.
#[tauri::command(async)]
fn now_playing_write(text: String, json: String) -> CmdResult<String> {
    now_playing_ok(&text, &json)?;
    let dir = now_playing_dir();
    // (one at a time: two songs in quick succession share the temp file's name)
    let _lock = KV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    kv_write(&dir.join("now-playing.txt"), &text, false).map_err(err)?;
    kv_write(&dir.join("now-playing.json"), &json, false).map_err(err)?;
    Ok(dir.display().to_string())
}

fn now_playing_dir() -> std::path::PathBuf {
    dirs::document_dir().unwrap_or_else(auth::data_dir).join(NOW_PLAYING_DIR)
}

/// What the now-playing JSON holds once nothing plays any more. `None`: it says
/// so already, or it is not one of these files (nothing is written then).
fn now_playing_idle(json: &str) -> Option<&'static str> {
    let facts: serde_json::Value = serde_json::from_str(json).ok()?;
    (facts["playing"] == true).then_some(r#"{"playing":false}"#)
}

/// The app closes: files that still say a song is playing say that nothing is (an
/// empty line, and "playing": false), or a tool that reads them would show that
/// song for ever. Only files that are there are written: who never switched the
/// extension on gets none.
fn now_playing_stopped() {
    let dir = now_playing_dir();
    let _lock = KV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(json) = std::fs::read_to_string(dir.join("now-playing.json")) else { return };
    if let Some(idle) = now_playing_idle(&json) {
        let _ = kv_write(&dir.join("now-playing.txt"), "", false);
        let _ = kv_write(&dir.join("now-playing.json"), idle, false);
    }
}

/// Shows the log file in Explorer, selected (to attach it to a bug report). Async:
/// starting Explorer takes a moment, and the window's own thread must not wait.
#[tauri::command(async)]
fn reveal_log() -> CmdResult<()> {
    let path = auth::log_path();
    if !path.exists() {
        return Err("there is no log file yet".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // (not waited for: Explorer answers through a window, not an exit code)
        std::process::Command::new("explorer.exe").arg("/select,").arg(&path).creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ()).map_err(err)
    }
    #[cfg(not(windows))]
    {
        Err("only on Windows".into())
    }
}

/// Tells Windows which app this process is. The installer's Start-menu shortcut carries
/// the same AppUserModelID, so the taskbar ties our window to it and shows its icon
/// (otherwise Explorer may keep a stale blank icon for the exe path after an update).
#[cfg(windows)]
fn set_app_id() {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(id: *const u16) -> i32;
    }
    let id: Vec<u16> = "dev.scarakazuha.femboyspotify".encode_utf16().chain([0]).collect();
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

#[cfg(not(windows))]
fn set_app_id() {}

// ---------- the Discord status ----------

/// This app as Discord knows it (the application "Femboy Spotify" in the owner's
/// Discord developer portal). It is public by nature: Discord shows it to everybody
/// who sees the status; it is no secret and gives no access to anything.
const DISCORD_APP_ID: &str = "1577059510177104042";

/// The app's mascot for the status (the owner's drawing on a pink square, kept in
/// this repository: docs/discord/buddy.png). Discord fetches it by this address.
const DISCORD_BUDDY: &str = "https://raw.githubusercontent.com/ScaraKazuha/femboy-spotify/main/docs/discord/buddy.png";

/// The song for the Discord status (the extension "Discord status"): what the
/// profile shows, and when the song started and ends (ms since 1970).
#[derive(serde::Deserialize)]
struct DiscordSong {
    title: String,
    artist: String,
    album: String,
    image: Option<String>,
    start: f64,
    end: f64,
}

/// The open line to the Discord app on this computer (its local pipe), once there is one.
static DISCORD: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

/// Sends one message over Discord's pipe and reads its answer. A message is a small
/// header (what kind, how long: two u32, little endian) and JSON.
fn discord_frame(pipe: &mut std::fs::File, kind: u32, body: &serde_json::Value) -> std::io::Result<serde_json::Value> {
    use std::io::{Read, Write};
    let data = body.to_string().into_bytes();
    let mut out = Vec::with_capacity(8 + data.len());
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    pipe.write_all(&out)?;
    pipe.flush()?;
    let mut head = [0u8; 8];
    pipe.read_exact(&mut head)?;
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len > 1 << 20 {
        return Err(std::io::Error::other("Discord's answer is too long"));
    }
    let mut answer = vec![0u8; len];
    pipe.read_exact(&mut answer)?;
    Ok(serde_json::from_slice(&answer).unwrap_or(serde_json::Value::Null))
}

/// Finds the Discord app (it listens on one of ten pipes) and says hello.
#[cfg(windows)]
fn discord_connect() -> Option<std::fs::File> {
    (0..10).find_map(|n| {
        let mut pipe = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")).ok()?;
        discord_frame(&mut pipe, 0, &serde_json::json!({ "v": 1, "client_id": DISCORD_APP_ID })).ok()?;
        Some(pipe)
    })
}

#[cfg(not(windows))]
fn discord_connect() -> Option<std::fs::File> {
    None
}

/// A text as Discord takes it: 2 to 128 characters (a shorter one gets a note sign).
fn discord_text(text: &str) -> String {
    let text: String = text.trim().chars().take(128).collect();
    if text.chars().count() < 2 { format!("♪ {text}") } else { text }
}

/// Shows the song on the user's Discord profile, or takes the status away (`None`).
fn discord_set(song: Option<&DiscordSong>) -> Result<(), String> {
    let activity = song.map(|s| {
        let mut a = serde_json::json!({
            // (2: "Listening to Femboy Spotify")
            "type": 2,
            "details": discord_text(&s.title),
            "state": discord_text(&s.artist),
            "timestamps": { "start": s.start.round() as i64, "end": s.end.round() as i64 },
            "instance": false,
        });
        // the cover, by its address at Spotify (https only, and no longer than Discord
        // takes), with the app's mascot as the small picture in its corner; a song
        // without a cover shows the mascot alone
        a["assets"] = match s.image.as_ref().filter(|u| u.starts_with("https://") && u.len() <= 256) {
            Some(cover) => serde_json::json!({ "large_image": cover, "large_text": discord_text(&s.album), "small_image": DISCORD_BUDDY, "small_text": "Femboy Spotify" }),
            None => serde_json::json!({ "large_image": DISCORD_BUDDY, "large_text": "Femboy Spotify" }),
        };
        a
    });
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0).to_string();
    let message = serde_json::json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": activity }, "nonce": nonce });
    // (one message at a time: while one waits for Discord's answer, a newer one gives up)
    let mut line = DISCORD.try_lock().map_err(|_| "Discord is still busy with the last status".to_string())?;
    for _ in 0..2 {
        if line.is_none() {
            *line = discord_connect();
        }
        let Some(pipe) = line.as_mut() else { return Err("Discord is not running on this computer".into()) };
        match discord_frame(pipe, 1, &message) {
            Ok(answer) if answer["evt"] == "ERROR" => {
                return Err(format!("Discord did not take the status: {}", answer["data"]["message"].as_str().unwrap_or("no reason given")));
            }
            Ok(_) => return Ok(()),
            // (Discord was closed or started again since: once more, on a new line)
            Err(_) => *line = None,
        }
    }
    Err("Discord did not answer".into())
}

/// The extension "Discord status": the song that plays (or `None`: nothing plays,
/// or the switch is off) goes to the Discord app on this computer.
#[tauri::command]
async fn discord_presence(song: Option<DiscordSong>) -> CmdResult<()> {
    tokio::task::spawn_blocking(move || discord_set(song.as_ref())).await.map_err(|e| e.to_string())?
}

// ---------- global hotkeys ----------

/// A key that works while another program is in front (the extension "Global
/// hotkeys"): the shortcut action it is for (ui/src/keys.rs), the modifiers, and
/// the key as a `KeyboardEvent.code` ("KeyP", "Space", "ArrowLeft"...).
#[derive(serde::Deserialize)]
struct GlobalKey {
    id: String,
    ctrl: bool,
    alt: bool,
    shift: bool,
    code: String,
}

/// The global keys Windows gave us: (the shortcut's id, the action it is for).
static GLOBAL_KEYS: std::sync::Mutex<Vec<(u32, String)>> = std::sync::Mutex::new(Vec::new());

/// The page says how the buttons on the window's taskbar preview stand: music plays
/// or not, and the tips of previous, play, pause and next in its language (taskbar.rs).
#[tauri::command]
fn taskbar_state(app: AppHandle, playing: bool, tips: Vec<String>) {
    #[cfg(windows)]
    taskbar::state(&app, playing, tips);
    #[cfg(not(windows))]
    let _ = (app, playing, tips);
}

/// Registers exactly these global hotkeys with Windows (none: all are let go).
/// Answers with the actions that got no key at all, because another program holds
/// every key they asked for.
#[tauri::command]
fn global_keys(app: tauri::AppHandle, keys: Vec<GlobalKey>) -> Vec<String> {
    use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};
    let windows = app.global_shortcut();
    let _ = windows.unregister_all();
    let mut held = Vec::new();
    for k in &keys {
        // (never a key without Ctrl or Alt: it would be taken from every program)
        let Ok(code) = k.code.parse::<Code>() else { continue };
        if !(k.ctrl || k.alt) {
            continue;
        }
        let mut mods = Modifiers::empty();
        mods.set(Modifiers::CONTROL, k.ctrl);
        mods.set(Modifiers::ALT, k.alt);
        mods.set(Modifiers::SHIFT, k.shift);
        let shortcut = Shortcut::new(Some(mods), code);
        let id = shortcut.id();
        if windows.register(shortcut).is_ok() {
            held.push((id, k.id.clone()));
        }
    }
    let mut taken: Vec<String> = Vec::new();
    for k in &keys {
        if !held.iter().any(|(_, a)| *a == k.id) && !taken.contains(&k.id) {
            taken.push(k.id.clone());
        }
    }
    if let Ok(mut now) = GLOBAL_KEYS.lock() {
        *now = held;
    }
    taken
}

fn main() {
    set_app_id();
    auth::init_runtime();
    auth::init_file_log();
    log_line(concat!("femboy spotify ", env!("CARGO_PKG_VERSION"), " started"));
    // before any webview starts: they lock the cookies file
    femboy_spotify::webplayer::take_sign_in();
    tauri::Builder::default()
        // a second launch (autostart + a click, say) just brings this window up
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.unminimize();
                let _ = main.show();
                let _ = main.set_focus();
                set_main_hidden(app, false);
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        // global hotkeys: none is registered until the page asks (global_keys); a
        // press is passed to the page as the name of a shortcut action
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        return;
                    }
                    let action = GLOBAL_KEYS.lock().ok().and_then(|held| held.iter().find(|(id, _)| *id == shortcut.id()).map(|(_, a)| a.clone()));
                    if let Some(action) = action {
                        let _ = app.emit_to("main", "global-key", action);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .manage(AppState::default())
        .setup(|app| {
            if let Some(main) = app.get_webview_window("main") {
                set_big_icon(&main);
                // (previous, play / pause, next on the window's preview in the taskbar)
                #[cfg(windows)]
                taskbar::setup(&main);
                fit_zoom(&main.as_ref().window());
            }
            setup_autostart(app.handle());
            // load the built-in player in the background right away
            if let Err(e) = player_window(app.handle()) {
                log_line(&format!("player: couldn't create window: {e}"));
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                match event {
                    // minimizing and restoring both arrive as a resize; the page is
                    // shown again before it is zoomed to the window
                    WindowEvent::Resized(_) => {
                        set_main_hidden(window.app_handle(), window.is_minimized().unwrap_or(false));
                        fit_zoom(window);
                        // maximizing and restoring arrive as a resize too
                        tell_window(window, false);
                    }
                    WindowEvent::ScaleFactorChanged { .. } => fit_zoom(window),
                    // some ways back from the taskbar bring no resize
                    WindowEvent::Focused(true) => set_main_hidden(window.app_handle(), false),
                    _ => {}
                }
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == PLAYER {
                    // closing the sign-in window only hides it; the player lives on.
                    // A sign-in waiting on it is cancelled.
                    api.prevent_close();
                    let _ = window.hide();
                    let _ = window.set_skip_taskbar(true);
                    let state = window.app_handle().state::<AppState>();
                    if let Some((_, tx)) = state.login_wait.lock().unwrap().take() {
                        let _ = tx.send(Err("sign-in window was closed".into()));
                    }
                } else {
                    // the hidden player would keep the app alive otherwise. Unload it
                    // first so it leaves Spotify Connect instead of lingering as a dead
                    // "active" device that swallows the next play command.
                    api.prevent_close();
                    // the page gets a moment to save what it holds (the wait below)
                    let _ = window.app_handle().emit_to("main", "closing", ());
                    let _ = window.hide();
                    let app = window.app_handle().clone();
                    if let Some(player) = app.get_webview_window(PLAYER) {
                        let _ = player.navigate("about:blank".parse().unwrap());
                    }
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(700));
                        // the song that was playing is being sent to ListenBrainz:
                        // it gets a moment more to arrive
                        wait_for_scrobbles(SCROBBLE_WAIT);
                        // (after the page's last write: nothing plays here any more)
                        now_playing_stopped();
                        app.exit(0);
                    });
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            spotify_home,
            player_volume,
            player_status,
            player_login,
            init,
            login,
            log_file,
            logout,
            me,
            liked,
            playlists,
            playlist_index,
            playlist_tracks,
            search,
            track_info,
            track_details,
            new_releases,
            scrobble_token_set,
            scrobble_token_present,
            scrobble_submit,
            save_track,
            set_saved,
            artist_page,
            album_page,
            song_radio,
            playlist_add,
            playlist_add_many,
            playlist_remove,
            playlist_duplicates,
            playlist_dedupe,
            playlist_copy,
            add_to_queue,
            play_next,
            queue_remove,
            recent_spotify,
            card_info,
            search_all,
            collection_set,
            set_followed,
            playlist_create,
            playlist_rename,
            playlist_unfollow,
            clear_queue,
            dj_switch,
            local_spotify,
            autostart_get,
            autostart_set,
            tracks_info,
            lyrics,
            lyrics_lrclib,
            remote_state,
            refresh_devices,
            play,
            play_dj,
            control,
            seek,
            set_option,
            set_volume,
            transfer,
            check_update,
            install_update,
            kv_get,
            kv_set,
            kv_append,
            export_config,
            now_playing_write,
            reveal_log,
            window_mode,
            global_keys,
            taskbar_state,
            discord_presence,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start femboy spotify");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names the page sends for a global hotkey's key (ui/src/keys.rs `code_of`)
    /// are names the hotkey plugin knows: the keys the app comes with, and one of
    /// every other kind a user can choose.
    #[test]
    fn global_key_names_are_known() {
        use tauri_plugin_global_shortcut::Code;
        for name in [
            "Space", "KeyP", "KeyL", "ArrowRight", "ArrowLeft", "ArrowUp", "ArrowDown", "Digit7", "F9", "BracketLeft", "BracketRight", "Slash", "Backslash",
            "Comma", "Period", "Minus", "Equal", "Semicolon", "Quote", "Backquote", "Tab", "Enter", "PageUp", "PageDown", "Home", "End",
        ] {
            assert!(name.parse::<Code>().is_ok(), "{name}");
        }
    }

    #[test]
    fn store_names_are_a_fixed_list() {
        assert!(kv_path("trash").unwrap().ends_with("store/trash.json"));
        assert!(kv_path("plays").unwrap().ends_with("store/plays.jsonl"));
        assert!(kv_path("x").is_err());
        assert!(kv_path("../credentials/credentials").is_err());
    }

    #[test]
    fn play_log_keeps_the_newest_plays_and_their_songs() {
        let log = [
            r#"{"m":"a","n":"old name"}"#,
            r#"{"t":1,"u":"a","ms":1000}"#,
            "not json",
            r#"{"m":"b","n":"b"}"#,
            r#"{"t":2,"u":"b","ms":1000}"#,
            r#"{"m":"a","n":"new name"}"#,
            r#"{"t":3,"u":"a","ms":1000}"#,
            r#"{"m":"c","n":"never played"}"#,
            r#"["t"]"#,
        ]
        .join("\n");
        // everything fits: only the broken lines, the older description of "a" and the unused one go
        let all = compact_plays(&log, 10);
        assert_eq!(all.lines().count(), 5);
        assert!(all.contains("new name") && !all.contains("old name") && !all.contains("never played"));
        // room for two plays: the oldest one goes; "b" and "a" are still pointed at
        let two = compact_plays(&log, 2);
        assert_eq!(two.lines().filter(|l| l.contains("\"t\"")).count(), 2);
        assert!(!two.contains(r#""t":1"#) && two.contains("new name") && two.contains(r#""m":"b""#));
        // room for one: the description of "b" has nothing pointing at it any more
        let one = compact_plays(&log, 1);
        assert_eq!(one, format!("{}\n{}\n", r#"{"m":"a","n":"new name"}"#, r#"{"t":3,"u":"a","ms":1000}"#));
        // a tidy log stays as it is
        assert_eq!(compact_plays(&one, 10), one);
    }

    #[test]
    fn days_become_dates() {
        use api::date_of_day;
        assert_eq!(date_of_day(0), (1970, 1, 1));
        assert_eq!(date_of_day(59), (1970, 3, 1));
        // a leap day, the day after it, and the last day of a year
        assert_eq!(date_of_day(19_782), (2024, 2, 29));
        assert_eq!(date_of_day(19_783), (2024, 3, 1));
        assert_eq!(date_of_day(20_453), (2025, 12, 31));
        let (y, m, d) = today();
        assert!(y >= 2025 && (1..=12).contains(&m) && (1..=31).contains(&d));
    }

    #[test]
    fn the_now_playing_file_takes_a_line_and_an_object() {
        assert!(now_playing_ok("pastel kid - strawberry milk", r#"{"title":"strawberry milk","playing":true}"#).is_ok());
        assert!(now_playing_ok("", "{}").is_ok());
        assert!(now_playing_ok("two\nlines", "{}").is_err());
        assert!(now_playing_ok(&"x".repeat(NOW_PLAYING_MAX_TEXT + 1), "{}").is_err());
        assert!(now_playing_ok("a - b", "[1]").is_err());
        assert!(now_playing_ok("a - b", "not json").is_err());
        assert!(now_playing_ok("a - b", &format!(r#"{{"title":"{}"}}"#, "x".repeat(NOW_PLAYING_MAX_JSON))).is_err());
    }

    #[test]
    fn the_now_playing_file_stops_playing_when_the_app_closes() {
        // a song that was playing: the files are written once more, and as the page may write them
        let idle = now_playing_idle(r#"{"title":"strawberry milk","playing":true}"#).unwrap();
        assert!(now_playing_ok("", idle).is_ok());
        assert_eq!(now_playing_idle(idle), None);
        // paused, or not one of these files: left as they are
        assert_eq!(now_playing_idle(r#"{"title":"strawberry milk","playing":false}"#), None);
        assert_eq!(now_playing_idle("{}"), None);
        assert_eq!(now_playing_idle("not json"), None);
    }

    #[test]
    fn a_stored_file_is_swapped_in_whole() {
        let dir = std::env::temp_dir().join(format!("femboy-spotify-test-{}", std::process::id()));
        let path = dir.join("store").join("ratings.json");
        for (text, kept) in [("first", true), ("second, and longer", false), ("3", true)] {
            kv_write(&path, text, kept).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
            assert!(!path.with_extension("tmp").exists());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_strip_goes_to_the_corner_of_the_work_area() {
        assert_eq!((strip_size("mini"), strip_size("lyrics")), (Some(MINI), Some(LYRICS)));
        assert_eq!((strip_size("normal"), strip_size(""), strip_size("huge")), (None, None, None));
        // a 1920x1040 work area (the taskbar took 40) at 100 %: 24 px from its edges
        assert_eq!(strip_position((0, 0), (1920, 1040), MINI, STRIP_MARGIN), (1436, 892));
        // a second screen to the left, at 150 %: sizes and margin are 1.5 times as many pixels
        assert_eq!(strip_position((-2560, 0), (2560, 1400), (MINI.0 * 1.5, MINI.1 * 1.5), STRIP_MARGIN * 1.5), (-726, 1178));
        // a work area smaller than the strip: the strip starts at its corner
        assert_eq!(strip_position((100, 50), (300, 100), LYRICS, STRIP_MARGIN), (100, 50));
        // a strip is never bigger than the smallest the usual window can be
        assert!(MINI.0 < WINDOW_MIN.0 && LYRICS.0 < WINDOW_MIN.0 && STRIP_MIN.0 <= MINI.0 && STRIP_MIN.1 <= MINI.1);
    }

    #[test]
    fn only_a_backup_is_written_as_one() {
        assert!(export_config("hello".into()).is_err());
        assert!(export_config(r#"{ "app": "something else" }"#.into()).is_err());
        assert!(export_config("x".repeat(BACKUP_MAX + 1)).is_err());
    }
}
