//! The cursor pet (the extension "pet", under Labs): a little buddy that follows
//! the pointer around the window at its own calm pace, and falls asleep when the
//! pointer rests.
//!
//! While the extension is on there is one `<div id="pet">` on the page (the
//! pointer goes through it) and one listener that only notes where the pointer
//! is. The pet itself is moved by the frames of motion.rs, 15 times a second.
//! Switched off, both are gone: nothing of it is left on the page.
//!
//! Its pictures are one sheet, art/icons/pet.png: 4 columns and 3 rows of 64x64
//! cells. Row 1: idle, four frames. Row 2: running to the right, four frames
//! (mirrored when it runs left). Row 3: asleep, two frames, then surprised (it
//! was woken), then happy (it has caught up with the pointer). Until the sheet is
//! drawn a small copy of the headphones buddy follows the pointer instead,
//! leaning into the way it goes.
//!
//! style.css hides it in the Spotify look, in Lite mode, in the mini player and
//! the lyrics strip, and for someone who asked for less motion.

use std::cell::RefCell;

use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{AddEventListenerOptions, Element, Event, MouseEvent};

use crate::util::*;

/// How far from the pointer it sits (px, to the right and below): beside what is
/// pointed at, not on it.
const BESIDE: (f64, f64) = (26.0, 30.0);
/// Closer to its place than this (px), it is there.
const NEAR: f64 = 6.0;
/// The most it moves in one step (px; 15 steps a second).
const STRIDE: f64 = 14.0;
/// After this long without the pointer moving (s) it falls asleep.
const SLEEPY_AFTER: f64 = 10.0;

struct Pet {
    el: Element,
    /// the pointermove listener, kept so it can be taken off again
    listener: Closure<dyn FnMut(Event)>,
    /// the sheet of pictures was drawn (else: the small headphones)
    sheet: bool,
    /// where the pointer is (`None` until it has moved once), and when it last moved (s)
    pointer: Option<(f64, f64)>,
    moved_at: f64,
    /// where the pet is (`None`: nowhere yet, it is not shown)
    at: Option<(f64, f64)>,
    /// the steps it has taken: the picture changes on every third
    steps: u32,
    /// it was running in the step before, and which way it looks while it runs
    ran: bool,
    left: bool,
    asleep: bool,
    /// woken a moment ago: it looks surprised until then (s)
    startled_until: f64,
    /// it has just got to the pointer: it looks happy until then (s)
    happy_until: f64,
    /// what was written last (the same is not written twice): where it is, which
    /// way it is turned (or leans), and its picture
    last_move: String,
    last_turn: String,
    last_cell: (u32, u32),
    /// it glides between its steps (from its second step on: style.css `#pet.glide`)
    glide: bool,
}

thread_local! {
    static PET: RefCell<Option<Pet>> = const { RefCell::new(None) };
}

/// The pointer moved: only where it is now is kept (the frames do the rest).
fn pointer_moved(e: Event) {
    let m: &MouseEvent = e.unchecked_ref();
    let here = (f64::from(m.client_x()), f64::from(m.client_y()));
    PET.with(|p| {
        if let Some(p) = p.borrow_mut().as_mut() {
            p.pointer = Some(here);
            p.moved_at = now_ms() / 1000.0;
        }
    });
}

/// Puts the pet on the page, or takes it off again (the extension's switch, and
/// once at start when it is on).
pub fn set(on: bool) {
    let doc = document();
    if !on {
        if let Some(p) = PET.with(|p| p.borrow_mut().take()) {
            let _ = doc.remove_event_listener_with_callback("pointermove", p.listener.as_ref().unchecked_ref());
            p.el.remove();
        }
        return crate::motion::set_pet(false);
    }
    if PET.with(|p| p.borrow().is_some()) {
        return;
    }
    let (Some(body), Ok(el)) = (doc.body(), doc.create_element("div")) else { return };
    el.set_id("pet");
    let _ = el.set_attribute("aria-hidden", "true");
    let sheet = crate::icons::has_art("pet");
    if sheet {
        // (named here, not in style.css: a sheet that was not drawn is never asked for)
        set_style(&el, "background-image", "url(art/icons/pet.png)");
    } else {
        el.set_class_name("stand-in");
    }
    let _ = body.append_child(&el);
    let listener = Closure::<dyn FnMut(Event)>::new(pointer_moved);
    let opts = AddEventListenerOptions::new();
    opts.set_passive(true);
    let _ = doc.add_event_listener_with_callback_and_add_event_listener_options("pointermove", listener.as_ref().unchecked_ref(), &opts);
    let pet = Pet {
        el,
        listener,
        sheet,
        pointer: None,
        moved_at: 0.0,
        at: None,
        steps: 0,
        ran: false,
        left: false,
        asleep: false,
        startled_until: 0.0,
        happy_until: 0.0,
        last_move: String::new(),
        last_turn: String::new(),
        last_cell: (0, 0),
        glide: false,
    };
    PET.with(|p| *p.borrow_mut() = Some(pet));
    crate::motion::set_pet(true);
}

/// One step, 15 times a second (motion.rs calls it while the pet is on and can
/// be seen; `t`: seconds). It goes a part of the way to its place beside the
/// pointer and shows the picture that fits: running, idle, asleep.
pub fn step(t: f64) {
    PET.with(|p| {
        let mut p = p.borrow_mut();
        let Some(p) = p.as_mut() else { return };
        // (nothing to follow until the pointer has moved once)
        let Some((px, py)) = p.pointer else { return };
        let goal = (px + BESIDE.0, py + BESIDE.1);
        // the first time it simply is there
        let (x, y) = p.at.unwrap_or(goal);
        if p.at.is_none() {
            add_class(&p.el, "shown");
        } else if !p.glide {
            // (it stands somewhere now: from here on it glides from step to step)
            add_class(&p.el, "glide");
            p.glide = true;
        }
        let (dx, dy) = (goal.0 - x, goal.1 - y);
        let far = (dx * dx + dy * dy).sqrt();
        let running = far > NEAR;
        // a fifth of the way each step, but never more than a stride: it trots
        // after the pointer, it does not jump to it
        let (x, y) = if running {
            let stride = (far * 0.2).clamp(2.0, STRIDE);
            (x + dx / far * stride, y + dy / far * stride)
        } else {
            (x, y)
        };
        p.at = Some((x, y));
        let was_asleep = p.asleep;
        p.asleep = !running && t - p.moved_at >= SLEEPY_AFTER;
        if was_asleep && !p.asleep {
            p.startled_until = t + 0.5;
        }
        if p.ran && !running {
            p.happy_until = t + 0.6;
        }
        p.ran = running;
        // (it turns round only for a real move to the side, not for a wobble)
        if running && dx.abs() > 2.0 {
            p.left = dx < 0.0;
        }
        p.steps = p.steps.wrapping_add(1);
        // (its picture changes on every second step while it runs, so its legs keep
        // up with it; on every third while it stands or sleeps)
        let beat = if running { p.steps / 2 } else { p.steps / 3 };
        // where it is: written as `translate`, which glides (style.css); which way it
        // is turned is written apart from that, so a turn is at once
        let turn = if p.sheet {
            // which cell of the sheet (column, row)
            let cell = if p.asleep {
                (beat % 2, 2)
            } else if t < p.startled_until {
                (2, 2)
            } else if running {
                (beat % 4, 1)
            } else if t < p.happy_until {
                (3, 2)
            } else {
                (beat % 4, 0)
            };
            if cell != p.last_cell {
                set_style(&p.el, "background-position", &format!("-{}px -{}px", cell.0 * 64, cell.1 * 64));
                p.last_cell = cell;
            }
            // (the running pictures look to the right)
            ("scale", if running && p.left { "-1 1".to_string() } else { "1 1".to_string() })
        } else {
            // the headphones lean into the way they go
            let lean = if running { (dx * 0.4).clamp(-12.0, 12.0) } else { 0.0 };
            ("rotate", format!("{lean:.0}deg"))
        };
        if turn.1 != p.last_turn {
            set_style(&p.el, turn.0, &turn.1);
            p.last_turn = turn.1;
        }
        let moved = format!("{x:.1}px {y:.1}px");
        if moved != p.last_move {
            set_style(&p.el, "translate", &moved);
            p.last_move = moved;
        }
    });
}
