//! The full view (Spicetify's Full App Display): what plays over the whole window,
//! with a soft blurred cover behind it, the line that is sung and the song that
//! comes next. It is the overlay `#fad` of index.html, not another window.
//!
//! While it is closed nothing of it runs: app.rs asks `State::fad_open` before it
//! calls any of the `draw_*` functions here, and motion.rs moves its background
//! only while it is open and on screen.

use std::cell::{Cell, RefCell};

use serde::{Deserialize, Serialize};
use web_sys::Element;

use crate::app;
use crate::bridge;
use crate::icons::set_icon;
use crate::state::st;
use crate::types::TrackItem;
use crate::util::*;
use crate::views;

// ---------- settings ----------

/// What the full view shows (store key "fad"; the switches are on the Extensions tab).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FadCfg {
    /// previous / play / next / like under the song
    pub controls: bool,
    /// the line that is sung now
    pub lyrics: bool,
    /// the song that comes next
    pub next: bool,
    /// the cover above the song's name (else next to it)
    pub vertical: bool,
    /// the window fills the whole screen while the view is open
    pub os_fullscreen: bool,
}

impl Default for FadCfg {
    fn default() -> Self {
        FadCfg { controls: true, lyrics: true, next: true, vertical: false, os_fullscreen: true }
    }
}

/// The switches of the "Full view" row: (the option, its label, what it does).
pub const OPTIONS: [(&str, &str, &str); 5] = [
    ("controls", "buttons", "previous, play, next and like under the song"),
    ("lyrics", "lyrics", "the line that is sung now"),
    ("next", "next up", "the song that comes next"),
    ("vertical", "cover on top", "the cover above the song's name instead of next to it"),
    ("os_fullscreen", "whole screen", "the window fills the whole screen while the full view is open"),
];

impl FadCfg {
    pub fn load() -> Self {
        store_get("fad", FadCfg::default())
    }

    fn save(&self) {
        store_set("fad", self);
    }

    /// Is the option `key` (one of `OPTIONS`) on?
    pub fn get(&self, key: &str) -> bool {
        match key {
            "controls" => self.controls,
            "lyrics" => self.lyrics,
            "next" => self.next,
            "vertical" => self.vertical,
            "os_fullscreen" => self.os_fullscreen,
            _ => false,
        }
    }

    /// Switches the option `key`; hands back what it is now (`None`: no such option).
    fn flip(&mut self, key: &str) -> Option<bool> {
        let option = match key {
            "controls" => &mut self.controls,
            "lyrics" => &mut self.lyrics,
            "next" => &mut self.next,
            "vertical" => &mut self.vertical,
            "os_fullscreen" => &mut self.os_fullscreen,
            _ => return None,
        };
        *option = !*option;
        Some(*option)
    }
}

/// One of the small switches of the "Full view" row was pressed (`el`). Switched in
/// place: nothing else on the page changes with it.
pub fn flip_option(key: &str, el: &Element) {
    let Some((on, cfg)) = st(|s| s.fad.flip(key).map(|on| (on, s.fad.clone()))) else { return };
    cfg.save();
    let _ = el.set_attribute("aria-checked", if on { "true" } else { "false" });
    if is_open() {
        show_options(&cfg);
    }
}

/// The options as classes on the view (style.css hides and arranges with them).
fn show_options(cfg: &FadCfg) {
    let view = el("fad");
    toggle(&view, "no-controls", !cfg.controls);
    toggle(&view, "no-lyrics", !cfg.lyrics);
    toggle(&view, "no-next", !cfg.next);
    toggle(&view, "vertical", cfg.vertical);
}

// ---------- opening and closing ----------

thread_local! {
    /// Did the window fill the screen before the view made it? Kept while the view
    /// is open with "whole screen" on: closing puts back exactly this.
    static WAS_FULLSCREEN: Cell<Option<bool>> = const { Cell::new(None) };
    /// what `tick` drew last: the bar, the clock (written only when they change)
    static TICK_LAST: RefCell<(String, String)> = RefCell::default();
}

/// Is the full view open? Uses `st`: never call it inside an `st` closure (ask
/// `State::fad_open` there).
pub fn is_open() -> bool {
    st(|s| s.fad_open)
}

/// The fullscreen button, the "Full view" entry of the song menu, F11.
pub fn open_or_close() {
    if is_open() { close() } else { open() }
}

pub fn open() {
    // (the mini player and the lyrics strip have no room for it)
    let cfg = match st(|s| if s.fad_open || s.small() { None } else { Some(s.fad.clone()) }) {
        Some(cfg) => cfg,
        None => return,
    };
    // nothing of the page under it stays open above it
    crate::menu::close();
    crate::hints::clear();
    app::toggle_devices(Some(false));
    st(|s| s.fad_open = true);
    show_options(&cfg);
    TICK_LAST.with(|l| *l.borrow_mut() = Default::default());
    // a record half behind the cover, when its picture was dropped in (motion.rs turns it)
    if crate::icons::has_art("vinyl") && !crate::icons::plain() {
        el("fad-vinyl").set_inner_html(r#"<img src="art/icons/vinyl.png" alt="" draggable="false">"#);
    }
    remove_class(&el("fad"), "hidden");
    set_icon(&el("btn-full"), "fullscreen-exit");
    // everything it shows, at once: the song, the clock, the line that is sung (the
    // line would otherwise only come when the next one starts) and what comes next
    app::render_now();
    app::tick();
    app::resync_lyrics();
    app::refresh_next_up();
    crate::motion::set_fad(true);
    if cfg.os_fullscreen {
        spawn(async {
            let was = bridge::is_fullscreen().await;
            // (closed again while the window was asked: nothing was changed, nothing to put back)
            if !is_open() {
                return;
            }
            // (opened, closed and opened again in one breath: the first answer is
            // the one from before the view touched the window)
            if WAS_FULLSCREEN.with(|w| w.get()).is_none() {
                WAS_FULLSCREEN.with(|w| w.set(Some(was)));
            }
            if !was {
                bridge::set_fullscreen(true).await;
            }
        });
    }
}

/// Takes the view off the screen. Hands back what the window has to be put back
/// to (`Some(false)`: it did not fill the screen before the view opened).
fn shut() -> Option<bool> {
    if !st(|s| std::mem::replace(&mut s.fad_open, false)) {
        return None;
    }
    crate::motion::set_fad(false);
    add_class(&el("fad"), "hidden");
    // its pictures are let go: a closed view keeps nothing in memory
    for id in ["fad-bg", "fad-cover", "fad-vinyl", "fad-next"] {
        el(id).set_inner_html("");
    }
    set_icon(&el("btn-full"), "fullscreen");
    WAS_FULLSCREEN.with(|w| w.take())
}

/// What `shut` leaves to do: the page under the view was not drawn while it was
/// covered, nor were the side panel's lyrics and its "next up".
fn uncovered() {
    app::render();
    uncovered_side();
}

/// The side panel's part of `uncovered`.
fn uncovered_side() {
    app::resync_lyrics();
    app::refresh_next_up();
}

pub fn close() {
    if !is_open() {
        return;
    }
    let was = shut();
    uncovered();
    if let Some(was) = was {
        spawn(bridge::set_fullscreen(was));
    }
}

/// Closes the view for a page that is opened right now (`app::go`): that page is
/// about to be drawn, so the one under the view is not drawn first.
pub fn make_way() {
    if !is_open() {
        return;
    }
    let was = shut();
    uncovered_side();
    if let Some(was) = was {
        spawn(bridge::set_fullscreen(was));
    }
}

/// The same for what changes the window next (the mini player), which has to wait
/// until the window is back as it was: it gets what `bridge::set_fullscreen` is to
/// be told (`None`: nothing to put back).
pub fn close_for_window() -> Option<bool> {
    if !is_open() {
        return None;
    }
    let was = shut();
    uncovered();
    was
}

/// A click on one of the view's buttons (`data-cz="fad:<arg>"`): the same as the
/// player bar's.
pub fn click(arg: &str) {
    match arg {
        "close" => close(),
        "prev" => app::prev(),
        "play" => app::toggle_play(),
        "next" => app::next(),
        "like" => app::save_current(),
        _ => {}
    }
}

// ---------- drawing (app.rs calls these only while the view is open) ----------

/// Shows a picture in one of the view's boxes, unless it is there already (the
/// same picture put in again would be loaded and painted once more).
fn set_picture(id: &str, src: &str) {
    let boxed = el(id);
    if query(&boxed, "img").is_some_and(|im| attr(&im, "src").as_deref() == Some(src)) {
        return;
    }
    boxed.set_inner_html(&format!(r#"<img src="{}" alt="" draggable="false">"#, esc(src)));
}

/// The song that plays: its cover (and the same one, small, as the blurred
/// background), its name and who it is by.
pub fn draw_now(t: Option<&TrackItem>) {
    let small = t.and_then(|t| t.image.as_deref()).filter(|u| !u.is_empty());
    let large = t.and_then(|t| t.image_large.as_deref()).filter(|u| !u.is_empty()).or(small);
    set_picture("fad-cover", large.unwrap_or(views::PLACEHOLDER));
    // (the Spotify look's view is plain black: no picture behind it, nothing to move)
    match small.filter(|_| !crate::icons::plain()) {
        Some(src) => set_picture("fad-bg", src),
        // (no cover: the look's own background)
        None => el("fad-bg").set_inner_html(""),
    }
    // (the frames find the new background on their next look)
    crate::motion::look_again();
    for id in ["fad-name", "fad-artist"] {
        own_words(&el(id), t.is_none());
    }
    set_text(&el("fad-name"), t.map(|t| t.name.as_str()).unwrap_or("nothing yet~"));
    set_text(&el("fad-artist"), t.map(|t| t.artists.as_str()).unwrap_or("pick a song ♡"));
}

pub fn draw_play(playing: bool) {
    set_icon(&el("fad-play"), if playing { "pause" } else { "play" });
}

/// The liked mark of the song that plays.
pub fn draw_saved(saved: bool) {
    let b = el("fad-like");
    set_icon(&b, if saved { "check-circle" } else { "plus-circle" });
    toggle(&b, "saved", saved);
}

/// The bar and the clock, four times a second; the page is only written to when
/// one of them changes.
pub fn tick(pos: f64, dur: f64) {
    let bar = format!("{:.2}%", if dur > 0.0 { pos / dur * 100.0 } else { 0.0 });
    let clock = format!("{} / {}", fmt(pos), fmt(dur));
    let (bar_changed, clock_changed) = TICK_LAST.with(|l| {
        let mut l = l.borrow_mut();
        let changed = (l.0 != bar, l.1 != clock);
        *l = (bar.clone(), clock.clone());
        changed
    });
    if bar_changed {
        set_style(&el("fad-fill"), "width", &bar);
    }
    if clock_changed {
        set_text(&el("fad-time"), &clock);
    }
}

/// The line that is sung now ("": none, or the lyrics have no times).
pub fn draw_line(words: &str) {
    set_text(&el("fad-line"), words);
}

/// The song that comes next (`None`: nothing is known to follow).
pub fn draw_next(t: Option<&TrackItem>) {
    let block = el("fad-next");
    toggle(&block, "hidden", t.is_none());
    let Some(t) = t else { return block.set_inner_html("") };
    if attr(&block, "data-uri").as_deref() == Some(t.uri.as_str()) && query(&block, "img").is_some() {
        return;
    }
    let _ = block.set_attribute("data-uri", &t.uri);
    block.set_inner_html(&format!(
        r#"<img src="{}" alt="" draggable="false"><span class="fad-next-text"><span class="fad-next-label">next up</span><span class="fad-next-name">{}</span><span class="fad-next-artist">{}</span></span>"#,
        views::thumb(&t.image, views::small_thumbs()),
        esc(&t.name),
        esc(&t.artists),
    ));
}

// ---------- the "Full view" row of the Extensions tab ----------

/// The row with its small switches. (Called while the page's HTML is built inside
/// `st`: it gets the options, it never asks the state.)
pub fn options_html(cfg: &FadCfg) -> String {
    let switches: String = OPTIONS
        .iter()
        .map(|(key, label, tip)| {
            format!(
                r#"<button class="cz-opt" role="switch" aria-checked="{}" data-cz="fad-opt:{key}" data-tip="{tip}" aria-label="{tip}">{label}<span class="switch"><i></i></span></button>"#,
                cfg.get(key),
            )
        })
        .collect();
    format!(
        r#"<div class="cz-row cz-side cz-fad">{}<span class="cz-text"><span class="cz-name">Full view</span><span class="cz-desc">what plays over the whole window: the fullscreen button of the player bar, or F11</span></span>
      <span class="cz-opts">{switches}</span>
    </div>"#,
        crate::icons::icon("full-view"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_of_the_row_is_an_option() {
        let mut cfg = FadCfg::default();
        for (key, ..) in OPTIONS {
            let before = cfg.get(key);
            assert_eq!(cfg.flip(key), Some(!before), "{key}");
            assert_eq!(cfg.get(key), !before, "{key}");
        }
        assert_eq!(cfg.flip("no-such-option"), None);
        assert!(!cfg.get("no-such-option"));
    }

    #[test]
    fn saved_options_with_parts_missing_still_read() {
        let cfg: FadCfg = serde_json::from_str(r#"{"vertical":true}"#).unwrap();
        assert_eq!(cfg, FadCfg { vertical: true, ..FadCfg::default() });
        // the window fills the screen unless that was switched off
        assert!(FadCfg::default().os_fullscreen);
    }
}
