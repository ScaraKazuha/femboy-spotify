//! Languages. The interface is written in English, in the code of every page; this
//! file shows it in Russian or Hebrew. It works on the page itself: whatever is put
//! on it is looked up in the dictionary (the tables in words/) and shown
//! translated, the text between tags and the texts of tips and fields.
//!
//! - English costs nothing: nothing watches the page then.
//! - What the user owns is never translated (a song called "Home" stays "Home"):
//!   the parts of the page that hold names of songs, artists, playlists and lyrics
//!   are left alone (`SKIP`). An app's own name that stands in such a part is marked
//!   `data-t` by the page and translated all the same.
//! - A text with a number or a name in it has a pattern in the dictionary, with a
//!   hole for the part that changes: "{#}" takes a number, "{}" anything
//!   ("{#} songs", "added to {}"). Its translation can pick a form by the number:
//!   "{} [трек|трека|треков]".
//! - The English of everything that was translated is remembered, so the language
//!   is changed where the page stands, without loading it again.
//! - A text without a translation stays English.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{Element, MutationObserver, MutationObserverInit, MutationRecord, Node};

use crate::util::*;

/// The languages: (code, its own name).
pub const LANGS: [(&str, &str); 3] = [("en", "English"), ("ru", "Русский"), ("he", "עברית")];

/// The attributes whose text is shown to the user.
const ATTRS: [&str; 4] = ["data-tip", "title", "placeholder", "aria-label"];

/// The parts of the page that hold what the user owns: names of songs, artists,
/// albums, playlists and devices, lyrics, the update log (it is English), and the
/// tags of the hint keys. A song may well be called "Home", "Dark" or "Today":
/// a new spot that shows a name goes in here, or gets `data-raw`. (What is typed
/// into a field is left alone too, see `is_field`.)
const SKIP: &str = ".tname, .tartist, .talbum, .ttag, .t, .list-title, .right-name, .right-artist, .np-name, .np-artist, .next-up-name, .next-up-artist, \
    .lyrics-view, .lyrics-lines, .lyr-title, .lyr-artist, .tile, select, [role=tooltip], .hints, #fad-name, #fad-artist, #fad-line, .fad-next-name, .fad-next-artist, \
    #side-thumbs, .hero-title, .dev-name, .alink[data-artist], .alink[data-album], .info-head h2, .info-sub, .st-row .cz-name, .bm-row .cz-name, \
    .update-notes, .st-line, .top-result, .mi-raw, [data-raw]";

/// A pattern: the fixed parts of an English text around its holes, which of the
/// holes take a number only ("{#}"; "{}" takes anything), and its translation.
struct Pattern {
    parts: Vec<&'static str>,
    numbers: Vec<bool>,
    to: &'static str,
}

impl Pattern {
    fn new(en: &'static str, to: &'static str) -> Self {
        let (mut parts, mut numbers, mut rest) = (Vec::new(), Vec::new(), en);
        while let Some(at) = rest.find("{}").into_iter().chain(rest.find("{#}")).min() {
            let number = rest[at..].starts_with("{#}");
            parts.push(&rest[..at]);
            numbers.push(number);
            rest = &rest[at + if number { 3 } else { 2 }..];
        }
        parts.push(rest);
        Pattern { parts, numbers, to }
    }

    /// How much of a text the pattern pins down: the more, the earlier it is tried.
    fn weight(&self) -> (usize, usize) {
        (self.parts.iter().map(|s| s.len()).sum(), self.numbers.iter().filter(|n| **n).count())
    }
}

#[derive(Default)]
struct Dict {
    exact: HashMap<&'static str, &'static str>,
    patterns: Vec<Pattern>,
}

impl Dict {
    /// From pairs of (English, translation); a pair without a translation is left out.
    fn of(words: impl Iterator<Item = (&'static str, &'static str)>) -> Self {
        let mut d = Dict::default();
        for (en, to) in words.filter(|(_, to)| !to.is_empty()) {
            if en.contains("{}") || en.contains("{#}") {
                d.patterns.push(Pattern::new(en, to));
            } else {
                d.exact.insert(en, to);
            }
        }
        // "{#} songs, {}" is tried before "{#} songs", and "{#} songs" before "{} songs"
        d.patterns.sort_by_key(|p| std::cmp::Reverse(p.weight()));
        d
    }
}

thread_local! {
    static LANG: RefCell<String> = const { RefCell::new(String::new()) };
    static DICT: RefCell<Dict> = RefCell::default();
    /// text node -> the English it came with
    static ENGLISH: js_sys::WeakMap = js_sys::WeakMap::new();
    /// text node -> the translation that was written into it
    static WRITTEN: js_sys::WeakMap = js_sys::WeakMap::new();
    static WATCH: RefCell<Option<MutationObserver>> = const { RefCell::new(None) };
    /// the demo's "?collect": every text that found no translation is noted in window.__missing
    static COLLECT: Cell<bool> = const { Cell::new(false) };
}

/// The language that is on.
pub fn current() -> String {
    LANG.with(|l| l.borrow().clone())
}

/// Does the page run from the right (Hebrew)? For what the page counts from an
/// edge itself: where the pointer is on the volume bar, which arrow opens a sub-menu.
pub fn rtl() -> bool {
    LANG.with(|l| l.borrow().as_str() == "he")
}

/// The language of Windows, when it is one of ours.
fn of_system() -> &'static str {
    let nav = js_sys::Reflect::get(&window(), &"navigator".into()).unwrap_or(JsValue::NULL);
    let lang = js_sys::Reflect::get(&nav, &"language".into()).ok().and_then(|l| l.as_string()).unwrap_or_default().to_lowercase();
    // ("iw" is what some systems still call Hebrew)
    match lang.split('-').next().unwrap_or("") {
        "ru" | "uk" | "be" | "kk" => "ru",
        "he" | "iw" => "he",
        _ => "en",
    }
}

/// Every text of the app with its translation into `lang` (none for English).
fn words(lang: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let at = match lang {
        "ru" => 1,
        "he" => 2,
        _ => 0,
    };
    crate::words::ALL.iter().flat_map(|table| table.iter()).filter(move |_| at > 0).map(move |(en, ru, he)| (*en, if at == 1 { *ru } else { *he }))
}

/// Which of a translation's forms a number takes: two forms are one / many, three
/// are the Russian one / a few / many.
fn form(n: u64, forms: usize) -> usize {
    match forms {
        3 => match (n % 10, n % 100) {
            (1, h) if h != 11 => 0,
            (2..=4, h) if !(12..=14).contains(&h) => 1,
            _ => 2,
        },
        2 => usize::from(n != 1),
        _ => 0,
    }
}

/// Is this what a "{#}" hole takes: a number, as it is written for people
/// ("12", "1,204", "3:05")?
fn is_number(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_digit()) && text.chars().all(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | ':' | ' ' | '+' | '-' | '−'))
}

/// The parts of `text` that stand in the pattern's holes, when it fits.
fn fit<'a>(p: &Pattern, text: &'a str) -> Option<Vec<&'a str>> {
    let (first, last) = (p.parts.first()?, p.parts.last()?);
    if p.parts.len() < 2 || !text.starts_with(first) || !text.ends_with(last) || text.len() < first.len() + last.len() {
        return None;
    }
    let mut rest = &text[first.len()..text.len() - last.len()];
    let mut found = Vec::new();
    for mid in &p.parts[1..p.parts.len() - 1] {
        let at = rest.find(mid)?;
        found.push(&rest[..at]);
        rest = &rest[at + mid.len()..];
    }
    found.push(rest);
    found.iter().zip(&p.numbers).all(|(f, number)| !number || is_number(f)).then_some(found)
}

/// A pattern's translation with the changing parts put in: every "{}" in turn (a
/// part that has a translation of its own is translated too), and every "[a|b|c]"
/// by the first number among the parts.
fn fill(d: &Dict, to: &str, found: &[&str], depth: u8) -> String {
    let as_number = |f: &str| f.trim().replace([',', ' '], "").parse::<u64>().ok();
    // (a form goes by the number put in just before it: "· 2025 · 4 [song|songs]";
    // before any number, by the first one there is)
    let mut number = found.iter().find_map(|f| as_number(f));
    let mut out = String::new();
    let mut next = 0;
    let mut rest = to;
    while let Some(at) = rest.find(['{', '[']) {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        if tail.starts_with("{}") {
            let part = found.get(next).copied().unwrap_or("");
            number = as_number(part).or(number);
            match lookup(d, part.trim(), depth + 1) {
                Some(said) => {
                    out.push_str(&part[..part.len() - part.trim_start().len()]);
                    out.push_str(&said);
                    out.push_str(&part[part.trim_end().len()..]);
                }
                None => out.push_str(part),
            }
            next += 1;
            rest = &tail[2..];
        } else if let Some(end) = tail.find(']').filter(|end| tail.starts_with('[') && tail[..*end].contains('|')) {
            let forms: Vec<&str> = tail[1..end].split('|').collect();
            out.push_str(forms[form(number.unwrap_or(0), forms.len()).min(forms.len() - 1)]);
            rest = &tail[end + 1..];
        } else {
            out.push_str(&tail[..1]);
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// A text (without spaces around it) in the language that is on: as a whole, or
/// by the first pattern it fits. A changing part of a pattern is looked up the
/// same way ("playing on {}" holds "{#} queued, {}", which holds "{#} hr {#} min").
fn lookup(d: &Dict, key: &str, depth: u8) -> Option<String> {
    if key.is_empty() || !key.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    if let Some(to) = d.exact.get(key) {
        return Some(to.to_string());
    }
    if depth > 3 {
        return None;
    }
    d.patterns.iter().find_map(|p| fit(p, key).map(|f| fill(d, p.to, &f, depth)))
}

/// An English text in the language that is on (`None`: it has no translation).
/// The spaces around it are kept.
fn translate(d: &Dict, en: &str) -> Option<String> {
    if en.len() > 1200 {
        return None;
    }
    // (a text written over several lines in the page's code is one line here)
    let key = en.split_whitespace().collect::<Vec<_>>().join(" ");
    let key = key.as_str();
    let Some(to) = lookup(d, key, 0) else {
        if COLLECT.with(|c| c.get()) && key.chars().any(|c| c.is_ascii_alphabetic()) {
            note_missing(key);
        }
        return None;
    };
    let lead = &en[..en.len() - en.trim_start().len()];
    let trail = &en[en.trim_end().len()..];
    Some(format!("{lead}{to}{trail}"))
}

/// The demo's "?collect": a text without a translation goes into window.__missing.
fn note_missing(key: &str) {
    let w = window();
    let set = js_sys::Reflect::get(&w, &"__missing".into()).ok().filter(|s| s.is_object()).unwrap_or_else(|| {
        let s: JsValue = js_sys::Set::new(&JsValue::UNDEFINED).into();
        let _ = js_sys::Reflect::set(&w, &"__missing".into(), &s);
        s
    });
    set.unchecked_ref::<js_sys::Set>().add(&key.into());
}

/// A field: its own words (the placeholder, the tip) are the app's and are
/// translated, what is typed into it is the user's.
fn is_field(el: &Element) -> bool {
    matches!(el.tag_name().as_str(), "INPUT" | "TEXTAREA")
}

/// Is the part of the page that starts at `el` the user's own (and so left alone)?
fn skipped(el: &Element, already: bool) -> bool {
    if el.has_attribute("data-t") {
        return false;
    }
    already || el.matches(SKIP).unwrap_or(false)
}

/// Shows a text node in the language that is on (English: as it came). A node the
/// page has written anew since it was translated is English again: that is told by
/// its text no longer being the translation that was written into it.
fn do_text(d: &Dict, node: &Node, english: bool) {
    let Some(now) = node.node_value() else { return };
    let key = node.unchecked_ref();
    let written = WRITTEN.with(|m| m.get(key)).as_string();
    let kept = ENGLISH.with(|m| m.get(key)).as_string().filter(|_| written.as_deref() == Some(now.as_str()));
    let en = kept.clone().unwrap_or_else(|| now.clone());
    match if english { None } else { translate(d, &en) } {
        Some(to) => {
            ENGLISH.with(|m| m.set(key, &en.as_str().into()));
            WRITTEN.with(|m| m.set(key, &to.as_str().into()));
            if to != now {
                node.set_node_value(Some(&to));
            }
        }
        None => {
            ENGLISH.with(|m| m.delete(key));
            WRITTEN.with(|m| m.delete(key));
            if kept.is_some() {
                node.set_node_value(Some(&en));
            }
        }
    }
}

/// The same for the texts an element carries in its attributes. The English of a
/// translated one is kept in data-en-<name>, the translation that was written in
/// data-tr-<name> (so a text the page writes anew is known to be English).
fn do_attrs(d: &Dict, el: &Element, english: bool) {
    for name in ATTRS {
        let Some(now) = el.get_attribute(name) else { continue };
        let (keep, wrote) = (format!("data-en-{name}"), format!("data-tr-{name}"));
        let written = el.get_attribute(&wrote);
        let kept = el.get_attribute(&keep).filter(|_| written.as_deref() == Some(now.as_str()));
        let en = kept.clone().unwrap_or_else(|| now.clone());
        match if english { None } else { translate(d, &en) } {
            Some(to) => {
                let _ = el.set_attribute(&keep, &en);
                let _ = el.set_attribute(&wrote, &to);
                if to != now {
                    let _ = el.set_attribute(name, &to);
                }
            }
            None => {
                if written.is_some() {
                    let _ = el.remove_attribute(&keep);
                    let _ = el.remove_attribute(&wrote);
                }
                if kept.is_some() {
                    let _ = el.set_attribute(name, &en);
                }
            }
        }
    }
}

/// Goes through a part of the page: its texts and its elements' attributes.
fn walk(d: &Dict, node: &Node, skip: bool, english: bool) {
    match node.node_type() {
        Node::TEXT_NODE => {
            if !skip {
                do_text(d, node, english);
            }
        }
        Node::ELEMENT_NODE => {
            let el: &Element = node.unchecked_ref();
            let tag = el.tag_name();
            if matches!(tag.as_str(), "SCRIPT" | "STYLE" | "svg" | "SVG") {
                return;
            }
            let skip = skipped(el, skip);
            if !skip {
                do_attrs(d, el, english);
            }
            let skip = skip || is_field(el);
            let kids = node.child_nodes();
            for i in 0..kids.length() {
                if let Some(kid) = kids.item(i) {
                    walk(d, &kid, skip, english);
                }
            }
        }
        _ => {}
    }
}

/// Is `node` inside a part of the page that is the user's own?
fn inside_skipped(node: &Node) -> bool {
    let text = node.node_type() != Node::ELEMENT_NODE;
    let el = if text { node.parent_element() } else { node.dyn_ref::<Element>().cloned() };
    let Some(el) = el else { return false };
    if text && is_field(&el) {
        return true;
    }
    // (the nearest mark decides: data-t inside a skipped part is translated)
    match (el.closest("[data-t]").ok().flatten(), el.closest(SKIP).ok().flatten()) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(t), Some(s)) => s != t && t.contains(Some(&s)),
    }
}

/// What the watcher was told: the page changed there.
fn changed(records: js_sys::Array, watcher: MutationObserver) {
    DICT.with(|d| {
        let d = d.borrow();
        for r in records.iter() {
            let r: MutationRecord = r.unchecked_into();
            match r.type_().as_str() {
                "childList" => {
                    let added = r.added_nodes();
                    for i in 0..added.length() {
                        if let Some(n) = added.item(i).filter(|n| n.is_connected()) {
                            let skip = n.parent_node().is_some_and(|p| inside_skipped(&p)) && !n.dyn_ref::<Element>().is_some_and(|e| e.has_attribute("data-t"));
                            walk(&d, &n, skip, false);
                        }
                    }
                }
                "characterData" => {
                    if let Some(n) = r.target().filter(|n| n.is_connected() && !inside_skipped(n)) {
                        do_text(&d, &n, false);
                    }
                }
                "attributes" => {
                    if let Some(el) = r.target().and_then(|n| n.dyn_into::<Element>().ok()).filter(|e| e.is_connected() && !inside_skipped(e)) {
                        do_attrs(&d, &el, false);
                    }
                }
                _ => {}
            }
        }
    });
    // (what was written just now is not news)
    let _ = watcher.take_records();
}

fn watch(on: bool) {
    WATCH.with(|w| {
        let mut w = w.borrow_mut();
        if let Some(old) = w.take() {
            old.disconnect();
        }
        if !on {
            return;
        }
        let Some(body) = document().body() else { return };
        let cb = Closure::<dyn FnMut(js_sys::Array, MutationObserver)>::new(changed);
        let Ok(watcher) = MutationObserver::new(cb.as_ref().unchecked_ref()) else { return };
        cb.forget();
        let init = MutationObserverInit::new();
        init.set_child_list(true);
        init.set_subtree(true);
        init.set_character_data(true);
        init.set_attributes(true);
        init.set_attribute_filter(&ATTRS.iter().map(|a| JsValue::from_str(a)).collect::<js_sys::Array>());
        let _ = watcher.observe_with_options(&body, &init);
        *w = Some(watcher);
    });
}

/// Puts the whole page into the language `lang` (where it stands) and keeps it so.
fn show(lang: &str) {
    let english = lang == "en";
    LANG.with(|l| *l.borrow_mut() = lang.to_string());
    DICT.with(|d| *d.borrow_mut() = Dict::of(words(lang)));
    if let Some(root) = document().document_element() {
        let _ = root.set_attribute("lang", lang);
        let _ = root.set_attribute("dir", if lang == "he" { "rtl" } else { "ltr" });
    }
    watch(false);
    if let Some(body) = document().body() {
        DICT.with(|d| walk(&d.borrow(), &body, false, english));
    }
    watch(!english);
}

/// A text of the app in the language that is on (the English itself when it has
/// no translation, or English is on). For the places that compare what the user
/// types with what the page shows: the search fields over the app's own lists.
pub fn say(en: &str) -> String {
    DICT.with(|d| lookup(&d.borrow(), en.trim(), 0)).unwrap_or_else(|| en.to_string())
}

/// At start, before the page is drawn: the language the user chose (store key
/// "lang"), else the one of Windows.
pub fn start() {
    COLLECT.with(|c| c.set(crate::bridge::is_demo() && crate::demo::has_flag("collect")));
    let lang: String = store_get("lang", String::new());
    let lang = if LANGS.iter().any(|(code, _)| *code == lang) { lang } else { of_system().to_string() };
    // (the demo's "?lang=ru", for screenshots: it is not kept)
    let asked = LANGS.iter().map(|(code, _)| *code).find(|code| crate::bridge::is_demo() && crate::demo::has_flag(&format!("lang={code}")));
    show(asked.unwrap_or(&lang));
}

/// The user chose a language (the globe's menu).
pub fn set(lang: &str) {
    if !LANGS.iter().any(|(code, _)| *code == lang) || current() == lang {
        return;
    }
    store_set("lang", &lang);
    show(lang);
    // (widths that were measured for the old words)
    crate::app::fit_hero_title();
    // (the tips of the buttons on the taskbar are words too)
    crate::app::tell_taskbar();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dict(words: &'static [(&'static str, &'static str)]) -> Dict {
        Dict::of(words.iter().copied())
    }

    #[test]
    fn exact_words_keep_their_spaces() {
        let d = dict(&[("queue", "очередь")]);
        assert_eq!(translate(&d, "  queue\n").as_deref(), Some("  очередь\n"));
        assert_eq!(translate(&d, "Queue"), None);
        assert_eq!(translate(&d, "12:34"), None);
    }

    #[test]
    fn patterns_take_numbers_and_names() {
        let d = dict(&[("{#} songs", "{} [трек|трека|треков]"), ("by {}", "от {}"), ("you", "тебя"), ("{#} songs, {}", "{} [трек|трека|треков], {}")]);
        assert_eq!(translate(&d, "1 songs").as_deref(), Some("1 трек"));
        assert_eq!(translate(&d, "3 songs").as_deref(), Some("3 трека"));
        assert_eq!(translate(&d, "11 songs").as_deref(), Some("11 треков"));
        assert_eq!(translate(&d, "1,204 songs").as_deref(), Some("1,204 трека"));
        assert_eq!(translate(&d, "by you").as_deref(), Some("от тебя"));
        assert_eq!(translate(&d, "by cutie").as_deref(), Some("от cutie"));
        assert_eq!(translate(&d, "8 songs, 22 min").as_deref(), Some("8 треков, 22 min"));
        // (a number's hole takes a number only: a name that ends the same way is left alone)
        assert_eq!(translate(&d, "sad songs"), None);
    }

    #[test]
    fn a_changing_part_is_translated_too() {
        let d = dict(&[
            ("playing on {}", "играет на {}"),
            ("{} · {#} queued, {}", "{} · в очереди {}, {}"),
            ("{#} hr {#} min", "{} ч {} мин"),
            ("(no room)", "(нет места)"),
            ("saved ♡{}", "сохранено ♡{}"),
        ]);
        assert_eq!(translate(&d, "playing on My PC · 5 queued, 1 hr 2 min").as_deref(), Some("играет на My PC · в очереди 5, 1 ч 2 мин"));
        assert_eq!(translate(&d, "saved ♡ (no room)").as_deref(), Some("сохранено ♡ (нет места)"));
        assert_eq!(translate(&d, "saved ♡").as_deref(), Some("сохранено ♡"));
        // (a form goes by the number just before it, not by the year)
        let d = dict(&[("· {#} · {#} songs", "· {} · {} [трек|трека|треков]")]);
        assert_eq!(translate(&d, "· 2025 · 4 songs").as_deref(), Some("· 2025 · 4 трека"));
    }

    #[test]
    fn two_forms_are_one_and_many() {
        let d = dict(&[("{#} songs", "{} [שיר|שירים]")]);
        assert_eq!(translate(&d, "1 songs").as_deref(), Some("1 שיר"));
        assert_eq!(translate(&d, "2 songs").as_deref(), Some("2 שירים"));
    }

    #[test]
    fn every_dictionary_is_sound() {
        let holes = |s: &str| s.matches("{}").count() + s.matches("{#}").count();
        let mut seen = std::collections::HashSet::new();
        for (en, ru, he) in crate::words::ALL.iter().flat_map(|t| t.iter()) {
            assert!(seen.insert(en), "{en:?} is there twice");
            assert!(!en.trim().is_empty(), "an empty entry");
            assert_eq!(en.trim(), *en, "spaces around {en:?}");
            for (lang, to) in [("ru", ru), ("he", he)] {
                assert_eq!(to.trim(), *to, "{lang}: spaces around the translation of {en:?}");
                assert!(!to.contains("{#}"), "{lang}: {en:?}: a translation's holes are written {{}}");
                // (a text with one number may say it in a word: "an hour ago")
                assert!(to.is_empty() || holes(to) == holes(en) || (holes(en) == 1 && holes(to) == 0), "{lang}: {en:?} and its translation have different holes");
                assert_eq!(to.matches('[').count(), to.matches(']').count(), "{lang}: {en:?}: a form list is not closed");
            }
        }
    }
}
