//! Hint keys (the extension "hint-keys", off until it is switched on): F puts a
//! two-letter tag on everything on screen that can be clicked, and typing a tag
//! clicks what it is on. For using the app without the mouse.
//!
//! Nothing is kept while no tags are shown: the tags and the listeners that take
//! them away come with F and go with the next key, click or scroll.

use std::cell::RefCell;

use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{Element, Event, HtmlElement};

use crate::util::*;

/// What gets a tag wherever it is, besides the main panel's own buttons
/// (events::CLICKABLE): the bars' buttons, the chips, the names that lead somewhere.
const ALSO: &str = ".side-btn,.icon-btn,.chip,.home-btn,.play-btn,.buddy,.avatar,.alink,.lyrics-head,.side-thumbs button,[data-cz]";
/// The letters of the tags, the middle row of the keyboard first.
const LETTERS: &[u8; 26] = b"ASDFGHJKLQWERTYUIOPZXCVBNM";

struct Shown {
    layer: Element,
    /// (its two letters, what it clicks, the tag itself)
    tags: Vec<(String, HtmlElement, Element)>,
    typed: String,
}

type Listener = Closure<dyn FnMut(Event)>;

thread_local! {
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    /// takes the tags away when the page scrolls, is clicked or resized (made the
    /// first time tags are shown, listening only while they are)
    static GONE: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

/// Are tags on screen? Then the next key belongs to them (`key`).
pub fn active() -> bool {
    SHOWN.with(|s| s.borrow().is_some())
}

/// The tag of the n-th button.
fn tag(n: usize) -> String {
    [LETTERS[n / 26 % 26] as char, LETTERS[n % 26] as char].iter().collect()
}

/// Can the element be clicked where it is: on screen, not scrolled out of its panel
/// and not under something else? Gives the corner its tag goes on.
fn place(e: &Element, width: f64, height: f64) -> Option<(f64, f64)> {
    if e.has_attribute("disabled") {
        return None;
    }
    let r = e.get_bounding_client_rect();
    if r.width() < 4.0 || r.height() < 4.0 {
        return None;
    }
    let (x, y) = (r.left() + r.width() / 2.0, r.top() + r.height() / 2.0);
    if x < 0.0 || y < 0.0 || x >= width || y >= height {
        return None;
    }
    // what a click in its middle would land on
    let top = document().element_from_point(x as f32, y as f32)?;
    // (the tag sits on the corner, a little outside: less of a name is under it)
    e.contains(Some(top.as_ref())).then(|| ((r.left() - 4.0).max(2.0), (r.top() - 6.0).max(2.0)))
}

/// The page changed under the tags (it scrolled, was clicked or resized): they go.
fn page_moved(e: Event) {
    // (the side panel's lyrics scroll by themselves with the song: no tag is on them)
    if e.type_() == "scroll" && event_element(&e).is_some_and(|t| t.id() == "lyrics-lines") {
        return;
    }
    clear();
}

/// Starts or stops listening for what takes the tags away.
fn listen(on: bool) {
    GONE.with(|g| {
        let mut g = g.borrow_mut();
        let f = g.get_or_insert_with(|| Listener::new(page_moved));
        let f: &js_sys::Function = f.as_ref().unchecked_ref();
        let (doc, win) = (document(), window());
        // (a panel's scrolling does not bubble: it is caught on its way down)
        for ev in ["scroll", "mousedown"] {
            let _ = if on { doc.add_event_listener_with_callback_and_bool(ev, f, true) } else { doc.remove_event_listener_with_callback_and_bool(ev, f, true) };
        }
        for ev in ["resize", "blur"] {
            let _ = if on { win.add_event_listener_with_callback(ev, f) } else { win.remove_event_listener_with_callback(ev, f) };
        }
    });
}

/// F: shows the tags (does nothing but say so while the extension is off).
pub fn start() {
    clear();
    // (the buttons the tags are for are behind the full view while it is open)
    if crate::fad::is_open() {
        return;
    }
    if !crate::ext::on("hint-keys") {
        return toast("hint keys are switched off: their switch is on the Extensions tab, under Labs");
    }
    let (width, height) = (inner_width(), inner_height());
    let selector = format!("{},{ALSO}", crate::events::CLICKABLE);
    let main = main_el();
    let mut found: Vec<(HtmlElement, f64, f64)> = Vec::new();
    for e in doc_query_all(&selector) {
        // a click on a song row only selects it (its own buttons get the tags), and
        // what the main panel's click listener knows is a button only in that panel
        if has_class(&e, "trow") || !(main.contains(Some(e.as_ref())) || e.matches(ALSO).unwrap_or(false)) {
            continue;
        }
        let Some((x, y)) = place(&e, width, height) else { continue };
        let Ok(e) = e.dyn_into::<HtmlElement>() else { continue };
        found.push((e, x, y));
        // (there are no more tags than two letters can make)
        if found.len() == LETTERS.len() * LETTERS.len() {
            break;
        }
    }
    if found.is_empty() {
        return;
    }
    let html: String = found.iter().enumerate().map(|(n, (_, x, y))| format!(r#"<span class="hint" style="left:{x:.0}px;top:{y:.0}px">{}</span>"#, tag(n))).collect();
    let doc = document();
    let Some(body) = doc.body() else { return };
    let Ok(layer) = doc.create_element("div") else { return };
    layer.set_class_name("hints");
    layer.set_inner_html(&html);
    let _ = body.append_child(&layer);
    let tags = query_all(&layer, ".hint");
    let tags = found.into_iter().zip(tags).enumerate().map(|(n, ((target, ..), label))| (tag(n), target, label)).collect();
    SHOWN.with(|s| *s.borrow_mut() = Some(Shown { layer, tags, typed: String::new() }));
    listen(true);
}

/// A key while the tags are shown (`code`: the physical key). A letter narrows the
/// tags down, the second one clicks; any other key takes them away.
pub fn key(code: &str) {
    let Some(letter) = code.strip_prefix("Key").filter(|l| l.len() == 1) else { return clear() };
    // (the state is let go before anything is clicked: the click may show new tags)
    let (left, hit) = SHOWN.with(|s| {
        let mut s = s.borrow_mut();
        let Some(shown) = s.as_mut() else { return (0, None) };
        shown.typed.push_str(letter);
        let (mut left, mut hit) = (0, None);
        for (tag, target, label) in &shown.tags {
            let fits = tag.starts_with(&shown.typed);
            toggle(label, "hidden", !fits);
            if fits {
                left += 1;
            }
            if *tag == shown.typed {
                hit = Some(target.clone());
            }
        }
        (left, hit)
    });
    if let Some(target) = hit {
        clear();
        target.click();
    } else if left == 0 {
        clear();
    }
}

/// Takes the tags away (nothing happens when none are shown).
pub fn clear() {
    let Some(shown) = SHOWN.with(|s| s.borrow_mut().take()) else { return };
    shown.layer.remove();
    listen(false);
}
