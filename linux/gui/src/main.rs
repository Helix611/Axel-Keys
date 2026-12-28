//! Axel Keys © Axel (https://github.com/axelsadovv/Axel-Keys). See LICENSE.
#![allow(dead_code)]
mod apps;
#[path = "../../../crates/app/src/areas.rs"]
mod areas;
mod backdrop;
mod card;
mod fx;
mod gfx;
mod host;
mod hotkey;
mod ipc;
mod keysound;
#[path = "../../../crates/app/src/paint.rs"]
mod paint;
mod pages;
mod rain;
mod rating;
mod shared;
#[path = "../../../crates/app/src/skin.rs"]
mod skin;
mod store;
mod text;
mod typing;
mod ui;
mod viewfile;
#[path = "../../../crates/app/src/views.rs"]
mod views;
use shared::*;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use store::UiLang;

static RU:AtomicBool=AtomicBool::new(true);
fn is_ru()->bool {RU.load(Relaxed)}
fn tr(ru:&'static str,en:&'static str)->&'static str {if is_ru() {ru} else {en}}
fn set_lang(lang:UiLang) {
    RU.store(match lang {
        UiLang::Auto=>std::env::var("AXEL_UI_LANG").as_deref()!=Ok("en"),
        UiLang::Ru=>true,UiLang::En=>false,
    },Relaxed);
}
fn switched() {}
mod window {
    use std::sync::{Mutex,atomic::AtomicBool};
    pub static FOCUSED:AtomicBool=AtomicBool::new(true);
    pub static PRACTICE:AtomicBool=AtomicBool::new(false);
    pub static TRAINING:AtomicBool=AtomicBool::new(false);
    pub static FIXED:Mutex<Vec<(String,String)>>=Mutex::new(Vec::new());
    pub enum Act { None, Close, Minimize, Resize }
    pub static LARGE:AtomicBool=AtomicBool::new(false);
    pub static LIGHTENED:AtomicBool=AtomicBool::new(false);
    pub fn is_large()->bool {LARGE.load(crate::Relaxed)}
    pub fn lightened()->bool {LIGHTENED.load(crate::Relaxed)}
    pub fn pasted()->String {crate::ipc::paste().unwrap_or_default()}
}
mod sound {
    use super::*;
    pub static PREVIEW:AtomicBool=AtomicBool::new(false);
    pub fn play() { PREVIEW.store(true,Relaxed); }
}
mod setup {
    pub fn memory_mb()->u64 {
        crate::ipc::MEMORY.load(crate::Relaxed)
    }
    pub fn open_channel() {crate::ipc::action(6);}
}
mod worker {
    use std::sync::{Mutex,atomic::{AtomicU32,AtomicBool}};
    pub static PENDING:AtomicU32=AtomicU32::new(0);
    pub static TUNING:AtomicBool=AtomicBool::new(false);
    pub static TOO_FEW:AtomicU32=AtomicU32::new(0);
    pub static LAST_TUNE:Mutex<Option<engine::personal::TuneReport>>=Mutex::new(None);
}
mod probe {
    pub static SEEN:std::sync::Mutex<Vec<(String,crate::apps::Class)>>=std::sync::Mutex::new(vec![]);
    pub fn refresh(_:bool) {}
}
mod input {
    pub const MSG_LOSE:u32=0;
    pub fn post(_:u32) { *crate::lock(&crate::shared().live)=Default::default(); }
}
fn main() -> std::io::Result<()> { ipc::run() }
