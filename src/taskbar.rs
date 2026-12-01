//! The three buttons on the window's preview in the Windows taskbar (what shows
//! when the pointer rests on the app's taskbar button): previous, play / pause,
//! next, with the owner's pictures (icons/taskbar, made by
//! tools/make-taskbar-icons.ps1 from ui/art/icons/task-*.png).
//!
//! Windows calls them thumbnail toolbar buttons. They are added through the shell's
//! `ITaskbarList3`, once the taskbar has made its button for the window (it says so
//! with the message "TaskbarButtonCreated", and says it again after Explorer was
//! started anew). A click comes back as WM_COMMAND to the window; the page is told
//! with the event "taskbar-button" ("prev", "play", "next") and does what its own
//! buttons do. The page says which of play and pause shows, and the tips in its
//! language, with the command `taskbar`.
//!
//! Everything in here runs on the main thread (the one the window lives on).

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::OnceLock;

use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

type Handle = *mut c_void;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const CLSID_TASKBAR_LIST: Guid = Guid(0x56FD_F344, 0xFD6D, 0x11D0, [0x95, 0x8A, 0x00, 0x60, 0x97, 0xC9, 0xA0, 0x90]);
const IID_TASKBAR_LIST3: Guid = Guid(0xEA1A_FB91, 0x9E28, 0x4B86, [0x90, 0xE9, 0x9E, 0x9F, 0x8A, 0x5E, 0xEF, 0xAF]);

/// THUMBBUTTON (shobjidl_core.h)
#[repr(C)]
struct ThumbButton {
    mask: u32,
    id: u32,
    bitmap: u32,
    icon: Handle,
    tip: [u16; 260],
    flags: u32,
}

const THB_ICON: u32 = 0x2;
const THB_TOOLTIP: u32 = 0x4;
const THB_FLAGS: u32 = 0x8;
const THBF_ENABLED: u32 = 0;
/// (the high word of WM_COMMAND's wParam when a thumbnail button was clicked)
const THBN_CLICKED: usize = 0x1800;
const WM_COMMAND: u32 = 0x0111;
const CLSCTX_INPROC_SERVER: u32 = 1;
const SM_CXSMICON: i32 = 49;

// the places of the methods in ITaskbarList3's table (after IUnknown's three)
const HR_INIT: usize = 3;
const THUMB_BAR_ADD_BUTTONS: usize = 15;
const THUMB_BAR_UPDATE_BUTTONS: usize = 16;

/// The buttons, in the order they stand: (id sent with a click, what the page is told).
const BUTTONS: [(u32, &str); 3] = [(1, "prev"), (2, "play"), (3, "next")];

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoCreateInstance(clsid: *const Guid, outer: Handle, context: u32, iid: *const Guid, out: *mut Handle) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn CreateIconFromResourceEx(bits: *const u8, size: u32, icon: i32, version: u32, cx: i32, cy: i32, flags: u32) -> Handle;
    fn GetSystemMetrics(index: i32) -> i32;
}
#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(hwnd: Handle, proc: unsafe extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize, id: usize, data: usize) -> i32;
    fn DefSubclassProc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize;
}

/// The owner's pictures at the sizes Windows asks for: (size, previous, play, pause, next).
const PICTURES: [(i32, &[u8], &[u8], &[u8], &[u8]); 5] = [
    (16, include_bytes!("../icons/taskbar/prev-16.png"), include_bytes!("../icons/taskbar/play-16.png"), include_bytes!("../icons/taskbar/pause-16.png"), include_bytes!("../icons/taskbar/next-16.png")),
    (20, include_bytes!("../icons/taskbar/prev-20.png"), include_bytes!("../icons/taskbar/play-20.png"), include_bytes!("../icons/taskbar/pause-20.png"), include_bytes!("../icons/taskbar/next-20.png")),
    (24, include_bytes!("../icons/taskbar/prev-24.png"), include_bytes!("../icons/taskbar/play-24.png"), include_bytes!("../icons/taskbar/pause-24.png"), include_bytes!("../icons/taskbar/next-24.png")),
    (32, include_bytes!("../icons/taskbar/prev-32.png"), include_bytes!("../icons/taskbar/play-32.png"), include_bytes!("../icons/taskbar/pause-32.png"), include_bytes!("../icons/taskbar/next-32.png")),
    (48, include_bytes!("../icons/taskbar/prev-48.png"), include_bytes!("../icons/taskbar/play-48.png"), include_bytes!("../icons/taskbar/pause-48.png"), include_bytes!("../icons/taskbar/next-48.png")),
];

struct Bar {
    /// the shell's ITaskbarList3 (kept for as long as the app runs)
    list: Handle,
    hwnd: Handle,
    /// previous, play, pause, next
    icons: [Handle; 4],
    /// the taskbar has the buttons (it loses them when Explorer starts anew)
    added: bool,
    playing: bool,
    /// previous, play, pause, next: what the buttons say under the pointer
    tips: [String; 4],
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}
static APP: OnceLock<AppHandle> = OnceLock::new();
static BUTTON_CREATED: OnceLock<u32> = OnceLock::new();

/// A method of a COM object, by its place in the object's table.
unsafe fn method<F: Copy>(object: Handle, place: usize) -> F {
    unsafe {
        let table = *(object as *const *const Handle);
        std::mem::transmute_copy(&*table.add(place))
    }
}

/// A picture file (PNG) as an icon of `size` pixels.
fn icon(png: &[u8], size: i32) -> Handle {
    // (0x00030000: the version of the icon format; Windows reads a PNG as one)
    unsafe { CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x0003_0000, size, size, 0) }
}

impl Bar {
    /// The three buttons as they stand now.
    fn buttons(&self) -> [ThumbButton; 3] {
        let middle = if self.playing { 2 } else { 1 };
        [0, middle, 3].map(|which| {
            let mut tip = [0u16; 260];
            for (to, from) in tip.iter_mut().take(259).zip(self.tips[which].encode_utf16()) {
                *to = from;
            }
            let place = if which == 0 { 0 } else if which == 3 { 2 } else { 1 };
            ThumbButton { mask: THB_ICON | THB_TOOLTIP | THB_FLAGS, id: BUTTONS[place].0, bitmap: 0, icon: self.icons[which], tip, flags: THBF_ENABLED }
        })
    }

    /// Gives the taskbar its buttons, or their new look when it has them.
    fn show(&mut self) {
        let buttons = self.buttons();
        type Call = unsafe extern "system" fn(Handle, Handle, u32, *const ThumbButton) -> i32;
        unsafe {
            let call: Call = method(self.list, if self.added { THUMB_BAR_UPDATE_BUTTONS } else { THUMB_BAR_ADD_BUTTONS });
            // (adding fails until the taskbar has made its button: tried again when it says so)
            let answer = call(self.list, self.hwnd, buttons.len() as u32, buttons.as_ptr());
            if answer >= 0 && !self.added {
                crate::log_line("taskbar: the preview has its three buttons");
            } else if answer < 0 && self.added {
                crate::log_line(&format!("taskbar: couldn't change the buttons ({answer:#x})"));
            }
            if answer >= 0 {
                self.added = true;
            }
        }
    }
}

/// What the window is sent goes through here first: the taskbar's two messages are
/// ours, everything else goes on as before.
unsafe extern "system" fn on_message(hwnd: Handle, msg: u32, wparam: usize, lparam: isize, _id: usize, _data: usize) -> isize {
    if msg == WM_COMMAND && (wparam >> 16) & 0xFFFF == THBN_CLICKED {
        let id = (wparam & 0xFFFF) as u32;
        if let (Some(app), Some((_, name))) = (APP.get(), BUTTONS.iter().find(|(b, _)| *b == id)) {
            let _ = app.emit_to("main", "taskbar-button", *name);
        }
        return 0;
    }
    if BUTTON_CREATED.get() == Some(&msg) {
        BAR.with(|b| {
            if let Some(bar) = b.borrow_mut().as_mut() {
                bar.added = false;
                bar.show();
            }
        });
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// At start, on the main thread: gets the shell's taskbar object, makes the icons
/// and begins to listen to the window's messages.
pub fn setup(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else { return };
    let hwnd = hwnd.0 as Handle;
    let _ = APP.set(window.app_handle().clone());
    let name: Vec<u16> = "TaskbarButtonCreated".encode_utf16().chain([0]).collect();
    let _ = BUTTON_CREATED.set(unsafe { RegisterWindowMessageW(name.as_ptr()) });
    let mut list: Handle = std::ptr::null_mut();
    let made = unsafe { CoCreateInstance(&CLSID_TASKBAR_LIST, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_TASKBAR_LIST3, &mut list) };
    if made < 0 || list.is_null() {
        return crate::log_line(&format!("taskbar: no ITaskbarList3 ({made:#x})"));
    }
    unsafe {
        let init: unsafe extern "system" fn(Handle) -> i32 = method(list, HR_INIT);
        if init(list) < 0 {
            return crate::log_line("taskbar: HrInit failed");
        }
    }
    // the size of a small icon on this screen: the nearest picture that is at least as big
    let want = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let (_, prev, play, pause, next) = PICTURES.iter().find(|p| p.0 >= want).unwrap_or(&PICTURES[PICTURES.len() - 1]);
    let icons = [icon(prev, want), icon(play, want), icon(pause, want), icon(next, want)];
    if icons.iter().any(|i| i.is_null()) {
        return crate::log_line("taskbar: couldn't make the icons");
    }
    let tips = ["previous", "play", "pause", "next"].map(String::from);
    BAR.with(|b| *b.borrow_mut() = Some(Bar { list, hwnd, icons, added: false, playing: false, tips }));
    if unsafe { SetWindowSubclass(hwnd, on_message, 0xFE60, 0) } == 0 {
        crate::log_line("taskbar: couldn't listen to the window");
    }
    // (the taskbar may have made its button already)
    BAR.with(|b| {
        if let Some(bar) = b.borrow_mut().as_mut() {
            bar.show();
        }
    });
}

/// The page says how the buttons stand: music plays or not, and the four tips
/// (previous, play, pause, next) in its language.
pub fn state(app: &AppHandle, playing: bool, tips: Vec<String>) {
    let _ = app.run_on_main_thread(move || {
        BAR.with(|b| {
            if let Some(bar) = b.borrow_mut().as_mut() {
                bar.playing = playing;
                for (to, from) in bar.tips.iter_mut().zip(tips) {
                    if !from.trim().is_empty() {
                        *to = from;
                    }
                }
                bar.show();
            }
        });
    });
}
