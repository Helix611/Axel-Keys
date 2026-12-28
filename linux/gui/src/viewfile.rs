//! Look files: the desktop shell opens the dialogs and touches the disk, only their text comes here.
use crate::views::{View, from_text, to_text};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};

/// 0 nothing to tell, 1 a dialog is open, 2 saved, 3 could not be read, 4 could not be written.
static STATE: AtomicU8 = AtomicU8::new(0);
static NEW: Mutex<Option<View>> = Mutex::new(None);
/// The name and the text of a look on its way to a file.
pub static OUT: Mutex<Option<(String, Vec<u8>)>> = Mutex::new(None);

pub fn state() -> u8 {
    STATE.load(SeqCst)
}
/// What was told is old news on the next page.
pub fn forget() {
    for told in 2..=4 {
        let _ = STATE.compare_exchange(told, 0, SeqCst, SeqCst);
    }
}
/// A look has come from a file; told once.
pub fn take_new() -> Option<View> {
    crate::lock(&NEW).take()
}
pub fn load_from_file() {
    STATE.store(1, SeqCst);
    crate::ipc::action(21);
}
pub fn save_to_file(v: View) {
    STATE.store(1, SeqCst);
    *crate::lock(&OUT) = Some((v.name.clone(), to_text(&v)));
}
/// The shell answers: the text of the chosen file, or how writing went.
pub fn read(text: &[u8]) {
    let v = from_text(text);
    STATE.store(if v.is_some() { 0 } else { 3 }, SeqCst);
    *crate::lock(&NEW) = v;
}
pub fn done(state: u8) {
    STATE.store(state.min(4), SeqCst);
}
