//! The little endless motions: the buddy swaying (and bopping while music plays,
//! with a floating note), the DJ X badge glowing, the panels' ears twitching and the
//! banner's stars twinkling; with "pretty lyrics" on, the lyrics page's blurred
//! cover drifting, its line filling up as it is sung and its interludes' marks; and,
//! while the full view is open, its blurred cover drifting and its record turning.
//! Also what is stepped picture by picture once the owner has drawn it (the frames
//! are counted when the app is built, see `Drawn`): the playing row's equalizer and
//! the buddy blinking, yawning, dancing, talking (while DJ X is on air) and
//! sleeping. And two things behind switches: the side panel's cover turning (the
//! snippet "spinning cover") and the cursor pet's steps (pet.rs).
//!
//! They used to be endless CSS animations. Those redraw at the screen's refresh rate
//! (240 times a second on a 240 Hz screen) for as long as they run, which kept
//! WebView2's GPU process busy at ~30-45 % of a core and its memory high. Here they
//! are moved by hand instead: 30 frames a second while something lively plays, 15
//! for the slow idle sway, none while the window is minimized or hidden. They look
//! the same.
//!
//! A frame is kept cheap: the fixed parts of the page are found once, the parts that
//! pages draw anew are looked up a few times a second, and an ear is only written to
//! while it twitches.

use std::cell::{Cell, RefCell};
use std::f64::consts::PI;

use gloo_timers::callback::Interval;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{Element, MediaQueryList};

use crate::state::st;
use crate::util::*;

/// The ear groups and when in the 7 s round each one twitches: the main panel, then
/// the right one, then the sidebar.
const GROUPS: [(&str, f64); 3] = [(".ears-main", 0.0), (".ears-right", 2.1), (".ears-side", 4.3)];

/// One cat ear.
struct Ear {
    el: Element,
    /// its place in `GROUPS`
    group: usize,
    right: bool,
    /// the transform written last (the same one is not written twice)
    last: String,
}

/// The parts of the page that are never drawn anew: found once, in `start`.
struct Chrome {
    buddy: Option<Element>,
    buddy_img: Option<Element>,
    onair: Option<Element>,
    ears: Vec<Ear>,
    /// the groups in a twitch right now (their ears carry the class `twitch`)
    twitching: [bool; 3],
    /// which of the frame animations were drawn (counted once, in `start`)
    drawn: Drawn,
    /// "the user asked Windows for less motion", asked once and kept
    reduced: Option<MediaQueryList>,
}

/// The frame animations the owner drew, of the things this file moves. Their
/// pictures are counted when the app is built (icons::frames), so nothing is asked
/// of the page: an animation that was not drawn costs one `false` here.
#[derive(Clone, Copy, Default)]
struct Drawn {
    /// the playing row's equalizer: art/icons/eq-1.png to eq-4.png
    eq: bool,
    /// the buddy blinks: buddy-blink-1.png to -3.png
    blink: bool,
    /// the buddy dances: how many of buddy-dance-1.png to -16.png (4 or more, else 0),
    /// shown there and back
    dance: usize,
    /// the buddy talks while DJ X is on air: how many of buddy-talk-1.png to -48.png
    /// (4 or more, else 0)
    talk: usize,
    /// the buddy yawns now and then: how many of buddy-yawn-1.png to -24.png (4 or
    /// more, else 0)
    yawn: usize,
    /// the buddy sleeps: how many of buddy-sleep-1.png to -3.png (2 or more, else 0)
    sleep: usize,
}

/// What the buddy's pictures need to remember between frames.
#[derive(Default)]
struct BuddyPics {
    /// when the music was last found stopped (s; 0 while it plays)
    still_since: f64,
    /// when the next blink starts (s; 0: not planned yet)
    blink_at: f64,
    /// that blink is a yawn
    yawning: bool,
    /// the picture written last ("": the usual one, as the page came)
    last: String,
}

/// The buddy as the page comes with it.
const BUDDY_REST: &str = "art/headphones.png";

/// What pages and dialogs draw anew, as of the last look.
#[derive(Default)]
struct Found {
    /// beating hearts (sign-in cards) and the update dot
    beating: Vec<Element>,
    /// the hopping star (while a page loads)
    hopping: Vec<Element>,
    /// the banner's stars
    stars: Vec<Element>,
    /// what "pretty lyrics" moves, while the lyrics page shows lines that it draws
    lyrics: Option<Lyrics>,
    /// what moves in the full view (fad.rs), while it is open
    fad: Option<Fad>,
    /// the little equalizer of the playing row, while one is on screen
    eq: Option<Element>,
    /// the side panel's cover, while the snippet "spinning cover" turns it
    spin: Option<Element>,
}

/// What moves in the full view.
struct Fad {
    /// the blurred cover behind everything
    bg: Option<Element>,
    /// the record half behind the cover (only when its picture was dropped in)
    vinyl: Option<Element>,
    /// how far the record has turned (degrees) and when it was last moved (s): it
    /// turns while the music plays and stands where it stopped
    angle: f64,
    turned_at: f64,
}

/// What "pretty lyrics" moves on the lyrics page.
struct Lyrics {
    /// the blurred cover behind the lines
    bg: Option<Element>,
    /// the line that is sung now
    now: Option<Element>,
    /// the three marks of the interlude after it, when it has one
    marks: Vec<Element>,
    /// what was written last: to the line, then to each mark (the same is not written twice)
    last: [String; 4],
}

thread_local! {
    static FRAME: Cell<u64> = const { Cell::new(0) };
    /// the buddy was straightened for the Spotify look (where it does not move)
    static BUDDY_STILL: Cell<bool> = const { Cell::new(false) };
    /// the Spotify look was on in the last frame that asked the page
    static PLAIN: Cell<bool> = const { Cell::new(false) };
    static CHROME: RefCell<Option<Chrome>> = const { RefCell::new(None) };
    static FOUND: RefCell<Found> = RefCell::default();
    /// look for what pages drew on the next frame, not only on every 8th
    static LOOK: Cell<bool> = const { Cell::new(true) };
    /// the frames' timer; gone while the page is hidden
    static TIMER: RefCell<Option<Interval>> = const { RefCell::new(None) };
    /// "Lite mode" is on (the extension's switch, kept here so a frame need not ask
    /// the state): the ears and the banner's stars are hidden and not moved
    static LITE: Cell<bool> = const { Cell::new(false) };
    /// "pretty lyrics" is on (kept here like `LITE`): while it is off the frames
    /// never look for the lyrics page
    static PRETTY: Cell<bool> = const { Cell::new(false) };
    /// the full view is open (kept here like `LITE`): while it is closed the frames
    /// never look for it
    static FAD: Cell<bool> = const { Cell::new(false) };
    /// the window is the mini player or the lyrics strip (kept here like `LITE`)
    static STRIP: Cell<bool> = const { Cell::new(false) };
    /// the snippet "spinning cover" is on (kept here like `LITE`), and how far
    /// the cover has turned (degrees)
    static SPIN: Cell<bool> = const { Cell::new(false) };
    static SPIN_ANGLE: Cell<f64> = const { Cell::new(0.0) };
    /// the cursor pet is on (the extension "pet", kept here like `LITE`): pet.rs
    /// is asked for a step 15 times a second
    static PET: Cell<bool> = const { Cell::new(false) };
    /// the sleep timer stopped the music: the buddy sleeps until it plays again
    static ASLEEP: Cell<bool> = const { Cell::new(false) };
    static BUDDY: RefCell<BuddyPics> = RefCell::default();
}

/// The snippet "spinning cover" on / off (snippets.rs says so, and `start`): the
/// side panel's cover is round while it is on, and stands straight again after.
pub fn set_spin(on: bool) {
    SPIN.with(|s| s.set(on));
    if let Some(cover) = try_el("right-cover") {
        toggle(&cover, "spin", on);
        if let Some(pic) = query(&cover, "img").filter(|_| !on) {
            set(&pic, "transform", "");
        }
    }
    look_again();
}

/// The cursor pet on / off (pet.rs says so).
pub fn set_pet(on: bool) {
    PET.with(|p| p.set(on));
}

/// The sleep timer has stopped the music (app.rs says so): the buddy goes to
/// sleep at once, if its sleeping pictures were drawn.
pub fn set_asleep() {
    ASLEEP.with(|a| a.set(true));
}

/// Nothing extra should move: Lite mode is on, or the user asked Windows for
/// less motion.
pub fn calm() -> bool {
    LITE.with(|l| l.get()) || CHROME.with(|c| c.borrow().as_ref().is_some_and(|c| c.reduced.as_ref().is_some_and(|q| q.matches())))
}

/// The full view opened or closed (fad.rs says so).
pub fn set_fad(on: bool) {
    FAD.with(|f| f.set(on));
    look_again();
}

/// The window became a strip, or the usual window again (app.rs says so).
pub fn set_strip(on: bool) {
    STRIP.with(|s| s.set(on));
    look_again();
}

/// Nobody sees the page: the full view lies over it, or the window is a strip that
/// shows only the player bar's song and buttons. The buddy, the ears, the banner's
/// stars and the lyrics page are not moved meanwhile.
fn covered() -> bool {
    FAD.with(|f| f.get()) || STRIP.with(|s| s.get())
}

/// "Pretty lyrics" on / off. Called by the extension's switch, and once at start.
pub fn set_pretty(on: bool) {
    PRETTY.with(|p| p.set(on));
    look_again();
}

/// Lite mode on / off: <html> gets the class `lite` (style.css hides the ears and
/// the banner's sparkles with it) and the frames stop, or start, moving them. Called
/// by the extension's switch at once, and once at start.
pub fn set_lite(on: bool) {
    LITE.with(|l| l.set(on));
    if let Some(root) = document().document_element() {
        toggle(&root, "lite", on);
    }
    // switched off: the stars are found again on the next frame
    look_again();
}

/// 0..1..0 smoothly, over `period` seconds (like `ease-in-out alternate`).
fn swing(t: f64, period: f64) -> f64 {
    (1.0 - (2.0 * PI * t / period).cos()) / 2.0
}

fn set(e: &Element, prop: &str, value: &str) {
    if let Some(h) = e.dyn_ref::<web_sys::HtmlElement>() {
        let _ = h.style().set_property(prop, value);
    }
}

/// Seconds into an ear twitch for a group that twitches every 7 s at `offset`, if
/// it is twitching now.
fn twitch_at(t: f64, offset: f64) -> Option<f64> {
    let p = (t - offset).rem_euclid(7.0);
    (p < 1.1).then_some(p)
}

/// The twitch shape (as the old keyframes): lean +16° and squash at 30 %, -5° at 60 %.
fn ear_transform(right: bool, p: f64) -> String {
    let (skew, sy) = if !(0.0..=0.7).contains(&p) {
        (0.0, 1.0)
    } else {
        let k = p / 0.7;
        if k < 0.3 {
            let s = k / 0.3;
            (16.0 * s, 1.0 - 0.1 * s)
        } else if k < 0.6 {
            let s = (k - 0.3) / 0.3;
            (16.0 - 21.0 * s, 0.9 + 0.13 * s)
        } else {
            let s = (k - 0.6) / 0.4;
            (-5.0 + 5.0 * s, 1.03 - 0.03 * s)
        }
    };
    let flip = if right { "scaleX(-1) " } else { "" };
    format!("{flip}skewX(calc(var(--lean) + {skew:.2}deg)) scaleY({sy:.3})")
}

/// A page was drawn anew: its stars or its loading star are found on the next frame
/// (they would stand still for a moment otherwise).
pub fn look_again() {
    LOOK.with(|l| l.set(true));
}

/// What is there to move of the things pages and dialogs draw. Picked by what the
/// page says about them (an open dialog, a dot that is not hidden) instead of
/// measuring every one. The Spotify look shows no stars and no loading star; Lite
/// mode hides the stars.
fn look(plain: bool, lite: bool, drawn: Drawn) -> Found {
    // (what is in the main panel is behind the full view, or not in a strip's window)
    let covered = covered();
    // the drawn equalizer of the row that plays: the first one on the page (its
    // frames are loaded when one is first seen)
    let eq = if drawn.eq && !plain && !lite && !covered { query(&main_el(), ".trow.playing img.eq") } else { None };
    if eq.is_some() {
        crate::icons::preload_frames("eq", 4);
    }
    // the cover that turns, while the side panel is shown
    let spin = SPIN.with(|s| s.get()) && !covered && !has_class(&el("app"), "no-right");
    Found {
        eq,
        spin: if spin { try_el("right-cover").and_then(|c| query(&c, "img")) } else { None },
        beating: doc_query_all(if covered { ".overlay:not(.hidden) .login-heart" } else { ".overlay:not(.hidden) .login-heart, .bell-dot:not(.hidden)" }),
        hopping: if plain || covered { Vec::new() } else { doc_query_all(".loading-art") },
        stars: if plain || lite || covered { Vec::new() } else { doc_query_all(".hero-deco .s") },
        lyrics: if PRETTY.with(|p| p.get()) && !covered { look_lyrics() } else { None },
        fad: if FAD.with(|f| f.get()) { look_fad() } else { None },
    }
}

/// What the full view has to move right now (`None`: it shows neither a cover
/// behind it nor a record).
fn look_fad() -> Option<Fad> {
    let bg = try_el("fad-bg").and_then(|b| query(&b, "img"));
    let vinyl = try_el("fad-vinyl").and_then(|v| query(&v, "img"));
    if bg.is_none() && vinyl.is_none() {
        return None;
    }
    // (a record that was turning goes on from where it stood: the page is looked at
    // again a few times a second)
    let (angle, turned_at) = FOUND.with(|f| f.borrow().fad.as_ref().map(|f| (f.angle, f.turned_at))).unwrap_or((0.0, now_ms() / 1000.0));
    Some(Fad { bg, vinyl, angle, turned_at })
}

/// One frame of the full view, 15 times a second: the blurred cover drifts (it is
/// small and stretched, so this moves one little texture), and the record turns
/// while the music plays, once round in ten seconds.
fn draw_fad(f: &mut Fad, t: f64, vibing: bool) {
    if let Some(bg) = &f.bg {
        let (x, y, turn) = (36.0 * (t / 13.0).sin(), 24.0 * (t / 9.0).cos(), (t * 1.2) % 360.0);
        set(bg, "transform", &format!("translate({x:.1}px, {y:.1}px) rotate({turn:.2}deg) scale(8)"));
    }
    if let Some(vinyl) = &f.vinyl {
        if vibing {
            f.angle = (f.angle + (t - f.turned_at) * 36.0) % 360.0;
            set(vinyl, "transform", &format!("rotate({:.1}deg)", f.angle));
        }
        f.turned_at = t;
    }
}

/// What "pretty lyrics" has to move right now. `None` on every other page, and
/// while the lyrics page has no lines that move with the song.
fn look_lyrics() -> Option<Lyrics> {
    let view = try_el("lyrics-view").filter(|v| has_class(v, "pretty"))?;
    let line = st(|s| s.last_line);
    Some(Lyrics {
        bg: doc_query_all(".lyr-bg img").into_iter().next(),
        now: query(&view, "p.now"),
        marks: query_all(&view, &format!(r#"p.interlude[data-gap="{line}"] .lyr-mark"#)),
        last: Default::default(),
    })
}

/// How full a mark of an interlude looks: a drawn one shows one of its three
/// pictures (empty, half, full), a heart gets brighter (style.css reads `--f`).
fn fill_mark(mark: &Element, fill: f64) -> (&'static str, String) {
    if mark.tag_name() == "IMG" {
        let frame = if fill >= 1.0 { 3 } else if fill > 0.3 { 2 } else { 1 };
        ("src", format!("art/icons/interlude-{frame}.png"))
    } else {
        ("--f", format!("{fill:.2}"))
    }
}

/// A drawn mark shows the picture `src`. Written only when it is another one: a
/// picture that is given its own address again is loaded again.
fn show_picture(mark: &Element, src: &str) {
    if attr(mark, "src").as_deref() != Some(src) {
        let _ = mark.set_attribute("src", src);
    }
}

/// The line that is sung changed on the lyrics page (`view`; app::sync_lyrics
/// calls this only while "pretty lyrics" is on): the interludes before it stand
/// filled, the ones after it empty, and the frames find the new line.
pub fn lyrics_line(view: &Element, line: i64) {
    for p in query_all(view, "p.interlude") {
        let after: i64 = attr(&p, "data-gap").and_then(|v| v.parse().ok()).unwrap_or(i64::MAX);
        toggle(&p, "past", after < line);
        for mark in query_all(&p, ".lyr-mark") {
            match fill_mark(&mark, if after < line { 1.0 } else { 0.0 }) {
                ("src", picture) => show_picture(&mark, &picture),
                // (a heart's look comes from the style sheet again)
                (prop, _) => {
                    if let Some(h) = mark.dyn_ref::<web_sys::HtmlElement>() {
                        let _ = h.style().remove_property(prop);
                    }
                }
            }
        }
    }
    look_again();
}

/// One frame of "pretty lyrics", 15 times a second: the cover drifts, the line
/// that is sung fills from its start to its end, the marks of an interlude fill
/// one after the other.
fn draw_lyrics(l: &mut Lyrics, t: f64) {
    if let Some(bg) = &l.bg {
        // a slow round: a little to the sides, up and down, and one turn in four minutes
        let (x, y, turn) = (40.0 * (t / 11.0).sin(), 28.0 * (t / 7.0).cos(), (t * 1.5) % 360.0);
        set(bg, "transform", &format!("translate({x:.1}px, {y:.1}px) rotate({turn:.2}deg) scale(8)"));
    }
    let Some(place) = st(|s| crate::lyrics::place(s)) else { return };
    if let Some(now) = &l.now {
        let fill = format!("{:.3}", place.fill);
        if l.last[0] != fill {
            set(now, "--p", &fill);
            l.last[0] = fill;
        }
    }
    let Some(gap) = place.gap else { return };
    for (i, mark) in l.marks.iter().take(3).enumerate() {
        let (prop, value) = fill_mark(mark, (gap * 3.0 - i as f64).clamp(0.0, 1.0));
        if l.last[i + 1] == value {
            continue;
        }
        if prop == "src" {
            show_picture(mark, &value);
        } else {
            set(mark, prop, &value);
        }
        l.last[i + 1] = value;
    }
}

fn frame() {
    let n = FRAME.with(|f| {
        f.set(f.get() + 1);
        f.get()
    });
    let t = now_ms() / 1000.0;
    let (vibing, dj) = st(|s| (s.playing && !s.buffering, s.dj_on));
    let lite = LITE.with(|l| l.get());
    // the page is behind the full view, or the window is a strip: the buddy and
    // the ears are not on screen, so they are not what a frame is for
    let covered = covered();
    // (no ears in the Spotify look, and none to move in Lite mode)
    let twitching = !lite && !covered && !PLAIN.with(|p| p.get()) && GROUPS.iter().any(|(_, o)| twitch_at(t, *o).is_some());
    let busy = FOUND.with(|f| {
        let f = f.borrow();
        !f.beating.is_empty() || !f.hopping.is_empty()
    });
    let looking = n % 8 == 0 || LOOK.with(|l| l.get());
    let lively = if covered { busy } else { vibing || dj || twitching || busy };
    // the slow idle sway (and the full view's drifting cover) needs only 15 frames
    // a second: every second frame ends here, before the page is asked or told anything
    if !(lively || looking) && n % 2 == 1 {
        return;
    }
    CHROME.with(|c| {
        let mut c = c.borrow_mut();
        let Some(c) = c.as_mut() else { return };
        if c.reduced.as_ref().is_some_and(|q| q.matches()) {
            return;
        }
        // the Spotify look has plain headphones for a buddy, and no ears or stars
        let plain = crate::icons::plain();
        PLAIN.with(|p| p.set(plain));
        if looking {
            LOOK.with(|l| l.set(false));
            // (looked at first, then put away: the look reads what was found before)
            let found = look(plain, lite, c.drawn);
            FOUND.with(|f| *f.borrow_mut() = found);
        }
        FOUND.with(|f| draw_found(&f.borrow(), t));
        // "pretty lyrics" and the full view: 15 times a second, and only while the
        // lyrics page is found, or the view is open. The same for the playing
        // row's equalizer and the cover that turns
        if n % 2 == 0 {
            FOUND.with(|f| {
                let mut f = f.borrow_mut();
                if let Some(l) = f.lyrics.as_mut() {
                    draw_lyrics(l, t);
                }
                if let Some(fad) = f.fad.as_mut() {
                    draw_fad(fad, t, vibing);
                }
                if let Some(eq) = &f.eq {
                    // its four frames in turn, four a second, while the music
                    // plays; the first one while it does not
                    let frame = if vibing { (t * 4.0) as usize % 4 + 1 } else { 1 };
                    show_picture(eq, &crate::icons::frame_src("eq", frame));
                }
                if let Some(cover) = f.spin.as_ref().filter(|_| vibing) {
                    // once round in ten seconds, like a record; it stands where
                    // it stopped while the music does
                    let angle = SPIN_ANGLE.with(|a| a.replace((a.get() + 2.4) % 360.0));
                    set(cover, "transform", &format!("rotate({angle:.1}deg)"));
                }
            });
            // the cursor pet takes a step (hidden by style.css in the Spotify look,
            // in Lite mode and in a strip: it does not move there either)
            if PET.with(|p| p.get()) && !plain && !lite && !STRIP.with(|s| s.get()) {
                crate::pet::step(t);
            }
        }
        if !covered {
            draw_buddy(c, t, vibing, dj, plain);
        }
        // (an ear caught in a twitch when Lite mode comes on, or when the page is
        // covered, is set back to rest by this call, like one in the Spotify look)
        draw_ears(c, t, plain || lite || covered);
    });
}

/// The hearts, the loading star and the banner's stars.
fn draw_found(f: &Found, t: f64) {
    for e in &f.beating {
        // a heartbeat every 1.4 s: up to 1.12, back, up to 1.08, back
        let k = (t % 1.4) / 1.4;
        let s = match k {
            k if k < 0.15 => 1.0 + 0.12 * (k / 0.15),
            k if k < 0.30 => 1.12 - 0.12 * ((k - 0.15) / 0.15),
            k if k < 0.45 => 1.0 + 0.08 * ((k - 0.30) / 0.15),
            k if k < 0.60 => 1.08 - 0.08 * ((k - 0.45) / 0.15),
            _ => 1.0,
        };
        set(e, "transform", &format!("scale({s:.3})"));
    }
    for e in &f.hopping {
        // a little hop with a tilt, once a second
        let k = t % 1.0;
        let (y, r, s) = if k < 0.4 {
            let a = k / 0.4;
            (-14.0 * a, -12.0 * a, 1.0 + 0.06 * a)
        } else if k < 0.7 {
            let a = (k - 0.4) / 0.3;
            (-14.0 + 14.0 * a, -12.0 + 20.0 * a, 1.06 - 0.10 * a)
        } else {
            let a = (k - 0.7) / 0.3;
            (0.0, 8.0 - 8.0 * a, 0.96 + 0.04 * a)
        };
        set(e, "transform", &format!("translateY({y:.1}px) rotate({r:.1}deg) scale({s:.3})"));
    }
    // the stars twinkle, each a little after the one before
    for (i, s) in f.stars.iter().enumerate() {
        let k = swing(t - i as f64 * 0.37, 3.0);
        set(s, "opacity", &format!("{:.2}", 1.0 - 0.55 * k));
        set(s, "transform", &format!("scale({:.3})", 1.0 - 0.25 * k));
    }
}

/// The buddy's sway or bop, its floating note and the DJ X badge's glow.
fn draw_buddy(c: &Chrome, t: f64, vibing: bool, dj: bool, plain: bool) {
    let (Some(b), Some(img)) = (&c.buddy, &c.buddy_img) else { return };
    if plain {
        // an icon, and icons stand still. Left as it was when the look changed:
        // straighten it, once
        if !BUDDY_STILL.with(|s| s.replace(true)) {
            set(img, "transform", "");
            // (and it is its usual picture: a drawn frame is not for this look)
            buddy_show(img, BUDDY_REST);
        }
    } else {
        BUDDY_STILL.with(|s| s.set(false));
        let pressed = b.matches(":active").unwrap_or(false);
        let tf = if vibing {
            let s = swing(t, if dj { 0.76 } else { 1.0 });
            format!("rotate({:.2}deg) translateY({:.2}px) scaleY({:.3})", -9.0 + 18.0 * s, -3.0 * s, 0.97 + 0.05 * s)
        } else {
            let s = swing(t, 3.4);
            format!("rotate({:.2}deg) translateY({:.2}px)", -3.0 + 6.0 * s, -1.5 * s)
        };
        set(img, "transform", &if pressed { format!("{tf} scale(.9)") } else { tf });
        // its drawn frames, under the sway: it dances, sleeps and blinks
        let d = c.drawn;
        if d.blink || d.dance > 0 || d.sleep > 0 || d.talk > 0 || d.yawn > 0 {
            buddy_show(img, &buddy_picture(d, t, vibing, dj));
        }
    }
    // the floating ♪ (the ::after reads these)
    if vibing {
        let p = (t % 1.6) / 1.6;
        let e = 1.0 - (1.0 - p) * (1.0 - p);
        let o = if p < 0.25 { p / 0.25 } else { 1.0 - (p - 0.25) / 0.75 };
        set(b, "--note-o", &format!("{o:.2}"));
        set(b, "--note-x", &format!("{:.1}px", 10.0 * e));
        set(b, "--note-y", &format!("{:.1}px", 8.0 - 26.0 * e));
        set(b, "--note-r", &format!("{:.1}deg", 18.0 * e));
    }
    // the badge's glow breathes: the glow itself is drawn once (the badge's ::after)
    // and only fades in and out here (the Spotify look's badge has no glow)
    if dj && !plain {
        if let Some(badge) = &c.onair {
            set(badge, "--onair-o", &format!("{:.2}", 0.35 + 0.65 * swing(t, 2.4)));
        }
    }
}

/// Which picture the buddy shows now, of the ones that were drawn: while the music
/// plays it talks when DJ X is on air (8 frames a second) and dances when not (9 a
/// second, there and back); it sleeps after three minutes without music or once
/// the sleep timer has stopped it (2 a second), and is its usual self the rest of
/// the time, with a blink every four to seven seconds, one in seven of them a yawn.
fn buddy_picture(d: Drawn, t: f64, vibing: bool, dj: bool) -> String {
    BUDDY.with(|b| {
        let mut b = b.borrow_mut();
        if vibing {
            // (the music came back: whatever the sleep timer said is over)
            if b.still_since > 0.0 {
                ASLEEP.with(|a| a.set(false));
            }
            b.still_since = 0.0;
            if dj && d.talk > 0 {
                crate::icons::preload_frames("buddy-talk", d.talk);
                return crate::icons::frame_src("buddy-talk", (t * 8.0) as usize % d.talk + 1);
            }
            if d.dance == 0 {
                return BUDDY_REST.to_string();
            }
            crate::icons::preload_frames("buddy-dance", d.dance);
            // first to last and back again: 1 2 3 ... n ... 3 2
            let k = (t * 9.0) as usize % (2 * d.dance - 2);
            let frame = if k < d.dance { k } else { 2 * d.dance - 2 - k };
            return crate::icons::frame_src("buddy-dance", frame + 1);
        }
        if b.still_since == 0.0 {
            b.still_since = t;
        }
        if d.sleep > 0 && (ASLEEP.with(|a| a.get()) || t - b.still_since >= 180.0) {
            crate::icons::preload_frames("buddy-sleep", d.sleep);
            return crate::icons::frame_src("buddy-sleep", (t * 2.0) as usize % d.sleep + 1);
        }
        if d.blink || d.yawn > 0 {
            let since = t - b.blink_at;
            // a blink is three frames, a tenth of a second each; a yawn 8 a second
            let long = if b.yawning { d.yawn as f64 / 8.0 } else { 0.3 };
            if b.blink_at == 0.0 || since >= long {
                // it is over (or none was planned yet): the next one, a yawn now and then
                b.blink_at = t + 4.0 + 3.0 * js_sys::Math::random();
                b.yawning = d.yawn > 0 && js_sys::Math::random() < 0.14;
                if b.yawning {
                    // (seconds away: its frames are loaded now)
                    crate::icons::preload_frames("buddy-yawn", d.yawn);
                }
            } else if since >= 0.0 && b.yawning {
                return crate::icons::frame_src("buddy-yawn", ((since * 8.0) as usize).min(d.yawn - 1) + 1);
            } else if since >= 0.0 && d.blink {
                return crate::icons::frame_src("buddy-blink", ((since * 10.0) as usize).min(2) + 1);
            }
        }
        BUDDY_REST.to_string()
    })
}

/// Gives the buddy the picture `src`, when it is another one than it shows.
fn buddy_show(img: &Element, src: &str) {
    let same = BUDDY.with(|b| {
        let mut b = b.borrow_mut();
        // ("": as the page came, which is the usual picture)
        let same = b.last == src || (b.last.is_empty() && src == BUDDY_REST);
        if !same {
            b.last = src.to_string();
        }
        same
    });
    if !same {
        let _ = img.set_attribute("src", src);
    }
}

/// An ear is written to only while its group twitches, and once more on the frame
/// after: back to the resting pose of the style sheet. While it moves it carries the
/// class `twitch`, which gives it a layer of its own for that second.
fn draw_ears(c: &mut Chrome, t: f64, plain: bool) {
    for (g, (_, offset)) in GROUPS.iter().enumerate() {
        let p = if plain { None } else { twitch_at(t, *offset) };
        let was = c.twitching[g];
        if p.is_none() && !was {
            continue;
        }
        for ear in c.ears.iter_mut().filter(|e| e.group == g) {
            let tf = match p {
                // the right ear follows 0.35 s later
                Some(p) => ear_transform(ear.right, if ear.right { p - 0.35 } else { p }),
                None => String::new(),
            };
            if p.is_some() && !was {
                add_class(&ear.el, "twitch");
            }
            if ear.last != tf {
                set(&ear.el, "transform", &tf);
                ear.last = tf;
            }
            if p.is_none() {
                remove_class(&ear.el, "twitch");
            }
        }
        c.twitching[g] = p.is_some();
    }
}

/// Starts the frames, or stops them: stopped, nothing in this file runs at all.
fn run(on: bool) {
    TIMER.with(|t| {
        let mut t = t.borrow_mut();
        if !on {
            *t = None;
        } else if t.is_none() {
            *t = Some(Interval::new(33, frame));
        }
    });
}

pub fn start() {
    let buddy = try_el("btn-panel");
    let mut ears = Vec::new();
    for (group, (sel, _)) in GROUPS.iter().enumerate() {
        for el in doc_query_all(&format!("{sel} .ear")) {
            let right = has_class(&el, "r");
            ears.push(Ear { el, group, right, last: String::new() });
        }
    }
    // which frame animations were drawn (their pictures are in art/icons)
    let frames = crate::icons::frames;
    let drawn = Drawn {
        eq: frames("eq", 4) == 4,
        blink: frames("buddy-blink", 3) == 3,
        dance: Some(frames("buddy-dance", 16)).filter(|n| *n >= 4).unwrap_or(0),
        talk: Some(frames("buddy-talk", 48)).filter(|n| *n >= 4).unwrap_or(0),
        yawn: Some(frames("buddy-yawn", 24)).filter(|n| *n >= 4).unwrap_or(0),
        sleep: Some(frames("buddy-sleep", 3)).filter(|n| *n >= 2).unwrap_or(0),
    };
    // (the buddy's first blink is seconds away: its frames are loaded now)
    if drawn.blink {
        crate::icons::preload_frames("buddy-blink", 3);
    }
    let buddy_img = buddy.as_ref().and_then(|b| query(b, "img"));
    // the floating note as a picture, once one is dropped in (art/icons/note.png):
    // a child of the buddy that style.css moves like the "♪" it stands in for
    if let Some(b) = buddy.as_ref().filter(|_| crate::icons::has_art("note")) {
        add_class(b, "drawn-note");
        let _ = b.insert_adjacent_html("beforeend", r#"<img class="buddy-note" src="art/icons/note.png" alt="" draggable="false">"#);
    }
    let chrome = Chrome {
        buddy_img,
        onair: buddy.as_ref().and_then(|b| query(b, ".onair")),
        buddy,
        ears,
        twitching: [false; 3],
        drawn,
        reduced: window().match_media("(prefers-reduced-motion: reduce)").ok().flatten(),
    };
    CHROME.with(|c| *c.borrow_mut() = Some(chrome));
    // Lite mode as it was left (after this only its switch says so: ext::toggled)
    set_lite(st(|s| s.ext.contains("lite")));
    set_pretty(st(|s| s.ext.contains("pretty-lyrics")));
    // the snippet "spinning cover" as it was left (after this, snippets.rs says so)
    set_spin(st(|s| crate::snippets::is_on(s, "spin-cover")));

    // no frames while nobody can see them (the window is minimized, or the page is in
    // a browser tab in the background); back on screen everything is drawn at once
    // instead of a frame, and a quarter second for the time bar, later
    let seen = Closure::<dyn FnMut()>::new(|| {
        let hidden = document().hidden();
        run(!hidden);
        if !hidden {
            look_again();
            frame();
            crate::app::tick();
        }
    });
    let _ = document().add_event_listener_with_callback("visibilitychange", seen.as_ref().unchecked_ref());
    seen.forget();
    run(!document().hidden());
}
