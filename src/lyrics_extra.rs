//! Lyrics from outside Spotify: LRCLIB (lrclib.net), a free collection of lyrics
//! that anyone can ask without an account.
//!
//! It is asked only when the user switched the "Find missing lyrics on LRCLIB"
//! extension on and Spotify has no lyrics for the song. The song's title, artist,
//! album and length go to that site, and nothing else: no login, no cookie, and the
//! program names itself only as "femboy-spotify".

use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use serde_json::Value;

use crate::api::{LyricLine, LyricsData, encode_query};

const TIMEOUT: Duration = Duration::from_secs(6);
/// The longest answer that is read (lyrics are a few KB).
const MAX_ANSWER: usize = 512 * 1024;
/// The most lines taken from one answer.
const MAX_LINES: usize = 2000;
/// The longest title, artist or album that is sent, in characters.
const MAX_FIELD: usize = 200;

fn short(text: &str) -> String {
    text.trim().chars().filter(|c| !c.is_control()).take(MAX_FIELD).collect()
}

/// Asks LRCLIB for the lyrics of one song. `None`: it has none for it (or the song
/// has no title or artist to ask with).
pub async fn lrclib(title: &str, artist: &str, album: &str, duration_s: u32) -> Result<Option<LyricsData>> {
    let (title, artist, album) = (short(title), short(artist), short(album));
    if title.is_empty() || artist.is_empty() {
        return Ok(None);
    }
    let url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}&album_name={}&duration={duration_s}",
        encode_query(&title),
        encode_query(&artist),
        encode_query(&album),
    );
    let client = reqwest::Client::builder()
        .user_agent("femboy-spotify")
        .timeout(TIMEOUT)
        // the question goes to lrclib.net and nowhere it might point to
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    // (the address has the song's name in it: errors are worded without it, they go to the log)
    let mut resp = client.get(&url).send().await.map_err(|e| anyhow!("could not reach lrclib.net: {}", e.without_url()))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        bail!("lrclib.net answered {}", resp.status());
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| anyhow!("lrclib.net: {}", e.without_url()))? {
        if body.len() + chunk.len() > MAX_ANSWER {
            bail!("lrclib.net sent more than lyrics take");
        }
        body.extend_from_slice(&chunk);
    }
    let answer: Value = serde_json::from_slice(&body).map_err(|_| anyhow!("lrclib.net sent something that is not JSON"))?;
    Ok(from_answer(&answer))
}

/// The lyrics in LRCLIB's answer: the time-synced ones when it has them, else the
/// plain text. `None` when it has neither (an instrumental, say).
fn from_answer(v: &Value) -> Option<LyricsData> {
    let synced = parse_lrc(v["syncedLyrics"].as_str().unwrap_or(""));
    let (lines, synced) = if synced.is_empty() { (plain_lines(v["plainLyrics"].as_str().unwrap_or("")), false) } else { (synced, true) };
    if lines.is_empty() {
        return None;
    }
    Some(LyricsData { lines, synced, provider: "LRCLIB".into(), ..Default::default() })
}

/// Lyrics without times: one line of text each, the empty ones left out.
fn plain_lines(text: &str) -> Vec<LyricLine> {
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.take(MAX_LINES).map(|l| LyricLine { start_ms: 0, words: l.to_string() }).collect()
}

/// Reads lyrics in the LRC format: "[mm:ss.xx] words" on every line. A line may
/// carry several times (a chorus that comes back). Lines with no words (a pause)
/// and tags like "[ar: someone]" are left out. The lines come back in the order
/// they are sung.
pub fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while let Some((ms, after)) = time_tag(rest) {
            times.push(ms);
            rest = after.trim_start();
        }
        if times.is_empty() || rest.is_empty() || rest == "♪" {
            continue;
        }
        lines.extend(times.into_iter().map(|start_ms| LyricLine { start_ms, words: rest.to_string() }));
        if lines.len() >= MAX_LINES {
            break;
        }
    }
    lines.sort_by_key(|l| l.start_ms);
    lines.truncate(MAX_LINES);
    lines
}

/// "[mm:ss.xx]" at the start of `s`: its time in ms, and what comes after it.
/// (Also read: no fraction at all, one to three digits of it, and ':' in place of the '.'.)
fn time_tag(s: &str) -> Option<(u64, &str)> {
    let inside = s.strip_prefix('[')?;
    let (tag, after) = inside.split_once(']')?;
    let digits = |t: &str, max: usize| (!t.is_empty() && t.len() <= max && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse::<u64>().ok()).flatten();
    let (min, sec) = tag.split_once(':')?;
    let (sec, frac) = sec.split_once(['.', ':']).unwrap_or((sec, "0"));
    let (min, sec) = (digits(min, 3)?, digits(sec, 2).filter(|s| *s < 60)?);
    // ".5" is half a second, ".50" and ".500" too
    let ms = digits(frac, 3)? * [100, 10, 1][frac.len() - 1];
    Some((min * 60_000 + sec * 1000 + ms, after))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(start_ms: u64, words: &str) -> LyricLine {
        LyricLine { start_ms, words: words.into() }
    }

    #[test]
    fn lrc_lines_are_read_with_their_times() {
        let text = "[ar: someone]\n[00:12.34] first line\n[01:02.5]second\n[00:03]  no fraction  \n[10:00.123] three digits\n";
        assert_eq!(
            parse_lrc(text),
            vec![line(3000, "no fraction"), line(12340, "first line"), line(62500, "second"), line(600_123, "three digits")]
        );
    }

    #[test]
    fn lrc_pauses_tags_and_junk_are_left_out() {
        let text = "[00:01.00]\n[00:02.00] ♪\n[length: 03:10]\nno time at all\n[00:99.00] bad seconds\n[xx:10.00] bad minutes\n[00:05.00 never closed\n\n[00:07.00] kept";
        assert_eq!(parse_lrc(text), vec![line(7000, "kept")]);
        assert!(parse_lrc("").is_empty());
    }

    #[test]
    fn lrc_line_with_several_times_is_sung_several_times() {
        let text = "[00:30.00][00:10.00] la la\n[00:20.00] in between";
        assert_eq!(parse_lrc(text), vec![line(10_000, "la la"), line(20_000, "in between"), line(30_000, "la la")]);
        // words that start with a bracket of their own stay as they are
        assert_eq!(parse_lrc("[00:01.00] [chorus] hey"), vec![line(1000, "[chorus] hey")]);
    }

    #[test]
    fn the_synced_lyrics_of_an_answer_come_first() {
        let both = json!({ "plainLyrics": "one\ntwo", "syncedLyrics": "[00:01.00] one\n[00:02.00] two" });
        let got = from_answer(&both).unwrap();
        assert!(got.synced && got.provider == "LRCLIB" && got.bg.is_none());
        assert_eq!(got.lines, vec![line(1000, "one"), line(2000, "two")]);

        let plain = json!({ "plainLyrics": "one\n\n  two  \n", "syncedLyrics": null });
        let got = from_answer(&plain).unwrap();
        assert!(!got.synced);
        assert_eq!(got.lines, vec![line(0, "one"), line(0, "two")]);

        assert!(from_answer(&json!({ "instrumental": true, "plainLyrics": null, "syncedLyrics": null })).is_none());
        assert!(from_answer(&json!({ "code": 404, "name": "TrackNotFound" })).is_none());
        assert!(from_answer(&json!("not an object")).is_none());
    }

    #[test]
    fn what_is_sent_is_short_and_one_line() {
        assert_eq!(short("  pink\nsky\t "), "pinksky");
        assert_eq!(short(&"a".repeat(500)).len(), MAX_FIELD);
    }
}
