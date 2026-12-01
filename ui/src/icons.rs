//! Icons: the line icons (SVG), the hand-drawn pictures that replace them
//! (ui/art/icons/*.png), and the cross-fade when a button's picture changes.

use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{AddEventListenerOptions, Element};

use crate::util::{add_class, attr, document, later, query_all, remove_class};

/// Line icons (24×24, stroke = currentColor).
fn svg(name: &str) -> &'static str {
    match name {
        "dots" => r##"<circle cx="5" cy="12" r="1.8" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.8" fill="currentColor" stroke="none"/><circle cx="19" cy="12" r="1.8" fill="currentColor" stroke="none"/>"##,
        "chevron-left" => r##"<path d="M15 4.5 7.5 12l7.5 7.5"/>"##,
        "chevron-right" => r##"<path d="M9 4.5 16.5 12 9 19.5"/>"##,
        "home" => r##"<path fill="currentColor" stroke="none" d="M2.6 11.2 11.2 3.9a1.3 1.3 0 0 1 1.6 0l8.6 7.3c.5.4.2 1.3-.5 1.3H20v7a1.5 1.5 0 0 1-1.5 1.5h-4v-6h-5v6h-4A1.5 1.5 0 0 1 4 19.5v-7h-.9c-.7 0-1-.9-.5-1.3z"/>"##,
        "search" => r##"<circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 5 5"/>"##,
        "browse" => r##"<rect x="3" y="4" width="18" height="5.5" rx="1.5"/><path d="M4.5 9.5v8.5a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V9.5M10 13.5h4"/>"##,
        "bell" => r##"<path d="M6 16.5V11a6 6 0 1 1 12 0v5.5l1.8 1.8H4.2z"/><path d="M10 20.5a2 2 0 0 0 4 0"/>"##,
        "users" => r##"<circle cx="9" cy="8" r="3.4"/><path d="M2.8 20c.4-3.6 3-5.6 6.2-5.6s5.8 2 6.2 5.6"/><circle cx="17" cy="8.8" r="2.6"/><path d="M17.2 14.3c2.4.3 3.9 2 4.2 4.6"/>"##,
        "minimize" => r##"<path d="M5 12.5h14"/>"##,
        "maximize" => r##"<rect x="5.5" y="5.5" width="13" height="13" rx="1.5"/>"##,
        "close" => r##"<path d="M6 6l12 12M18 6 6 18"/>"##,
        "library" => r##"<path d="M5 4v16M10 4v16M14.2 4.6 19 19.4"/>"##,
        "plus-circle" => r##"<circle cx="12" cy="12" r="9"/><path d="M12 7.5v9M7.5 12h9"/>"##,
        "check-circle" => r##"<circle cx="12" cy="12" r="9" fill="currentColor"/><path d="m7.8 12.3 2.8 2.8 5.6-5.8" stroke="#fff"/>"##,
        "heart" => r##"<path d="M12 20.5s-7.6-4.6-9.5-9.3C1.1 7.7 3.3 4 7 4c2.2 0 3.9 1.3 5 3 1.1-1.7 2.8-3 5-3 3.7 0 5.9 3.7 4.5 7.2-1.9 4.7-9.5 9.3-9.5 9.3z"/>"##,
        "bookmark" => r##"<path d="M6.5 3.5h11v17L12 16.6l-5.5 3.9z"/>"##,
        "pie" => r##"<circle cx="12" cy="12" r="9"/><path d="M12 3v9h9"/>"##,
        "cat" => r##"<path d="M4.2 9.4 5 3.2l4.4 3.4h5.2L19 3.2l.8 6.2c1.1 1.3 1.7 2.8 1.7 4.4 0 4.3-4.3 7-9.5 7s-9.5-2.7-9.5-7c0-1.6.6-3.1 1.7-4.4z"/><circle cx="8.8" cy="12.6" r=".9" fill="currentColor"/><circle cx="15.2" cy="12.6" r=".9" fill="currentColor"/><path d="M10.6 15.6c.5.5.9.6 1.4.2.5.4.9.3 1.4-.2"/>"##,
        "ribbon" => r##"<path fill="currentColor" d="M12 11.5 3.5 6.5v10zM12 11.5l8.5-5v10z"/><circle cx="12" cy="11.5" r="2.3" fill="currentColor"/><path d="m11 13.5-3 7.5M13 13.5l3 7.5"/>"##,
        "shuffle" => r##"<path d="M3 6.5h3.5c4.5 0 6.5 11 11 11H21M3 17.5h3.5c1.6 0 2.8-1.4 3.8-3.2M13.7 9.7c1-1.8 2.2-3.2 3.8-3.2H21M18 3.5l3 3-3 3M18 14.5l3 3-3 3"/>"##,
        "prev" => r##"<path fill="currentColor" d="M6 5h2.6v14H6zM19.5 5.6v12.8a.8.8 0 0 1-1.2.7L9.4 12.7a.8.8 0 0 1 0-1.4l8.9-6.4a.8.8 0 0 1 1.2.7z"/>"##,
        "next" => r##"<path fill="currentColor" d="M15.4 5H18v14h-2.6zM4.5 5.6v12.8a.8.8 0 0 0 1.2.7l8.9-6.4a.8.8 0 0 0 0-1.4L5.7 4.9a.8.8 0 0 0-1.2.7z"/>"##,
        // optically centred: the box sits 1px right of centre (a triangle looks left-heavy)
        "play" => r##"<path fill="currentColor" d="M6.7 5.3v13.4a1 1 0 0 0 1.5.9l10.7-6.7a1 1 0 0 0 0-1.8L8.2 4.4A1 1 0 0 0 6.7 5.3z"/>"##,
        "pause" => r##"<rect x="6.5" y="5" width="3.8" height="14" rx="1.2" fill="currentColor"/><rect x="13.7" y="5" width="3.8" height="14" rx="1.2" fill="currentColor"/>"##,
        "repeat" => r##"<path d="M4 11.5v-1.5a3.5 3.5 0 0 1 3.5-3.5H19M16 3.5l3 3-3 3M20 12.5V14a3.5 3.5 0 0 1-3.5 3.5H5M8 20.5l-3-3 3-3"/>"##,
        "repeat-one" => r##"<path d="M4 11.5v-1.5a3.5 3.5 0 0 1 3.5-3.5H19M16 3.5l3 3-3 3M20 12.5V14a3.5 3.5 0 0 1-3.5 3.5H5M8 20.5l-3-3 3-3"/><path d="M11.3 10.3l1.2-.8v5" stroke-width="1.8"/>"##,
        "disc" => r##"<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="2.6"/>"##,
        "pen" => r##"<path d="M14.5 4.5l5 5L9 20H4v-5z"/><path d="M12.5 6.5l5 5"/>"##,
        "moon" => r##"<path d="M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5z"/>"##,
        "sun" => r##"<circle cx="12" cy="12" r="4.2"/><path d="M12 2.5v2.2M12 19.3v2.2M4.6 4.6l1.6 1.6M17.8 17.8l1.6 1.6M2.5 12h2.2M19.3 12h2.2M4.6 19.4l1.6-1.6M17.8 6.2l1.6-1.6"/>"##,
        "plus" => r##"<path d="M12 5v14M5 12h14"/>"##,
        "minus" => r##"<path d="M5 12h14"/>"##,
        "timer" => r##"<circle cx="12" cy="13.5" r="7.5"/><path d="M12 13.5V9.5M9.5 2.5h5M18.5 6l1.5-1.5"/>"##,
        "radio" => r##"<circle cx="12" cy="12" r="2.2" fill="currentColor"/><path d="M7.8 7.8a6 6 0 0 0 0 8.4M16.2 7.8a6 6 0 0 1 0 8.4M4.9 4.9a10 10 0 0 0 0 14.2M19.1 4.9a10 10 0 0 1 0 14.2"/>"##,
        "user" => r##"<circle cx="12" cy="8" r="4"/><path d="M4.5 20.5c1.2-4 4-6 7.5-6s6.3 2 7.5 6"/>"##,
        "share" => r##"<path d="M12 3.5v11M7.5 8 12 3.5 16.5 8"/><path d="M5 12.5V19a1.5 1.5 0 0 0 1.5 1.5h11A1.5 1.5 0 0 0 19 19v-6.5"/>"##,
        "link" => r##"<path d="M10 14a4 4 0 0 0 5.7 0l3.6-3.6a4 4 0 0 0-5.7-5.7L12 6.3"/><path d="M14 10a4 4 0 0 0-5.7 0l-3.6 3.6a4 4 0 0 0 5.7 5.7L12 17.7"/>"##,
        "np" => r##"<rect x="3" y="4" width="18" height="16" rx="3"/><path fill="currentColor" stroke="none" d="M9.6 8.7v6.6a.7.7 0 0 0 1.1.6l5-3.3a.7.7 0 0 0 0-1.2l-5-3.3a.7.7 0 0 0-1.1.6z"/>"##,
        "mic" => r##"<circle cx="15" cy="9" r="5.5"/><path d="M11.3 5.3l7.4 7.4"/><path fill="currentColor" stroke="none" d="M10.4 11.2l2.4 2.4-7.4 7a1.6 1.6 0 0 1-2.3-2.3z"/>"##,
        "queue" => r##"<path d="M4 6.5h16M4 12h16M4 17.5h10"/>"##,
        "devices" => r##"<rect x="3" y="4" width="11" height="16" rx="2"/><rect x="16.5" y="8" width="4.5" height="12" rx="1.2"/><path d="M7.5 16.5h2"/>"##,
        "volume" => r##"<path d="M4 9.5v5h3.5l5 4v-13l-5 4z" fill="currentColor"/><path d="M16 8.8a4.6 4.6 0 0 1 0 6.4M18.7 6.2a8.3 8.3 0 0 1 0 11.6"/>"##,
        "volume-off" => r##"<path d="M4 9.5v5h3.5l5 4v-13l-5 4z" fill="currentColor"/><path d="m16 9.5 5 5M21 9.5l-5 5"/>"##,
        "mini" => r##"<rect x="3" y="5" width="18" height="14" rx="2"/><rect x="12" y="11.5" width="6.5" height="5" rx="1" fill="currentColor"/>"##,
        "fullscreen" => r##"<path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5"/>"##,
        "sparkle" => r##"<path fill="currentColor" stroke="none" d="M12 1.5c.6 5.2 2.3 7.6 9.5 10.5-7.2 2.9-8.9 5.3-9.5 10.5-.6-5.2-2.3-7.6-9.5-10.5C9.7 9.1 11.4 6.7 12 1.5z"/>"##,
        // plain versions of the ones that only had a drawing (Spotify theme)
        "menu" => r##"<path d="M4 7h16M4 12h16M4 17h16"/>"##,
        "clock" => r##"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"##,
        "sort" => r##"<path d="M4 7h16M7 12h10M10 17h4"/>"##,
        "search-in-list" => r##"<circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 5 5"/>"##,
        "delete" => r##"<path d="M4 7h16M9 7V4.5h6V7M6.5 7l1 13h9l1-13"/>"##,
        "rename" => r##"<path d="M4 20l1-4.5L15.5 5a2.1 2.1 0 0 1 3 3L8 18.5z"/>"##,
        "clear-queue" => r##"<path d="M4 7h11M4 12h11M4 17h7M15 15l5 5M20 15l-5 5"/>"##,
        "follow" => r##"<circle cx="9" cy="8" r="3.4"/><path d="M2.8 20c.4-3.6 3-5.6 6.2-5.6s5.8 2 6.2 5.6M19 8v6M16 11h6"/>"##,
        "following" => r##"<circle cx="9" cy="8" r="3.4"/><path d="M2.8 20c.4-3.6 3-5.6 6.2-5.6s5.8 2 6.2 5.6M16 11l2 2 4-4"/>"##,
        "save-album" => r##"<circle cx="12" cy="12" r="9"/><path d="M12 7.5v9M7.5 12h9"/>"##,
        "album-saved" => r##"<circle cx="12" cy="12" r="9" fill="currentColor"/><path d="m7.8 12.3 2.8 2.8 5.6-5.8" stroke="#000"/>"##,
        // the art slots (SLOTS below): plain shapes for the Spotify look
        "palette" => r##"<path d="M12 3.5a8.5 8.5 0 1 0 0 17c1.3 0 1.9-1 1.5-2.2-.5-1.4.4-2.8 1.9-2.8H18a3 3 0 0 0 3-3c0-5-4-9-9-9z"/><path d="M8 10.5h.01M12 7.5h.01M16 10.5h.01" stroke-width="2.6"/>"##,
        "extensions" => r##"<rect x="4" y="9" width="11" height="11" rx="2"/><path d="M15 12.5h2.5a2 2 0 1 1 0 4H15M7.5 9V6.5a2 2 0 1 1 4 0V9"/>"##,
        "snippets" => r##"<path d="M9 4.5c-2 0-3 1-3 3v2c0 1.5-.8 2.5-2 2.5 1.2 0 2 1 2 2.5v2c0 2 1 3 3 3M15 4.5c2 0 3 1 3 3v2c0 1.5.8 2.5 2 2.5-1.2 0-2 1-2 2.5v2c0 2-1 3-3 3"/>"##,
        "shortcuts" => r##"<rect x="3" y="6" width="18" height="12" rx="2.5"/><path d="M7 10h.01M11 10h.01M15 10h.01M8 14h8"/>"##,
        "layout" => r##"<rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><path d="M9.5 4.5v15M9.5 11h11"/>"##,
        "backup" => r##"<path d="M5 4.5h11l3 3V19a.5.5 0 0 1-.5.5h-13A.5.5 0 0 1 5 19z"/><path d="M8.5 4.5v5h6v-5M8.5 19.5v-6h7v6"/>"##,
        "export" => r##"<path d="M12 15V4M8 8l4-4 4 4"/><path d="M5 14v4.5A1.5 1.5 0 0 0 6.5 20h11a1.5 1.5 0 0 0 1.5-1.5V14"/>"##,
        "import" => r##"<path d="M12 4v11M8 11l4 4 4-4"/><path d="M5 14v4.5A1.5 1.5 0 0 0 6.5 20h11a1.5 1.5 0 0 0 1.5-1.5V14"/>"##,
        "reset" => r##"<path d="M5 12a7 7 0 1 0 2.2-5.1"/><path d="M4.5 4.5v4h4"/>"##,
        "labs" => r##"<path d="M9.5 3.5h5M10.5 3.5v6L5.2 18a1.6 1.6 0 0 0 1.4 2.5h10.8a1.6 1.6 0 0 0 1.4-2.5l-5.3-8.5v-6M7.8 14.5h8.4"/>"##,
        "info" => r##"<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7.5h.01"/>"##,
        "check" => r##"<path d="m5 12.5 4.5 4.5L19 7.5"/>"##,
        "trash" => r##"<path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.9 12.5h9.2L17.5 7M10 11v5M14 11v5"/>"##,
        "trash-on" => r##"<path d="M4.5 7h15M9.5 7V4.5h5V7"/><path fill="currentColor" d="M6.5 7l.9 12.5h9.2L17.5 7z"/>"##,
        "ban-artist" => r##"<circle cx="10" cy="8" r="3.6"/><path d="M3.5 20c.9-3.6 3.4-5.4 6.5-5.4.8 0 1.5.1 2.2.3"/><circle cx="17.5" cy="17.5" r="3.5"/><path d="m15.1 19.9 4.8-4.8"/>"##,
        "bookmarks" => r##"<path d="M8.5 7h9.5v13.5l-4.75-3.3-4.75 3.3z"/><path d="M5.5 16V3.5H15"/>"##,
        "bookmark-add" => r##"<path d="M6.5 3.5h11v17L12 16.6l-5.5 3.9z"/><path d="M12 7.5v5M9.5 10h5"/>"##,
        "loop-ab" => r##"<path d="M7 5H4.5v14H7M17 5h2.5v14H17M8.5 12h7M13 9.5l2.5 2.5-2.5 2.5"/>"##,
        "loop-a" => r##"<path d="M8 5H5.5v14H8M11 12h8.5"/>"##,
        "loop-b" => r##"<path d="M16 5h2.5v14H16M4.5 12H13"/>"##,
        "shuffle-true" => r##"<path d="M3 7h3l9 10h6M3 17h3l3-3.3M12.7 9.6 15 7h6M18.5 4.5 21 7l-2.5 2.5M18.5 14.5 21 17l-2.5 2.5"/><path d="M12 3.5h.01M12 20.5h.01" stroke-width="2.6"/>"##,
        "play-next" => r##"<path fill="currentColor" stroke="none" d="M4 4.8v7.4a.7.7 0 0 0 1.1.6l5.6-3.7a.7.7 0 0 0 0-1.2L5.1 4.2a.7.7 0 0 0-1.1.6z"/><path d="M14.5 8.5H20M4 16h16M4 20.5h10"/>"##,
        "queue-remove" => r##"<path d="M4 6.5h16M4 12h9M4 17.5h7M15.5 16.5h5"/>"##,
        "copy-playlist" => r##"<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5.5A1.5 1.5 0 0 0 14.5 4h-9A1.5 1.5 0 0 0 4 5.5v9A1.5 1.5 0 0 0 5.5 16H8"/>"##,
        "stats" => r##"<path d="M6 19.5V11M12 19.5v-15M18 19.5V14"/>"##,
        "new-releases" => r##"<circle cx="11" cy="13" r="7.5"/><circle cx="11" cy="13" r="2"/><path d="M19 2.5v5M16.5 5h5"/>"##,
        "full-view" => r##"<path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5"/><rect x="9" y="9" width="6" height="6" rx="1"/>"##,
        "fullscreen-exit" => r##"<path d="M9 4v5H4M15 4v5h5M20 15h-5v5M4 15h5v5"/>"##,
        "lyrics-popup" => r##"<path d="M12 6H5.5A1.5 1.5 0 0 0 4 7.5v11A1.5 1.5 0 0 0 5.5 20h11a1.5 1.5 0 0 0 1.5-1.5V12M14.5 4H20v5.5M20 4l-8.5 8.5"/>"##,
        "restore" => r##"<rect x="4.5" y="8.5" width="11" height="11" rx="1.5"/><path d="M8.5 8.5v-4h11v11h-4"/>"##,
        "pin" => r##"<path d="M9 3.5h6l-1 6 3 3.5H7l3-3.5zM12 13v7.5"/>"##,
        "pin-on" => r##"<path fill="currentColor" d="M9 3.5h6l-1 6 3 3.5H7l3-3.5z"/><path d="M12 13v7.5"/>"##,
        "shy" => r##"<path d="M3 12s3.3-6 9-6 9 6 9 6-3.3 6-9 6-9-6-9-6z"/><circle cx="12" cy="12" r="2.5"/><path d="m4.5 19.5 15-15"/>"##,
        "device-computer" => r##"<rect x="5" y="5" width="14" height="10" rx="1.5"/><path d="M2.5 19h19"/>"##,
        "device-phone" => r##"<rect x="7.5" y="3" width="9" height="18" rx="2"/><path d="M11 17.5h2"/>"##,
        "device-speaker" => r##"<rect x="6.5" y="3" width="11" height="18" rx="2"/><circle cx="12" cy="14.5" r="3"/><path d="M12 7h.01"/>"##,
        "device-tv" => r##"<rect x="3" y="5" width="18" height="12" rx="2"/><path d="M8.5 20.5h7"/>"##,
        "theme-auto" => r##"<circle cx="12" cy="12" r="8.5"/><path fill="currentColor" stroke="none" d="M12 3.5a8.5 8.5 0 0 1 0 17z"/>"##,
        "autostart" => r##"<path d="M12 3.5v8M7 6.8a7.5 7.5 0 1 0 10 0"/>"##,
        "pause-big" => r##"<rect x="5.5" y="4" width="4.5" height="16" rx="1.3" fill="currentColor"/><rect x="14" y="4" width="4.5" height="16" rx="1.3" fill="currentColor"/>"##,
        "timer-off" => r##"<circle cx="12" cy="13.5" r="7.5"/><path d="M9.5 2.5h5M4 4.5l16 16.5"/>"##,
        "end-of-song" => r##"<path d="M4 12h11M11.5 8l4 4-4 4M19.5 5v14"/>"##,
        // the Layout tab and the home page while it is rearranged: move up / down, shown / hidden
        "arrow-up" => r##"<path d="M12 19.5v-15M5.5 11 12 4.5l6.5 6.5"/>"##,
        "arrow-down" => r##"<path d="M12 4.5v15M5.5 13l6.5 6.5 6.5-6.5"/>"##,
        "eye" => r##"<path d="M2.5 12s3.5-6.5 9.5-6.5 9.5 6.5 9.5 6.5-3.5 6.5-9.5 6.5S2.5 12 2.5 12z"/><circle cx="12" cy="12" r="2.8"/>"##,
        "eye-off" => r##"<path d="M2.5 12s3.5-6.5 9.5-6.5 9.5 6.5 9.5 6.5-3.5 6.5-9.5 6.5S2.5 12 2.5 12z"/><path d="M5 19 19 5"/>"##,
        _ => "",
    }
}

// The names of the pictures in ui/art/icons, listed when the app is built (build.rs):
// `pub const ART: &[&str]`, sorted. Asking the files at start instead would mean
// dozens of failed requests and a second draw under the user.
include!(concat!(env!("OUT_DIR"), "/art.rs"));

/// Is there a picture art/icons/<name>.png?
pub fn has_art(name: &str) -> bool {
    ART.binary_search(&name).is_ok()
}

/// How many of <base>-1.png, <base>-2.png ... exist in a row (at most `max`):
/// the frames of a little animation.
pub fn frames(base: &str, max: usize) -> usize {
    (1..=max).take_while(|i| has_art(&format!("{base}-{i}"))).count()
}

/// The address of frame `i` (counted from 1) of the little animation `base`.
pub fn frame_src(base: &str, i: usize) -> String {
    format!("art/icons/{base}-{i}.png")
}

thread_local! {
    /// the animations whose frames were loaded ahead (`preload_frames`), with their
    /// pictures: kept, so the browser keeps them ready to show
    static FRAMES: std::cell::RefCell<Vec<(&'static str, Vec<web_sys::HtmlImageElement>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Loads the `n` frames of the animation `base` when it is first needed, once: a
/// frame is on screen for a tenth of a second and must not arrive in the middle
/// of it. Nothing is loaded for an animation nobody drew, or nobody plays.
pub fn preload_frames(base: &'static str, n: usize) {
    FRAMES.with(|f| {
        let mut f = f.borrow_mut();
        if f.iter().any(|(b, _)| *b == base) {
            return;
        }
        let load = |i| {
            let img = web_sys::HtmlImageElement::new().ok()?;
            img.set_src(&frame_src(base, i));
            Some(img)
        };
        f.push((base, (1..=n).filter_map(load).collect()));
    });
}

/// Drop-in art slots: (icon name, the icon shown until a picture is dropped in).
/// A file art/icons/<name>.png takes the slot over at the next build; in the
/// Spotify look the slot has its own line shape (see `svg`).
const SLOTS: &[(&str, &str)] = &[
    ("palette", "sparkle"),
    ("extensions", "sparkle"),
    ("snippets", "pen"),
    ("shortcuts", "menu"),
    ("layout", "library"),
    ("backup", "share"),
    ("export", "share"),
    ("import", "plus"),
    ("reset", "clear-queue"),
    ("labs", "sparkle"),
    ("info", "sparkle"),
    ("check", "check-circle"),
    ("trash", "delete"),
    ("trash-on", "delete"),
    ("ban-artist", "user"),
    ("bookmarks", "link"),
    ("bookmark-add", "plus"),
    ("loop-ab", "repeat"),
    ("loop-a", "chevron-left"),
    ("loop-b", "chevron-right"),
    ("shuffle-true", "shuffle"),
    ("play-next", "queue"),
    ("queue-remove", "minus"),
    ("copy-playlist", "plus"),
    ("stats", "pie"),
    ("new-releases", "disc"),
    ("full-view", "fullscreen"),
    ("fullscreen-exit", "fullscreen"),
    ("lyrics-popup", "mic"),
    ("restore", "maximize"),
    ("pin", "plus-circle"),
    ("pin-on", "check-circle"),
    ("shy", "moon"),
    ("device-computer", "devices"),
    ("device-phone", "devices"),
    ("device-speaker", "volume"),
    ("device-tv", "mini"),
    ("theme-auto", "devices"),
    ("autostart", "devices"),
    ("pause-big", "play"),
    // the extensions that shared an icon with another one: each has its own slot
    ("skip-explicit", "next"),
    ("skip-episodes", "next"),
    ("global-keys", "shortcuts"),
    ("hint-keys", "shortcuts"),
    ("lrclib", "mic"),
    ("pretty-lyrics", "mic"),
    ("romanize", "mic"),
    ("listenbrainz", "stats"),
    ("popularity", "stats"),
    ("discord", "users"),
    // the language button (the top bar)
    ("globe", "browse"),
    // no picture: nothing is shown
    ("timer-off", ""),
    ("end-of-song", ""),
];

fn slot(name: &str) -> Option<&'static str> {
    SLOTS.iter().find(|(n, _)| *n == name).map(|(_, fallback)| *fallback)
}

/// Player buttons marked `data-art` use these pictures for their icon name.
fn player_art(name: &str) -> Option<&'static str> {
    Some(match name {
        "play" => "play",
        "pause" => "pause",
        "prev" => "previous",
        "next" => "next",
        "shuffle" => "shuffle",
        "repeat" => "repeat",
        "repeat-one" => "repeat-one",
        "queue" => "queue",
        "volume" => "volume",
        "volume-off" => "mute",
        "plus-circle" => "add",
        "check-circle" => "liked",
        "mic" => "lyrics",
        "devices" => "devices",
        "mini" => "mini-player",
        "fullscreen" => "fullscreen",
        _ => return None,
    })
}

/// The hand-drawn set used everywhere in place of a line icon of the same meaning.
fn icon_art(name: &str) -> Option<&'static str> {
    Some(match name {
        "menu" => "menu",
        "dots" => "more",
        "chevron-left" => "back",
        "chevron-right" => "forward",
        "home" => "home",
        "search" => "search",
        "browse" => "browse",
        "bell" => "bell",
        "users" => "friends",
        "minimize" => "minimize",
        "maximize" => "maximize",
        "close" => "close",
        "library" => "library",
        "plus-circle" | "create" => "create",
        "heart" => "liked-songs",
        "bookmark" => "queue-nav",
        "pie" => "recent",
        "cat" => "customize",
        "ribbon" => "logout",
        "np" => "now-playing",
        "pen" => "edit",
        "play" => "play-big",
        "shuffle" => "shuffle-play",
        "plus" => "add-to-playlist",
        "minus" => "remove",
        "queue" => "add-to-queue",
        "clear-queue" => "clear-queue",
        "timer" => "sleep-timer",
        "radio" => "song-radio",
        "user" => "artist",
        "disc" => "album",
        "share" => "share",
        "link" => "copy-link",
        "sparkle" => "loading",
        "sort" => "sort",
        "search-in-list" => "search-in-list",
        "clock" => "clock",
        "rename" => "rename",
        "delete" => "delete",
        "follow" => "follow",
        "following" => "following",
        "save-album" => "save-album",
        "album-saved" => "album-saved",
        "moon" => "theme-dark",
        "sun" => "theme-light",
        // the player's own drawings, wherever else these icons stand (a menu, a row
        // of the settings page): no line icon is left among the drawn ones
        "next" => "next",
        "prev" => "previous",
        "pause" => "pause",
        "repeat" => "repeat",
        "repeat-one" => "repeat-one",
        "volume" => "volume",
        "volume-off" => "mute",
        "mic" => "lyrics",
        "devices" => "devices",
        "mini" => "mini-player",
        "fullscreen" => "fullscreen",
        "check-circle" => "check",
        _ => return None,
    })
}

fn art_img(file: &str, cls: &str) -> String {
    format!(r#"<img class="ico art {cls}" src="art/icons/{file}.png" alt="" draggable="false">"#)
}

/// An icon by name: the hand-drawn picture when there is one, else the line icon.
pub fn icon(name: &str) -> String {
    icon_cls(name, "")
}

/// The Spotify theme uses plain line icons instead of the drawings.
pub fn plain() -> bool {
    document().document_element().is_some_and(|r| attr(&r, "data-look").as_deref() == Some("spotify"))
}

pub fn icon_cls(name: &str, cls: &str) -> String {
    if !plain() {
        // the hand-drawn set first: a file that happens to carry an icon's name
        // (queue.png, play.png: the player's own set) must not take that icon over
        if let Some(file) = icon_art(name) {
            return art_img(file, cls);
        }
        if let Some(fallback) = slot(name) {
            return if has_art(name) { art_img(name, cls) } else { icon_cls(fallback, cls) };
        }
        // any other line icon: a picture dropped in under the icon's own name takes
        // it over (arrow-up.png, arrow-down.png, eye.png, eye-off.png)
        if has_art(name) {
            return art_img(name, cls);
        }
    } else if let Some(shape) = crate::spot_icons::spot(name) {
        return format!(r#"<svg class="ico spot {cls}" viewBox="0 0 24 24" fill="currentColor" stroke="none" aria-hidden="true">{shape}</svg>"#);
    }
    // a slot without a line shape of its own (the Spotify look, where no picture is
    // used) is drawn as the icon it stands in for
    if svg(name).is_empty() {
        if let Some(fallback) = slot(name).filter(|f| !f.is_empty()) {
            return icon_cls(fallback, cls);
        }
    }
    format!(
        r#"<svg class="ico {cls}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{}</svg>"#,
        svg(name)
    )
}

fn icon_for(el: &Element, name: &str) -> String {
    if el.has_attribute("data-art") && !plain() {
        if let Some(file) = player_art(name) {
            return art_img(file, "");
        }
        // an empty slot on a player button falls back to the player's drawn picture
        // (not to a thin line icon next to the drawn ones)
        if let Some(fallback) = slot(name) {
            return if has_art(name) { art_img(name, "") } else { icon_for(el, fallback) };
        }
    }
    icon(name)
}

/// Puts the icon into every `[data-icon]` element under `root` that has none yet.
pub fn hydrate(root: &Element) {
    for e in query_all(root, "[data-icon]") {
        if e.query_selector(":scope > .ico").ok().flatten().is_none() {
            let name = attr(&e, "data-icon").unwrap_or_default();
            let _ = e.insert_adjacent_html("afterbegin", &icon_for(&e, &name));
        }
    }
}

pub fn hydrate_page() {
    if let Some(body) = document().body() {
        hydrate(&body);
    }
}

/// Draws every icon on the page again (the theme switched between drawings and plain icons).
pub fn redraw_all() {
    let Some(body) = document().body() else { return };
    for e in query_all(&body, "[data-icon]") {
        for old in query_all(&e, ":scope > .ico") {
            old.remove();
        }
        let name = attr(&e, "data-icon").unwrap_or_default();
        let _ = e.insert_adjacent_html("afterbegin", &icon_for(&e, &name));
    }
}

fn once() -> AddEventListenerOptions {
    let o = AddEventListenerOptions::new();
    o.set_once(true);
    o
}

/// Changes a button's icon. Pictures cross-fade: the old one spins out while the
/// new one pops in, in the same spot.
pub fn set_icon(el: &Element, name: &str) {
    let old = el.query_selector(":scope > .ico:not(.leaving)").ok().flatten();
    if old.is_some() && attr(el, "data-icon").as_deref() == Some(name) {
        return; // nothing changes: no re-animation
    }
    let _ = el.set_attribute("data-icon", name);
    let Some(old) = old else {
        let _ = el.insert_adjacent_html("afterbegin", &icon_for(el, name));
        return;
    };
    // (the Spotify look's icons do not fade into each other: without that animation
    // the old one would stay beside the new one until its timer took it away)
    if !el.has_attribute("data-art") || plain() {
        old.set_outer_html(&icon_for(el, name));
        return;
    }
    for x in query_all(el, ":scope > .ico.leaving") {
        x.remove();
    }
    add_class(&old, "leaving");
    {
        let o = old.clone();
        let cb = Closure::once_into_js(move || o.remove());
        let _ = old.add_event_listener_with_callback_and_add_event_listener_options("animationend", cb.unchecked_ref(), &once());
    }
    {
        let o = old.clone();
        later(600, move || o.remove());
    }
    let fresh_html = icon_for(el, name).replacen("class=\"ico art \"", "class=\"ico art entering\"", 1);
    let _ = old.insert_adjacent_html("afterend", &fresh_html);
    if let Some(fresh) = old.next_element_sibling() {
        let f = fresh.clone();
        let cb = Closure::once_into_js(move || remove_class(&f, "entering"));
        let _ = fresh.add_event_listener_with_callback_and_add_event_listener_options("animationend", cb.unchecked_ref(), &once());
    }
}

/// Loads every button picture up front so swaps never flash empty.
pub fn preload() {
    let names = [
        "play", "pause", "previous", "next", "shuffle", "repeat", "repeat-one", "queue", "volume", "mute", "add",
        "liked", "lyrics", "devices", "mini-player", "fullscreen", "unlike", "theme-dark", "theme-light", "play-big",
        "more", "loading", "empty",
    ];
    for n in names {
        if let Ok(img) = web_sys::HtmlImageElement::new() {
            img.set_src(&format!("art/icons/{n}.png"));
        }
    }
}
