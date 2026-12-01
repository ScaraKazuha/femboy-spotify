//! Themes: light / dark (or the same as Windows) with the drawn icons, and "Spotify"
//! (for normies): Spotify's own dark look with plain icons, no ears. The custom banner
//! and everything else stay. Spotify is the dark theme plus `data-look="spotify"`.
//!
//! Palettes recolour the pink looks. A palette is eight colours (`Seeds`); `derive`
//! works every colour variable of the stylesheet out of them, and `apply` writes
//! those on <html>, over the stylesheet's own. The two default palettes write
//! nothing: they are the stylesheet. Spicetify's color.ini is read and written as
//! data (`palettes_from_ini`, `to_color_ini`).

use std::cell::Cell;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use wasm_bindgen::{JsCast, closure::Closure};

use crate::bridge::is_demo;
use crate::color::{self, Rgb};
use crate::icons::set_icon;
use crate::state::st;
use crate::util::*;

// ---------- palettes ----------

/// The eight colours of a palette, in the order they are stored and edited:
/// (name, what the editor calls it).
pub const SEEDS: [(&str, &str); 8] = [
    ("bg", "background"),
    ("panel", "panels"),
    ("card", "cards"),
    ("text", "text"),
    ("subtext", "soft text"),
    ("accent", "accent"),
    ("line", "borders"),
    ("lyrics", "lyrics card"),
];

/// A palette's colours as numbers. Only `color::parse` makes them, so whatever is
/// worked out of them is safe to write into a style.
#[derive(Clone, Copy, PartialEq)]
pub struct Seeds {
    pub bg: Rgb,
    pub panel: Rgb,
    pub card: Rgb,
    pub text: Rgb,
    pub subtext: Rgb,
    pub accent: Rgb,
    pub line: Rgb,
    pub lyrics: Rgb,
}

impl Seeds {
    /// From eight "#rrggbb" texts in the order of `SEEDS`. One that is not a colour
    /// spoils the lot.
    pub fn read<S: AsRef<str>>(hex: &[S]) -> Option<Seeds> {
        if hex.len() != SEEDS.len() {
            return None;
        }
        let c = |i: usize| color::parse(hex[i].as_ref());
        Some(Seeds { bg: c(0)?, panel: c(1)?, card: c(2)?, text: c(3)?, subtext: c(4)?, accent: c(5)?, line: c(6)?, lyrics: c(7)? })
    }

    /// The eight colours as "#rrggbb", in the order of `SEEDS`.
    pub fn hex(&self) -> Vec<String> {
        [self.bg, self.panel, self.card, self.text, self.subtext, self.accent, self.line, self.lyrics].into_iter().map(color::hex).collect()
    }
}

/// A palette as it is listed and kept (store key "palettes" holds the user's own).
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Palette {
    pub id: String,
    pub name: String,
    pub dark: bool,
    /// eight "#rrggbb", in the order of `SEEDS`
    pub seeds: Vec<String>,
}

impl Palette {
    pub fn colours(&self) -> Option<Seeds> {
        Seeds::read(&self.seeds)
    }
}

/// A built-in palette: (id, name, dark, its eight colours).
type Builtin = (&'static str, &'static str, bool, [&'static str; 8]);

/// The palettes that come with the app. The first two are the stylesheet's own
/// light and dark colours (see `is_default`); their colours are listed here for the
/// cards, the editor and the cover colours. In the five other light palettes the
/// soft text and the lyrics card are a little darker than first drawn, so the soft
/// text reads on the panels (contrast 4.5) and the white lyrics on their card (4.1),
/// as they do in the stock light look.
pub const PALETTES: &[Builtin] = &[
    ("strawberry", "Strawberry Milk", false, ["#ecdff4", "#fbf2f8", "#fff5f4", "#6d3462", "#8f6088", "#ff7fb2", "#ddb3d8", "#5b7fb0"]),
    ("midnight", "Midnight Plum", true, ["#1b1322", "#2b1d34", "#33233d", "#f8ddef", "#b991b3", "#ff8fc0", "#573a5c", "#4d6f99"]),
    ("blueberry", "Blueberry", false, ["#dfe6f7", "#f3f6fd", "#f8faff", "#3d4a7a", "#646e93", "#7fa2ff", "#b8c4ea", "#7c72c1"]),
    ("matcha", "Matcha", false, ["#e3f1e1", "#f4faf2", "#fbfff7", "#3f5f4a", "#5e7764", "#7fcf9b", "#b9d9bd", "#558575"]),
    ("lavender", "Lavender", false, ["#e9e1f8", "#f7f3fd", "#fcf9ff", "#54407e", "#776795", "#b08cff", "#cdbdea", "#8172bb"]),
    ("peach", "Peach", false, ["#fbe6dc", "#fff5ef", "#fffaf5", "#7a4638", "#90675a", "#ff9a7f", "#f0c3b1", "#aa6c60"]),
    ("pastel-flag", "Pastel Flag", false, ["#e3f2fb", "#fbf6fa", "#ffffff", "#5a4a78", "#776c8d", "#f5a9c8", "#a9d8f2", "#3e84a1"]),
    ("blahaj", "Blahaj Deep Sea", true, ["#101a2a", "#182538", "#1f2f47", "#dbe9ff", "#9db4d6", "#7fb8ff", "#2f4466", "#3f6fa8"]),
    ("cocoa", "Cocoa", true, ["#1f1716", "#2b201f", "#35282a", "#fde6dc", "#cfa99c", "#ff9cb0", "#54403c", "#8a5a6a"]),
    ("goth-pink", "Goth Pink", true, ["#0f0b10", "#1a141c", "#231b26", "#ffe3f1", "#c79ab3", "#ff5fa2", "#3a2a3c", "#7a3b68"]),
    // skobeloff (#007474, a deep teal) in a dark and a light shade: it is the lyrics
    // card of both, the panels of the dark one are darker shades of it, and the light
    // one has it for its accent
    ("skobeloff", "Skobeloff", true, ["#032f30", "#064446", "#0a5557", "#e6fffb", "#9fd4cf", "#3fe0d0", "#1a6b6c", "#007474"]),
    ("skobeloff-mist", "Skobeloff Mist", false, ["#d9f0ee", "#f1faf9", "#f8fffe", "#0b4a4a", "#3f6f6e", "#007474", "#a9d6d2", "#007474"]),
];

/// How many palettes of their own a user may keep (they live in localStorage).
pub const MAX_USER: usize = 40;

/// Strawberry Milk and Midnight Plum are the stylesheet itself: choosing one writes
/// no variables.
fn is_default(id: &str) -> bool {
    id == "strawberry" || id == "midnight"
}

pub fn is_builtin(id: &str) -> bool {
    PALETTES.iter().any(|p| p.0 == id)
}

pub fn builtins() -> Vec<Palette> {
    PALETTES
        .iter()
        .map(|(id, name, dark, seeds)| Palette { id: (*id).into(), name: (*name).into(), dark: *dark, seeds: seeds.iter().map(|s| (*s).to_string()).collect() })
        .collect()
}

/// An id this app would have given to a palette of the user's (see `add_palettes`).
pub fn own_id(id: &str) -> bool {
    id.starts_with("my-") && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The user's own palettes. One that was damaged in the store (a colour that is not
/// a colour, an id this app would not have made) is left out.
pub fn user_palettes() -> Vec<Palette> {
    store_get::<Vec<Palette>>("palettes", Vec::new()).into_iter().filter(|p| own_id(&p.id) && p.colours().is_some()).collect()
}

pub fn find(id: &str) -> Option<Palette> {
    builtins().into_iter().chain(user_palettes()).find(|p| p.id == id)
}

/// Adds palettes to the user's own and hands back the ids it gave them (made here).
/// Those past `MAX_USER` are left out; nothing is added when the store is full.
pub fn add_palettes(new: Vec<Palette>) -> Vec<String> {
    let mut list = user_palettes();
    let stamp = js_sys::Date::now() as u64;
    let mut ids = Vec::new();
    for (i, mut p) in new.into_iter().enumerate() {
        if list.len() >= MAX_USER {
            break;
        }
        p.id = format!("my-{stamp}-{i}");
        ids.push(p.id.clone());
        list.push(p);
    }
    if !ids.is_empty() && !store_set("palettes", &list) {
        return Vec::new();
    }
    ids
}

/// Removes one of the user's palettes. If it was in use, the look goes back to the
/// stock colours of its light or dark theme.
pub fn delete_palette(id: &str) {
    let list: Vec<Palette> = user_palettes().into_iter().filter(|p| p.id != id).collect();
    store_set("palettes", &list);
    if store_get("palette", String::new()) == id {
        store_remove("palette");
    }
    apply(true);
}

/// The palette the user chose, when it is not a default one and may be used
/// (safe mode leaves the user's own palettes out).
///
/// This and everything below that asks which palette is in use (`active`,
/// `active_seeds`, `now`) never touch the state: the Customize page asks them while
/// its HTML is built inside `st`.
fn chosen() -> Option<Palette> {
    let id: String = store_get("palette", String::new());
    if id.is_empty() || is_default(&id) {
        return None;
    }
    let p = find(&id)?;
    if !is_builtin(&p.id) && crate::customize::safe_wanted() {
        return None;
    }
    Some(p)
}

/// The id of the palette the app is painted with now ("" in the Spotify look, which
/// has its own colours).
pub fn active() -> String {
    if choice() == "spotify" {
        return String::new();
    }
    match chosen() {
        Some(p) => p.id,
        None => if now() == "dark" { "midnight" } else { "strawberry" }.into(),
    }
}

/// The colours the app is painted with now and whether they are a dark palette's
/// (the editor starts from these). In the Spotify look: those of the dark default.
pub fn active_seeds() -> (Seeds, bool) {
    let p = find(&active()).or_else(|| find("midnight"));
    let p = p.unwrap_or_default();
    (p.colours().unwrap_or(FALLBACK), p.dark)
}

/// (never used in practice: the built-in palettes always read)
const FALLBACK: Seeds = Seeds {
    bg: Rgb(236, 223, 244),
    panel: Rgb(251, 242, 248),
    card: Rgb(255, 245, 244),
    text: Rgb(109, 52, 98),
    subtext: Rgb(143, 96, 136),
    accent: Rgb(255, 127, 178),
    line: Rgb(221, 179, 216),
    lyrics: Rgb(91, 127, 176),
};

// ---------- from eight colours to every variable ----------

/// Every variable `derive` writes. `apply` removes these from <html> before it
/// writes a palette (or instead of writing one), so nothing of the last palette
/// stays behind.
const VARS: &[&str] = &[
    "--bg",
    "--panel",
    "--panel-solid",
    "--cream",
    "--peach",
    "--plum",
    "--plum-2",
    "--plum-soft",
    "--pink-2",
    "--pink",
    "--pink-soft",
    "--pink-text",
    "--line",
    "--line-strong",
    "--track",
    "--hover",
    "--hover-strong",
    "--surface-hi",
    "--field",
    "--btn-grad",
    "--accent-grad-top",
    "--accent-grad-bottom",
    "--accent-shadow-rgb",
    "--glow-rgb",
    "--ledge",
    "--heart",
    "--blue",
    "--blue-2",
    "--toast-bg",
    "--toast-fg",
    "--focus",
    "--glow-1",
    "--glow-2",
    "--overlay-bg",
    "--head-grad-top",
    "--shadow-rgb",
    "--hero-1",
    "--hero-2",
    "--hero-3",
    "--hero-title",
    "--hero-stroke",
    "--sticker-edge",
    "--ear",
    "--ear-card",
];

/// The variables that follow the accent colour. The "cover colours" extension
/// repaints only these when the song changes.
const ACCENT_VARS: &[&str] = &[
    "--pink-2",
    "--pink",
    "--pink-soft",
    "--pink-text",
    "--hover",
    "--hover-strong",
    "--btn-grad",
    "--accent-grad-top",
    "--accent-grad-bottom",
    "--accent-shadow-rgb",
    "--glow-rgb",
    "--heart",
];

/// `c` as text on `on`: moved away from the background (darker on a light one,
/// lighter on a dark one) until it reads (contrast 4.5). An accent that already
/// reads stays as it is.
fn readable(c: Rgb, on: Rgb, dark: bool) -> Rgb {
    let mut c = c;
    for _ in 0..40 {
        if color::contrast(c, on) >= 4.5 {
            break;
        }
        c = if dark { color::lighten(c, 0.06) } else { color::darken(c, 0.06) };
    }
    c
}

/// A cat ear as a CSS picture: the same drawing as --ear / --ear-card in style.css,
/// in the palette's colours (the panel it sits on, that panel's border, a pink inside).
fn ear(fill: Rgb, stroke: Rgb, inner: Rgb) -> String {
    // ('#' is written %23 inside a data: address)
    let h = |c: Rgb| color::hex(c).replacen('#', "%23", 1);
    format!(
        "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 46 36'%3E%3Cpath d='M2 36 11 7Q14-1 20 5L44 36Z' fill='{}'/%3E%3Cpath d='M2 36 11 7Q14-1 20 5L44 36' fill='none' stroke='{}' stroke-width='2' stroke-linejoin='round' vector-effect='non-scaling-stroke'/%3E%3Cpath d='M11.5 34 15.5 15Q17 11 20 14L33 34Z' fill='{}'/%3E%3C/svg%3E\")",
        h(fill),
        h(stroke),
        h(inner),
    )
}

/// Every colour variable of the stylesheet, worked out of a palette's eight colours
/// (the names are those of the `:root` block in style.css; `VARS` lists them).
/// `--danger` and DJ X's violet `--dj` keep their own colour in every palette.
pub fn derive(s: &Seeds, dark: bool) -> Vec<(&'static str, String)> {
    use color::{WHITE, darken, hex, lighten, mix, rgba, triplet};
    /// how see-through the panels are (the page's background shows a little)
    const PANEL_ALPHA: f64 = 0.78;
    let line_strong = mix(s.line, s.text, 0.3);
    let plum_2 = mix(s.text, s.subtext, 0.5);
    // a card or a field: lighter than the panel in a light palette, a touch of the
    // accent in a dark one (white would glare there)
    let surface_hi = if dark { mix(s.panel, s.accent, 0.1) } else { mix(s.panel, WHITE, 0.8) };
    let field = if dark { mix(s.panel, s.accent, 0.07) } else { surface_hi };
    let (hover, hover_strong) = if dark { (0.12, 0.22) } else { (0.18, 0.3) };
    let glow_1 = mix(s.accent, s.bg, 0.8);
    let glow_2 = mix(s.lyrics, s.bg, 0.8);
    // what a panel looks like with the background behind it: the ears on it match
    let panel_seen = mix(s.bg, s.panel, PANEL_ALPHA);
    let ear_inner = mix(s.accent, s.panel, if dark { 0.18 } else { 0.5 });
    vec![
        ("--bg", hex(s.bg)),
        ("--panel", rgba(s.panel, PANEL_ALPHA)),
        ("--panel-solid", hex(s.panel)),
        ("--cream", hex(s.card)),
        // the chosen chip
        ("--peach", hex(mix(if dark { s.panel } else { s.card }, s.accent, 0.3))),
        ("--plum", hex(s.text)),
        ("--plum-2", hex(plum_2)),
        ("--plum-soft", hex(s.subtext)),
        ("--pink-2", hex(s.accent)),
        ("--pink", hex(mix(s.accent, s.panel, 0.35))),
        ("--pink-soft", hex(mix(s.accent, s.panel, if dark { 0.82 } else { 0.7 }))),
        ("--pink-text", hex(readable(s.accent, s.panel, dark))),
        ("--line", hex(s.line)),
        ("--line-strong", hex(line_strong)),
        // the empty part of the bars
        ("--track", hex(if dark { mix(s.line, s.bg, 0.25) } else { mix(s.line, s.subtext, 0.2) })),
        ("--hover", rgba(s.accent, hover)),
        ("--hover-strong", rgba(s.accent, hover_strong)),
        ("--surface-hi", hex(surface_hi)),
        ("--field", hex(field)),
        ("--btn-grad", format!("linear-gradient(180deg, {}, {})", hex(lighten(s.accent, 0.2)), hex(s.accent))),
        ("--accent-grad-top", hex(lighten(s.accent, 0.06))),
        ("--accent-grad-bottom", hex(s.accent)),
        ("--accent-shadow-rgb", triplet(darken(s.accent, 0.2))),
        ("--glow-rgb", triplet(s.accent)),
        ("--ledge", rgba(line_strong, 0.35)),
        ("--heart", hex(s.accent)),
        ("--blue", hex(s.lyrics)),
        ("--blue-2", hex(darken(s.lyrics, 0.08))),
        ("--toast-bg", hex(s.text)),
        ("--toast-fg", hex(s.panel)),
        ("--focus", hex(if dark { lighten(s.accent, 0.3) } else { plum_2 })),
        ("--glow-1", hex(glow_1)),
        ("--glow-2", hex(glow_2)),
        ("--overlay-bg", rgba(s.bg, 0.93)),
        ("--head-grad-top", hex(mix(s.panel, s.accent, if dark { 0.12 } else { 0.18 }))),
        ("--shadow-rgb", if dark { "0, 0, 0".into() } else { triplet(s.text) }),
        // the banner without a picture: its sky, its title, the frame of its stickers
        ("--hero-1", hex(if dark { mix(s.panel, s.lyrics, 0.2) } else { glow_2 })),
        ("--hero-2", hex(if dark { mix(s.panel, s.accent, 0.08) } else { mix(s.accent, s.bg, 0.86) })),
        ("--hero-3", hex(if dark { mix(s.panel, s.accent, 0.18) } else { glow_1 })),
        ("--hero-title", hex(s.text)),
        ("--hero-stroke", hex(if dark { s.panel } else { lighten(s.panel, 0.6) })),
        ("--sticker-edge", hex(surface_hi)),
        ("--ear", ear(panel_seen, s.line, ear_inner)),
        ("--ear-card", ear(s.panel, line_strong, ear_inner)),
    ]
}

// ---------- color.ini (Spicetify's theme colours), as data ----------

/// Reads the text of a color.ini: "[section]" lines, "key = value" lines, and
/// comment lines that start with ';' or '#'. Values come back as they were written
/// (nothing is checked here: `palettes_from_ini` does that).
pub fn parse_color_ini(text: &str) -> Vec<(String, HashMap<String, String>)> {
    let mut out: Vec<(String, HashMap<String, String>)> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push((name.trim().to_string(), HashMap::new()));
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        // keys before any "[section]" make a palette of their own
        if out.is_empty() {
            out.push((String::new(), HashMap::new()));
        }
        if let Some((_, keys)) = out.last_mut() {
            keys.insert(key.trim().to_lowercase(), value.trim().to_string());
        }
    }
    out
}

/// A color.ini value: six (or three) hex digits, with or without '#'.
fn ini_colour(v: &str) -> Option<Rgb> {
    let v = v.trim();
    color::parse(&format!("#{}", v.strip_prefix('#').unwrap_or(v)))
}

/// At most this many sections of one color.ini become palettes.
const MAX_SECTIONS: usize = 20;

/// Every section of a color.ini as a palette of the user's (without an id yet), and
/// how many values were refused because they are not colours. A section needs at
/// least `main` and `text`; what else is missing is worked out of those.
pub fn palettes_from_ini(text: &str) -> (Vec<Palette>, usize) {
    use color::{lighten, luminance, mix};
    let mut refused = 0;
    let mut out = Vec::new();
    for (section, keys) in parse_color_ini(text).into_iter().take(MAX_SECTIONS) {
        // every colour passes `ini_colour`: "red; }" is counted and left out
        let mut get = |key: &str| -> Option<Rgb> {
            let c = ini_colour(keys.get(key)?);
            if c.is_none() {
                refused += 1;
            }
            c
        };
        let (main, text, sidebar, card) = (get("main"), get("text"), get("sidebar"), get("card"));
        let (subtext, misc, notification) = (get("subtext"), get("misc"), get("notification"));
        let button = get("button").or_else(|| get("button-active"));
        let (Some(panel), Some(text)) = (main, text) else { continue };
        let accent = button.unwrap_or(text);
        let seeds = Seeds {
            bg: sidebar.unwrap_or_else(|| mix(panel, text, 0.08)),
            panel,
            card: card.unwrap_or_else(|| lighten(panel, 0.08)),
            text,
            subtext: subtext.unwrap_or_else(|| mix(text, panel, 0.35)),
            accent,
            line: misc.unwrap_or_else(|| mix(panel, text, 0.2)),
            lyrics: notification.unwrap_or(accent),
        };
        let name: String = section.chars().filter(|c| !c.is_control()).take(30).collect();
        out.push(Palette {
            id: String::new(),
            name: if name.trim().is_empty() { "imported".into() } else { name.trim().to_string() },
            dark: luminance(panel) < 0.4,
            seeds: seeds.hex(),
        });
    }
    (out, refused)
}

/// A palette as one section of a color.ini, with the keys `palettes_from_ini`
/// reads (importing the text gives the same eight colours back).
pub fn to_color_ini(name: &str, s: &Seeds) -> String {
    let name: String = name.chars().filter(|c| !c.is_control() && !matches!(c, '[' | ']')).collect();
    let name = if name.trim().is_empty() { "my palette" } else { name.trim() };
    let rows = [
        ("text", s.text),
        ("subtext", s.subtext),
        ("main", s.panel),
        ("sidebar", s.bg),
        ("card", s.card),
        ("button", s.accent),
        ("button-active", s.accent),
        ("misc", s.line),
        ("notification", s.lyrics),
    ];
    let mut out = format!("[{name}]\n");
    for (key, c) in rows {
        // (color.ini writes its colours without the '#')
        out.push_str(&format!("{key:<14}= {}\n", &color::hex(c)[1..]));
    }
    out
}

// ---------- the theme on the page ----------

thread_local! {
    /// a palette being tried out in the editor: painted, not saved
    static PREVIEW: Cell<Option<(Seeds, bool)>> = const { Cell::new(None) };
    /// the accent taken from the album cover (the "cover colours" extension)
    static COVER: Cell<Option<Rgb>> = const { Cell::new(None) };
}

/// light | dark | auto | spotify
pub fn choice() -> String {
    // demo / screenshots: ?theme=spotify
    if is_demo() && !store_get("themeTouched", false) && window().location().search().unwrap_or_default().contains("theme=spotify") {
        return "spotify".into();
    }
    store_get("theme", "light".to_string())
}

fn dark_query() -> Option<web_sys::MediaQueryList> {
    window().match_media("(prefers-color-scheme: dark)").ok().flatten()
}

/// What paints the app on top of the stylesheet: the palette being tried out, else
/// the chosen one, as (its id, its colours, is it dark). None: the stylesheet's own
/// colours (the Spotify look, or a default palette).
fn painting() -> Option<(String, Seeds, bool)> {
    if choice() == "spotify" {
        return None;
    }
    if let Some((seeds, dark)) = PREVIEW.with(|p| p.get()) {
        return Some(("preview".into(), seeds, dark));
    }
    let p = chosen()?;
    Some((p.id.clone(), p.colours()?, p.dark))
}

fn now() -> String {
    // a palette says itself whether it is a light or a dark one
    if let Some((_, _, dark)) = painting() {
        return if dark { "dark" } else { "light" }.into();
    }
    // demo / screenshots: ?theme=dark
    if is_demo() && !store_get("themeTouched", false) {
        let q = window().location().search().unwrap_or_default();
        for t in ["light", "dark"] {
            if q.contains(&format!("theme={t}")) {
                return t.into();
            }
        }
    }
    match choice().as_str() {
        "spotify" => "dark".into(),
        "auto" => if dark_query().is_some_and(|q| q.matches()) { "dark" } else { "light" }.into(),
        c => c.into(),
    }
}

/// The colours glide for a moment instead of snapping (see `theme-switching` in style.css).
fn glide(root: &web_sys::Element) {
    add_class(root, "theme-switching");
    let r = root.clone();
    later(450, move || remove_class(&r, "theme-switching"));
}

/// Writes the palette's variables on <html>, or takes them all off when the
/// stylesheet's own colours are wanted (`pal` = None). Then the cover's accent, if
/// the "cover colours" extension gave one, goes over the palette's.
fn paint(root: &web_sys::Element, pal: Option<&(String, Seeds, bool)>, dark: bool) {
    let style = root.unchecked_ref::<web_sys::HtmlElement>().style();
    for name in VARS {
        let _ = style.remove_property(name);
    }
    let _ = match pal {
        Some((id, ..)) => root.set_attribute("data-palette", id),
        None => root.remove_attribute("data-palette"),
    };
    if let Some((_, seeds, dark)) = pal {
        for (name, value) in derive(seeds, *dark) {
            let _ = style.set_property(name, &value);
        }
    }
    let Some(accent) = COVER.with(|c| c.get()) else { return };
    // not in the Spotify look, and not over a palette that is being made: the
    // editor has to show the accent that was just picked
    if choice() == "spotify" || PREVIEW.with(|p| p.get()).is_some() {
        return;
    }
    // the same sums as a palette's, from the colours in use with the cover's accent
    let base = match pal {
        Some((_, seeds, _)) => *seeds,
        None => find(if dark { "midnight" } else { "strawberry" }).and_then(|p| p.colours()).unwrap_or(FALLBACK),
    };
    for (name, value) in derive(&Seeds { accent, ..base }, dark) {
        if ACCENT_VARS.contains(&name) {
            let _ = style.set_property(name, &value);
        }
    }
}

/// Sets the theme on the page. Called first thing, before anything is drawn
/// (the page stays hidden until it has a theme, so it never flashes light).
pub fn apply(animate: bool) {
    let Some(root) = document().document_element() else { return };
    let next = now();
    let pal = painting();
    let pal_id = pal.as_ref().map(|p| p.0.clone()).unwrap_or_default();
    let same_theme = attr(&root, "data-theme").as_deref() == Some(next.as_str());
    let same_palette = attr(&root, "data-palette").unwrap_or_default() == pal_id;
    if animate && !(same_theme && same_palette) {
        glide(&root);
    }
    let _ = root.set_attribute("data-theme", &next);
    let spotify = choice() == "spotify";
    let was_spotify = attr(&root, "data-look").as_deref() == Some("spotify");
    if spotify {
        let _ = root.set_attribute("data-look", "spotify");
    } else {
        let _ = root.remove_attribute("data-look");
    }
    paint(&root, pal.as_ref(), next == "dark");
    let drawn = try_el("btn-theme").is_some_and(|b| query(&b, ".ico").is_some());
    if drawn && spotify != was_spotify {
        // drawings <-> plain icons: draw the page again
        crate::icons::redraw_all();
        crate::app::render();
        crate::app::render_now();
        crate::app::render_play_state();
    }
    if let Some(btn) = try_el("btn-theme") {
        if drawn {
            set_icon(&btn, if next == "dark" { "sun" } else { "moon" });
        }
        let title = match (spotify, next.as_str()) {
            (true, _) => "theme: Spotify (click to change)",
            (_, "dark") => "theme: dark (click to change)",
            _ => "theme: light (click to change)",
        };
        let _ = btn.set_attribute("title", title);
    }
    // the settings page: "Femboy Workspace" in the pink looks, "Customize" in the plain one
    if let Ok(Some(cat)) = document().query_selector("[data-nav=\"customize\"]") {
        let _ = cat.set_attribute("title", if spotify { "customize" } else { "femboy workspace ♡" });
    }
}

/// The Customize page marks the chosen look and palette, whichever button chose it.
fn redraw_customize() {
    if st(|s| s.view.name == "customize") {
        crate::app::render();
    }
}

/// Light, dark, the same as Windows, or Spotify: the look with its own stock
/// colours (a palette that was chosen is let go).
pub fn set(c: &str) {
    store_set("theme", &c);
    store_set("themeTouched", &true);
    store_remove("palette");
    PREVIEW.with(|p| p.set(None));
    crate::customize::forget_palette_draft();
    apply(true);
    redraw_customize();
}

/// Chooses a palette (a built-in one or one of the user's). It brings its light or
/// dark theme with it.
pub fn set_palette(id: &str) {
    let Some(p) = find(id) else { return };
    if is_default(id) {
        store_remove("palette");
    } else {
        store_set("palette", &id);
    }
    store_set("theme", &if p.dark { "dark" } else { "light" });
    store_set("themeTouched", &true);
    PREVIEW.with(|p| p.set(None));
    crate::customize::forget_palette_draft();
    apply(true);
    redraw_customize();
}

/// Paints a palette that is being made in the editor without saving it (`None`:
/// back to the saved one).
pub fn preview(p: Option<(Seeds, bool)>) {
    if PREVIEW.with(|c| c.replace(p)) != p {
        apply(true);
    }
}

/// The accent the album cover gives ("cover colours"), or `None` to go back to the
/// palette's own. It glides over.
pub fn set_cover(c: Option<Rgb>) {
    if COVER.with(|x| x.replace(c)) == c {
        return;
    }
    if let Some(root) = document().document_element() {
        glide(&root);
    }
    apply(false);
}

/// follows Windows when the choice is "Same as Windows"
pub fn watch_system() {
    let Some(q) = dark_query() else { return };
    let cb = Closure::<dyn FnMut()>::new(|| {
        if choice() == "auto" {
            apply(true);
        }
    });
    let _ = q.add_event_listener_with_callback("change", cb.as_ref().unchecked_ref());
    cb.forget();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_reads_and_derives_every_variable() {
        let mut ids = std::collections::HashSet::new();
        for p in builtins() {
            assert!(ids.insert(p.id.clone()), "{} twice", p.id);
            let s = p.colours().unwrap_or_else(|| panic!("{} has a bad colour", p.id));
            let names: Vec<&str> = derive(&s, p.dark).into_iter().map(|(n, _)| n).collect();
            assert_eq!(names, VARS, "{}", p.id);
        }
        for v in ACCENT_VARS {
            assert!(VARS.contains(v), "{v}");
        }
    }

    #[test]
    fn builtins_read_on_their_panels() {
        for p in builtins() {
            let s = p.colours().unwrap();
            let on_panel = |c| color::contrast(c, s.panel);
            assert!(on_panel(s.text) >= 6.0, "{}: text {:.2}", p.id, on_panel(s.text));
            assert!(on_panel(s.subtext) >= 4.0, "{}: soft text {:.2}", p.id, on_panel(s.subtext));
            assert!(on_panel(readable(s.accent, s.panel, p.dark)) >= 4.5, "{}: accent as text", p.id);
            assert!(color::contrast(color::WHITE, s.lyrics) >= 3.9, "{}: lyrics {:.2}", p.id, color::contrast(color::WHITE, s.lyrics));
        }
    }

    #[test]
    fn color_ini_goes_round() {
        for p in builtins() {
            let s = p.colours().unwrap();
            let (back, refused) = palettes_from_ini(&to_color_ini(&p.name, &s));
            assert_eq!(refused, 0);
            assert_eq!(back.len(), 1);
            assert_eq!(back[0].name, p.name);
            assert_eq!(back[0].seeds, s.hex());
            assert_eq!(back[0].dark, p.dark, "{}", p.id);
        }
    }

    #[test]
    fn color_ini_refuses_what_is_not_a_colour() {
        let text = "\u{feff}; a comment\n# another\nstray = 123456\n[One]\nText = 3d4a7a\nmain = #F3F6FD\nmisc = red; }\nbutton = url(x)\n[Broken]\nmain = zzz\ntext = 000\n[ Two ]\nmain=101010\ntext=eee\nbutton-active = ff00ff\n";
        let ini = parse_color_ini(text);
        assert_eq!(ini.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["", "One", "Broken", "Two"]);
        let (list, refused) = palettes_from_ini(text);
        assert_eq!(refused, 3);
        assert_eq!(list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
        for p in &list {
            assert!(p.colours().is_some());
            for s in &p.seeds {
                assert!(s.len() == 7 && color::parse(s).is_some());
            }
        }
        assert!(!list[0].dark && list[1].dark);
        // button-active stands in for a missing button
        assert_eq!(list[1].seeds[5], "#ff00ff");
        // more sections than are taken
        let many: String = (0..50).map(|i| format!("[s{i}]\nmain = 101010\ntext = ffffff\n")).collect();
        assert_eq!(palettes_from_ini(&many).0.len(), MAX_SECTIONS);
        // a name cannot carry a line break or a bracket into the exported text
        let s = builtins()[0].colours().unwrap();
        assert!(to_color_ini("a]\n[b", &s).starts_with("[ab]\n"));
    }
}
