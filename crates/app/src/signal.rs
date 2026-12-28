//! What the program tells the island of Atoll (https://github.com/Fuwni/dynamic-island-windows):
//! that something was corrected and what kind of thing, or that the help is on, off or gone. It is
//! one number in an ordinary message of Windows. There is no text in it, nor a place for any.
//!
//! `AxelKeys.Event.v1`, posted to every window, the number in `wParam`:
//!    1 a slip, 2 the layout, 3 spaces, 4 anything else (commas, capitals, endings)
//!   10 the help is on, 11 it is switched off, 12 the program closes
//! `AxelKeys.Query.v1`, posted by an island that started later: answered with 10 or 11.
//!
//! Numbers are only ever added; a listener passes over those it does not know.
use crate::{MSG_SIGNAL, read, shared};
use engine::Kind;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// The project and the channel of its author, for the row in the settings.
pub const SITE: &str = "https://fuwni.github.io/";
pub const CHANNEL: &str = "https://t.me/atollisland";

const ON: usize = 10;
const OFF: usize = 11;
const CLOSED: usize = 12;

/// The last word has been said: messages still waiting in the queue add nothing after it.
static GONE: AtomicBool = AtomicBool::new(false);

/// The messages as this session of Windows numbers them; zero when it could not.
fn event() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("AxelKeys.Event.v1")) })
}
fn query() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("AxelKeys.Query.v1")) })
}

fn number(kind: Kind) -> usize {
    match kind {
        Kind::Typo => 1,
        Kind::Layout => 2,
        Kind::Split => 3,
        Kind::CapsSlip | Kind::Capital | Kind::Yo | Kind::Short | Kind::Double | Kind::Comma | Kind::Grammar => 4,
    }
}

fn wanted() -> bool {
    !GONE.load(SeqCst) && read(&shared().settings).atoll
}

/// Posted, never sent: a window that hangs cannot hold us up.
fn broadcast(n: usize) {
    let m = event();
    if m != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND_BROADCAST), m, WPARAM(n), LPARAM(0));
        }
    }
}

/// A correction has arrived in the text. Called by the thread of the keyboard, which must not wait
/// and takes no lock here: the main window looks at the switch and does the rest (`corrected`).
pub fn fixed(kind: Kind) {
    let main = shared().main_window.load(SeqCst);
    if main != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(main as *mut _)), MSG_SIGNAL, WPARAM(number(kind)), LPARAM(0));
        }
    }
}

/// `MSG_SIGNAL` in the main window. Any program may post it to us, so only corrections pass.
pub fn corrected(n: usize) {
    if (1..=4).contains(&n) && wanted() {
        broadcast(n);
    }
}

/// Is the help on? Told at the start, at every switch and when asked.
pub fn state() {
    if wanted() {
        broadcast(if read(&shared().settings).paused { OFF } else { ON });
    }
}

pub fn closing() {
    if wanted() && !GONE.swap(true, SeqCst) {
        broadcast(CLOSED);
    }
}

/// The row in the settings was switched. For the island, no signals and no program are the same.
pub fn switched(on: bool) {
    if on { state() } else { broadcast(CLOSED) }
}

pub fn asked(message: u32) -> bool {
    message != 0 && message == query()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;

    #[test]
    fn every_correction_has_its_number() {
        assert_eq!([Kind::Typo, Kind::Layout, Kind::Split, Kind::Comma, Kind::Capital, Kind::Grammar].map(number), [1, 2, 3, 4, 4, 4]);
    }

    /// A window like the island's gets the number and nothing else.
    #[test]
    fn the_island_hears_the_number() {
        unsafe {
            let h = GetModuleHandleW(None).unwrap();
            let w = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(h.into()), None).unwrap();
            // Ends with the help on: a real island may be listening on this computer.
            for n in [1, 4, CLOSED, ON] {
                broadcast(n);
            }
            let (mut heard, mut m) = (vec![], MSG::default());
            while PeekMessageW(&mut m, Some(w), event(), event(), PM_REMOVE).as_bool() {
                assert_eq!(m.lParam.0, 0);
                heard.push(m.wParam.0);
            }
            let _ = DestroyWindow(w);
            // An installed copy may speak at the same moment.
            for n in [1, 4, CLOSED, ON] {
                assert!(heard.contains(&n), "{heard:?}");
            }
            assert!(event() != 0 && query() != 0 && event() != query() && asked(query()) && !asked(event()) && !asked(0));
        }
    }
}
