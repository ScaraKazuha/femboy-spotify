//! New releases (Spicetify's New Releases app): the new albums and singles of the
//! artists you follow, on a page of their own.
//!
//! The app's side does the asking and keeps what it found in a file (`new_releases`
//! in src/api.rs). At start only that file is read, to put a dot on the sidebar
//! button when something in it is new; Spotify is asked when the page is opened
//! and, once per start, two minutes in, if the last answer is older than six hours.

use std::cell::{Cell, RefCell};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::app;
use crate::bridge::{self, invoke};
use crate::icons::icon;
use crate::state::st;
use crate::types::{ReleaseCard, Releases};
use crate::util::*;
use crate::views::{self, section_head};

/// How long an answer is good for (ms): the app's side keeps to the same six hours.
const FRESH_MS: f64 = 6.0 * 3600.0 * 1000.0;
/// The one look at Spotify per start comes this long after it (ms), never earlier:
/// the start has enough to load.
const FIRST_LOOK_MS: u32 = 120_000;
const DAYS: [u32; 3] = [7, 30, 90];
/// (store value, label)
const KINDS: [(&str, &str); 3] = [("both", "Albums and singles"), ("albums", "Albums"), ("singles", "Singles")];

/// What the page lists (the store key "releases").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cfg {
    /// how many days back: 7, 30 or 90
    pub days: u32,
    /// both | albums | singles
    pub kinds: String,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg { days: 30, kinds: "both".into() }
    }
}

impl Cfg {
    /// The same with anything it cannot be put right (a stored value may come from
    /// a backup).
    pub fn fit(self) -> Self {
        let usual = Cfg::default();
        Cfg {
            days: if DAYS.contains(&self.days) { self.days } else { usual.days },
            kinds: if KINDS.iter().any(|(k, _)| *k == self.kinds) { self.kinds } else { usual.kinds },
        }
    }

    fn load() -> Self {
        store_get("releases", Cfg::default()).fit()
    }
}

thread_local! {
    /// what the app's side answered last, and for how many days back
    static DATA: RefCell<Option<(Releases, u32)>> = const { RefCell::new(None) };
    /// Spotify is being asked right now
    static BUSY: Cell<bool> = const { Cell::new(false) };
    /// how far the asking is: (requests answered, requests in all)
    static PROGRESS: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    static LISTENING: Cell<bool> = const { Cell::new(false) };
    /// why the last asking failed ("": it did not)
    static FAILED: RefCell<String> = const { RefCell::new(String::new()) };
    /// the sidebar button has its dot
    static DOT: Cell<bool> = const { Cell::new(false) };
    /// the opened page Spotify was last asked for (see `page_drawn`)
    static ASKED_FOR: Cell<u64> = const { Cell::new(0) };
}

fn on_page() -> bool {
    st(|s| s.view.name == "releases")
}

fn redraw() {
    if on_page() {
        app::render();
    }
}

/// Asks the app's side (`mode`: cache | normal | force, see src/main.rs) and
/// keeps the answer.
async fn ask(mode: &str) -> Result<(), String> {
    let days = Cfg::load().days;
    let got = invoke::<Releases>("new_releases", json!({ "days": days, "mode": mode })).await?;
    DATA.with(|d| *d.borrow_mut() = Some((got, days)));
    Ok(())
}

/// At start: what was found last time is read from the file (Spotify is not
/// asked, nothing is loaded) and gives the sidebar button its dot. Then one timer
/// for the one look at Spotify this start makes by itself.
pub fn start() {
    spawn(async {
        let _ = ask("cache").await;
        mark_dot();
    });
    later(FIRST_LOOK_MS, || {
        let stale = DATA.with(|d| d.borrow().as_ref().is_none_or(|(r, _)| js_sys::Date::now() - r.fetched_ms > FRESH_MS));
        if stale {
            fetch("normal", true);
        }
    });
}

/// Has the app's side found something since the page was last looked at?
fn has_new() -> bool {
    let seen: f64 = store_get("releasesSeen", 0.0);
    DATA.with(|d| d.borrow().as_ref().is_some_and(|(r, _)| r.cards.iter().any(|c| c.first_seen_ms > seen)))
}

/// Puts the dot on the sidebar button, or takes it off: on while something is new
/// and the page is not the one on screen. (Also called when the sidebar's buttons
/// are drawn again: the dot is a class on the button.)
pub fn mark_dot() {
    let dot = has_new() && !on_page();
    DOT.with(|d| d.set(dot));
    for b in doc_query_all(r#".side-btn[data-nav="releases"]"#) {
        toggle(&b, "has-dot", dot);
    }
}

/// The dot as it stands, for buttons that were just drawn (no storage is read).
pub fn redraw_dot() {
    if DOT.with(|d| d.get()) {
        for b in doc_query_all(r#".side-btn[data-nav="releases"]"#) {
            add_class(&b, "has-dot");
        }
    }
}

/// Everything that is listed now has been seen: the dot goes.
fn mark_seen() {
    store_set("releasesSeen", &js_sys::Date::now());
    if DOT.with(|d| d.replace(false)) {
        mark_dot();
    }
}

/// Asks Spotify (through the app's side) and shows the answer. One asking at a
/// time. `quiet`: nobody asked for it (the look two minutes after start), so a
/// failure is not said.
fn fetch(mode: &'static str, quiet: bool) {
    if BUSY.with(|b| b.replace(true)) {
        return;
    }
    // how far the asking is, said by the app's side on the way
    if !LISTENING.with(|l| l.replace(true)) {
        bridge::listen("releases-progress", |v| {
            let n = |key: &str| v[key].as_u64().unwrap_or(0);
            PROGRESS.with(|p| p.set((n("done"), n("total"))));
            // (only the line is written again, not the page)
            if let Some(line) = try_el("rel-progress") {
                set_text(&line, &progress_text());
            }
        });
    }
    PROGRESS.with(|p| p.set((0, 0)));
    FAILED.with(|f| f.borrow_mut().clear());
    redraw();
    spawn(async move {
        let got = ask(mode).await;
        BUSY.with(|b| b.set(false));
        if let Err(e) = got {
            if !quiet {
                toast(format!("couldn't look for new releases: {e}"));
            }
            FAILED.with(|f| *f.borrow_mut() = e);
        }
        // (the number of days was changed while Spotify was asked: the answer is
        // cut to the new number, from the file)
        if DATA.with(|d| d.borrow().as_ref().is_some_and(|(_, days)| *days != Cfg::load().days)) {
            let _ = ask("cache").await;
        }
        if on_page() {
            mark_seen();
            app::render();
        } else {
            mark_dot();
        }
    });
}

/// The page was drawn (app::render): what it lists is seen, and Spotify is asked
/// once for every time the page is opened, if the answer at hand is not fresh.
pub fn page_drawn() {
    mark_seen();
    let seq = st(|s| s.view.seq);
    if ASKED_FOR.with(|a| a.replace(seq)) == seq {
        return;
    }
    let fresh = DATA.with(|d| d.borrow().as_ref().is_some_and(|(r, _)| js_sys::Date::now() - r.fetched_ms <= FRESH_MS));
    if !fresh {
        fetch("normal", false);
    }
}

fn progress_text() -> String {
    match PROGRESS.with(|p| p.get()) {
        (_, 0) => String::new(),
        (done, total) => format!("{done} / {total}"),
    }
}

/// Which group a release goes in: 0 = today, 1 = this week, 2 = earlier. `age`:
/// how many days ago it came out (less than 0: its day has not come here yet). A
/// release without its day is never "today" or "this week".
pub fn group_of(age: f64, precise: bool) -> usize {
    if !precise {
        2
    } else if age <= 0.0 {
        0
    } else if age < 7.0 {
        1
    } else {
        2
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "Nov 28" for a release's day (its date has no time zone: read as it stands);
/// the year alone when the day is not known.
fn day_text(c: &ReleaseCard) -> String {
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(c.date_ms));
    if !c.precise {
        return d.get_utc_full_year().to_string();
    }
    format!("{} {}", MONTHS[(d.get_utc_month() as usize).min(11)], d.get_utc_date())
}

fn card_html(c: &ReleaseCard) -> String {
    format!(
        r#"<button class="card-item" data-album="{}">
      <img class="cov" src="{}" alt="" loading="lazy">
      <div class="t">{}</div>
      <div class="st">{} · {} · {}</div>
    </button>"#,
        esc(&c.uri),
        views::img(&c.image),
        esc(&c.name),
        esc(&c.artist),
        if c.kind == "single" { "single" } else { "album" },
        day_text(c),
    )
}

/// The page. (Built while the state is held: it does not use `st`.)
pub fn html() -> String {
    let cfg = Cfg::load();
    let busy = BUSY.with(|b| b.get());
    let chip = |cz: String, label: &str, on: bool| format!(r#"<button class="chip {}" data-cz="{cz}">{label}</button>"#, if on { "active" } else { "" });
    let kinds: String = KINDS.iter().map(|(k, label)| chip(format!("rel:kind:{k}"), label, cfg.kinds == *k)).collect();
    let days: String = DAYS.iter().map(|d| chip(format!("rel:days:{d}"), &format!("{d} days"), cfg.days == *d)).collect();
    let (meta, partial, groups) = DATA.with(|d| {
        let d = d.borrow();
        let Some((r, _)) = d.as_ref() else { return (String::new(), false, String::new()) };
        let meta = if r.fetched_ms > 0.0 { format!("looked {}", ago(Some(r.fetched_ms))) } else { "not looked yet".to_string() };
        let today = today_day();
        let wanted = |c: &&ReleaseCard| match cfg.kinds.as_str() {
            "albums" => c.kind != "single",
            "singles" => c.kind == "single",
            _ => true,
        };
        let mut groups = [String::new(), String::new(), String::new()];
        for c in r.cards.iter().filter(wanted) {
            groups[group_of(today - (c.date_ms / DAY_MS).floor(), c.precise)].push_str(&card_html(c));
        }
        let html: String = ["Today", "This week", "Earlier"]
            .iter()
            .zip(&groups)
            .filter(|(_, cards)| !cards.is_empty())
            .map(|(title, cards)| format!(r#"{}<div class="cards">{cards}</div>"#, section_head(title)))
            .collect();
        (meta, r.partial, html)
    });
    // while Spotify is asked: a line that says so, over what is there already
    let loader = if busy {
        format!(
            r#"<p class="rel-note">asking your artists… the first time takes a few minutes <b id="rel-progress">{}</b></p>"#,
            progress_text()
        )
    } else {
        String::new()
    };
    let failed = FAILED.with(|f| f.borrow().clone());
    let note = if busy {
        String::new()
    } else if !failed.is_empty() {
        format!(r#"<p class="rel-note">couldn't ask Spotify ({}): this is what was found before</p>"#, esc(&failed))
    } else if partial {
        r#"<p class="rel-note">Spotify stopped answering on the way, so some releases may be missing: "refresh" goes on from here</p>"#.to_string()
    } else {
        String::new()
    };
    let body = if !groups.is_empty() {
        groups
    } else if busy {
        String::new()
    } else {
        views::empty_html(&format!("nothing new from the artists you follow in the last {} days~", cfg.days))
    };
    format!(
        r#"<div class="list-head"><div class="list-cover recent-art">{pic}</div><div>
      <div class="list-kind">from the artists you follow</div>
      <h1 class="list-title" data-t>New releases</h1>
      <div class="list-meta">{meta}</div>
    </div></div>
    <div class="chips rel-chips">{kinds}<span class="rel-gap"></span>{days}<span class="rel-gap"></span>
      <button class="chip icon-chip" data-cz="rel:refresh"{off}>{again}refresh</button></div>
    {loader}{note}{body}"#,
        pic = icon("new-releases"),
        off = if busy { " disabled" } else { "" },
        again = icon("reset"),
    )
}

/// A click on one of the page's controls (`data-cz="rel:<arg>"`).
pub fn click(arg: &str) {
    match arg.split_once(':').unwrap_or((arg, "")) {
        ("refresh", _) => fetch("force", false),
        ("kind", kind) => {
            store_set("releases", &Cfg { kinds: kind.to_string(), ..Cfg::load() }.fit());
            redraw();
        }
        ("days", days) => {
            store_set("releases", &Cfg { days: days.parse().unwrap_or(0), ..Cfg::load() }.fit());
            // the other number of days is cut from the file: Spotify is not asked
            // (an asking that runs now does the same when it is done)
            if BUSY.with(|b| b.get()) {
                return redraw();
            }
            spawn(async {
                let _ = ask("cache").await;
                redraw();
            });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_grouped_by_its_day() {
        assert_eq!(group_of(0.0, true), 0);
        // (its day has not come here yet: out already further east)
        assert_eq!(group_of(-1.0, true), 0);
        assert_eq!((group_of(1.0, true), group_of(6.0, true)), (1, 1));
        assert_eq!((group_of(7.0, true), group_of(80.0, true)), (2, 2));
        // without its day it is never "today" or "this week"
        assert_eq!((group_of(0.0, false), group_of(3.0, false), group_of(200.0, false)), (2, 2, 2));
    }

    #[test]
    fn what_the_page_lists_is_put_right() {
        assert_eq!(Cfg { days: 31, kinds: "eps".into() }.fit(), Cfg::default());
        let mine = Cfg { days: 90, kinds: "singles".into() };
        assert_eq!(mine.clone().fit(), mine);
        let read: Cfg = serde_json::from_str(r#"{"days":7}"#).unwrap();
        assert_eq!(read, Cfg { days: 7, kinds: "both".into() });
    }
}
