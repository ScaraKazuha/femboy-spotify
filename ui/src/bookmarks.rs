//! Bookmarks (Spicetify's bookmark extension): pages, songs and moments in a song
//! to come back to, and the page that lists them.
//!
//! They are in the state (`bookmarks`) and in the app's store under the name
//! "bookmarks".

use std::cell::Cell;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::app;
use crate::bridge::invoke;
use crate::icons::icon;
use crate::menu;
use crate::prefs;
use crate::state::{State, View, st};
use crate::types::{Card, Track, TrackItem, item};
use crate::util::*;
use crate::views::{card_html2, empty_html, section_head};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bookmark {
    /// page | track | moment
    pub kind: String,
    pub uri: String,
    pub title: String,
    pub sub: String,
    pub image: Option<String>,
    /// a moment: where in the song (ms)
    pub pos_ms: f64,
    /// when it was made (ms since 1970); also the name its buttons know it by
    pub at: f64,
}

/// How many bookmarks are kept.
const MAX: usize = 500;
/// What Liked Songs is called as a bookmarked page (app::open_card opens it).
const LIKED_URI: &str = "spotify:collection";
const OFF: &str = "bookmarks are switched off: their switch is on the Extensions tab";

thread_local! {
    /// the stored bookmarks: 0 = not asked for, 1 = on their way, 2 = here
    static LOADED: Cell<u8> = const { Cell::new(0) };
    /// one was made before the stored ones arrived: they are saved once they are here
    static UNSAVED: Cell<bool> = const { Cell::new(false) };
}

/// Reads the stored bookmarks, once (at start, or when the extension is switched on).
pub fn load() {
    if LOADED.with(|l| l.get()) != 0 {
        return;
    }
    LOADED.with(|l| l.set(1));
    spawn(async {
        match prefs::kv_load::<Vec<Bookmark>>("bookmarks").await {
            Ok(mut stored) => {
                st(|s| {
                    // (one made in the moment before they arrived stays, after them)
                    stored.append(&mut s.bookmarks);
                    s.bookmarks = tidy(stored);
                });
                LOADED.with(|l| l.set(2));
                if UNSAVED.with(|u| u.replace(false)) {
                    save();
                }
                redraw();
            }
            Err(e) => {
                // nothing is saved over bookmarks that could not be read
                LOADED.with(|l| l.set(0));
                toast(format!("couldn't read the bookmarks: {e}"));
            }
        }
    });
}

/// The bookmarks of a stored list that can be shown and opened (the file may have
/// been written by hand, or by an older version): the ones of a kind this app
/// knows that have a uri, at most `MAX`, and each with a time of its own, because
/// that is the name its buttons know it by.
fn tidy(mut list: Vec<Bookmark>) -> Vec<Bookmark> {
    list.retain(|b| matches!(b.kind.as_str(), "page" | "track" | "moment") && b.uri.starts_with("spotify:"));
    list.truncate(MAX);
    for i in 0..list.len() {
        let mut at = list[i].at.max(0.0).floor();
        while list[..i].iter().any(|x| x.at == at) {
            at += 1.0;
        }
        list[i].at = at;
        list[i].pos_ms = list[i].pos_ms.max(0.0);
    }
    list
}

fn save() {
    let loaded = LOADED.with(|l| l.get());
    if loaded != 2 {
        UNSAVED.with(|u| u.set(true));
        // (the stored ones could not be read before: it is tried again, and what was
        // changed meanwhile is saved together with them once they are here)
        if loaded == 0 {
            load();
        }
        return;
    }
    let list = st(|s| s.bookmarks.clone());
    if list.is_empty() {
        prefs::kv_set("bookmarks", &());
    } else {
        prefs::kv_set("bookmarks", &list);
    }
}

fn redraw() {
    if st(|s| s.view.name == "bookmarks") {
        app::render();
    }
}

/// Keeps a new bookmark. A page or a song that is bookmarked already is taken out
/// instead: its menu entry is a switch.
fn mark(mut b: Bookmark) {
    let added = st(|s| {
        if b.kind != "moment" {
            if let Some(i) = s.bookmarks.iter().position(|x| x.kind == b.kind && x.uri == b.uri) {
                s.bookmarks.remove(i);
                return Some(false);
            }
        }
        if s.bookmarks.len() >= MAX {
            return None;
        }
        // (the time is its name: no two may share one)
        b.at = js_sys::Date::now().floor();
        while s.bookmarks.iter().any(|x| x.at == b.at) {
            b.at += 1.0;
        }
        s.bookmarks.push(b);
        Some(true)
    });
    match added {
        Some(true) => toast("bookmarked ♡"),
        Some(false) => toast("bookmark removed"),
        None => return toast("that is a lot of bookmarks: remove one first~"),
    }
    save();
    redraw();
}

/// The uri a page is bookmarked under (`None`: a page that cannot be opened again
/// by a uri, like search results or the queue).
fn page_uri(v: &View) -> Option<String> {
    if v.loading || v.title.is_empty() {
        return None;
    }
    let uri = match app::context_of(v) {
        Some(c) if c == "liked" => LIKED_URI.to_string(),
        Some(c) => c,
        None => v.uri.clone(),
    };
    let known = uri == LIKED_URI || ["spotify:playlist:", "spotify:album:", "spotify:artist:"].iter().any(|p| uri.starts_with(p));
    known.then_some(uri)
}

fn is_marked(kind: &str, uri: &str) -> bool {
    st(|s| s.bookmarks.iter().any(|b| b.kind == kind && b.uri == uri))
}

/// The bookmark entry of a page's "•••" menu.
pub fn list_items(v: &View, items: &mut Vec<menu::Item>) {
    let Some(uri) = page_uri(v) else { return };
    let b = Bookmark {
        kind: "page".into(),
        sub: match v.kind.as_str() {
            "liked" => "Liked Songs".into(),
            "playlist" | "album" => v.kind.clone(),
            _ => v.name.clone(),
        },
        title: v.title.clone(),
        image: if v.kind == "liked" {
            Some("art/icons/liked-cover.png".into())
        } else {
            // (a playlist without a picture of its own shows its first song's, as on its page)
            v.image.clone().or_else(|| v.tracks.as_ref().and_then(|t| t.first()).and_then(|t| t.image.clone()))
        },
        uri,
        ..Default::default()
    };
    let (pic, label) = if is_marked("page", &b.uri) { ("bookmarks", "Remove page bookmark") } else { ("bookmark-add", "Bookmark this page") };
    items.push(menu::item(pic, label, move || mark(b.clone())));
}

/// The bookmark entries of a song's menu. The menu of the song that plays
/// (`index` -1) can also keep the moment it is at.
pub fn track_items(t: &Track, index: i64, items: &mut Vec<menu::Item>) {
    let b = Bookmark { kind: "track".into(), uri: t.uri.clone(), title: t.name.clone(), sub: t.artists.clone(), image: t.image.clone(), ..Default::default() };
    // (whether it is bookmarked, and where the song is now, asked in one go)
    let (marked, pos) = st(|s| {
        let marked = s.bookmarks.iter().any(|x| x.kind == "track" && x.uri == t.uri);
        let playing = index == -1 && s.now.as_ref().is_some_and(|n| n.uri == t.uri);
        (marked, playing.then(|| s.position()))
    });
    {
        let b = b.clone();
        let (pic, label) = if marked { ("bookmarks", "Remove song bookmark") } else { ("bookmark-add", "Bookmark song") };
        items.push(menu::item(pic, label, move || mark(b.clone())));
    }
    if let Some(pos) = pos {
        let b = Bookmark { kind: "moment".into(), pos_ms: pos.floor(), ..b };
        items.push(menu::item("bookmark-add", format!("Bookmark this moment ({})", fmt(pos)), move || mark(b.clone())));
    }
}

// ---------- the Bookmarks page ----------

/// B, the page's card on the Library page, the command palette.
pub fn open_page() {
    if !crate::ext::on("bookmarks") {
        return toast(OFF);
    }
    crate::pages::open("bookmarks");
}

fn page_card(b: &Bookmark) -> String {
    let kind = b.uri.split(':').nth(1).unwrap_or("").to_string();
    let card = Card { uri: b.uri.clone(), kind, name: b.title.clone(), sub: b.sub.clone(), image: b.image.clone() };
    // (the card is opened here, see `click`: the wrapper has the `data-cz`)
    format!(
        r#"<div class="bm-card" data-cz="bm-open:{at}">{}<button class="cz-pal-del" data-cz="bm-del:{at}" data-tip="remove this bookmark" aria-label="remove this bookmark">{}</button></div>"#,
        card_html2(&card),
        icon("delete"),
        at = b.at,
    )
}

fn song_row(b: &Bookmark, small: bool) -> String {
    let cover = crate::views::img(&b.image);
    let sub = if b.kind == "moment" { format!("{} · at {}", b.sub, fmt(b.pos_ms)) } else { b.sub.clone() };
    format!(
        r#"<div class="bm-row"><button class="cz-row" data-cz="bm-open:{at}"><img class="cz-pin" src="{}" alt="" loading="lazy"><span class="cz-text"><span class="cz-name">{}</span><span class="cz-desc">{}</span></span>{}</button>
      <button class="icon-btn" data-cz="bm-del:{at}" data-tip="remove this bookmark" aria-label="remove this bookmark">{}</button></div>"#,
        if small { crate::views::small_cover(&cover) } else { cover },
        esc(&b.title),
        esc(&sub),
        icon("play"),
        icon("delete"),
        at = b.at,
    )
}

/// The page: the bookmarked pages as cards, the songs and moments as rows (the
/// newest first).
pub fn html(s: &State) -> String {
    let small = crate::views::small_thumbs();
    let pages: String = s.bookmarks.iter().rev().filter(|b| b.kind == "page").map(page_card).collect();
    let songs: String = s.bookmarks.iter().rev().filter(|b| b.kind != "page").map(|b| song_row(b, small)).collect();
    let body = if s.bookmarks.is_empty() {
        empty_html("nothing bookmarked yet~ a page's ••• menu and a song's menu have \"Bookmark\"")
    } else {
        format!(
            "{}{}",
            if pages.is_empty() { String::new() } else { format!(r#"{}<div class="cards">{pages}</div>"#, section_head("Pages")) },
            if songs.is_empty() { String::new() } else { format!(r#"{}<div class="cz-list">{songs}</div>"#, section_head("Songs and moments")) },
        )
    };
    format!(
        r#"<div class="list-head"><div class="list-cover recent-art">{}</div><div>
      <div class="list-kind">to come back to</div>
      <h1 class="list-title" data-t>Bookmarks</h1>
      <div class="list-meta">{} bookmark{}</div>
    </div></div>
    {body}"#,
        icon("bookmarks"),
        s.bookmarks.len(),
        if s.bookmarks.len() == 1 { "" } else { "s" },
    )
}

/// A click on one of the page's controls (`data-cz="bm-open:<at>"`, `"bm-del:<at>"`).
pub fn click(action: &str, arg: &str) {
    let Ok(at) = arg.parse::<f64>() else { return };
    match action {
        "bm-del" => {
            st(|s| s.bookmarks.retain(|b| b.at != at));
            save();
            redraw();
        }
        "bm-open" => {
            let Some(b) = st(|s| s.bookmarks.iter().find(|b| b.at == at).cloned()) else { return };
            if b.kind == "page" { open_bookmarked_page(b) } else { play(b) }
        }
        _ => {}
    }
}

fn open_bookmarked_page(b: Bookmark) {
    // a playlist that is not in the library is opened under the name and picture
    // the bookmark has (app::open_card looks them up among the cards it has seen)
    if b.uri.starts_with("spotify:playlist:") {
        st(|s| {
            let card = Card { uri: b.uri.clone(), kind: "playlist".into(), name: b.title.clone(), sub: String::new(), image: b.image.clone() };
            s.cards.entry(b.uri.clone()).or_insert(card);
        });
    }
    app::open_card(b.uri);
}

/// Plays a bookmarked song. A moment plays the song and then seeks: the seek waits
/// in `State::pending_seek` until Spotify says the song plays (ext::track_confirmed).
fn play(b: Bookmark) {
    let moment = b.kind == "moment";
    // the song plays already: its moment is only a seek away
    let (here, playing) = st(|s| {
        let here = s.active_device.is_some() && s.confirmed_uri == b.uri && s.now.as_ref().is_some_and(|n| n.uri == b.uri);
        (here, s.playing)
    });
    if moment && here {
        app::seek_to(b.pos_ms);
        if !playing {
            app::toggle_play();
        }
        return;
    }
    spawn(async move {
        let known = st(|s| s.cache.get(&b.uri).cloned());
        let t: TrackItem = match known {
            Some(t) => t,
            // (not seen in this run: asked from Spotify, else what the bookmark knows)
            None => invoke::<Option<TrackItem>>("track_info", json!({ "uri": b.uri })).await.ok().flatten().unwrap_or_else(|| {
                item(Track {
                    id: b.uri.rsplit(':').next().unwrap_or("").into(),
                    uri: b.uri.clone(),
                    name: b.title.clone(),
                    artists: b.sub.clone(),
                    image: b.image.clone(),
                    image_large: b.image.clone(),
                    ..Default::default()
                })
            }),
        };
        if moment {
            st(|s| {
                s.pending_seek = Some((b.uri.clone(), b.pos_ms, now_ms()));
                // (a song Spotify confirmed before starts again: it is confirmed anew)
                if s.confirmed_uri == b.uri {
                    s.confirmed_uri.clear();
                }
            });
        }
        app::play_from(vec![t], 0, "Bookmarks", None);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_bookmarks_each_get_a_time_of_their_own() {
        let b = |kind: &str, uri: &str, at: f64| Bookmark { kind: kind.into(), uri: uri.into(), at, ..Default::default() };
        let list = tidy(vec![
            b("track", "spotify:track:t1", 0.0),
            b("moment", "spotify:track:t1", 0.0),
            b("", "spotify:track:t2", 5.0),
            b("page", "", 6.0),
            b("page", "spotify:album:a1", 1.0),
        ]);
        let got: Vec<(&str, f64)> = list.iter().map(|b| (b.kind.as_str(), b.at)).collect();
        assert_eq!(got, [("track", 0.0), ("moment", 1.0), ("page", 2.0)]);
        let many = tidy((0..MAX + 20).map(|_| b("track", "spotify:track:t1", 7.0)).collect());
        assert_eq!((many.len(), many[MAX - 1].at), (MAX, 7.0 + (MAX - 1) as f64));
    }

    #[test]
    fn old_bookmarks_with_parts_missing_still_read() {
        let list: Vec<Bookmark> = serde_json::from_str(r#"[{"kind":"moment","uri":"spotify:track:t1","pos_ms":83000},{"title":"x"}]"#).unwrap();
        assert_eq!((list[0].kind.as_str(), list[0].pos_ms, list[0].image.clone()), ("moment", 83000.0, None));
        assert_eq!((list[1].title.as_str(), list[1].at), ("x", 0.0));
    }
}
