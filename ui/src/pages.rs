//! Pages that parts of the app add to the main panel (what Spicetify calls custom
//! apps), and which buttons the sidebar shows, in which order (its sidebar config).
//!
//! A page is a row in `PAGES` plus an arm in `html`. It is opened with `open`, from
//! its card on the Library page, from the sidebar when the user put it there on the
//! Layout tab, and from whatever else its own part of the app offers.

use serde::{Deserialize, Serialize};

use crate::app;
use crate::state::{State, View, st};
use crate::util::{store_get, store_remove, store_set};

pub struct Page {
    /// also the page's `View::name` and its `data-nav` in the sidebar
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    /// its sidebar button is there until the user hides it (see the note on `PAGES`)
    pub default_shown: bool,
    /// the extension it belongs to: while that one is off the page is offered nowhere
    pub ext: Option<&'static str>,
}

/// Every page. The parts of the app that have a page add it here.
///
/// Room in the sidebar: the window is always laid out about 880 px high (the app
/// zooms the page to fit), and the six buttons it has leave about 236 px for the
/// playlist thumbnails. So AT MOST ONE page may have `default_shown: true`; every
/// other page is reached from its card on the Library page, and gets a sidebar
/// button only when the user switches it on on the Layout tab.
pub const PAGES: &[Page] = &[
    Page { id: "trash", title: "Trash bin", icon: "trash", default_shown: false, ext: Some("trash-bin") },
    Page { id: "bookmarks", title: "Bookmarks", icon: "bookmarks", default_shown: false, ext: Some("bookmarks") },
    Page { id: "stats", title: "Stats", icon: "stats", default_shown: false, ext: None },
    // (the one page that is in the sidebar from the start)
    Page { id: "releases", title: "New releases", icon: "new-releases", default_shown: true, ext: None },
];

pub fn find(id: &str) -> Option<&'static Page> {
    PAGES.iter().find(|p| p.id == id)
}

/// May the page be shown and offered (its extension is on, or it has none)?
pub fn is_offered(s: &State, p: &Page) -> bool {
    p.ext.is_none_or(|e| crate::ext::is_on(s, e))
}

/// The pages that are offered now, for the code that already holds the state.
pub fn offered(s: &State) -> Vec<&'static Page> {
    PAGES.iter().filter(|p| is_offered(s, p)).collect()
}

/// Opens the page `id` (nothing happens for a page that is not offered, or that is
/// the one on screen).
pub fn open(id: &str) {
    let view = st(|s| find(id).filter(|p| is_offered(s, p) && s.view.name != p.id).map(|p| s.new_view(p.id)));
    if let Some(view) = view {
        app::go(view, true);
    }
}

/// The HTML of the page `v`, or `None` when `v` is not one of `PAGES`.
pub fn html(s: &State, v: &View) -> Option<String> {
    let page = find(&v.name)?;
    if !is_offered(s, page) {
        // (still in "back" after its extension was switched off)
        return Some(crate::views::empty_html("this page is switched off (its switch is on the Extensions tab)"));
    }
    // each page's own part of the app adds its arm here
    match page.id {
        "trash" => Some(crate::trash::html(s)),
        "bookmarks" => Some(crate::bookmarks::html(s)),
        "stats" => Some(crate::stats::html(s)),
        "releases" => Some(crate::releases::html()),
        _ => None,
    }
}

// ---------- the sidebar's buttons ----------

/// The sidebar's own buttons, in their usual order: (id, what its tip says, icon).
/// The cat, the playlist thumbnails and the logout ribbon are not here: they are
/// always there and never move.
pub const SIDE_FIXED: [(&str, &str, &str); 5] = [
    ("library", "your library", "library"),
    ("create", "create", "plus-circle"),
    ("liked", "liked songs", "heart"),
    ("queue", "queue", "bookmark"),
    ("recent", "recently played", "pie"),
];

/// One button of the sidebar as the store keeps it (key "sidebar": a list of these,
/// in the order the buttons stand).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SideEntry {
    pub id: String,
    pub hidden: bool,
}

/// The most playlist thumbnails the sidebar shows (store key "sideThumbs").
pub const THUMBS_MAX: usize = 40;
const THUMBS_DEFAULT: usize = 12;
/// How many playlists can be pinned (store key "sidePins"): as many as there can be thumbnails.
pub const PINS_MAX: usize = THUMBS_MAX;

/// Everything that can be a sidebar button: (id, shown until the user hides it).
fn side_known() -> Vec<(&'static str, bool)> {
    let fixed = SIDE_FIXED.iter().map(|(id, _, _)| (*id, true));
    fixed.chain(PAGES.iter().map(|p| (p.id, p.default_shown))).collect()
}

/// A saved list made to fit the buttons there are: one that no longer exists is
/// dropped, one the list does not know yet goes to its end (hidden, unless it is
/// shown by default). An empty list gives the usual sidebar.
pub fn tidy_sidebar(saved: Vec<SideEntry>, known: &[(&str, bool)]) -> Vec<SideEntry> {
    let mut list: Vec<SideEntry> = Vec::new();
    for e in saved {
        if known.iter().any(|(id, _)| *id == e.id) && !list.iter().any(|x| x.id == e.id) {
            list.push(e);
        }
    }
    for (id, shown) in known {
        if !list.iter().any(|x| x.id == *id) {
            list.push(SideEntry { id: (*id).to_string(), hidden: !shown });
        }
    }
    list
}

/// The sidebar's buttons in the user's order. (A page whose extension is off stays
/// in the list, so it is back in its place when the extension comes on again;
/// `side_button` says whether a button is there to draw.)
pub fn sidebar() -> Vec<SideEntry> {
    fit_sidebar(store_get("sidebar", Vec::new()))
}

/// A list of sidebar buttons from anywhere (the store, a backup) made to fit the
/// buttons this app has.
pub fn fit_sidebar(saved: Vec<SideEntry>) -> Vec<SideEntry> {
    tidy_sidebar(saved, &side_known())
}

/// What the sidebar button `id` shows: (its tip, its icon). `None` for a page that
/// is not offered now.
pub fn side_button(s: &State, id: &str) -> Option<(&'static str, &'static str)> {
    if let Some((_, tip, icon)) = SIDE_FIXED.iter().find(|(x, _, _)| *x == id) {
        return Some((*tip, *icon));
    }
    find(id).filter(|p| is_offered(s, p)).map(|p| (p.title, p.icon))
}

/// Moves the button `id` one place up or down, past the buttons that are not
/// offered now, and saves the list.
pub fn move_side(id: &str, up: bool) {
    let mut list = sidebar();
    // (where the buttons that can be seen on the Layout tab are in the list)
    let listed: Vec<usize> = st(|s| (0..list.len()).filter(|i| side_button(s, &list[*i].id).is_some()).collect());
    let Some(from) = listed.iter().position(|i| list[*i].id == id) else { return };
    let to = if up { from.checked_sub(1) } else { Some(from + 1).filter(|t| *t < listed.len()) };
    let Some(to) = to else { return };
    list.swap(listed[from], listed[to]);
    store_set("sidebar", &list);
}

/// Hides the button `id`, or shows it again, and saves the list.
pub fn toggle_side(id: &str) {
    let mut list = sidebar();
    let Some(e) = list.iter_mut().find(|e| e.id == id) else { return };
    e.hidden = !e.hidden;
    store_set("sidebar", &list);
}

/// How many of the sidebar's buttons stand above the divider (store key
/// "sideOpen"), not counting the first one, which always stays. The divider is
/// dragged like a slider: pulled up, the buttons move up with it and leave under the
/// first one, and the playlists get their room. Nothing stored:
/// all of them.
pub fn side_shown() -> usize {
    store_get("sideOpen", usize::MAX)
}

/// `n` buttons stay above the divider (`None`: all of them, also ones added later).
pub fn set_side_shown(n: Option<usize>) {
    match n {
        Some(n) => {
            store_set("sideOpen", &n);
        }
        None => store_remove("sideOpen"),
    }
}

/// How many playlist thumbnails the sidebar shows.
pub fn side_thumbs() -> usize {
    store_get("sideThumbs", THUMBS_DEFAULT).min(THUMBS_MAX)
}

pub fn set_side_thumbs(n: usize) {
    store_set("sideThumbs", &n.min(THUMBS_MAX));
}

/// The ids of the playlists that come first among the thumbnails.
pub fn side_pins() -> Vec<String> {
    let mut pins: Vec<String> = store_get("sidePins", Vec::new());
    pins.truncate(PINS_MAX);
    pins
}

/// Pins the playlist `id`, or lets it go again. Says which of the two it did
/// (`None`: no room for another pin).
pub fn toggle_pin(id: &str) -> Option<bool> {
    let mut pins = side_pins();
    let pinned = pins.iter().any(|p| p == id);
    if pinned {
        pins.retain(|p| p != id);
    } else if pins.len() >= PINS_MAX {
        return None;
    } else {
        pins.push(id.to_string());
    }
    store_set("sidePins", &pins);
    Some(!pinned)
}

/// The playlist `id` left the library for good (deleted, or no longer followed):
/// it is not kept as a pin that shows nothing.
pub fn forget_pin(id: &str) {
    let pins = side_pins();
    if pins.iter().any(|p| p == id) {
        let rest: Vec<&String> = pins.iter().filter(|p| *p != id).collect();
        store_set("sidePins", &rest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, hidden: bool) -> SideEntry {
        SideEntry { id: id.into(), hidden }
    }

    const KNOWN: [(&str, bool); 5] = [("library", true), ("create", true), ("liked", true), ("releases", true), ("stats", false)];

    #[test]
    fn nothing_saved_gives_the_usual_sidebar() {
        let list = tidy_sidebar(vec![], &KNOWN);
        let want = vec![entry("library", false), entry("create", false), entry("liked", false), entry("releases", false), entry("stats", true)];
        assert_eq!(list, want);
        // the real one starts with the five buttons the sidebar always had
        let real = tidy_sidebar(vec![], &side_known());
        let ids: Vec<&str> = real.iter().take(5).map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["library", "create", "liked", "queue", "recent"]);
        assert!(real.iter().take(5).all(|e| !e.hidden));
    }

    #[test]
    fn a_saved_order_is_kept_and_made_to_fit() {
        let saved = vec![entry("liked", false), entry("gone", false), entry("library", true), entry("liked", true)];
        let list = tidy_sidebar(saved, &KNOWN);
        // "gone" no longer exists, "liked" is listed once; the rest goes last:
        // shown when it is shown by default, hidden when not
        let want = vec![entry("liked", false), entry("library", true), entry("create", false), entry("releases", false), entry("stats", true)];
        assert_eq!(list, want);
    }

    #[test]
    fn at_most_one_page_is_in_the_sidebar_by_default() {
        assert!(PAGES.iter().filter(|p| p.default_shown).count() <= 1);
        // a page's id is its sidebar button's name: it may not take one that is in use
        let taken = ["library", "create", "liked", "queue", "recent", "customize", "logout", "home", "list", "artist", "search", "lyrics", "shelf"];
        assert!(PAGES.iter().all(|p| !taken.contains(&p.id)));
    }
}
