//! The Customize page ("Femboy Workspace ♡" in the pink looks): looks and the banner,
//! the extensions' switches, the snippets and custom CSS (their tab is drawn by
//! snippets.rs), the keyboard shortcuts (keys.rs), the layout, backup and reset
//! (backup.rs).
//!
//! Its controls carry `data-cz="action:arg"`. One click listener on the whole
//! document (events.rs) hands them to `click` here, so such a control works wherever
//! it is drawn: on this page, in a song row, in the side panel or in a pop-up.

use std::cell::RefCell;

use gloo_timers::callback::Timeout;
use wasm_bindgen::JsCast;
use web_sys::Element;

use crate::app;
use crate::backup;
use crate::color;
use crate::ext;
use crate::icons::{icon, plain};
use crate::snippets;
use crate::state::{State, View, st};
use crate::theme::{self, Palette, Seeds};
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
    /// what is typed into the Extensions tab's search (small letters; kept while the
    /// page is drawn again, as after a switch was used)
    static EXT_FIND: RefCell<String> = const { RefCell::new(String::new()) };
    /// the banner title while it is typed but not saved (the page is drawn again
    /// when a look is picked, and must not lose it)
    static TITLE_DRAFT: RefCell<Option<String>> = const { RefCell::new(None) };
    /// the palette being made in the editor (None: the editor shows the colours in use)
    static PAL_DRAFT: RefCell<Option<Draft>> = const { RefCell::new(None) };
    /// waits 200 ms after the last move in a colour picker, then paints the draft
    static PREVIEW_TIMER: RefCell<Option<Timeout>> = const { RefCell::new(None) };
    /// the color.ini text pasted but not imported yet
    static INI_DRAFT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// What the palette editor holds: eight "#rrggbb" in the order of `theme::SEEDS`,
/// the light / dark switch and the name.
#[derive(Clone)]
struct Draft {
    seeds: Vec<String>,
    dark: bool,
    name: String,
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

/// The editor goes back to showing the colours in use (a look or a palette was
/// chosen, or the draft was saved). A preview that still waits is called off.
pub fn forget_palette_draft() {
    PREVIEW_TIMER.with(|t| t.borrow_mut().take());
    PAL_DRAFT.with(|d| *d.borrow_mut() = None);
}

/// Another page is drawn: a palette that was only being tried out goes with the
/// Customize page, so the rest of the app never wears colours that are not saved.
/// (Called for every other page that is drawn; without a draft it does next to nothing.)
pub fn left() {
    INI_DRAFT.with(|d| d.borrow_mut().clear());
    if PAL_DRAFT.with(|d| d.borrow().is_none()) {
        return;
    }
    forget_palette_draft();
    theme::preview(None);
}

// ---------- parts ----------

/// One setting with a switch: the whole row is the button. (`icon_name` may be
/// empty: the snippets are a long list of rows without pictures.)
pub fn switch_row(cz: &str, on: bool, icon_name: &str, name: &str, desc: &str) -> String {
    format!(
        r#"<button class="cz-row" role="switch" aria-checked="{on}" data-cz="{}">
      {}<span class="cz-text"><span class="cz-name">{}</span><span class="cz-desc">{}</span></span>
      <span class="switch"><i></i></span>
    </button>"#,
        esc(cz),
        if icon_name.is_empty() { String::new() } else { icon(icon_name) },
        esc(name),
        esc(desc),
    )
}

/// A page is drawn again after a switch is used. The new switch starts from where
/// the old one stood, so the knob still glides; the keyboard stays on it.
pub fn glide(cz: &str, on: bool) {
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

/// One palette as a card: a tiny window in its colours (background, a panel, an
/// accent pill, two lines of text), its name, and a delete button when it is the
/// user's. `off`: listed but not for use (the user's palettes in safe mode).
fn palette_card(p: &Palette, on: bool, mine: bool, off: bool) -> String {
    let Some(c) = p.colours() else { return String::new() };
    // (the colours were read by color::parse and are printed from their numbers)
    let hex = color::hex;
    let kind = match (off, mine, p.dark) {
        (true, ..) => "off in safe mode",
        (_, true, true) => "yours · dark",
        (_, true, false) => "yours · light",
        (_, false, true) => "dark",
        (_, false, false) => "light",
    };
    let del = if mine {
        format!(
            r#"<button class="cz-pal-del" data-cz="palette-del:{}" data-tip="delete this palette" aria-label="delete this palette">{}</button>"#,
            esc(&p.id),
            icon("delete"),
        )
    } else {
        String::new()
    };
    format!(
        r#"<div class="cz-pal {}"><button class="card-item" data-cz="palette:{}" aria-pressed="{on}" {}>
        <span class="cz-mock" style="background:{}"><span class="cz-mock-panel" style="background:{};border-color:{}"><i style="background:{}"></i><b style="background:{}"></b><b style="background:{}"></b></span></span>
        <span class="t">{}<span>{}</span></span>
        <span class="st">{kind}</span>
      </button>{del}</div>"#,
        if on { "on" } else { "" },
        esc(&p.id),
        if off { "disabled" } else { "" },
        hex(c.bg),
        hex(c.panel),
        hex(c.line),
        hex(c.accent),
        hex(c.text),
        hex(c.subtext),
        if on { icon("check") } else { String::new() },
        esc(&p.name),
    )
}

/// The palettes: the grid of cards, the editor ("Make your own") and color.ini
/// import / export.
fn palettes_html(s: &State) -> String {
    let active = theme::active();
    let mut cards: String = theme::builtins().iter().map(|p| palette_card(p, active == p.id, false, false)).collect();
    for p in theme::user_palettes() {
        cards.push_str(&palette_card(&p, active == p.id, true, s.safe_mode));
    }
    let grid = format!(
        r#"{}<div class="cards cz-pals">{cards}</div>{}"#,
        section_head("Palettes"),
        // (the Spotify look has no drawn icons)
        if plain() { "" } else { r#"<p class="cz-hint">the hand-drawn icons keep their own pink ink in every palette</p>"# },
    );
    // the Spotify look has its own colours, and safe mode leaves custom ones out:
    // nothing to make or try there
    if plain() {
        return format!(r#"{grid}<p class="cz-hint">palettes recolour the pink looks: picking one leaves the Spotify look</p>"#);
    }
    if s.safe_mode {
        return format!(r#"{grid}<p class="cz-hint">making and importing palettes is off in safe mode</p>"#);
    }
    // the editor starts from the colours in use
    let draft = PAL_DRAFT.with(|d| d.borrow().clone()).unwrap_or_else(|| {
        let (seeds, dark) = theme::active_seeds();
        Draft { seeds: seeds.hex(), dark, name: String::new() }
    });
    let seeds: String = theme::SEEDS
        .iter()
        .zip(&draft.seeds)
        .map(|((key, label), value)| {
            // (a colour field only takes "#rrggbb": anything else in a draft is shown as black)
            let value = color::parse(value).map(color::hex).unwrap_or_else(|| "#000000".into());
            format!(r#"<label class="cz-seed"><input type="color" id="cz-seed-{key}" value="{value}"><span>{label}</span></label>"#)
        })
        .collect();
    format!(
        r#"{grid}
    {make}<div class="cz-editor">
      <div class="cz-seeds">{seeds}</div>
      <div class="cz-editor-side">
        <label class="field">palette name
          <input type="text" id="cz-pal-name" placeholder="e.g. Cotton Candy" maxlength="30" value="{name}" spellcheck="false" autocomplete="off">
        </label>
        {dark}
        <div class="custom-actions">
          <button class="chip icon-chip" data-cz="pal:reset">{reset}reset</button>
          <button class="pink-btn" data-cz="pal:save">save as my palette</button>
        </div>
      </div>
    </div>
    {ini}<div class="cz-ini">
      <div class="cz-ini-form">
        <label class="field">import a color.ini file
          <input type="file" id="cz-ini-file" accept=".ini,.txt">
        </label>
        <label class="field">or paste its text
          <textarea id="cz-ini-text" rows="6" spellcheck="false" autocomplete="off" placeholder="[my-theme]&#10;text = 3d4a7a&#10;subtext = 7682ad&#10;main = f3f6fd&#10;sidebar = dfe6f7&#10;button = 7fa2ff">{pasted}</textarea>
        </label>
      </div>
      <div class="custom-actions">
        <button class="chip icon-chip" data-cz="pal:export">{export}copy as color.ini</button>
        <button class="chip icon-chip" data-cz="pal:import">{import}import</button>
      </div>
    </div>"#,
        make = section_head("Make your own ♡"),
        name = esc(&draft.name),
        dark = switch_row("pal:dark", draft.dark, "moon", "Dark palette", "light text on dark panels"),
        reset = icon("reset"),
        ini = section_head("color.ini"),
        pasted = esc(&INI_DRAFT.with(|d| d.borrow().clone())),
        export = icon("export"),
        import = icon("import"),
    )
}

fn themes_html(s: &State) -> String {
    let choice = crate::theme::choice();
    // with a palette of its own colours in use, neither Light nor Dark is what the
    // app wears: the mark is on the palette's card (the theme menu ticks the same way)
    let stock = matches!(theme::active().as_str(), "strawberry" | "midnight" | "");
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
            let on = choice == *id && stock;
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
    {palettes}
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
        palettes = palettes_html(s),
        banner = section_head("Banner"),
        now = banner_now(s),
        title = esc(&title),
    )
}

/// Does an extension answer the search? Every word that was typed is in its name
/// or in what it says it does (`find` is in small letters already).
fn ext_found(find: &str, e: &ext::Ext) -> bool {
    // (in the words the page shows, and in their English)
    let text = format!("{} {} {} {}", crate::lang::say(e.name), crate::lang::say(e.desc), e.name, e.desc).to_lowercase();
    find.split_whitespace().all(|word| text.contains(word))
}

fn extensions_html(s: &State) -> String {
    let find = EXT_FIND.with(|f| f.borrow().clone());
    let rows = |labs: bool| -> String {
        ext::EXTS
            .iter()
            .filter(|e| e.labs == labs)
            .map(|e| {
                let note = if e.network { format!(r#"<div class="cz-note">sends data to {}</div>"#, esc(ext::sends_to(e.id))) } else { String::new() };
                // (while it is on: the field its token is typed into)
                let token = if e.id == "listenbrainz" && ext::is_on(s, e.id) { crate::stats::token_row() } else { String::new() };
                // (in a box of its own, so the search can put the whole of it away)
                format!(
                    r#"<div class="cz-ext{}" data-ext="{}">{}{note}{token}</div>"#,
                    if ext_found(&find, e) { "" } else { " hidden" },
                    e.id,
                    switch_row(&format!("ext:{}", e.id), ext::is_on(s, e.id), e.icon, e.name, e.desc)
                )
            })
            .collect()
    };
    let (main, labs) = (rows(false), rows(true));
    let any = ext::EXTS.iter().any(|e| ext_found(&find, e));
    // (the full view is not an extension: it costs nothing until it is opened. Its
    // row holds what it shows)
    format!(
        r#"{}<div class="cz-form cz-find">
      <label class="field"><input type="text" id="cz-ext-find" placeholder="find an extension…" aria-label="find an extension…" maxlength="40" value="{}" spellcheck="false" autocomplete="off"></label>
      <p class="cz-hint{}" id="cz-ext-none">no extension is called that</p>
    </div><div class="cz-list">{main}{}</div>{}"#,
        section_head("Extensions"),
        esc(&find),
        if any { " hidden" } else { "" },
        crate::fad::options_html(&s.fad),
        if labs.is_empty() { String::new() } else { format!(r#"{}<div class="cz-list">{labs}</div>"#, section_head(if plain() { "Labs" } else { "Labs ♡" })) },
    )
}

/// A number with a button on each side (`data-cz="<action>:dec"` and `:inc`).
/// A press shows the new number in place (`show_step`): the page is not drawn again.
fn stepper_row(action: &str, value: usize, icon_name: &str, name: &str, desc: &str) -> String {
    format!(
        r#"<div class="cz-row cz-side">{}<span class="cz-text"><span class="cz-name">{}</span><span class="cz-desc">{}</span></span>
      <span class="cz-step">
        <button class="icon-btn small" data-cz="{action}:dec" data-tip="fewer" aria-label="fewer">−</button>
        <b class="cz-step-n">{value}</b>
        <button class="icon-btn small" data-cz="{action}:inc" data-tip="more" aria-label="more">+</button>
      </span>
    </div>"#,
        icon(icon_name),
        esc(name),
        esc(desc),
    )
}

/// The number a stepper shows, after one of its buttons (`el`) changed it.
fn show_step(el: &Element, value: usize) {
    if let Some(n) = el.parent_element().and_then(|p| query(&p, ".cz-step-n")) {
        set_text(&n, &value.to_string());
    }
}

/// The page was drawn again after one of its buttons was used: the keyboard goes
/// back on the button, so Enter can move the same row once more. (Looked up by
/// comparing, not by a selector: a shelf's title can hold any character.)
pub fn focus_cz(cz: &str) {
    let again = query_all(&main_el(), "[data-cz]").into_iter().find(|b| attr(b, "data-cz").as_deref() == Some(cz));
    if let Some(b) = again {
        let _ = b.unchecked_ref::<web_sys::HtmlElement>().focus();
    }
}

/// The Layout tab: which buttons the sidebar has and in which order, its playlist
/// thumbnails, and how the home page is put together.
fn layout_html(s: &State) -> String {
    // (a page whose extension is off has no row: it is offered nowhere)
    let list = crate::pages::sidebar();
    let buttons: Vec<_> = list.iter().filter_map(|e| crate::pages::side_button(s, &e.id).map(|(name, ico)| (e, name, ico))).collect();
    let last = buttons.len().saturating_sub(1);
    let off = |end: bool| if end { " disabled" } else { "" };
    let side: String = buttons
        .iter()
        .enumerate()
        .map(|(i, (e, name, ico))| {
            let show = if e.hidden { "show" } else { "hide" };
            format!(
                r#"<div class="cz-row cz-side {cls}">{pic}<span class="cz-text"><span class="cz-name">{name}</span></span>
        <button class="icon-btn small" data-cz="side-up:{id}" data-tip="move up" aria-label="move {name} up"{up_off}>{up}</button>
        <button class="icon-btn small" data-cz="side-down:{id}" data-tip="move down" aria-label="move {name} down"{down_off}>{down}</button>
        <button class="icon-btn small" data-cz="side-hide:{id}" data-tip="{show} in the sidebar" aria-label="{show} {name} in the sidebar">{eye}</button>
      </div>"#,
                cls = if e.hidden { "off" } else { "" },
                pic = icon(ico),
                name = esc(name),
                id = esc(&e.id),
                up_off = off(i == 0),
                down_off = off(i == last),
                up = icon("arrow-up"),
                down = icon("arrow-down"),
                eye = icon(if e.hidden { "eye-off" } else { "eye" }),
            )
        })
        .collect();
    let pins: String = crate::pages::side_pins()
        .iter()
        .map(|id| {
            let p = s.playlists.iter().find(|p| p.id == *id).or_else(|| s.home_items.get(id));
            format!(
                r#"<div class="cz-row cz-side"><img class="cz-pin" src="{}" alt=""><span class="cz-text"><span class="cz-name">{}</span></span>
        <button class="chip" data-cz="unpin:{}">unpin</button>
      </div>"#,
                p.map(|p| crate::views::img(&p.image)).unwrap_or_else(|| crate::views::PLACEHOLDER.into()),
                esc(p.map(|p| p.name.as_str()).unwrap_or("a playlist that is not in your library now")),
                esc(id),
            )
        })
        .collect();
    let pins = if pins.is_empty() {
        r#"<p class="cz-hint">none yet: "Pin to sidebar" is in a playlist's ••• menu. Pinned playlists come first among the thumbnails.</p>"#.to_string()
    } else {
        format!(r#"<div class="cz-list">{pins}</div>"#)
    };
    let chosen = &s.home_cfg.hero;
    let options: String = s
        .playlists
        .iter()
        .map(|p| format!(r#"<option value="{}"{}>{}</option>"#, esc(&p.id), if p.id == *chosen { " selected" } else { "" }, esc(&p.name)))
        .collect();
    format!(
        r#"{side_head}<div class="cz-list">{side}{thumbs}</div>
    {pins_head}{pins}
    {home_head}<div class="cz-list">
      <button class="cz-row" data-cz="home:edit">{layout}<span class="cz-text"><span class="cz-name">Rearrange home</span><span class="cz-desc">move the home page's sections up and down, or hide them</span></span>{go}</button>
      {tiles}
      <label class="cz-row cz-side">{heart}<span class="cz-text"><span class="cz-name">Featured playlist</span><span class="cz-desc">what the banner shows and its play button plays</span></span>
        <select id="cz-home-hero"><option value="" data-t>picked by the app</option>{options}</select>
      </label>
      {remember}
    </div>"#,
        side_head = section_head("Sidebar"),
        thumbs = stepper_row("thumbs", crate::pages::side_thumbs(), "disc", "Playlist thumbnails", "how many playlists the sidebar shows under its buttons"),
        pins_head = section_head("Pinned playlists"),
        home_head = section_head("Home page"),
        layout = icon("layout"),
        go = icon("chevron-right"),
        tiles = stepper_row("tiles", usize::from(s.home_cfg.tiles), "browse", "Quick tiles", "how many of your playlists are tiles at the top of the home page"),
        heart = icon("heart"),
        remember = switch_row(
            "np-remember",
            store_get("npRemember", true),
            "np",
            "Remember the now-playing panel",
            "the side panel starts shown or hidden, the way you left it",
        ),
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
        "snippets" => snippets::tab_html(s),
        "shortcuts" => crate::keys::tab_html(),
        "layout" => layout_html(s),
        "backup" => backup::tab_html(s),
        _ => empty_html("coming soon~"),
    };
    format!(
        r#"<div class="list-head"><div class="list-cover recent-art">{cat}</div><div>
      <div class="list-kind">make it yours</div>
      <h1 class="list-title" data-t>{title}</h1>
      <div class="list-meta">looks, extras and little tweaks</div>
    </div></div>
    {safe}
    <div class="chips cz-tabs">{tabs}</div>
    <div class="cz-body">{body}</div>"#,
        cat = icon("cat"),
        title = if plain() { "Customize" } else { "Femboy Workspace ♡" },
    )
}

// ---------- what the controls do ----------

/// A click on a `data-cz="action:arg"` control (`el` is that control).
pub fn click(action: &str, arg: &str, el: &Element) {
    match (action, arg) {
        // (theme::set draws this page again, which moves the mark to the chosen card)
        ("look", "light" | "dark" | "auto" | "spotify") => theme::set(arg),
        // (so does theme::set_palette)
        // (a palette that is listed but off, in safe mode, does nothing)
        ("palette", id) if !el.has_attribute("disabled") => theme::set_palette(id),
        ("palette-del", id) => {
            theme::delete_palette(id);
            toast("palette deleted");
            redraw();
        }
        ("pal", "dark") => {
            // (switched in place, like the colour fields: the page is not drawn again)
            let on = attr(el, "aria-checked").as_deref() != Some("true");
            let _ = el.set_attribute("aria-checked", if on { "true" } else { "false" });
            draft_from_editor();
            paint_draft();
        }
        ("pal", "save") => save_palette(),
        ("pal", "reset") => {
            forget_palette_draft();
            theme::preview(None);
            redraw();
        }
        ("pal", "import") => {
            let text = try_el("cz-ini-text").map(|t| t.unchecked_into::<web_sys::HtmlTextAreaElement>().value()).unwrap_or_default();
            import_ini(&text);
        }
        ("pal", "export") => export_ini(),
        ("ext", _) => {
            let on = !ext::on(arg);
            ext::set(arg, on);
            glide(&format!("ext:{arg}"), on);
        }
        ("snip" | "usnip" | "usnip-on" | "usnip-edit" | "usnip-del" | "usercss", _) => snippets::click(action, arg),
        ("backup", _) => backup::click(arg),
        // the Shortcuts tab: a row waits for its new key, reset, the cheat sheet
        ("key" | "gkey" | "keys", _) => crate::keys::click(action, arg, el),
        // a page's card on the Library page
        ("page", id) => crate::pages::open(id),
        // the trash bin: its chip on an artist's page, the buttons of its own page
        ("bin-artist" | "trash" | "trash-restore", _) => crate::trash::click(action, arg),
        // the Bookmarks page
        ("bm-open" | "bm-del", _) => crate::bookmarks::click(action, arg),
        // the lyrics page's row of tools
        ("lyr", _) => crate::lyrics::click(arg),
        // the full view: its own buttons, and its switches on the Extensions tab
        ("fad", _) => crate::fad::click(arg),
        ("fad-opt", key) => crate::fad::flip_option(key, el),
        // the sleep timer's time left, in the player bar
        ("sleep", "menu") => crate::menu::open_sleep_menu(el.clone()),
        // a song row's own buttons: "quick queue" (the row's number), and on the
        // queue page the one that takes a queued song out again (the entry's id)
        ("queue", row) => {
            if let Ok(i) = row.parse() {
                app::queue_row(i);
            }
        }
        ("q-remove", uid) => app::queue_remove(uid, el),
        // the hearts of a song row and of the song that plays, the Stats page, the
        // "Song info" card, the ListenBrainz token under its switch
        ("rate" | "stats" | "stats-range" | "info" | "lb", _) => crate::stats::click(action, arg, el),
        // the New releases page
        ("rel", _) => crate::releases::click(arg),
        // the Layout tab: the sidebar's buttons...
        ("side-up" | "side-down", id) => {
            crate::pages::move_side(id, action == "side-up");
            app::render_sidebar();
            redraw();
            focus_cz(&format!("{action}:{id}"));
        }
        ("side-hide", id) => {
            crate::pages::toggle_side(id);
            app::render_sidebar();
            redraw();
            focus_cz(&format!("{action}:{id}"));
        }
        ("thumbs", "dec" | "inc") => {
            let n = crate::pages::side_thumbs();
            let n = if arg == "inc" { (n + 1).min(crate::pages::THUMBS_MAX) } else { n.saturating_sub(1) };
            crate::pages::set_side_thumbs(n);
            app::render_side_thumbs();
            show_step(el, n);
        }
        // (app::toggle_pin draws the tab again)
        ("unpin", id) => app::toggle_pin(id),
        // ...and the home page, on the tab and on the home page while it is rearranged
        ("home", "edit") => app::edit_home(),
        ("home", "done") => app::done_home(),
        ("home-up" | "home-down", id) => {
            app::move_home_section(id, action == "home-up");
            focus_cz(&format!("{action}:{id}"));
        }
        ("home-hide", id) => {
            app::toggle_home_section(id);
            focus_cz(&format!("{action}:{id}"));
        }
        ("tiles", "dec" | "inc") => {
            let n = st(|s| s.home_cfg.tiles);
            let n = if arg == "inc" { (n + 1).min(crate::state::HOME_TILES_MAX) } else { n.saturating_sub(1) };
            app::set_home_tiles(n);
            show_step(el, usize::from(n));
        }
        ("np-remember", _) => {
            // (switched in place: nothing else on the page changes with it)
            let on = attr(el, "aria-checked").as_deref() != Some("true");
            let _ = el.set_attribute("aria-checked", if on { "true" } else { "false" });
            app::set_np_remember(on);
        }
        ("banner", "save") => app::save_banner(),
        ("banner", "reset") => app::reset_banner(),
        ("safe", _) => toggle_safe_mode(),
        // "try again" on a page that could not be loaded
        ("retry", _) => app::retry_view(),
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
    if el.id() == "cz-ini-file" {
        let field: web_sys::HtmlInputElement = el.clone().unchecked_into();
        let Some(file) = field.files().and_then(|f| f.get(0)) else { return };
        spawn(async move {
            let text = read_text(file, MAX_INI_BYTES).await;
            // (emptied, so picking the same file again after mending it is a change too)
            field.set_value("");
            match text {
                Some(text) => import_ini(&text),
                None => toast("couldn't read that file (｡•́︿•̀｡)"),
            }
        });
    }
    if el.id() == "cz-backup-file" {
        backup::file_picked(el);
    }
    // the Layout tab's "featured playlist"
    if el.id() == "cz-home-hero" {
        app::set_home_hero(&el.unchecked_ref::<web_sys::HtmlSelectElement>().value());
    }
}

/// An `input` event anywhere on the page (typing, or moving in a colour picker).
/// Nothing here draws the page again: a colour picker that is open would close.
pub fn input(el: &Element) {
    let id = el.id();
    if id == "banner-title" {
        let text = el.unchecked_ref::<web_sys::HtmlInputElement>().value();
        TITLE_DRAFT.with(|d| *d.borrow_mut() = Some(text));
    } else if id == "cz-ini-text" {
        let text = el.unchecked_ref::<web_sys::HtmlTextAreaElement>().value();
        INI_DRAFT.with(|d| *d.borrow_mut() = text);
    } else if id == "cz-ext-find" {
        // the search of the Extensions tab: the rows that do not answer are put away
        // where they stand (the field keeps the keyboard)
        let find = el.unchecked_ref::<web_sys::HtmlInputElement>().value().to_lowercase();
        let mut any = false;
        for row in query_all(&main_el(), ".cz-ext") {
            let found = attr(&row, "data-ext").and_then(|id| ext::EXTS.iter().find(|e| e.id == id)).is_some_and(|e| ext_found(&find, e));
            toggle(&row, "hidden", !found);
            any |= found;
        }
        if let Some(none) = try_el("cz-ext-none") {
            toggle(&none, "hidden", any);
        }
        EXT_FIND.with(|f| *f.borrow_mut() = find);
    } else if id == "cz-pal-name" {
        draft_from_editor();
    } else if id.starts_with("cz-seed-") {
        draft_from_editor();
        // a picker sends a change for every pixel the pointer moves: the app is
        // repainted once it has rested for 200 ms
        let t = Timeout::new(200, paint_draft);
        PREVIEW_TIMER.with(|p| *p.borrow_mut() = Some(t));
    } else if matches!(id.as_str(), "cz-user-css" | "cz-usnip-name" | "cz-usnip-css") {
        snippets::typed(el);
    }
}

// ---------- the palette editor ----------

/// Draws the page again if it is still the Customize page.
pub fn redraw() {
    if st(|s| s.view.name == "customize") {
        app::render();
    }
}

/// Draws the page again if it is the Customize page with `tab` open (something that
/// tab shows was changed from elsewhere: a playlist's menu, the home page).
pub fn redraw_tab(tab: &str) {
    if st(|s| s.view.name == "customize" && s.view.tab == tab) {
        app::render();
    }
}

/// What the editor's fields say now (`None` when the editor is not on screen).
fn read_editor() -> Option<Draft> {
    let field = |id: &str| try_el(id).map(|e| e.unchecked_into::<web_sys::HtmlInputElement>().value());
    let mut seeds = Vec::new();
    for (key, _) in theme::SEEDS {
        seeds.push(field(&format!("cz-seed-{key}"))?);
    }
    let dark = query(&main_el(), r#"[data-cz="pal:dark"]"#).is_some_and(|b| attr(&b, "aria-checked").as_deref() == Some("true"));
    Some(Draft { seeds, dark, name: field("cz-pal-name")?.trim().to_string() })
}

/// Remembers the editor's fields, so the page can be drawn again without losing them.
fn draft_from_editor() {
    if let Some(d) = read_editor() {
        PAL_DRAFT.with(|p| *p.borrow_mut() = Some(d));
    }
}

/// Paints the app with the draft (not saved: see theme::preview).
fn paint_draft() {
    let Some(d) = PAL_DRAFT.with(|d| d.borrow().clone()) else { return };
    if let Some(seeds) = Seeds::read(&d.seeds) {
        theme::preview(Some((seeds, d.dark)));
    }
}

/// "save as my palette": the editor's colours become a palette of the user's, and
/// the one in use.
fn save_palette() {
    let Some(d) = read_editor() else { return };
    let Some(seeds) = Seeds::read(&d.seeds) else { return toast("one of those is not a colour (｡•́︿•̀｡)") };
    if theme::user_palettes().len() >= theme::MAX_USER {
        return toast("that is a lot of palettes: delete one first~");
    }
    let name = if d.name.is_empty() { "my palette".to_string() } else { d.name };
    let ids = theme::add_palettes(vec![Palette { id: String::new(), name, dark: d.dark, seeds: seeds.hex() }]);
    let Some(id) = ids.first() else { return toast("couldn't save the palette") };
    // (set_palette lets the draft go and draws the page again)
    theme::set_palette(id);
    toast("palette saved ♡");
}

/// A color.ini is a few hundred bytes; a text over 256 KB is something else.
const MAX_INI_BYTES: usize = 256 * 1024;

/// The text of a picked file (not one over `max` bytes).
pub async fn read_text(file: web_sys::File, max: usize) -> Option<String> {
    if file.size() > max as f64 {
        return None;
    }
    // (the same way app::downscale reads the banner picture)
    let reader = web_sys::FileReader::new().ok()?;
    let p = js_sys::Promise::new(&mut |resolve, reject| {
        reader.set_onload(Some(&resolve));
        reader.set_onerror(Some(&reject));
    });
    reader.read_as_text(&file).ok()?;
    wasm_bindgen_futures::JsFuture::from(p).await.ok()?;
    reader.result().ok()?.as_string()
}

/// Every section of a color.ini becomes a palette of the user's. Each colour is
/// checked (theme::palettes_from_ini); a value that is not one is left out and counted.
fn import_ini(text: &str) {
    if text.trim().is_empty() {
        return toast("paste the text of a color.ini first~");
    }
    // (a pasted text gets the same limit as a picked file: see read_text)
    if text.len() > MAX_INI_BYTES {
        return toast("that is too long for a color.ini (｡•́︿•̀｡)");
    }
    let (list, refused) = theme::palettes_from_ini(text);
    let left_out = match refused {
        0 => String::new(),
        1 => " (1 value is not a colour and was left out)".to_string(),
        n => format!(" ({n} values are not colours and were left out)"),
    };
    if list.is_empty() {
        return toast(format!("no palette in that text: a section needs main and text colours{left_out}"));
    }
    let found = list.len();
    let added = theme::add_palettes(list).len();
    if added == 0 {
        return toast("no room for more palettes: delete one first~");
    }
    let no_room = if added < found { " (no room for the rest)" } else { "" };
    toast(format!("imported {added} palette{} ♡{left_out}{no_room}", if added == 1 { "" } else { "s" }));
    INI_DRAFT.with(|d| d.borrow_mut().clear());
    redraw();
}

/// "copy as color.ini": the colours the editor shows, as one section.
fn export_ini() {
    let Some(d) = read_editor() else { return };
    let Some(seeds) = Seeds::read(&d.seeds) else { return toast("one of those is not a colour (｡•́︿•̀｡)") };
    // no name typed: the name of the palette in use
    let name = if d.name.is_empty() { theme::find(&theme::active()).map(|p| p.name).unwrap_or_default() } else { d.name };
    crate::menu::copy(theme::to_color_ini(&name, &seeds), "color.ini");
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

/// Does this start run in safe mode ("?safe" in the address, or switched on with
/// Ctrl+Shift+U)? The state keeps the answer (`State::safe_mode`); this is for the
/// code that cannot ask the state because it also runs while a page's HTML is
/// built inside `st` (theme.rs: which palette is in use). The two always agree:
/// switching safe mode loads the page again.
pub fn safe_wanted() -> bool {
    safe_in_url() || store_get("safeMode", false)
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
