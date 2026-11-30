//! Scrobbling to ListenBrainz (listenbrainz.org): every finished song is sent to
//! the account whose user token is saved here.
//!
//! Only while the user switched the "Scrobble to ListenBrainz" extension on and
//! saved a token. What goes to that site: the song's artist, title, album and
//! length, when it was played, and the token. Nothing about the Spotify account.
//!
//! The token is a file next to the login (listenbrainz.token). The page hands it
//! over once and never gets it back: it can only ask whether one is saved.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};

const SUBMIT_URL: &str = "https://api.listenbrainz.org/1/submit-listens";
const TIMEOUT: Duration = Duration::from_secs(8);
/// The longest title, artist or album that is sent, in characters.
const MAX_FIELD: usize = 200;
/// A token is 36 characters (letters, digits and dashes); nothing longer is one.
const MAX_TOKEN: usize = 100;

fn token_path() -> PathBuf {
    crate::auth::data_dir().join("listenbrainz.token")
}

/// Is this what a ListenBrainz token looks like? (It goes into a request header:
/// nothing but letters, digits and dashes may be in it.)
fn token_ok(token: &str) -> bool {
    (8..=MAX_TOKEN).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Saves the token; an empty one deletes the file.
pub fn token_set(token: &str) -> Result<()> {
    let token = token.trim();
    let path = token_path();
    if token.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    if !token_ok(token) {
        bail!("that does not look like a ListenBrainz token (letters, digits and dashes)");
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, token)?;
    Ok(())
}

/// The saved token (`None`: none, or a file that does not hold one).
fn token() -> Option<String> {
    let text = std::fs::read_to_string(token_path()).ok()?;
    let text = text.trim();
    token_ok(text).then(|| text.to_string())
}

pub fn token_present() -> bool {
    token().is_some()
}

fn short(text: &str) -> String {
    text.trim().chars().filter(|c| !c.is_control()).take(MAX_FIELD).collect()
}

/// What is sent for one song: a "single" listen. `None` when the song has no
/// artist or no title (ListenBrainz takes neither).
fn listen(artist: &str, title: &str, album: &str, duration_ms: u64, listened_at: i64) -> Option<Value> {
    let (artist, title, album) = (short(artist), short(title), short(album));
    if artist.is_empty() || title.is_empty() {
        return None;
    }
    let mut meta = json!({
        "artist_name": artist,
        "track_name": title,
        "additional_info": { "media_player": "Femboy Spotify", "submission_client": "Femboy Spotify", "music_service": "spotify.com" },
    });
    if !album.is_empty() {
        meta["release_name"] = json!(album);
    }
    if duration_ms > 0 {
        meta["additional_info"]["duration_ms"] = json!(duration_ms);
    }
    Some(json!({ "listen_type": "single", "payload": [{ "listened_at": listened_at, "track_metadata": meta }] }))
}

/// Sends one finished song. `listened_at`: when it started, in seconds since 1970.
pub async fn submit(artist: &str, title: &str, album: &str, duration_ms: u64, listened_at: i64) -> Result<()> {
    let Some(token) = token() else { bail!("no ListenBrainz token is saved yet") };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    // (a time that is no time, or one from the future, is not sent)
    if listened_at < 1_000_000_000 || listened_at > now + 600 {
        bail!("that is not a time a song was played at");
    }
    let Some(body) = listen(artist, title, album, duration_ms, listened_at) else { return Ok(()) };
    let client = reqwest::Client::builder()
        .user_agent("femboy-spotify")
        .timeout(TIMEOUT)
        // the listen (and the token) goes to listenbrainz.org and nowhere it might point to
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let resp = client
        .post(SUBMIT_URL)
        .header(reqwest::header::AUTHORIZATION, format!("Token {token}"))
        .json(&body)
        .send()
        .await
        .map_err(|e| anyhow!("could not reach listenbrainz.org: {}", e.without_url()))?;
    match resp.status() {
        s if s.is_success() => Ok(()),
        reqwest::StatusCode::UNAUTHORIZED => Err(anyhow!("listenbrainz.org does not know the saved token")),
        s => Err(anyhow!("listenbrainz.org answered {s}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_letters_digits_and_dashes() {
        assert!(token_ok("6c3f1a2b-9d4e-4f70-8a1b-2c3d4e5f6a7b"));
        assert!(!token_ok(""));
        assert!(!token_ok("short"));
        assert!(!token_ok("has a space in it and is long"));
        assert!(!token_ok("line\r\nbreak-in-a-header-0000"));
        assert!(!token_ok(&"a".repeat(MAX_TOKEN + 1)));
    }

    #[test]
    fn a_listen_says_the_song_and_when() {
        let v = listen("  pastel kid ", "strawberry\nmilk", "cute album vol. 1", 184_000, 1_790_000_000).unwrap();
        assert_eq!(v["listen_type"], "single");
        let l = &v["payload"][0];
        assert_eq!(l["listened_at"], 1_790_000_000i64);
        let m = &l["track_metadata"];
        assert_eq!((m["artist_name"].as_str(), m["track_name"].as_str(), m["release_name"].as_str()), (Some("pastel kid"), Some("strawberrymilk"), Some("cute album vol. 1")));
        assert_eq!(m["additional_info"]["duration_ms"], 184_000);
        // no album, no length: left out, not sent empty
        let v = listen("a", "b", "", 0, 1_790_000_000).unwrap();
        let m = &v["payload"][0]["track_metadata"];
        assert!(m.get("release_name").is_none() && m["additional_info"].get("duration_ms").is_none());
        // a song without an artist or a title is not sent at all
        assert!(listen("", "b", "c", 1, 1_790_000_000).is_none());
        assert!(listen("a", " ", "c", 1, 1_790_000_000).is_none());
        assert_eq!(short(&"x".repeat(500)).len(), MAX_FIELD);
    }
}
