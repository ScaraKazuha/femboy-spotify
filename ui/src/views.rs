//! The main panel's pages as HTML, built from the state. Pure: no DOM, no state
//! changes (except remembering what the rows show in `view.shown`).

use crate::icons::{icon, icon_cls};
use crate::state::{State, View};
use crate::types::*;
use crate::util::{ago, esc, fmt, fmt_long, store_get};

pub const PLACEHOLDER: &str = "art/icons/no-cover.png";
pub const NO_ARTIST: &str = "art/icons/no-artist.png";
pub const DJ_URI: &str = "spotify:playlist:37i9dQZF1EYkqdzj48dyYq";
pub const DJ_ART: &str = "art/headphones.png";

pub fn img(url: &Option<String>) -> String {
    esc(url.as_deref().filter(|u| !u.is_empty()).unwrap_or(PLACEHOLDER))
}

/// Spotify keeps an album cover in three sizes; their addresses differ in this part only.
const COVER_300: &str = "/image/ab67616d00001e02";
const COVER_64: &str = "/image/ab67616d00004851";

/// May song rows show the 64 px covers? A row's cover is 44 px wide, which is at most
/// 64 real pixels while the screen magnifies up to about 1.45x. Past that (the 1.5x
/// common on a 1440p screen) the 300 px one stays: a stretched picture looks soft.
pub fn small_thumbs() -> bool {
    crate::util::window().device_pixel_ratio() * 44.0 <= 64.0
}

/// A song row's cover. `small` (see `small_thumbs`) asks for the 64 px file: a
/// 300 px one takes about twenty times the memory once it is on screen.
pub fn thumb(url: &Option<String>, small: bool) -> String {
    let u = img(url);
    if small { small_cover(&u) } else { u }
}

/// The address of a cover's 64 px file (any other address stays as it is).
pub fn small_cover(url: &str) -> String {
    if url.contains(COVER_300) { url.replacen(COVER_300, COVER_64, 1) } else { url.to_string() }
}

pub fn loading_html(text: &str) -> String {
    format!(r#"<div class="empty"><img class="loading-art" src="art/icons/loading.png" alt="">{text}</div>"#)
}

pub fn loading() -> String {
    loading_html("loading... ₍ᐢ. .ᐢ₎")
}

pub fn empty_html(text: &str) -> String {
    format!(r#"<div class="empty"><img class="empty-art" src="art/icons/empty.png" alt="">{text}</div>"#)
}

/// What a page shows when it could not be loaded: that it could not, why, and a
/// button that asks again (app::retry_view). With a picture of its own when one is
/// dropped in (art/icons/error.png). `small`: as a part of a page, not all of it.
pub fn error_html(why: &str, small: bool) -> String {
    let pic = if crate::icons::has_art("error") { "error" } else { "empty" };
    format!(
        r#"<div class="empty load-error{}"><img class="empty-art" src="art/icons/{pic}.png" alt="">{}<div class="load-why">{}</div><button class="chip" data-cz="retry:">try again</button></div>"#,
        if small { " small" } else { "" },
        if crate::icons::plain() { "couldn’t load this" } else { "couldn’t load this (｡•́︿•̀｡)" },
        esc(why),
    )
}

pub fn section_head(title: &str) -> String {
    format!(r#"<div class="section-head"><h2>{}</h2><div class="line">{}</div></div>"#, esc(title), icon("heart"))
}

/// every artist name links to their page (older saved history has names only)
pub fn artist_links(t: &Track) -> String {
    if t.artist_list.is_empty() {
        return esc(&t.artists);
    }
    t.artist_list
        .iter()
        .map(|a| format!(r#"<span class="alink" data-artist="{}">{}</span>"#, esc(&a.uri), esc(&a.name)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The "E" of an explicit song. It goes in front of the artist names: after the song's
/// name it would be cut off together with a long name.
pub fn explicit_flag(t: &Track) -> &'static str {
    if !t.explicit {
        ""
    } else if !crate::icons::plain() && crate::icons::has_art("explicit") {
        r#"<img class="tflag" src="art/icons/explicit.png" alt="E" data-tip="explicit" draggable="false">"#
    } else {
        r#"<span class="tflag" data-tip="explicit">E</span>"#
    }
}

/// What the row of the song that plays shows in place of its number: a note, or
/// the little equalizer once its four frames are dropped in (art/icons/eq-1.png to
/// eq-4.png: motion.rs steps them while the music plays). A note in the Spotify look.
pub fn playing_mark() -> &'static str {
    if !crate::icons::plain() && crate::icons::frames("eq", 4) == 4 {
        r#"<img class="eq" src="art/icons/eq-1.png" alt="♪" draggable="false">"#
    } else {
        "♪"
    }
}

/// The picture of a big play button (a list's, the banner's). While the music
/// plays from that very list it is "pause": the plain shape in the Spotify look,
/// else the drawn one, which is an art slot. Until its picture is dropped in
/// (art/icons/pause-big.png) the slot shows the play picture: a thin line pause
/// would look wrong next to the drawn buttons.
pub fn big_play_icon(playing: bool) -> &'static str {
    if !playing {
        "play"
    } else if crate::icons::plain() {
        "pause"
    } else {
        "pause-big"
    }
}

/// A big play button: `id` is list-play or hero-play, `class` its look, `what`
/// the name of what it plays. (`data-icon`: app::draw_big_play changes the picture
/// when the music starts or stops.)
fn big_play(id: &str, class: &str, playing: bool, what: &str) -> String {
    let name = big_play_icon(playing);
    // (`data-play-tip`: what the button says again once the music has stopped)
    let play_tip = format!("play {}", esc(what));
    let play_tip = play_tip.trim_end();
    let tip = if playing { "pause" } else { play_tip };
    format!(r#"<button class="{class}" id="{id}" data-icon="{name}" data-play-tip="{play_tip}" title="{tip}">{}</button>"#, icon(name))
}

/// A cover that is a drawing: its own big picture once that is dropped in
/// (art/icons/<name>.png), else `fallback`. The Spotify look keeps the fallback.
fn drawn_cover(name: &str, class: &str, fallback: String) -> String {
    if !crate::icons::plain() && crate::icons::has_art(name) {
        format!(r#"<img class="{class}" src="art/icons/{name}.png" alt="">"#)
    } else {
        fallback
    }
}

/// What the liked mark of a row says when pointed at.
pub fn like_tip(saved: bool) -> &'static str {
    if saved { "remove from Liked Songs" } else { "save to Liked Songs" }
}

/// (The buttons of a row carry `data-tip` and `aria-label` themselves: a `title`
/// would make tips.rs rewrite three attributes on every row after every redraw.)
pub fn like_button(s: &State, t: &Track, i: usize) -> String {
    let saved = s.saved.contains(&t.id);
    format!(
        r#"<button class="tlike {}" data-like="{i}" data-tip="{tip}" aria-label="{tip}">{}</button>"#,
        if saved { "on" } else { "" },
        like_mark(saved),
        tip = like_tip(saved),
    )
}

/// The liked / not liked mark: the drawn hearts, or Spotify's check / plus in its theme.
pub fn like_mark(saved: bool) -> String {
    if crate::icons::plain() {
        icon(if saved { "check-circle" } else { "plus-circle" })
    } else {
        format!(r#"<img class="ico art" src="art/icons/{}.png" alt="" draggable="false">"#, if saved { "liked" } else { "add" })
    }
}

pub struct RowOpts {
    pub album: bool,
    pub dates: bool,
    pub offset: usize,
    pub head: bool,
    /// long lists draw only the rows near the screen: (first, end, row height);
    /// the rest is empty space of the same height, so scrolling looks the same
    pub window: Option<(usize, usize, f64)>,
    /// the rows that are selected (their data-index, in rising order): a row that
    /// is drawn later, as a long list scrolls, is drawn selected too
    pub sel: Vec<usize>,
    // optional columns (each is filled in by the extension that owns it)
    /// "quick queue": a button that adds the row's song to the queue
    pub queue_btn: bool,
    /// the queue page: a button that takes a queued song out again (drawn on the
    /// rows that are in `State::queue_uris`; the other rows keep the column empty)
    pub remove_btn: bool,
    /// "popularity meter": five small marks
    pub pop: bool,
    /// "heart ratings": five hearts to click
    pub rate: bool,
    /// "playlist tags": the playlists a song is in, as small tags under its artists.
    /// `Some` while the extension is on, holding the id of the playlist the page
    /// shows ("" on any other page): its own tag would be on every row
    pub tags: Option<String>,
}

impl Default for RowOpts {
    fn default() -> Self {
        RowOpts {
            album: true,
            dates: false,
            offset: 0,
            head: true,
            window: None,
            sel: Vec::new(),
            queue_btn: false,
            remove_btn: false,
            pop: false,
            rate: false,
            tags: None,
        }
    }
}

/// The columns of a song row (the grid template), in the order the cells are drawn.
/// The one place that knows them: `tracks_html` puts it on the list as `--cols` and
/// draws the head and the rows from the same flags.
pub fn grid_cols(o: &RowOpts) -> String {
    let mut cols = vec!["40px", if o.album { "minmax(0,1.6fr)" } else { "minmax(0,1fr)" }];
    for (shown, width) in [
        (o.album, "minmax(0,1fr)"),
        (o.dates, "minmax(90px,.55fr)"),
        (o.pop, "64px"),
        (o.rate, "112px"),
        (o.queue_btn, "36px"),
        (true, "36px"), // liked mark
        (true, "56px"), // time
        (true, "36px"), // "•••"
        (o.remove_btn, "36px"),
    ] {
        if shown {
            cols.push(width);
        }
    }
    cols.join(" ")
}

/// Lists longer than this draw only the rows around what's on screen.
pub const WINDOW_FROM: usize = 100;
/// rows drawn when a long list opens (more than a tall screen shows)
pub const WINDOW_FIRST: usize = 40;
/// a row's height until the real one is measured
pub const ROW_H: f64 = 60.0;

/// The columns every list of songs starts from: the usual ones, without those a
/// snippet hides. Extensions and snippets switch columns on and off here, so the
/// lists that are not a list page (search, an artist's songs, the queue, history)
/// follow too.
pub fn base_opts(s: &State) -> RowOpts {
    RowOpts {
        album: !crate::snippets::is_on(s, "hide-album"),
        queue_btn: crate::ext::is_on(s, "quick-queue"),
        pop: crate::ext::is_on(s, "popularity-meter"),
        rate: crate::ext::is_on(s, "ratings"),
        tags: crate::ext::is_on(s, "playlist-tags").then(String::new),
        ..Default::default()
    }
}

/// The same for a page that is not a list page (search, an artist's songs, the
/// history): with the rows that are selected on it.
fn page_opts(s: &State, v: &View) -> RowOpts {
    RowOpts { sel: v.sel.clone(), ..base_opts(s) }
}

/// How the rows of the list page `v` are drawn.
pub fn row_opts(s: &State, v: &View, len: usize) -> RowOpts {
    let window = (len > WINDOW_FROM).then(|| {
        let (a, b) = if v.win.1 == 0 { (0, WINDOW_FIRST) } else { v.win };
        let b = b.min(len);
        (a.min(b), b, if v.row_h > 0.0 { v.row_h } else { ROW_H })
    });
    let base = base_opts(s);
    RowOpts {
        album: base.album && v.kind != "album",
        dates: (v.kind == "liked" || v.kind == "playlist") && !crate::snippets::is_on(s, "hide-date"),
        window,
        sel: v.sel.clone(),
        tags: base.tags.as_ref().map(|_| if v.kind == "playlist" { v.id.clone() } else { String::new() }),
        ..base
    }
}

/// The five marks of the popularity column: Spotify's own 0 to 100, in fifths.
fn pop_html(t: &Track) -> String {
    let p = t.popularity.clamp(0, 100);
    let lit = ((p + 10) / 20) as usize;
    format!(
        r#"<div class="tpop" data-tip="popularity: {p} of 100" aria-label="popularity: {p} of 100">{}{}</div>"#,
        r#"<i class="on"></i>"#.repeat(lit),
        "<i></i>".repeat(5 - lit),
    )
}

/// How many playlist tags a row shows before the rest becomes "+n".
const TAGS_SHOWN: usize = 2;

/// The playlists of the user's own that hold the song, as small tags (without the
/// playlist `here`, the one the page shows). Every row gets the line, also an empty
/// one: the rows of a list must all be the same height.
fn tags_html(s: &State, t: &Track, here: &str) -> String {
    let ids = s.in_playlists.get(&t.uri).map(Vec::as_slice).unwrap_or(&[]);
    // (in the library's order, whatever order the index came in)
    let held = |id: &String| *id != here && ids.contains(id);
    let names: Vec<&str> = if ids.is_empty() { Vec::new() } else { s.playlists.iter().filter(|p| held(&p.id)).map(|p| p.name.as_str()).collect() };
    let mut tags: String = names.iter().take(TAGS_SHOWN).map(|n| format!(r#"<span class="ttag">{}</span>"#, esc(n))).collect();
    if names.len() > TAGS_SHOWN {
        let rest = names[TAGS_SHOWN..].join(", ");
        tags.push_str(&format!(r#"<span class="ttag more" data-tip="{}">+{}</span>"#, esc(&rest), names.len() - TAGS_SHOWN));
    }
    format!(r#"<div class="ttags">{tags}</div>"#)
}

fn pad(class: &str, rows: usize, h: f64) -> String {
    format!(r#"<div class="trow-pad {class}" style="height:{}px"></div>"#, rows as f64 * h)
}

/// Song rows like Spotify's: ▶ on hover, liked mark, time, "•••".
/// `offset` numbers the rows when one list is split into sections (the queue).
pub fn tracks_html(s: &State, tracks: &[TrackItem], o: &RowOpts) -> String {
    let cur = s.now.as_ref().map(|t| t.uri.as_str());
    let small = small_thumbs();
    // the songs that are in the trash bin are dimmed (asked per row only while
    // something is in it)
    let bin = crate::trash::in_use(s);
    // (the same two pictures on every row: made once)
    let (play, dots) = (icon("play"), icon("dots"));
    let mark = playing_mark();
    let (queue_pic, remove_pic) = (if o.queue_btn { icon("queue") } else { String::new() }, if o.remove_btn { icon("queue-remove") } else { String::new() });
    let cell = |shown: bool, html: &str| if shown { html.to_string() } else { String::new() };
    let mut html = format!(r#"<div class="tracks{}" style="--cols: {}">"#, if o.tags.is_some() { " tagged" } else { "" }, grid_cols(o));
    if o.head {
        html.push_str(&format!(
            r#"<div class="trow head"><div class="tnum">#</div><div>title</div>{}{}{}{}{}<div></div><div class="tdur">{}</div><div></div>{}</div>"#,
            cell(o.album, "<div>album</div>"),
            cell(o.dates, "<div>date added</div>"),
            cell(o.pop, "<div></div>"),
            cell(o.rate, "<div></div>"),
            cell(o.queue_btn, "<div></div>"),
            icon_cls("clock", "head-clock"),
            cell(o.remove_btn, "<div></div>"),
        ));
    }
    let (first, end) = match o.window {
        Some((a, b, h)) => {
            html.push_str(&pad("top", a, h));
            (a, b)
        }
        None => (0, tracks.len()),
    };
    for (n, t) in tracks.iter().enumerate().take(end).skip(first) {
        let i = n + o.offset;
        let playing = cur == Some(t.uri.as_str());
        let album_cell = match &t.album_uri {
            Some(u) => format!(r#"<span class="alink" data-album="{}">{}</span>"#, esc(u), esc(&t.album)),
            None => esc(&t.album),
        };
        let name = esc(&t.name);
        let queue_btn = if o.queue_btn {
            format!(r#"<button class="tqueue" data-cz="queue:{i}" data-tip="add to queue" aria-label="add {name} to queue">{queue_pic}</button>"#)
        } else {
            String::new()
        };
        // the queue page: a queued song can be taken out again. The button carries
        // the id the device gave that entry (the same song may be queued twice)
        let remove_btn = if !o.remove_btn {
            String::new()
        } else if i < s.queue_uris.len() {
            format!(
                r#"<button class="tremove" data-cz="q-remove:{}" data-tip="remove from queue" aria-label="remove {name} from queue">{remove_pic}</button>"#,
                esc(s.queue_uids.get(i).map(String::as_str).unwrap_or(""))
            )
        } else {
            "<div></div>".to_string()
        };
        html.push_str(&format!(
            r#"<div class="trow {playing_cls}{selected_cls}{trashed_cls}" data-index="{i}" data-n="{num}">
        <div class="tnum"><span class="n">{numtxt}</span><button class="tplay" data-play="{i}" data-tip="play {name}" aria-label="play {name}">{play}</button></div>
        <div class="tmain"><img src="{img}" alt="" loading="lazy"><div class="ttext"><div class="tname">{name}</div><div class="tartist">{flag}{artists}</div>{tags}</div></div>
        {album}{date}{pop}{rate}{queue_btn}{like}
        <div class="tdur">{dur}</div>
        <button class="tmore" data-more="{i}" data-tip="more options for {name}" aria-label="more options for {name}">{dots}</button>{remove_btn}
      </div>"#,
            playing_cls = if playing { "playing" } else { "" },
            selected_cls = if o.sel.binary_search(&i).is_ok() { " selected" } else { "" },
            trashed_cls = if bin && crate::trash::is_binned(s, t) { " trashed" } else { "" },
            num = n + 1,
            numtxt = if playing { mark.to_string() } else { (n + 1).to_string() },
            img = thumb(&t.image, small),
            flag = explicit_flag(t),
            artists = artist_links(t),
            tags = o.tags.as_ref().map(|here| tags_html(s, t, here)).unwrap_or_default(),
            album = if o.album { format!(r#"<div class="talbum">{album_cell}</div>"#) } else { String::new() },
            date = if o.dates { format!(r#"<div class="tdate">{}</div>"#, ago(t.added_at)) } else { String::new() },
            pop = if o.pop { pop_html(t) } else { String::new() },
            rate = if o.rate { crate::stats::rate_html(s, t, i) } else { String::new() },
            like = like_button(s, t, i),
            dur = fmt(t.duration_ms),
        ));
    }
    if let Some((_, b, h)) = o.window {
        html.push_str(&pad("bottom", tracks.len() - b, h));
    }
    html.push_str("</div>");
    html
}

// ---------- playlist search + sort ----------

pub const SORTS: [(&str, &str); 10] = [
    ("custom", "Custom order"),
    ("title", "Title"),
    ("artist", "Artist"),
    ("album", "Album"),
    ("added", "Date added"),
    ("duration", "Duration"),
    ("popularity", "Popularity"),
    ("release", "Release year"),
    // how often the song was played here (the play log, see stats.rs)
    ("plays", "Your plays"),
    // the heart ratings: offered only while that extension is on (`sort_offered`)
    ("rating", "Your rating"),
];

pub fn sort_label(key: &str) -> &'static str {
    SORTS.iter().find(|(k, _)| *k == key).map(|(_, l)| *l).unwrap_or("Custom order")
}

/// Is the order `key` there to choose now? ("Your rating" goes with its extension.)
pub fn sort_offered(s: &State, key: &str) -> bool {
    key != "rating" || crate::ext::is_on(s, "ratings")
}

/// The order the page `v` is in: its own, or the list's order when the one it had
/// is not offered any more.
pub fn sort_key<'a>(s: &State, v: &'a View) -> &'a str {
    if v.sort_key.is_empty() || !sort_offered(s, &v.sort_key) { "custom" } else { &v.sort_key }
}

/// Which way the page's order runs: "↑" from A or the smallest up, "↓" from the
/// newest or the largest down, "" for the list's own order. The newest songs and
/// the most popular ones come first until the order is chosen a second time
/// (`View::sort_desc`); names and lengths start small.
pub fn sort_arrow(s: &State, v: &View) -> &'static str {
    let falls = match sort_key(s, v) {
        "custom" => return "",
        "added" | "popularity" | "release" | "plays" | "rating" => true,
        _ => false,
    };
    if falls != v.sort_desc { "↓" } else { "↑" }
}

fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let r = js_sys::JsString::from(a).locale_compare(b, &js_sys::Array::new(), &js_sys::Object::new());
    r.cmp(&0)
}

/// What the rows show: the list filtered by the search box and sorted.
pub fn shown_tracks(s: &State, v: &View) -> Vec<TrackItem> {
    let q = v.filter_text.trim().to_lowercase();
    // (only the songs that match are copied, not the whole list first)
    let matches = |t: &&TrackItem| q.is_empty() || format!("{} {} {}", t.name, t.artists, t.album).to_lowercase().contains(&q);
    let mut list: Vec<TrackItem> = v.tracks.iter().flatten().filter(matches).cloned().collect();
    // text sorts keep songs with no name / artist / album at the end
    let text = |a: &str, b: &str| a.is_empty().cmp(&b.is_empty()).then_with(|| locale_cmp(a, b));
    match sort_key(s, v) {
        "title" => list.sort_by(|a, b| text(&a.name, &b.name)),
        "artist" => list.sort_by(|a, b| text(&a.artists, &b.artists)),
        "album" => list.sort_by(|a, b| text(&a.album, &b.album)),
        "added" => list.sort_by(|a, b| b.added_at.unwrap_or(0.0).total_cmp(&a.added_at.unwrap_or(0.0))),
        "duration" => list.sort_by(|a, b| a.duration_ms.total_cmp(&b.duration_ms)),
        "popularity" => list.sort_by(|a, b| b.popularity.cmp(&a.popularity)),
        "release" => list.sort_by(|a, b| b.year.cmp(&a.year)),
        // (0 for every song until the play log is read: the page is drawn again then)
        "plays" => list.sort_by_cached_key(|t| std::cmp::Reverse(crate::stats::count(&t.uri))),
        "rating" => list.sort_by_cached_key(|t| std::cmp::Reverse(s.ratings.get(&t.uri).copied().unwrap_or(0))),
        // (the list's own order is never turned round)
        _ => return list,
    }
    // the order was chosen a second time: the other way round
    if v.sort_desc {
        list.reverse();
    }
    list
}

pub fn is_reordered(v: &View) -> bool {
    !v.filter_text.trim().is_empty() || (!v.sort_key.is_empty() && v.sort_key != "custom")
}

fn list_tools_html(s: &State, v: &View) -> String {
    if !["liked", "playlist", "album"].contains(&v.kind.as_str()) {
        return String::new();
    }
    let sort = if v.kind != "album" {
        format!(
            r#"<button class="chip sort-btn" id="list-sort" title="sort">{} {}{}</button>"#,
            esc(sort_label(sort_key(s, v))),
            // (which way it runs, for every order but the list's own)
            match sort_arrow(s, v) {
                "" => String::new(),
                arrow => format!("{arrow} "),
            },
            icon("sort")
        )
    } else {
        String::new()
    };
    format!(
        r#"<div class="list-tools">
    <label class="list-find {open}" title="search in {title}">
      {ico}<input id="list-find" type="text" placeholder="Search in {what}" value="{val}" spellcheck="false" autocomplete="off">
    </label>
    {sort}
  </div>"#,
        open = if v.filter_text.is_empty() { "" } else { "open" },
        title = esc(if v.title.is_empty() { "this list" } else { &v.title }),
        ico = icon("search-in-list"),
        what = if v.kind == "album" { "album" } else { "playlist" },
        val = esc(&v.filter_text),
    )
}

/// Only the rows (used while typing in the list's search box).
pub fn rows_html(s: &State, shown: &[TrackItem]) -> String {
    if shown.is_empty() {
        return r#"<div class="tracks"><div class="empty small">no songs match (｡•́︿•̀｡)</div></div>"#.into();
    }
    tracks_html(s, shown, &row_opts(s, &s.view, shown.len()))
}

// ---------- pages ----------

/// The playlist the user chose for the banner (the pen's menu, the Layout tab),
/// while it is in the library.
fn chosen_hero(s: &State) -> Option<&Playlist> {
    let id = &s.home_cfg.hero;
    if id.is_empty() {
        return None;
    }
    s.playlists.iter().find(|p| p.id == *id)
}

/// The playlist the banner shows and its button plays: the chosen one, else
/// "Boykisser Mix" when there is one, else the first of the library.
pub fn featured_playlist(s: &State) -> Option<Playlist> {
    featured(s).cloned()
}

/// The same, to look at (no copy is made).
pub fn featured(s: &State) -> Option<&Playlist> {
    chosen_hero(s)
        .or_else(|| s.playlists.iter().find(|p| p.name.to_lowercase().contains("boykisser")))
        .or_else(|| s.playlists.first())
}

fn hero_html(s: &State) -> String {
    // (the picture itself is the CSS variable --banner, see app::apply_banner)
    let custom: bool = store_get("bannerOn", false);
    let banner_title: String = store_get("bannerTitle", String::new());
    let featured = featured_playlist(s);
    // (its button shows "pause" while the music plays from that playlist)
    let on = crate::app::featured_playing(s);
    // a playlist was chosen for the banner. (Until the library is here nobody knows
    // whether it still exists: it counts as chosen, so the painted banner below
    // does not show for a moment at every start.)
    let chose = !s.home_cfg.hero.is_empty() && (!s.library_loaded || chosen_hero(s).is_some());
    // default look: the Boykisser Mix artwork (title & play button are painted into
    // the picture), only while nothing says the banner is about something else
    if !custom && banner_title.is_empty() && !chose {
        let name = featured.map(|p| p.name).unwrap_or_else(|| "Liked Songs".into());
        return format!(
            r#"<section class="hero art-hero" style="background-image:url('art/boykisser-banner.jpg')">
      {}
      <button class="icon-btn hero-edit" id="hero-edit" title="banner and home page">{}</button>
    </section>"#,
            big_play("hero-play", "art-play", on, &name),
            icon("pen")
        );
    }
    // everything else says what the play button plays: the featured playlist's
    // name (unless a title was typed), its song count and its cover
    let playing = match &featured {
        Some(p) => p.name.clone(),
        None if s.library_loaded => "Liked Songs".into(),
        // (not known yet: no name is better than a wrong one for a second)
        None => String::new(),
    };
    let title = if banner_title.is_empty() { playing.clone() } else { banner_title.clone() };
    let art = if custom {
        r#"<div class="hero-art"></div>"#.to_string()
    } else {
        // the big sticker is the featured playlist's cover, the small one another playlist's
        let other = s.playlists.iter().find(|p| p.image.is_some() && featured.as_ref().is_none_or(|f| f.id != p.id));
        let small = other.map(|p| format!(r#"<div class="sticker small" style="background-image:url('{}')"></div>"#, img(&p.image))).unwrap_or_default();
        let big_img = featured.as_ref().map(|p| img(&p.image)).unwrap_or_else(|| PLACEHOLDER.into());
        format!(r#"<div class="hero-stickers">{small}<div class="sticker big" style="background-image:url('{big_img}')"></div></div>"#)
    };
    // the sparkles: the drawn twinkle once it is dropped in (art/icons/twinkle.png),
    // which needs no glow around it
    let twinkle = crate::icons::has_art("twinkle") && !crate::icons::plain();
    let deco: String = [
        ('s', 3, 10, 22), ('s', 30, 6, 16), ('s', 58, 70, 28), ('s', 88, 12, 20), ('s', 46, 22, 14), ('s', 93, 70, 26),
        ('h', 2, 52, 30), ('h', 52, 14, 40), ('h', 40, 78, 26), ('h', 85, 36, 30),
    ]
    .iter()
    .map(|(k, x, y, sz)| {
        let star = *k == 's';
        format!(
            r#"<span class="{k}{}" style="left:{x}%;top:{y}%;width:{sz}px;height:{sz}px">{}</span>"#,
            if star && twinkle { " drawn" } else { "" },
            match (star, twinkle) {
                (true, true) => r#"<img class="ico art" src="art/icons/twinkle.png" alt="" draggable="false">"#.to_string(),
                (true, false) => icon("sparkle"),
                (false, _) => icon("heart"),
            }
        )
    })
    .collect();
    let sub = match &featured {
        Some(p) if banner_title.is_empty() => format!("{} songs", p.total),
        _ => String::new(),
    };
    format!(
        r#"<section class="hero">
    {art}
    <div class="hero-deco">{deco}</div>
    <div class="hero-content">
      <h1 class="hero-title">{}</h1>
      <div class="hero-row">
        {}
        <span class="hero-sub">{sub}</span>
      </div>
    </div>
    <button class="icon-btn hero-edit" id="hero-edit" title="banner and home page">{}</button>
  </section>"#,
        esc(&title),
        big_play("hero-play", "hero-play", on, &playing),
        icon("pen")
    )
}

fn card_html(p: &Playlist) -> String {
    format!(
        r#"<button class="card-item" data-playlist="{}">
      <img class="cov" src="{}" alt="" loading="lazy">
      <div class="t">{}</div>
      <div class="st">{} · {} songs</div>
    </button>"#,
        esc(&p.id),
        img(&p.image),
        esc(&p.name),
        esc(if p.owner.is_empty() { "playlist" } else { &p.owner }),
        p.total
    )
}

fn home_card_html(p: &ShelfItem) -> String {
    let dj = DJ_URI.ends_with(&format!(":{}", p.id));
    format!(
        r#"<button class="card-item" {attr}>
      <img class="cov" src="{img}" alt="" loading="lazy">
      <div class="t">{name}</div>
      <div class="st">{sub}</div>
    </button>"#,
        attr = if dj { r#"data-open="dj""#.to_string() } else { format!(r#"data-playlist="{}""#, esc(&p.id)) },
        img = if p.image.is_empty() { PLACEHOLDER.to_string() } else { esc(&p.image) },
        name = esc(&p.name),
        sub = esc(if p.sub.is_empty() { "Spotify" } else { &p.sub }),
    )
}

/// How many cards of a Spotify shelf the home page shows: one row (the CSS hides
/// what does not fit in it). "show all" opens the rest.
const SHELF_ROW: usize = 8;

/// Spotify's shelves, one per title: the title is the name a shelf is known by
/// (in the saved arrangement of the home page, and by its "show all" page).
fn shelves(s: &State) -> Vec<&Shelf> {
    let mut list: Vec<&Shelf> = Vec::new();
    for sh in &s.home {
        if !list.iter().any(|x| x.title == sh.title) {
            list.push(sh);
        }
    }
    list
}

/// The sections the home page has now, in their usual order (state::HomeCfg keeps
/// the user's order of these names).
pub fn home_ids(s: &State) -> Vec<String> {
    let mut ids: Vec<String> = vec!["hero".into(), "chips".into(), "tiles".into()];
    // Spotify's own shelves: Daily Mixes, Release Radar, top mixes... (from the built-in player)
    ids.extend(shelves(s).iter().map(|sh| format!("shelf:{}", sh.title)));
    ids.push("playlists".into());
    ids
}

/// What a section of the home page is called in its edit bar.
fn home_section_name(id: &str) -> &str {
    match id {
        "hero" => "Banner",
        "chips" => "Filter chips",
        "tiles" => "Quick tiles",
        "playlists" => "Your playlists",
        _ => id.strip_prefix("shelf:").unwrap_or(id),
    }
}

/// One shelf on the home page: its heading with "show all", and one row of its cards.
fn shelf_html(sh: &Shelf) -> String {
    format!(
        r#"<div class="section-head"><h2>{title}</h2><div class="line">{heart}</div><button class="alink shelf-all" data-shelf="{title}">show all</button></div>
    <div class="cards shelf">{cards}</div>"#,
        title = esc(&sh.title),
        heart = icon("heart"),
        cards = sh.items.iter().take(SHELF_ROW).map(home_card_html).collect::<String>(),
    )
}

/// The "show all" page of a shelf (`v.title`): every card of it.
fn shelf_page_html(s: &State, v: &View) -> String {
    let Some(sh) = s.home.iter().find(|sh| sh.title == v.title) else {
        // (Spotify sends the shelves again from time to time, under new titles)
        return empty_html("Spotify took this shelf away~");
    };
    format!(
        r#"<div class="list-head"><div>
      <div class="list-kind">from Spotify</div>
      <h1 class="list-title" style="font-size:{size}px">{title}</h1>
      <div class="list-meta">{n} playlists</div>
    </div></div>
    <div class="cards">{cards}</div>"#,
        size = if sh.title.chars().count() > 24 { 40 } else { 60 },
        title = esc(&sh.title),
        n = sh.items.len(),
        cards = sh.items.iter().map(home_card_html).collect::<String>(),
    )
}

/// The home page: its sections in the user's order, without the ones that are
/// hidden. While it is rearranged (`State::home_edit`) every section is there
/// (a hidden one dimmed) under a bar that moves and hides it.
fn home_html(s: &State) -> String {
    let cfg = &s.home_cfg;
    let edit = s.home_edit;
    // the "Playlists" chip leaves only the playlists (not while the page is rearranged)
    let all = edit || s.filter == "all";
    // the playlists that are quick tiles are not listed a second time below
    let as_tiles = if all && !cfg.is_hidden("tiles") { usize::from(cfg.tiles) } else { 0 };
    let section = |id: &str| -> String {
        match id {
            "hero" => hero_html(s),
            "chips" => {
                let chips: String = [("all", "All"), ("playlists", "Playlists")]
                    .iter()
                    .map(|(k, l)| format!(r#"<button class="chip {}" data-filter="{k}">{l}</button>"#, if s.filter == *k { "active" } else { "" }))
                    .collect();
                format!(r#"<div class="chips">{chips}</div>"#)
            }
            "tiles" if all => {
                // (drawings of their own when they are dropped in, like the other covers)
                let recent_art = drawn_cover("recent-cover", "tile-art", format!(r#"<div class="tile-art tile-icon">{}</div>"#, icon("pie")));
                let dj_art = drawn_cover("dj-cover", "tile-art", r#"<img class="dj-art" src="art/headphones.png" alt="">"#.to_string());
                let mut tiles = vec![
                    r#"<button class="tile" data-open="liked"><img class="tile-art liked-cover" src="art/icons/liked-cover.png" alt=""><span data-t>Liked Songs</span></button>"#.to_string(),
                    format!(r#"<button class="tile" data-open="dj" title="Spotify DJ">{dj_art}<span data-t>DJ X</span></button>"#),
                    format!(r#"<button class="tile" data-open="recent">{recent_art}<span data-t>Recently played</span></button>"#),
                ];
                tiles.extend(s.playlists.iter().take(usize::from(cfg.tiles)).map(|p| {
                    format!(r#"<button class="tile" data-playlist="{}"><img src="{}" alt=""><span>{}</span></button>"#, esc(&p.id), img(&p.image), esc(&p.name))
                }));
                format!(r#"<div class="tiles">{}</div>"#, tiles.join(""))
            }
            "playlists" => {
                let cards: String = s.playlists.iter().skip(as_tiles).map(card_html).collect();
                if cards.is_empty() { String::new() } else { format!(r#"{}<div class="cards">{cards}</div>"#, section_head("Your playlists")) }
            }
            _ if all => {
                let title = id.strip_prefix("shelf:").unwrap_or_default();
                shelves(s).into_iter().find(|sh| sh.title == title).map(shelf_html).unwrap_or_default()
            }
            _ => String::new(),
        }
    };
    let secs: Vec<(String, String)> = cfg
        .sorted(home_ids(s))
        .into_iter()
        .filter(|id| edit || !cfg.is_hidden(id))
        .map(|id| {
            let html = section(&id);
            (id, html)
        })
        .collect();
    let body: String = if edit {
        let last = secs.len().saturating_sub(1);
        secs.iter().enumerate().map(|(i, (id, html))| home_edit_section(id, html, cfg.is_hidden(id), i == 0, i == last)).collect()
    } else {
        secs.into_iter().map(|(_, html)| html).collect()
    };
    // an empty library: still on its way, or really empty
    let tail = if !s.playlists.is_empty() {
        String::new()
    } else if s.library_loaded {
        empty_html("no playlists yet~ make one with +")
    } else {
        loading_html("loading your library...")
    };
    let done = if edit {
        format!(
            r#"<div class="home-done"><button class="chip" data-cz="home:done">{}</button></div>"#,
            if crate::icons::plain() { "done" } else { "done ♡" }
        )
    } else {
        String::new()
    };
    format!("{body}{tail}{done}")
}

/// A section of the home page while the page is rearranged: a bar with its name
/// and the buttons that move and hide it, then the section itself (`inert`
/// meanwhile: neither the mouse nor the Tab key reaches the buttons in it, so
/// nothing in it opens another page; dimmed when it is hidden).
fn home_edit_section(id: &str, html: &str, hidden: bool, first: bool, last: bool) -> String {
    let name = esc(home_section_name(id));
    let id = esc(id);
    let off = |end: bool| if end { " disabled" } else { "" };
    format!(
        r#"<div class="home-sec {cls}">
      <div class="home-bar"><span class="home-bar-name">{name}</span>
        <button class="icon-btn small" data-cz="home-up:{id}" data-tip="move up" aria-label="move {name} up"{up_off}>{up}</button>
        <button class="icon-btn small" data-cz="home-down:{id}" data-tip="move down" aria-label="move {name} down"{down_off}>{down}</button>
        <button class="chip" data-cz="home-hide:{id}">{toggle}</button>
      </div>
      <div class="home-sec-body" inert>{body}</div>
    </div>"#,
        cls = if hidden { "off" } else { "" },
        up_off = off(first),
        down_off = off(last),
        up = icon("arrow-up"),
        down = icon("arrow-down"),
        toggle = if hidden { "show" } else { "hide" },
        body = if html.is_empty() { r#"<p class="cz-hint">nothing in it right now</p>"# } else { html },
    )
}

fn library_html(s: &State) -> String {
    // the pages parts of the app added (pages.rs): a card each, opened by customize::click
    let pages: String = crate::pages::offered(s)
        .iter()
        .map(|p| {
            format!(
                r#"<button class="card-item" data-cz="page:{}"><div class="cov page-cov">{}</div><div class="t" data-t>{}</div><div class="st">page</div></button>"#,
                esc(p.id),
                icon(p.icon),
                esc(p.title),
            )
        })
        .collect();
    format!(
        r#"<div class="list-head"><div>
      <div class="list-kind">library</div>
      <h1 class="list-title" data-t>Your playlists</h1>
      <div class="list-meta">{} playlists</div>
    </div></div>
    <div class="cards">
      <button class="card-item" id="create-playlist">{create}<div class="t" data-t>Create playlist</div><div class="st">a new one, just yours</div></button>
      <button class="card-item" data-open="liked"><img class="cov liked-cover" src="art/icons/liked-cover.png" alt=""><div class="t" data-t>Liked Songs</div><div class="st">♡</div></button>
      <button class="card-item" data-open="dj">{dj}<div class="t" data-t>DJ X</div><div class="st">Spotify DJ ♪</div></button>
      {pages}
      {}
    </div>"#,
        s.playlists.len(),
        s.playlists.iter().map(card_html).collect::<String>(),
        create = drawn_cover("create-cover", "cov", r#"<img class="cov" src="art/icons/create.png" alt="">"#.to_string()),
        dj = drawn_cover("dj-cover", "cov", r#"<img class="cov dj-art" src="art/headphones.png" alt="">"#.to_string()),
    )
}

/// The page's "•••" button (menu::open_list_menu). One per page.
fn list_more(what: &str, cls: &str) -> String {
    format!(r#"<button class="icon-btn {cls}" id="list-more" title="more options for {}">{}</button>"#, esc(what), icon("dots"))
}

fn list_html(s: &State, v: &View) -> String {
    let cover = if v.kind == "liked" {
        r#"<img class="list-cover liked-cover" src="art/icons/liked-cover.png" alt="">"#.to_string()
    } else {
        let im = v.image.clone().or_else(|| v.tracks.as_ref().and_then(|t| t.first()).and_then(|t| t.image.clone()));
        format!(r#"<img class="list-cover" src="{}" alt="">"#, img(&im))
    };
    let kind_label = match v.kind.as_str() {
        "liked" | "playlist" => "playlist",
        "search" => "search",
        "recent" => "history",
        "queue" => "queue",
        "album" => "album",
        "radio" => "song radio",
        _ => "",
    };
    let tracks: &[TrackItem] = v.tracks.as_deref().unwrap_or(&[]);
    let body = if let Some(why) = &v.error {
        error_html(why, false)
    } else if v.loading {
        loading()
    } else if tracks.is_empty() {
        empty_html("nothing here yet~")
    } else {
        let shown: &[TrackItem] = v.shown.as_deref().unwrap_or(&[]);
        if shown.is_empty() {
            r#"<div class="tracks"><div class="empty small">no songs match (｡•́︿•̀｡)</div></div>"#.to_string()
        } else {
            tracks_html(s, shown, &row_opts(s, v, shown.len()))
        }
    };
    let total: f64 = tracks.iter().map(|t| t.duration_ms).sum();
    let album_saved = v.kind == "album" && s.saved_albums.contains(&v.uri);
    let has_menu = ["liked", "playlist", "album", "radio"].contains(&v.kind.as_str());
    let meta_tail = if tracks.is_empty() { String::new() } else { format!(" · {} songs, {}", tracks.len(), fmt_long(total)) };
    let actions = if tracks.is_empty() {
        // an empty playlist still has its menu (rename, delete)
        if v.kind == "playlist" && !v.loading {
            format!(r#"<div class="list-actions">{}</div>"#, list_more(&v.title, ""))
        } else {
            String::new()
        }
    } else {
        format!(
            r#"<div class="list-actions">
      {play}
      <button class="icon-btn" id="list-shuffle" title="shuffle play">{shuffle}</button>
      {save}
      {more}
      {tools}
    </div>"#,
            play = big_play("list-play", "round-play", crate::app::list_playing(s, v), ""),
            shuffle = icon("shuffle"),
            save = if v.kind == "album" {
                format!(
                    r#"<button class="icon-btn save-btn {}" id="album-save" title="{}">{}</button>"#,
                    if album_saved { "on" } else { "" },
                    if album_saved { "remove from Your Library" } else { "save to Your Library" },
                    icon(if album_saved { "album-saved" } else { "save-album" })
                )
            } else {
                String::new()
            },
            more = if has_menu { list_more(&v.title, "") } else { String::new() },
            tools = list_tools_html(s, v),
        )
    };
    format!(
        r#"<div class="list-head">{cover}<div>
      <div class="list-kind">{kind_label}</div>
      <h1 class="list-title" style="font-size:{size}px"{tip}{own}>{title}</h1>
      <div class="list-meta">{sub}{meta_tail}</div>
    </div></div>
    {actions}
    {body}"#,
        size = if v.title.chars().count() > 24 { 40 } else { 60 },
        tip = full_name_tip(&v.title),
        // ("Liked Songs" is the app's own name for the list, not a name the user gave: lang.rs)
        own = if v.kind == "liked" { " data-t" } else { "" },
        title = esc(&v.title),
        sub = v.sub_html.clone().unwrap_or_else(|| esc(&v.sub)),
    )
}

/// A page's big title is cut after two lines: pointing at it says the whole name.
fn full_name_tip(title: &str) -> String {
    if title.is_empty() { String::new() } else { format!(r#" title="{}""#, esc(title)) }
}

pub fn card_html2(c: &Card) -> String {
    let artist = c.kind == "artist";
    let im = match &c.image {
        Some(i) if !i.is_empty() => esc(i),
        _ => (if artist { NO_ARTIST } else { PLACEHOLDER }).to_string(),
    };
    format!(
        r#"<button class="card-item {round}" data-card="{uri}">
      <img class="cov" src="{im}" alt="" loading="lazy">
      <div class="t">{name}</div>
      <div class="st">{sub}</div>
    </button>"#,
        round = if artist { "round" } else { "" },
        uri = esc(&c.uri),
        name = esc(&c.name),
        sub = esc(if c.sub.is_empty() { &c.kind } else { &c.sub }),
    )
}

fn search_html(s: &State, v: &View) -> String {
    let tabs: String = [("all", "All"), ("songs", "Songs"), ("artists", "Artists"), ("albums", "Albums")]
        .iter()
        .map(|(k, l)| format!(r#"<button class="chip {}" data-tab="{k}">{l}</button>"#, if v.tab == *k { "active" } else { "" }))
        .collect();
    // a tab that has nothing of its kind, while another one has something
    let none = |what: &str| format!(r#"<div class="empty small">no {what} found for "{}"</div>"#, esc(&v.q));
    let found_none = |r: &SearchResults| r.tracks.is_empty() && r.artists.is_empty() && r.albums.is_empty();
    // While the next answer is on its way (the user types on) the results of the
    // query before stay, dimmed: `stale`. The loading star shows only when there
    // is nothing to keep.
    let stale = v.loading && v.error.is_none() && v.results.as_ref().is_some_and(|r| !found_none(r));
    let body = match &v.results {
        _ if v.error.is_some() => error_html(v.error.as_deref().unwrap_or_default(), false),
        None => loading(),
        Some(r) if v.loading && found_none(r) => loading(),
        Some(r) if found_none(r) => empty_html(&format!("nothing found for \"{}\"", esc(&v.q))),
        Some(r) => match v.tab.as_str() {
            "songs" if r.tracks.is_empty() => none("songs"),
            "artists" if r.artists.is_empty() => none("artists"),
            "albums" if r.albums.is_empty() => none("albums"),
            "songs" => tracks_html(s, &r.tracks, &page_opts(s, v)),
            "artists" => format!(r#"<div class="cards">{}</div>"#, r.artists.iter().map(card_html2).collect::<String>()),
            "albums" => format!(r#"<div class="cards">{}</div>"#, r.albums.iter().map(card_html2).collect::<String>()),
            _ => {
                let top = r.artists.first().map(|t| {
                    format!(
                        r#"<div><h2 class="mini-head">Top result</h2>
          <button class="top-result" data-card="{}"><img src="{}" alt=""><div class="t">{}</div><div class="st" data-t>artist</div></button></div>"#,
                        esc(&t.uri),
                        t.image.as_deref().filter(|i| !i.is_empty()).map(esc).unwrap_or_else(|| NO_ARTIST.into()),
                        esc(&t.name)
                    )
                });
                let first4 = &r.tracks[..r.tracks.len().min(4)];
                // (a query that found only artists or albums has no "Songs" block)
                let songs = if first4.is_empty() {
                    String::new()
                } else {
                    format!(
                        r#"<div class="search-songs"><h2 class="mini-head">Songs</h2>{}</div>"#,
                        tracks_html(s, first4, &RowOpts { album: false, head: false, ..page_opts(s, v) })
                    )
                };
                format!(
                    r#"<div class="search-top">
        {}
        {songs}
      </div>
      {}
      {}"#,
                    top.unwrap_or_default(),
                    if r.artists.is_empty() { String::new() } else { format!(r#"{}<div class="cards">{}</div>"#, section_head("Artists"), r.artists.iter().take(6).map(card_html2).collect::<String>()) },
                    if r.albums.is_empty() { String::new() } else { format!(r#"{}<div class="cards">{}</div>"#, section_head("Albums"), r.albums.iter().take(6).map(card_html2).collect::<String>()) },
                )
            }
        },
    };
    format!(
        r#"<div class="search-page{}"><div class="chips search-tabs">{tabs}{}</div>{body}</div>"#,
        if stale { r#" stale" aria-busy="true"# } else { "" },
        list_more("these results", "tabs-more")
    )
}

fn recent_html(s: &State, v: &View) -> String {
    let cards = match (&v.cards, &v.error) {
        // (cards from the last time the page was open stay when Spotify could not
        // be asked again)
        (Some(c), _) if !c.is_empty() => format!(r#"<div class="cards">{}</div>"#, c.iter().map(card_html2).collect::<String>()),
        (_, Some(why)) => error_html(why, true),
        (None, None) => loading(),
        (Some(_), None) => r#"<div class="empty small">nothing yet~</div>"#.to_string(),
    };
    let tracks: &[TrackItem] = v.tracks.as_deref().unwrap_or(&[]);
    format!(
        r#"<div class="list-head">{}<div>
      <div class="list-kind">history</div>
      <h1 class="list-title" data-t>Recently played</h1>
      <div class="list-meta">where you listened lately, on any device</div>
    </div>{}</div>
    {cards}
    {}"#,
        drawn_cover("recent-cover", "list-cover", format!(r#"<div class="list-cover recent-art">{}</div>"#, icon("pie"))),
        list_more("your history", "head-more"),
        if tracks.is_empty() { String::new() } else { format!("{}{}", section_head("Songs you played here"), tracks_html(s, tracks, &page_opts(s, v))) }
    )
}

/// The rows of the queue page in the order they are numbered: the songs queued by
/// hand, then the rest of what plays. Also says how many of them are queued.
pub fn queue_rows(s: &State) -> (Vec<TrackItem>, usize) {
    // A queued song the app has not looked up yet is a row all the same (named
    // "..." until app::refresh_queue has fetched it): the queued rows stay in step
    // with `State::queue_uris` and `queue_uids`, which the remove buttons rely on.
    let placeholder = |uri: &String| item(Track::unknown(uri));
    let mut rows: Vec<TrackItem> = s.queue_uris.iter().map(|u| s.cache.get(u).cloned().unwrap_or_else(|| placeholder(u))).collect();
    let queued = rows.len();
    rows.extend(s.next_uris.iter().filter(|u| !s.queue_uris.contains(u)).filter_map(|u| s.cache.get(u).cloned()));
    (rows, queued)
}

/// The queue page. `v.tracks` holds its rows (`queue_rows`), the first `n_queued`
/// of them queued by hand.
fn queue_html(s: &State, v: &View, n_queued: usize) -> String {
    let rows: &[TrackItem] = v.tracks.as_deref().unwrap_or(&[]);
    let (queued, rest) = rows.split_at(n_queued.min(rows.len()));
    // (the same columns in the three lists of this page: the queued songs have a
    // button that takes them out again, the other rows keep its place empty)
    let opts = RowOpts { head: false, remove_btn: !queued.is_empty(), ..page_opts(s, v) };
    let now = s.now.as_ref().map(|t| {
        let album = match &t.album_uri {
            Some(u) => format!(r#"<span class="alink" data-album="{}">{}</span>"#, esc(u), esc(&t.album)),
            None => esc(&t.album),
        };
        let album = if opts.album { format!(r#"<div class="talbum">{album}</div>"#) } else { String::new() };
        // (a cell for every column the lists below have, in grid_cols' order)
        let pop = if opts.pop { pop_html(t) } else { String::new() };
        let cell = |shown: bool| if shown { "<div></div>" } else { "" };
        format!(
            r#"{}<div class="tracks now-row{}" style="--cols: {}"><div class="trow playing"><div class="tnum"><span class="n">{}</span></div>
        <div class="tmain"><img src="{}" alt=""><div class="ttext"><div class="tname">{}</div><div class="tartist">{}{}</div>{}</div></div>
        {album}{pop}{}{}
        <div></div><div class="tdur">{}</div><div></div>{}</div></div>"#,
            section_head("Now playing"),
            if opts.tags.is_some() { " tagged" } else { "" },
            grid_cols(&opts),
            playing_mark(),
            thumb(&t.image, small_thumbs()),
            esc(&t.name),
            explicit_flag(t),
            artist_links(t),
            opts.tags.as_ref().map(|here| tags_html(s, t, here)).unwrap_or_default(),
            cell(opts.rate),
            cell(opts.queue_btn),
            fmt(t.duration_ms),
            cell(opts.remove_btn),
        )
    });
    // what is queued by hand: how many songs, and how long they play together
    let queued_meta = if queued.is_empty() {
        String::new()
    } else {
        let total: f64 = queued.iter().map(|t| t.duration_ms).sum();
        format!(" · {} queued, {}", queued.len(), fmt_long(total))
    };
    let html = format!(
        r#"<div class="list-head">{cover}<div>
      <div class="list-kind">queue</div><h1 class="list-title" data-t>Queue</h1>
      <div class="list-meta">{meta}</div>
    </div>{more}</div>
    {now}
    {queued}
    {rest}
    {empty}"#,
        cover = drawn_cover("queue-cover", "list-cover", format!(r#"<div class="list-cover recent-art">{}</div>"#, icon("bookmark"))),
        more = list_more("the queue", "head-more"),
        meta = match &s.active_device_name {
            Some(n) => format!("playing on {}{queued_meta}", esc(n)),
            None => format!("nothing is playing{queued_meta}"),
        },
        now = now.as_deref().unwrap_or_default(),
        queued = if queued.is_empty() {
            String::new()
        } else {
            format!(
                r#"<div class="queue-head">{}<button class="chip icon-chip" id="queue-clear">{}Clear queue</button></div>{}"#,
                section_head("Next in queue"),
                icon("clear-queue"),
                tracks_html(s, queued, &opts)
            )
        },
        rest = if rest.is_empty() {
            String::new()
        } else {
            let from = if s.context.is_empty() { "what's playing".to_string() } else { s.context.clone() };
            format!(
                "{}{}",
                section_head(&format!("Next from: {from}")),
                tracks_html(s, rest, &RowOpts { offset: queued.len(), sel: opts.sel.clone(), tags: opts.tags.clone(), ..opts })
            )
        },
        empty = if now.is_none() && queued.is_empty() && rest.is_empty() { empty_html("play something and it shows up here~") } else { String::new() },
    );
    html
}

fn artist_html(s: &State, v: &View) -> String {
    if let Some(why) = &v.error {
        return error_html(why, false);
    }
    if v.loading {
        return loading();
    }
    let cards = |list: &[AlbumCard]| -> String {
        list.iter()
            .map(|al| {
                format!(
                    r#"<button class="card-item" data-album="{}">
      <img class="cov" src="{}" alt="" loading="lazy">
      <div class="t">{}</div>
      <div class="st">{}</div>
    </button>"#,
                    esc(&al.uri),
                    img(&al.image),
                    esc(&al.name),
                    if al.year > 0 { al.year.to_string() } else { String::new() }
                )
            })
            .collect()
    };
    let following = s.followed.contains(&v.uri);
    let mut meta = vec![];
    if !v.albums.is_empty() {
        meta.push(format!("{} albums", v.albums.len()));
    }
    if !v.singles.is_empty() {
        meta.push(format!("{} singles & EPs", v.singles.len()));
    }
    format!(
        r#"<div class="list-head artist-head"><img class="list-cover artist-cover" src="{img}" alt=""><div>
      <div class="list-kind">artist</div>
      <h1 class="list-title" style="font-size:{size}px"{tip}>{title}</h1>
      <div class="list-meta">{meta}</div>
    </div></div>
    <div class="list-actions">
      {play}
      <button class="chip icon-chip follow-btn {fcls}" id="artist-follow">{ficon}{flabel}</button>
      {bin}
      {more}
    </div>
    {popular}
    {albums}
    {singles}"#,
        img = v.image.as_deref().filter(|i| !i.is_empty()).map(esc).unwrap_or_else(|| NO_ARTIST.into()),
        size = if v.title.chars().count() > 24 { 40 } else { 60 },
        tip = full_name_tip(&v.title),
        title = esc(&v.title),
        meta = meta.join(" · "),
        play = if v.top.is_empty() {
            String::new()
        } else {
            format!(
                r#"{}
      <button class="icon-btn" id="list-shuffle" title="shuffle play">{}</button>"#,
                big_play("list-play", "round-play", crate::app::list_playing(s, v), &v.title),
                icon("shuffle")
            )
        },
        fcls = if following { "active" } else { "" },
        ficon = icon(if following { "following" } else { "follow" }),
        flabel = if following { "Following" } else { "Follow" },
        // the trash bin's chip (an extension: not there while it is off)
        bin = if crate::ext::is_on(s, "trash-bin") && v.uri.starts_with("spotify:artist:") { crate::trash::artist_chip(s, &v.uri) } else { String::new() },
        more = list_more(&v.title, ""),
        // (an artist's "Popular" list always says how popular: its order is that)
        popular = if v.top.is_empty() { String::new() } else { format!("{}{}", section_head("Popular"), tracks_html(s, &v.top, &RowOpts { pop: true, ..page_opts(s, v) })) },
        albums = if v.albums.is_empty() { String::new() } else { format!(r#"{}<div class="cards">{}</div>"#, section_head("Albums"), cards(&v.albums)) },
        singles = if v.singles.is_empty() { String::new() } else { format!(r#"{}<div class="cards">{}</div>"#, section_head("Singles and EPs"), cards(&v.singles)) },
    )
}

/// The three marks of an interlude ("pretty lyrics"): they fill up one after the
/// other while a long pause lasts (motion.rs). `after`: the line it follows (-1:
/// it stands before the first line). Drawn marks when all three frames are dropped
/// in (art/icons/interlude-1.png to -3.png), else hearts; dots in the Spotify look.
fn interlude_html(after: i64) -> String {
    let plain = crate::icons::plain();
    let mark = if !plain && crate::icons::frames("interlude", 3) == 3 {
        r#"<img class="lyr-mark" src="art/icons/interlude-1.png" alt="" draggable="false">"#
    } else if plain {
        r#"<span class="lyr-mark">•</span>"#
    } else {
        r#"<span class="lyr-mark">♥</span>"#
    };
    format!(r#"<p class="interlude" data-gap="{after}" aria-hidden="true">{}</p>"#, mark.repeat(3))
}

fn lyrics_view_html(s: &State) -> String {
    let Some(t) = &s.now else { return empty_html("play something first~") };
    // the song; under it comes the row of tools, while there are lines to use them on
    let head = format!(
        r#"<div class="lyr-head"><div class="list-kind">lyrics</div><h1 class="lyr-title">{}</h1><div class="lyr-artist">{}</div></div>"#,
        esc(&t.name),
        artist_links(t),
    );
    let Some(lines) = &s.lyrics else {
        let body = if s.lyrics_for.as_deref() != Some(t.id.as_str()) {
            loading_html("loading lyrics...")
        } else if crate::icons::has_art("no-lyrics") {
            r#"<div class="empty"><img class="empty-art" src="art/icons/no-lyrics.png" alt="">no lyrics for this song (｡•́︿•̀｡)</div>"#.to_string()
        } else {
            empty_html("no lyrics for this song (｡•́︿•̀｡)")
        };
        return format!("{head}{body}");
    };
    // lines that have their time are clicked to go there, and marked as the song
    // goes; the others are plain text
    let timed = crate::lyrics::timed(s);
    // (two extensions: nothing of theirs is drawn while they are off)
    let pretty = crate::ext::is_on(s, "pretty-lyrics");
    let roman = crate::ext::is_on(s, "romanize");
    let marks = pretty && timed;
    let mut body = String::new();
    if marks && crate::lyrics::gap_after(lines, -1) {
        body.push_str(&interlude_html(-1));
    }
    for (i, l) in lines.iter().enumerate() {
        let latin = if roman { crate::lyrics::romanize(&l.words) } else { None };
        let sub = latin.map(|text| format!(r#"<span class="lyr-sub">{}</span>"#, esc(&text))).unwrap_or_default();
        let line = if timed { format!(r#" data-line="{i}""#) } else { String::new() };
        body.push_str(&format!("<p{line}>{}{sub}</p>", esc(&l.words)));
        if marks && crate::lyrics::gap_after(lines, i as i64) {
            body.push_str(&interlude_html(i as i64));
        }
    }
    // "pretty lyrics": the cover, small and blurred, drifts behind the lines (motion.rs)
    let cover = t.image.as_deref().filter(|u| pretty && !u.is_empty());
    let bg = cover.map(|u| format!(r#"<div class="lyr-bg" aria-hidden="true"><img src="{}" alt="" draggable="false"></div>"#, esc(u))).unwrap_or_default();
    // (the tools stay in sight while the lines scroll under them: style.css)
    let tools = format!(r#"<div class="lyr-tools" id="lyr-tools">{}</div>"#, crate::lyrics::tools_html(s));
    format!(
        r#"{bg}{head}{tools}<div class="lyrics-view{}{}{}" id="lyrics-view"{} style="{}">{body}</div>"#,
        if timed { "" } else { " unsynced" },
        if s.lyr_cfg.centered() { " center" } else { "" },
        if pretty { " pretty" } else { "" },
        // (said both ways: in a Hebrew interface the page itself runs from the right)
        if s.lyr.rtl { r#" dir="rtl""# } else { r#" dir="ltr""# },
        crate::lyrics::view_style(&s.lyr_cfg),
    )
}

/// The main panel for the current page. Also fills `view.shown` / queue rows.
pub fn page_html(s: &mut State) -> String {
    // The page is taken out of the state while its HTML is made and put back after,
    // so its lists are not copied. Until then `s.view` is empty: everything below
    // gets the page as `v`.
    let mut v = std::mem::take(&mut s.view);
    // Rows are selected by their number: a selection that no longer fits the rows is
    // let go before they are drawn (View::fit_sel). A list page and the queue work
    // their rows out first, below.
    if !matches!(v.name.as_str(), "list" | "queue") {
        v.fit_sel();
    }
    let html = match v.name.as_str() {
        "home" => home_html(s),
        "library" => library_html(s),
        "list" => {
            // an order that is not offered any more (the page was left sorted by
            // "Your rating" and the heart ratings were switched off meanwhile) is
            // let go for good: the page is not a reordered one (`is_reordered`)
            if !sort_offered(s, &v.sort_key) {
                v.sort_key.clear();
                v.sort_desc = false;
            }
            if v.tracks.is_some() && !v.loading {
                v.shown = Some(shown_tracks(s, &v));
            }
            v.fit_sel();
            list_html(s, &v)
        }
        "queue" => {
            let (rows, n_queued) = queue_rows(s);
            v.tracks = Some(rows);
            v.shown = None;
            v.fit_sel();
            queue_html(s, &v, n_queued)
        }
        "lyrics" => lyrics_view_html(s),
        "artist" => artist_html(s, &v),
        "search" => search_html(s, &v),
        "recent" => recent_html(s, &v),
        "shelf" => shelf_page_html(s, &v),
        "customize" => crate::customize::html(s, &v),
        // a page some part of the app added (see pages.rs)
        _ => crate::pages::html(s, &v).unwrap_or_default(),
    };
    s.view = v;
    html
}
