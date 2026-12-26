//! State shared by the threads, and the messages they send each other.
use crate::store::{Settings, Stats};
use engine::{Engine, Personal};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock, RwLock};

pub struct Shared {
    pub engine: Mutex<Engine>,
    pub me: RwLock<Personal>,
    pub settings: RwLock<Settings>,
    pub stats: Mutex<Stats>,
    pub gate: Gate,
    pub suggestion: Mutex<Option<Suggestion>>,
    pub requested: AtomicU64,
    pub live: Mutex<Live>,
    /// The last program in front besides our own window, and how the help works in it.
    pub front: Mutex<(String, Why)>,
    pub worker: Sender<Job>,
    pub overlay: Overlay,
    pub probe: Mutex<Sender<Ask>>,
    /// Window that owns the tray icon; also receives `WM_APP_*` messages.
    pub main_window: AtomicIsize,
    pub input_thread: AtomicU32,
}
use std::sync::atomic::AtomicIsize;

pub static SHARED: OnceLock<Shared> = OnceLock::new();
pub fn shared() -> &'static Shared {
    SHARED.get().expect("started")
}

/// Whether the keys typed right now may be read at all.
#[derive(Default)]
pub struct Gate {
    /// The program in front is allowed and the person has not paused us.
    pub app: AtomicBool,
    /// The keyboard is watched here at all: for corrections, or only for the sound of keys.
    pub hook: AtomicBool,
    /// Every question to the field checker gets a number. Nothing is corrected or learned until
    /// the question about this field is answered with "ordinary field".
    asked: AtomicU32,
    /// The question asked when the field changed. Later ones only look again, so that a slow
    /// program does not hold corrections back in the middle of a sentence.
    first: AtomicU32,
    safe: AtomicU32,
    secret: AtomicU32,
    /// The field is the address bar of a browser: it finishes words by itself, and what is typed
    /// there may be an address.
    pub address: AtomicBool,
    /// A game is in front and the person lets its chat be corrected: keys are text only while the
    /// chat is open.
    pub game: AtomicBool,
    /// Keys do not sound here: the hook may still be in, for the key that switches the layout.
    pub mute: AtomicBool,
    /// Tracker version for which the address bar had nothing of its own after the cursor.
    pub bare: AtomicU64,
}
impl Gate {
    pub fn ask(&self, new_field: bool) -> u32 {
        let n = self.asked.fetch_add(1, SeqCst) + 1;
        if new_field {
            self.first.store(n, SeqCst);
        }
        n
    }
    /// The newest question that has no answer yet.
    pub fn waiting(&self) -> Option<u32> {
        let n = self.asked.load(SeqCst);
        (self.safe.load(SeqCst).max(self.secret.load(SeqCst)) < n).then_some(n)
    }
    /// The question is about the field in front, not about one the focus has left. A later look
    /// at the same field does not cancel it, or a slow program would never get an answer through.
    pub fn current(&self, n: u32) -> bool {
        self.hook.load(SeqCst) && n >= self.first.load(SeqCst) && n <= self.asked.load(SeqCst)
    }
    /// Keys are read here. Also while the field is still being checked: a word seen only from its
    /// middle could be "corrected". Nothing is changed or learned before the answer.
    pub fn watched(&self) -> bool {
        self.app.load(Relaxed) && !self.is_secret()
    }
    /// A stalled accessibility provider may finish after the focus has changed.
    pub fn answer(&self, n: u32, ordinary: bool, address: bool) -> bool {
        if !self.current(n) {
            return false;
        }
        self.address.store(ordinary && address, SeqCst);
        if ordinary { &self.safe } else { &self.secret }.fetch_max(n, SeqCst);
        self.current(n)
    }
    pub fn open(&self) -> bool {
        self.app.load(Relaxed) && self.checked()
    }
    pub fn checked(&self) -> bool {
        let (safe, first) = (self.safe.load(SeqCst), self.first.load(SeqCst));
        self.hook.load(Relaxed) && first > 0 && safe >= first && safe > self.secret.load(SeqCst)
    }
    pub fn is_secret(&self) -> bool {
        let (secret, first) = (self.secret.load(SeqCst), self.first.load(SeqCst));
        first > 0 && secret >= first && secret >= self.safe.load(SeqCst)
    }
    /// Nothing is in doubt: the newest question is answered too. Learning waits for this.
    pub fn certain(&self) -> bool {
        self.open() && self.safe.load(SeqCst) == self.asked.load(SeqCst)
    }
}

/// Why the help does or does not work in the program that was in front last.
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

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub rest: String,
    pub correction: Option<engine::Fix>,
    /// Tracker version it was made for.
    pub version: u64,
    /// It is really on screen, so Tab may take it.
    pub shown: bool,
}

impl Shared {
    pub fn ask(&self, a: Ask) {
        let _ = lock(&self.probe).send(a);
    }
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
    /// Text before the word, the word, whether the text starts a message, tracker version.
    Typed {
        before: String,
        chunk: String,
        from_start: bool,
        version: u64,
    },
    Learn(String),
    /// Words of a training text and how the person typed them, without the program's help.
    Slips(Vec<(String, String)>),
    Save,
    /// Write the counters down, if they changed.
    Count,
    Forget,
    TuneNow,
    /// Training ended: what it found, the new layer, how many examples it saw.
    Trained(Option<(engine::personal::TuneReport, Box<engine::personal::Tuned>, u32)>),
    Quit(Sender<()>),
}

pub enum Show {
    Suggest { rest: String, version: u64 },
    Hide,
    Fixed { now: String, after: usize },
    Undone,
    /// The text with the corrected word is gone: sent, or the cursor went elsewhere.
    Gone,
    /// The help was switched on (true) or off: say so above the taskbar.
    Switched(bool),
}

/// Address of the overlay thread, which sleeps in a Windows message queue rather than a channel.
pub struct Overlay;
impl Overlay {
    pub fn send(&self, s: Show) {
        crate::overlay::send(s);
    }
}

pub enum Ask {
    /// Is the focused field safe to read? Answers into the gate. With `true` also: what stands
    /// before the cursor?
    Field(u32, bool),
    /// Did the address bar add an ending of its own to this version of the text?
    Tail(u64),
    /// What is marked in the field? For the capitals combination; the number comes back with it.
    Selection(u32),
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

#[cfg(test)]
mod gate_tests {
    use super::*;

    #[test]
    fn stale_field_answers_cannot_reopen_a_protected_field() {
        let gate = Gate::default();
        gate.hook.store(true, SeqCst);
        gate.app.store(true, SeqCst);
        let first = gate.ask(true);
        assert!(!gate.open());
        let password = gate.ask(true);
        assert!(gate.answer(password, false, false));
        assert!(!gate.answer(first, true, true));
        assert!(gate.is_secret() && !gate.open() && !gate.address.load(SeqCst));
        let next = gate.ask(true);
        assert!(!gate.open() && !gate.certain());
        assert!(gate.answer(next, true, true) && gate.certain());
        assert!(!gate.answer(password, false, false));
        assert!(gate.open() && gate.address.load(SeqCst));
        gate.app.store(false, SeqCst);
        assert!(gate.checked() && !gate.open()); // sound only
        gate.hook.store(false, SeqCst);
        assert!(!gate.answer(next, true, false) && !gate.open());
    }

    #[test]
    fn keys_are_read_while_the_field_is_being_checked_but_not_in_a_secret_one() {
        let gate = Gate::default();
        gate.hook.store(true, SeqCst);
        gate.app.store(true, SeqCst);
        assert!(gate.watched());
        let n = gate.ask(true);
        assert!(gate.watched() && !gate.open());
        // A second look at the same field does not lose the first answer.
        gate.ask(false);
        assert!(gate.answer(n, false, false) && !gate.watched());
        gate.ask(false);
        assert!(!gate.watched());
        let next = gate.ask(true);
        assert!(gate.watched() && !gate.open());
        gate.ask(false);
        assert!(gate.answer(next, true, false) && gate.open() && !gate.certain());
        gate.app.store(false, SeqCst);
        assert!(!gate.watched());
    }
}
