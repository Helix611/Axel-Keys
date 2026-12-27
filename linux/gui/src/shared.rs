//! State shared by the threads, and the messages they send each other.
use crate::store::{Settings, Stats};
use engine::{Engine, Personal};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock, RwLock};

pub struct Shared {
    pub engine: Mutex<Engine>,
    pub me: RwLock<Personal>,
    pub settings: RwLock<Settings>,
    pub stats: Mutex<Stats>,
    pub live: Mutex<Live>,
    /// The last program in front besides our own window, and how the help works in it.
    pub front: Mutex<(String, Why)>,
    pub worker: Sender<Job>,
}
pub static SHARED: OnceLock<Shared> = OnceLock::new();
pub fn shared() -> &'static Shared {
    SHARED.get().expect("started")
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Why {
    #[default]
    Working,
    Passwords,
    /// The person has switched it off for this program.
    Off,
    /// A code editor, a terminal or a remote desktop: off until the person switches it on.
    OffByDefault,
    GameSound,
    GameOff,
    /// A game whose chat is corrected while it is open.
    GameChat,
    /// Off on the whole screen.
    FullScreen,
    /// A program with higher rights: Windows hides its keys.
    Admin,
}

/// What the live keyboard on the home page shows. Filled only while the window is open.
#[derive(Default, Clone)]
pub struct Live {
    pub watching: bool,
    pub next: Vec<(char, f32)>,
    pub pressed: Option<(u32, std::time::Instant)>,
    pub ru: bool,
    pub tick: u64,
}

pub enum Job {
    Learn(String),
    /// Words of a training text and how the person typed them, without the program's help.
    Slips(Vec<(String, String)>),
    Save,
    Forget,
    TuneNow,
}
pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn read<T>(m: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    m.read().unwrap_or_else(|e| e.into_inner())
}
pub fn write<T>(m: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    m.write().unwrap_or_else(|e| e.into_inner())
}
