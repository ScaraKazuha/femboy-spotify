//! The Customize page ("Marketplace ♡" in the pink looks): looks and the banner,
//! the extensions' switches, and tabs that later parts of the app fill in.
//!
//! Its controls carry `data-cz="action:arg"`. One click listener on the whole
//! document (events.rs) hands them to `click` here, so such a control works wherever
//! it is drawn: on this page, in a song row, in the side panel or in a pop-up.

use std::cell::RefCell;

use wasm_bindgen::JsCast;
use web_sys::Element;

use crate::app;
use crate::ext;
use crate::icons::{icon, plain};
use crate::state::{State, View, st};
use crate::util::*;
use crate::views::{empty_html, section_head};

/// (tab, its label, its icon)
pub const TABS: [(&str, &str, &str); 6] = [
    ("themes", "Themes", "palette"),
    ("extensions", "Extensions", "extensions"),
    ("snippets", "Snippets", "snippets"),
    ("shortcuts", "Shortcuts", "shortcuts"),
    ("layout", "Layout", "layout"),
    ("backup", "Backup", "backup"),
];

thread_local! {
    /// the banner title while it is typed but not saved (the page is drawn again
    /// when a look is picked, and must not lose it)
    static TITLE_DRAFT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The tab to open: the one used last.
pub fn start_tab() -> String {
    let tab: String = store_get("customizeTab", String::new());
    if TABS.iter().any(|(k, _, _)| *k == tab) { tab } else { "themes".into() }
}

/// A fresh visit: nothing half-chosen is left over from the last one.
pub fn forget_drafts() {
    TITLE_DRAFT.with(|d| *d.borrow_mut() = None);
}

// ---------- parts ----------

/// One setting with a switch: the whole row is the button.
pub fn switch_row(cz: &str, on: bool, icon_name: &str, name: &str, desc: &str) -> String {
    format!(
        r#"<button class="cz-row" role="switch" aria-checked="{on}" data-cz="{}">
      {}<span class="cz-text"><span class="cz-name">{}</span><span class="cz-desc">{}</span></span>
      <span class="switch"><i></i></span>
    </button>"#,
        esc(cz),
        icon(icon_name),
        esc(name),
        esc(desc),
    )
}

/// A page is drawn again after a switch is used. The new switch starts from where
/// the old one stood, so the knob still glides; the keyboard stays on it.
fn glide(cz: &str, on: bool) {
    let Some(row) = query(&main_el(), &format!(r#"[data-cz="{cz}"]"#)) else { return };
    let h: &web_sys::HtmlElement = row.unchecked_ref();
    let _ = row.set_attribute("aria-checked", if on { "false" } else { "true" });
    let _ = h.offset_width();
    let _ = row.set_attribute("aria-checked", if on { "true" } else { "false" });
    let _ = h.focus();
}

/// The picture the banner shows now, as a CSS `background-image` value: a picked one
/// that is not saved yet first, then the saved one (the variable `--banner`, see
/// app::apply_banner: its text is not written into the page again).
fn banner_now(s: &State) -> String {
    match &s.pending_banner {
        Some(pic) => format!("url('{}')", esc(pic)),
        None if store_get("bannerOn", false) => "var(--banner)".into(),
        None => "url('art/boykisser-banner.jpg')".into(),
    }
}

fn themes_html(s: &State) -> String {
    let choice = crate::theme::choice();
    // (look, name, icon, preview: background, second background, panel, accent)
    let looks = [
        ("light", "Light", "sun", ["#ecdff4", "#ecdff4", "#fbf2f8", "#ff9cc5"]),
        ("dark", "Dark", "moon", ["#1b1322", "#1b1322", "#2b1d34", "#ff9cc5"]),
        ("auto", "Same as Windows", "theme-auto", ["#ecdff4", "#1b1322", "#fbf2f8", "#ff9cc5"]),
        ("spotify", "Spotify (for normies)", "sparkle", ["#000", "#000", "#121212", "#1ed760"]),
    ];
    let cards: String = looks
        .iter()
        .map(|(id, name, ico, c)| {
            let on = choice == *id;
            format!(
                r#"<button class="cz-card {}" data-cz="look:{id}" aria-pressed="{on}">
        <span class="cz-swatch" style="--a:{};--a2:{};--b:{};--c:{}"><i></i></span>
        <span class="cz-card-name">{}{name}</span>
      </button>"#,
                if on { "on" } else { "" },
                c[0],
                c[1],
                c[2],
                c[3],
                icon(ico),
            )
        })
        .collect();
    let title = TITLE_DRAFT.with(|d| d.borrow().clone()).unwrap_or_else(|| store_get("bannerTitle", String::new()));
    format!(
        r#"{look}<div class="cz-cards">{cards}</div>
    {banner}<div class="cz-banner">
      <div class="cz-banner-now" id="banner-now" style="background-image:{now}"></div>
      <div class="cz-banner-form">
        <label class="field">banner picture
          <input type="file" id="banner-file" accept="image/*">
        </label>
        <label class="field">banner title
          <input type="text" id="banner-title" placeholder="e.g. Boykisser Mix" maxlength="40" value="{title}" spellcheck="false" autocomplete="off">
        </label>
        <div class="custom-actions">
          <button class="chip" data-cz="banner:reset">reset</button>
          <button class="pink-btn" data-cz="banner:save">save</button>
        </div>
      </div>
    </div>"#,
        look = section_head("Look"),
        banner = section_head("Banner"),
        now = banner_now(s),
        title = esc(&title),
    )
}

fn extensions_html(s: &State) -> String {
    let rows = |labs: bool| -> String {
        ext::EXTS
            .iter()
            .filter(|e| e.labs == labs)
            .map(|e| {
                let note = if e.network { format!(r#"<div class="cz-note">sends data to {}</div>"#, esc(ext::sends_to(e.id))) } else { String::new() };
                format!("{}{note}", switch_row(&format!("ext:{}", e.id), ext::is_on(s, e.id), e.icon, e.name, e.desc))
            })
            .collect()
    };
    let (main, labs) = (rows(false), rows(true));
    format!(
        r#"{}<div class="cz-list">{main}</div>{}"#,
        section_head("Extensions"),
        if labs.is_empty() { String::new() } else { format!(r#"{}<div class="cz-list">{labs}</div>"#, section_head("Labs ♡")) },
    )
}

/// The page. Its open tab is `v.tab`.
pub fn html(s: &State, v: &View) -> String {
    let tabs: String = TABS
        .iter()
        .map(|(k, label, ico)| {
            format!(r#"<button class="chip icon-chip {}" data-tab="{k}">{}{label}</button>"#, if v.tab == *k { "active" } else { "" }, icon(ico))
        })
        .collect();
    let safe = if s.safe_mode {
        r#"<div class="cz-safe"><span>safe mode: custom CSS, snippets and custom palettes are off</span><button class="chip" data-cz="safe:off">turn off safe mode</button></div>"#
    } else {
        ""
    };
    let body = match v.tab.as_str() {
        "themes" => themes_html(s),
        "extensions" => extensions_html(s),
        _ => empty_html("coming soon~"),
    };
    format!(
        r#"<div class="list-head"><div class="list-cover recent-art">{cat}</div><div>
      <div class="list-kind">make it yours</div>
      <h1 class="list-title">{title}</h1>
      <div class="list-meta">looks, extras and little tweaks</div>
    </div></div>
    {safe}
    <div class="chips cz-tabs">{tabs}</div>
    <div class="cz-body">{body}</div>"#,
        cat = icon("cat"),
        title = if plain() { "Customize" } else { "Marketplace ♡" },
    )
}

// ---------- what the controls do ----------

/// A click on a `data-cz="action:arg"` control (`el` is that control).
pub fn click(action: &str, arg: &str, _el: &Element) {
    match (action, arg) {
        // (theme::set draws this page again, which moves the mark to the chosen card)
        ("look", "light" | "dark" | "auto" | "spotify") => crate::theme::set(arg),
        ("ext", _) => {
            let on = !ext::on(arg);
            ext::set(arg, on);
            glide(&format!("ext:{arg}"), on);
        }
        ("banner", "save") => app::save_banner(),
        ("banner", "reset") => app::reset_banner(),
        ("safe", _) => toggle_safe_mode(),
        _ => {}
    }
}

/// A `change` event anywhere on the page (`el` is the control that changed).
pub fn changed(el: &Element) {
    if el.id() == "banner-file" {
        let Some(file) = el.unchecked_ref::<web_sys::HtmlInputElement>().files().and_then(|f| f.get(0)) else { return };
        spawn(async move {
            let Some(pic) = app::downscale(file, 1800.0).await else { return toast("couldn't read that picture (｡•́︿•̀｡)") };
            // shown at once; kept when "save" is pressed
            if let Some(now) = try_el("banner-now") {
                set_style(&now, "background-image", &format!("url('{pic}')"));
            }
            st(|s| s.pending_banner = Some(pic));
        });
    }
}

/// An `input` event anywhere on the page (typing).
pub fn input(el: &Element) {
    if el.id() == "banner-title" {
        let text = el.unchecked_ref::<web_sys::HtmlInputElement>().value();
        TITLE_DRAFT.with(|d| *d.borrow_mut() = Some(text));
    }
}

/// The title typed on the Themes tab (`None` when the tab is not on screen).
pub fn typed_title() -> Option<String> {
    try_el("banner-title").map(|i| i.unchecked_into::<web_sys::HtmlInputElement>().value().trim().to_string())
}

/// Is `part` (one "name" or "name=value" of the address' query) the safe-mode flag?
fn is_safe_flag(part: &str) -> bool {
    part == "safe" || part.starts_with("safe=")
}

/// Was the page opened with "?safe" in its address?
pub fn safe_in_url() -> bool {
    window().location().search().unwrap_or_default().trim_start_matches('?').split('&').any(is_safe_flag)
}

/// Safe mode on / off (Ctrl+Shift+U, or the button in its banner): remembers the
/// choice and loads the page again, so everything starts with it.
pub fn toggle_safe_mode() {
    let on = !st(|s| s.safe_mode);
    store_set("safeMode", &on);
    let loc = window().location();
    let query = loc.search().unwrap_or_default();
    // "?safe" in the address would switch it right back on
    let kept: Vec<&str> = query.trim_start_matches('?').split('&').filter(|p| !p.is_empty() && !is_safe_flag(p)).collect();
    let new_query = if kept.is_empty() { String::new() } else { format!("?{}", kept.join("&")) };
    if !on && new_query != query {
        let _ = loc.set_search(&new_query);
    } else {
        let _ = loc.reload();
    }
}
