//! The settings window: a plain Windows window whose whole surface we draw ourselves.
use crate::backdrop;
use crate::gfx::{Back, Gfx};
use crate::pages::{Page, Pages};
use crate::shared::*;
use crate::skin::Skin;
use crate::store::Theme;
use crate::ui::{Events, Ui};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Our own window is in front.
pub static FOCUSED: AtomicBool = AtomicBool::new(false);
/// The practice line on the home page has the cursor.
pub static PRACTICE: AtomicBool = AtomicBool::new(false);

/// The window was closed a moment ago: its memory can go.
pub static CLOSED: AtomicBool = AtomicBool::new(false);
/// The typing test is running with corrections on.
pub static TRAINING: AtomicBool = AtomicBool::new(false);
/// What the program changed during the typing test: the word as typed and what it became. The
/// test compares it with the words it asked for, and the person's slips are learned from that.
pub static FIXED: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

const MIN: (i32, i32) = (960, 640);
const BAR: f32 = 44.0;
/// Movement is drawn at most this often: 120 times a second, in economy mode 60 times.
const PACE: Duration = Duration::from_micros(8_333);
const ECO_PACE: Duration = Duration::from_micros(16_667);

/// Frames of a movement came too far apart: this computer is slow at drawing the window.
static SLOW: AtomicBool = AtomicBool::new(false);

/// The window is drawn lighter than usual to suit a slow computer, as the settings let it.
pub fn lightened() -> bool {
    SLOW.load(Relaxed) && SHARED.get().is_some_and(|s| read(&s.settings).auto_light)
}

/// Counts the frames of movements that came late. A late one weighs as two in time.
#[derive(Default)]
struct Meter(u32);

impl Meter {
    /// True once movement keeps below 25 pictures a second.
    fn add(&mut self, since_last: Duration) -> bool {
        self.0 = if since_last > Duration::from_millis(40) { self.0 + 2 } else { self.0.saturating_sub(1) };
        self.0 >= 40
    }
}

/// A window that is shown while the graphics card is still being made ready.
struct Loading {
    w: HWND,
    page: Page,
    /// Open the update controls once there is a page.
    updates: bool,
    /// Closed before it was ready.
    gone: bool,
    dpi: u32,
    light: f32,
    eco: bool,
    gfx: JoinHandle<Option<Gfx>>,
}

#[derive(Default)]
struct Inbox {
    e: Events,
    size: Option<(u32, u32)>,
    dpi: Option<u32>,
    close: bool,
    dirty: bool,
    exposed: bool,
    last: Option<Instant>,
}

struct Win {
    w: HWND,
    ui: Ui,
    pages: Pages,
    frame: Instant,
    /// When the page itself was last drawn.
    page: Instant,
    covered: bool,
    /// The last predictions of the live keyboard that are on the page.
    seen: u64,
    size: (u32, u32),
    dpi: u32,
    /// Colours and background as they were last applied.
    look: Option<Look>,
    meter: Meter,
}

/// The settings that change how everything looks.
#[derive(PartialEq)]
struct Look {
    tint: Option<[u8; 3]>,
    accent: Option<[u8; 3]>,
    background: String,
    picture: u32,
    dim: f32,
    blur: f32,
    base: Option<[u8; 3]>,
    silk: Option<[u8; 3]>,
    mid: bool,
    eco: bool,
    skin: Skin,
}

/// Points to pixels: the scale of the screen times the size the person chose, but never so large
/// that the page no longer fits into the window.
fn scale_of(dpi: u32, size: f32, window: (u32, u32)) -> f32 {
    let screen = dpi.max(96) as f32 / 96.0;
    let most = (window.0 as f32 / 900.0).min(window.1 as f32 / 600.0);
    (screen * size).min(most.max(screen * size.min(1.0)))
}

impl Look {
    fn now() -> Option<Look> {
        let s = read(&SHARED.get()?.settings);
        Some(Look {
            tint: s.tint,
            accent: s.accent,
            background: s.background.clone(),
            picture: backdrop::generation(),
            dim: s.bg_dim,
            blur: s.bg_blur,
            base: s.bg_base,
            silk: s.bg_silk,
            mid: s.graphics_mid,
            eco: s.eco,
            skin: s.skin,
        })
    }

    fn apply(&self, ui: &mut Ui) {
        let colour = |c: Option<[u8; 3]>| c.map(|c| c.map(|v| v as f32 / 255.0));
        (ui.tint, ui.accent_color) = (colour(self.tint), colour(self.accent));
        ui.skin = self.skin;
        ui.g.set_skin(&self.skin);
        let kind = match self.background.as_str() {
            "builtin:flat" => Back::Flat,
            "builtin:gradient" => Back::Gradient,
            "own" => Back::Photo,
            _ => Back::Silk,
        };
        // Economy mode draws no background, so the picture is not kept either.
        if kind != Back::Photo || self.eco {
            ui.g.set_photo(None, 0);
        } else if ui.g.photo_generation() != Some(self.picture) {
            ui.g.set_photo(backdrop::load(), self.picture);
        }
        ui.g.set_back(kind, self.mid, self.dim, self.blur);
        let over = (self.skin.back_bright - 1.0).max(0.0);
        ui.halo = match kind {
            Back::Photo => (0.62 * (1.0 - self.dim) + over * 0.4).min(0.7),
            _ => (over * 0.8).min(0.7),
        };
        // Colours are for the drawn backgrounds; a picture has its own.
        let own = |c: Option<[u8; 3]>| c.filter(|_| kind != Back::Photo);
        ui.g.set_colours(own(self.base), own(self.silk));
    }
}

thread_local! {
    /// Height of the system caret in the practice line, 0 for none.
    static CARET: Cell<i32> = const { Cell::new(0) };
    static INBOX: RefCell<Inbox> = RefCell::default();
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
    static LOADING: RefCell<Option<Loading>> = const { RefCell::new(None) };
    static HAND: Cell<bool> = const { Cell::new(false) };
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static LARGE: Cell<bool> = const { Cell::new(false) };
}

/// The window fills the screen.
pub fn is_large() -> bool {
    LARGE.get()
}
/// The same for other threads.
static SHOWN: AtomicBool = AtomicBool::new(false);
pub fn is_shown() -> bool {
    SHOWN.load(SeqCst)
}
pub fn is_open() -> bool {
    WIN.with(|w| w.try_borrow().map(|w| w.is_some()).unwrap_or(true))
        || LOADING.with(|l| l.try_borrow().map(|l| l.is_some()).unwrap_or(true))
}

/// Wake the UI thread even when a static page is sleeping in economy mode.
pub fn updates_changed() {
    if is_shown() && let Some(s) = SHARED.get() {
        let w = HWND(s.main_window.load(SeqCst) as *mut _);
        unsafe { let _ = PostMessageW(Some(w), crate::MSG_UPDATE, WPARAM(0), LPARAM(0)); }
    }
}

pub fn redraw() {
    inbox(|_| {});
}

pub fn open_updates() {
    if open(Page::Settings) {
        LOADING.with(|l| {
            if let Some(l) = l.borrow_mut().as_mut() {
                l.updates = true;
            }
        });
        WIN.with(|w| {
            if let Some(win) = w.borrow_mut().as_mut() {
                win.pages.open_updates(&mut win.ui);
            }
        });
        redraw();
    }
}

pub fn open(page: Page) -> bool {
    let shown = WIN.with(|w| {
        let w = w.borrow();
        w.as_ref().map(|w| unsafe {
            let _ = ShowWindow(w.w, if IsIconic(w.w).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(w.w);
        })
    });
    if shown.is_some() {
        return true;
    }
    // Asked for again before it was ready, even right after it was closed.
    let loading = LOADING.with(|l| {
        l.borrow_mut().as_mut().map(|l| {
            (l.gone, l.page) = (false, page);
            l.w
        })
    });
    if let Some(h) = loading {
        SHOWN.store(true, SeqCst);
        INBOX.with(|i| i.borrow_mut().close = false);
        unsafe {
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetForegroundWindow(h);
        }
        return true;
    }
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: hinst.into(),
            lpszClassName: w!("AxelKeysWindow"),
            hIcon: LoadIconW(Some(hinst.into()), windows::core::PCWSTR(1 as _)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        RegisterClassW(&class);
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let mon = MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let own = SHARED.get().map_or(1.0, |s| read(&s.settings).skin.size);
        let k = dx as f32 / 96.0 * own;
        let work = mi.rcWork;
        let (ww, wh) = (work.right - work.left, work.bottom - work.top);
        let (cw, ch) = (((1080.0 * k) as i32).min(ww), ((740.0 * k) as i32).min(wh));
        let Ok(h) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("AxelKeysWindow"),
            w!("Axel Keys"),
            WS_OVERLAPPEDWINDOW,
            work.left + (ww - cw) / 2,
            work.top + (wh - ch) / 2,
            cw,
            ch,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            return false;
        };
        let on: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        // One pixel of real frame keeps the system shadow and the opening animation.
        let m = MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 };
        let _ = DwmExtendFrameIntoClientArea(h, &m);
        let _ = SetWindowPos(
            h,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        LARGE.set(false);
        let mut c = RECT::default();
        let _ = GetClientRect(h, &mut c);
        SCALE.set(scale_of(dx, own, (c.right as u32, c.bottom as u32)));
        let (eco, light) = appearance();
        INBOX.with(|i| *i.borrow_mut() = Inbox { dirty: true, last: Some(Instant::now()), ..Default::default() });
        // The window appears at once, in the colour of its background; the graphics card is made
        // ready beside it and draws over that in a moment.
        let (raw, module) = (h.0 as isize, hinst.0 as isize);
        let (cw, ch) = (c.right as u32, c.bottom as u32);
        let gfx = std::thread::spawn(move || {
            let g = Gfx::new(raw, module, cw, ch, eco);
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_NULL, WPARAM(0), LPARAM(0));
            g
        });
        LOADING.with(|l| {
            *l.borrow_mut() = Some(Loading { w: h, page, updates: false, gone: false, dpi: dx, light, eco, gfx })
        });
        SHOWN.store(true, SeqCst);
        if cfg!(debug_assertions) && std::env::var_os("AXELKEYS_BEHIND").is_some() {
            // Looked at by a test, not by a person: do not get in anybody's way.
            let _ = SetWindowPos(h, Some(HWND_BOTTOM), -9000, -9000, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            return true;
        }
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = UpdateWindow(h);
        true
    }
}

/// While the graphics card is being made ready: wait for it, then take the window into use. None
/// when there is nothing to wait for any more.
fn arrive() -> Option<Duration> {
    let ready = LOADING.with(|l| l.borrow().as_ref().map(|l| (l.gone, l.gfx.is_finished())));
    let Some((gone, ready)) = ready else { return None };
    if !gone && INBOX.with(|i| i.borrow().close) {
        close();
    }
    if !ready {
        return Some(Duration::from_millis(10));
    }
    let l = LOADING.with(|l| l.borrow_mut().take())?;
    let g = l.gfx.join().ok().flatten();
    let Some(g) = g.filter(|_| !l.gone) else {
        // Closed in the meantime, or nothing on this computer can draw.
        SHOWN.store(false, SeqCst);
        CLOSED.store(true, SeqCst);
        unsafe {
            let _ = DestroyWindow(l.w);
        }
        return None;
    };
    let mut c = RECT::default();
    unsafe {
        let _ = GetClientRect(l.w, &mut c);
    }
    let mut win = Win {
        w: l.w,
        ui: Ui::new(g, SCALE.get(), l.light, l.eco),
        pages: Pages::new(l.page),
        frame: Instant::now(),
        page: Instant::now(),
        covered: false,
        seen: 0,
        size: (c.right as u32, c.bottom as u32),
        dpi: l.dpi,
        look: None,
        meter: Meter::default(),
    };
    win.ui.g.resize(win.size.0, win.size.1);
    if l.updates {
        win.pages.open_updates(&mut win.ui);
    }
    WIN.with(|w| *w.borrow_mut() = Some(win));
    watch_live(!l.eco);
    None
}

/// The colour of the window before there is anything to draw it with.
fn blank(h: HWND) {
    let (eco, light) = appearance();
    let tones = SHARED.get().and_then(|s| {
        let s = read(&s.settings);
        backdrop::tones(s.bg_base, s.bg_silk).filter(|_| s.background != "own")
    });
    let [r, g, b] = match tones {
        Some(t) => [0, 1, 2].map(|i| t[if light > 0.5 { 2 } else { 0 }][i]),
        None => [match (light > 0.5, eco) {
            (false, false) => 0.03,
            (false, true) => 0.055,
            (true, false) => 0.9,
            (true, true) => 0.93,
        }; 3],
    }
    .map(|v| (v * 255.0).round() as u32);
    unsafe {
        let mut p = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut p);
        let brush = CreateSolidBrush(COLORREF(r | g << 8 | b << 16));
        FillRect(dc, &p.rcPaint, brush);
        let _ = DeleteObject(brush.into());
        let _ = EndPaint(h, &p);
    }
}

pub fn close() {
    // Not ready yet: hidden now, and destroyed when the graphics card lets go of it.
    let loading = LOADING.with(|l| {
        l.borrow_mut().as_mut().map(|l| {
            l.gone = true;
            l.w
        })
    });
    if let Some(h) = loading {
        SHOWN.store(false, SeqCst);
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
    let w = WIN.with(|w| w.borrow_mut().take());
    if let Some(w) = w {
        CLOSED.store(true, SeqCst);
        SHOWN.store(false, SeqCst);
        let h = w.w;
        // Frees all graphics memory: in the background only the keyboard part stays.
        drop(w);
        crate::pages::closed();
        // The caret goes with its window.
        CARET.set(0);
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    FOCUSED.store(false, SeqCst);
    crate::hotkey::record(false);
    PRACTICE.store(false, SeqCst);
    TRAINING.store(false, SeqCst);
    watch_live(false);
}

fn watch_live(watching: bool) {
    if let Some(s) = SHARED.get() {
        let mut l = lock(&s.live);
        l.watching = watching;
        if !watching {
            l.next.clear();
            l.pressed = None;
        }
    }
}

/// The theme of Windows, asked of the registry at most twice a second instead of on every frame.
fn system_light() -> bool {
    thread_local!(static SEEN: Cell<Option<(Instant, bool)>> = const { Cell::new(None) });
    match SEEN.get() {
        Some((at, light)) if at.elapsed() < Duration::from_millis(500) => light,
        _ => {
            let light = crate::system_is_light();
            SEEN.set(Some((Instant::now(), light)));
            light
        }
    }
}

fn appearance() -> (bool, f32) {
    let (eco, theme) = SHARED.get().map_or((false, Theme::Dark), |s| {
        let set = read(&s.settings);
        (set.eco, set.theme)
    });
    let light = match theme {
        Theme::Light => true,
        Theme::System => system_light(),
        _ => false,
    };
    (eco, if light { 1.0 } else { 0.0 })
}

/// Text the person copied, for Ctrl+V in a field of ours.
pub fn pasted() -> String {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    const TEXT: u32 = 13;
    unsafe {
        if OpenClipboard(None).is_err() {
            return String::new();
        }
        let text = GetClipboardData(TEXT).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(p, (GlobalSize(g) / 2).min(10_000));
            let text = String::from_utf16_lossy(v.split(|c| *c == 0).next().unwrap_or(&[]));
            let _ = GlobalUnlock(g);
            Some(text)
        });
        let _ = CloseClipboard();
        text.unwrap_or_default()
    }
}

/// Draw one frame if there is a window. Returns how long the next one may wait.
pub fn frame() -> Option<Duration> {
    if let Some(wait) = arrive() {
        return Some(wait);
    }
    let mut quit = false;
    let mut grow = None;
    let wait = WIN.with(|w| {
        let Ok(mut w) = w.try_borrow_mut() else { return Some(Duration::from_millis(10)) };
        let w = w.as_mut()?;
        unsafe {
            if IsIconic(w.w).as_bool() {
                watch_live(false);
                return Some(Duration::from_millis(400));
            }
        }
        let look = Look::now();
        let (e, size, dpi, recent, dirty, exposed) = INBOX.with(|i| {
            let mut i = i.borrow_mut();
            quit = i.close;
            let keep = Events { mouse: i.e.mouse, down: i.e.down, ..Default::default() };
            let e = std::mem::replace(&mut i.e, keep);
            (
                e,
                i.size.take(),
                i.dpi.take(),
                i.last.is_some_and(|t| t.elapsed() < Duration::from_millis(250)),
                std::mem::take(&mut i.dirty),
                std::mem::take(&mut i.exposed),
            )
        });
        if quit {
            return None;
        }
        if exposed {
            w.ui.g.expose();
        }
        let (eco, to) = appearance();
        let elapsed = w.frame.elapsed();
        // New colours or a new background: the kept picture is no longer good.
        let changed = look != w.look;
        let tick = SHARED.get().map_or(0, |s| lock(&s.live).tick);
        let dirty = dirty || changed || std::mem::replace(&mut w.seen, tick) != tick;
        let focused = FOCUSED.load(Relaxed);
        let due = w.pages.wake().is_some_and(|t| Instant::now() >= t);
        if eco && !w.pages.busy() && !w.ui.moving && w.ui.eco && to == w.ui.light && !dirty && !w.covered && elapsed < Duration::from_millis(700) {
            // Stats and system settings still refresh, but static windows need no busy frame loop.
            return Some(Duration::from_millis(200));
        }
        let still = !eco && !w.ui.eco && to == w.ui.light && !dirty && !recent && !w.covered && !w.ui.moving
            && size.is_none() && dpi.is_none() && w.pages.still() && !due && (focused || !w.pages.busy())
            && w.page.elapsed() < Duration::from_millis(950);
        if still {
            w.frame = Instant::now();
            // Only a moving background has anything new to show.
            let moves = w.ui.g.moves();
            if moves {
                w.covered = !w.ui.again(elapsed.as_secs_f32());
            }
            // A window behind other work needs no more than five pictures a second.
            let wait = Duration::from_millis(match (moves && focused, lightened()) {
                (true, false) => 33,
                (true, true) => 100,
                _ => 200,
            });
            return Some(w.pages.wake().map_or(wait, |t| wait.min(t.saturating_duration_since(Instant::now()))));
        }
        // Movement is drawn at an even pace, not as often as the screen can show it.
        if w.ui.moving || recent || w.pages.busy() {
            let pace = if eco { ECO_PACE } else { PACE };
            if let Some(early) = pace.checked_sub(w.frame.elapsed()) {
                std::thread::sleep(early);
            }
        }
        let elapsed = w.frame.elapsed();
        if w.ui.moving && !eco && !w.covered && size.is_none() && w.meter.add(elapsed) {
            SLOW.store(true, Relaxed);
        }
        w.ui.g.set_coarse(lightened());
        w.page = Instant::now();
        if eco != w.ui.eco {
            w.ui.set_eco(eco);
        }
        if changed {
            let was = w.look.as_ref().map(|l| l.skin.size);
            let now = look.as_ref().map(|l| l.skin.size);
            if let Some(l) = &look {
                l.apply(&mut w.ui);
            }
            w.look = look;
            if let (Some(was), Some(now)) = (was, now)
                && was != now
            {
                grow = Some(now / was);
            }
        }
        // A hidden keyboard does not need a prediction for every key.
        watch_live(!eco && w.pages.shows_keyboard());
        if let Some(d) = dpi {
            w.dpi = d;
        }
        if let Some(s) = size {
            w.size = s;
            w.ui.g.resize(s.0, s.1);
        }
        w.ui.scale = scale_of(w.dpi, w.ui.skin.size, w.size);
        SCALE.set(w.ui.scale);
        let dt = elapsed.as_secs_f32();
        w.frame = Instant::now();
        let k = w.ui.scale;
        w.ui.begin(w.size.0 as f32 / k, w.size.1 as f32 / k, e, dt);
        let theme = crate::ui::id("theme");
        let from = w.ui.light;
        w.ui.light = w.ui.spring_from(theme, to, 60.0, from).clamp(0.0, 1.0);
        let act = w.pages.show(&mut w.ui);
        HAND.set(w.ui.hand);
        w.covered = !w.ui.end();
        unsafe {
            match act {
                Act::None => {}
                Act::Close => quit = true,
                Act::Minimize => {
                    let _ = ShowWindow(w.w, SW_MINIMIZE);
                }
                Act::Resize => {
                    let _ = ShowWindow(w.w, if IsZoomed(w.w).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
                }
            }
        }
        if let Some((x, y, hgt)) = w.pages.caret {
            caret(w.w, Some(((x * k) as i32, (y * k) as i32, (hgt * k) as i32)));
        } else {
            caret(w.w, None);
        }
        // What the page has just changed is shown at once.
        let changed = Look::now() != w.look;
        let wait = if w.covered {
            Duration::from_millis(250)
        } else if eco {
            if w.pages.busy() || w.ui.moving { Duration::ZERO } else { Duration::from_millis(200) }
        } else if w.ui.moving || recent || changed {
            Duration::ZERO
        } else if FOCUSED.load(Relaxed) {
            // Only the slow background or a blinking cursor is moving.
            if w.ui.g.moves() || !w.pages.still() { Duration::from_millis(33) } else { Duration::from_millis(200) }
        } else if w.pages.shows_keyboard() {
            Duration::from_millis(300)
        } else {
            // Nobody looks at it: the picture stands still.
            Duration::from_millis(1000)
        };
        Some(w.pages.wake().map_or(wait, |t| wait.min(t.saturating_duration_since(Instant::now()))))
    });
    if quit {
        close();
        return None;
    }
    if let Some(k) = grow
        && let Some(h) = WIN.with(|w| w.borrow().as_ref().map(|w| w.w))
    {
        // Outside of the borrow: the window answers at once and draws itself.
        resize_by(h, k);
        redraw();
    }
    wait
}

thread_local! {
    /// The size the window was cut to by the screen, and the one it would have had: the way back
    /// from a large interface starts from there.
    static CUT: Cell<((i32, i32), (f32, f32))> = const { Cell::new(((0, 0), (0.0, 0.0))) };
}

/// The window grows or shrinks with everything in it, around its middle and within the screen.
fn resize_by(h: HWND, k: f32) {
    unsafe {
        if IsZoomed(h).as_bool() || IsIconic(h).as_bool() {
            return;
        }
        let mut r = RECT::default();
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        if GetWindowRect(h, &mut r).is_err() || !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return;
        }
        let a = mi.rcWork;
        let now = (r.right - r.left, r.bottom - r.top);
        let (cut, meant) = CUT.get();
        let from = if cut == now { meant } else { (now.0 as f32, now.1 as f32) };
        let to = (from.0 * k, from.1 * k);
        let (w, t) = ((to.0.round() as i32).min(a.right - a.left), (to.1.round() as i32).min(a.bottom - a.top));
        CUT.set(((w, t), to));
        let x = ((r.left + r.right - w) / 2).clamp(a.left, a.right - w);
        let y = ((r.top + r.bottom - t) / 2).clamp(a.top, a.bottom - t);
        let _ = SetWindowPos(h, None, x, y, w, t, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

#[derive(PartialEq, Clone, Copy)]
pub enum Act {
    None,
    Close,
    Minimize,
    /// To the whole screen and back.
    Resize,
}

/// A system text cursor, invisible, so other parts can find where the practice line ends.
fn caret(w: HWND, at: Option<(i32, i32, i32)>) {
    unsafe {
        match at {
            Some((x, y, h)) => {
                if CARET.get() != h {
                    let _ = DestroyCaret();
                    let _ = CreateCaret(w, None, 1, h);
                    CARET.set(h);
                }
                let _ = SetCaretPos(x, y);
            }
            None if CARET.get() != 0 => {
                let _ = DestroyCaret();
                CARET.set(0);
            }
            None => {}
        }
    }
}

fn inbox(f: impl FnOnce(&mut Inbox)) {
    INBOX.with(|i| {
        if let Ok(mut i) = i.try_borrow_mut() {
            i.dirty = true;
            i.last = Some(Instant::now());
            f(&mut i)
        }
    });
}

fn point(l: LPARAM) -> [f32; 2] {
    let k = SCALE.get();
    [(l.0 & 0xffff) as i16 as f32 / k, (l.0 >> 16 & 0xffff) as i16 as f32 / k]
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_NCCALCSIZE if w.0 != 0 => {
                // The whole window is ours, but a maximized one must not hang over the edges.
                if IsZoomed(h).as_bool() {
                    let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
                    let d = GetDpiForWindow(h);
                    let b = GetSystemMetricsForDpi(SM_CXFRAME, d) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d);
                    let r = &mut p.rgrc[0];
                    (r.left, r.top, r.right, r.bottom) = (r.left + b, r.top + b, r.right - b, r.bottom - b);
                }
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                let mut p = POINT { x: (l.0 & 0xffff) as i16 as i32, y: (l.0 >> 16 & 0xffff) as i16 as i32 };
                let _ = ScreenToClient(h, &mut p);
                let mut c = RECT::default();
                let _ = GetClientRect(h, &mut c);
                let k = SCALE.get();
                let b = (6.0 * k) as i32;
                let sizable = GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 && !IsZoomed(h).as_bool();
                if sizable {
                    let (lf, rt) = (p.x < b, p.x >= c.right - b);
                    let (tp, bt) = (p.y < b, p.y >= c.bottom - b);
                    let hit = match (lf, rt, tp, bt) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, ..) => HTLEFT,
                        (_, true, ..) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ => 0,
                    };
                    if hit != 0 {
                        return LRESULT(hit as isize);
                    }
                }
                let bar = p.y < (BAR * k) as i32 && p.x < c.right - (148.0 * k) as i32;
                return LRESULT(if bar { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_GETMINMAXINFO => {
                let own = SHARED.get().map_or(1.0, |s| read(&s.settings).skin.size).min(1.0);
                let k = GetDpiForWindow(h).max(96) as f32 / 96.0 * own;
                let i = &mut *(l.0 as *mut MINMAXINFO);
                if GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 {
                    i.ptMinTrackSize = POINT { x: (MIN.0 as f32 * k) as i32, y: (MIN.1 as f32 * k) as i32 };
                }
                return LRESULT(0);
            }
            WM_SIZE if w.0 as u32 != SIZE_MINIMIZED => {
                LARGE.set(w.0 as u32 == SIZE_MAXIMIZED);
                inbox(|i| i.size = Some(((l.0 & 0xffff) as u32, (l.0 >> 16 & 0xffff) as u32)));
                frame();
            }
            WM_DPICHANGED => {
                inbox(|i| i.dpi = Some((w.0 & 0xffff) as u32));
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(
                    h,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                return LRESULT(0);
            }
            // While the person drags the window Windows runs its own loop; keep drawing from a timer.
            WM_ENTERSIZEMOVE => {
                SetTimer(Some(h), 1, 10, None);
            }
            WM_EXITSIZEMOVE => {
                let _ = KillTimer(Some(h), 1);
            }
            WM_TIMER => {
                frame();
                return LRESULT(0);
            }
            WM_PAINT => {
                if LOADING.with(|l| l.try_borrow().is_ok_and(|l| l.is_some())) {
                    blank(h);
                } else {
                    let _ = ValidateRect(Some(h), None);
                }
                INBOX.with(|i| {
                    if let Ok(mut i) = i.try_borrow_mut() {
                        i.dirty = true;
                        i.exposed = true;
                    }
                });
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_MOUSEMOVE => {
                inbox(|i| i.e.mouse = point(l));
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut t);
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                inbox(|i| i.e.mouse = [-1000.0, -1000.0]);
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                SetCapture(h);
                inbox(|i| {
                    i.e.mouse = point(l);
                    (i.e.down, i.e.pressed) = (true, true);
                });
                // A quick click must not press and release within one frame.
                frame();
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                inbox(|i| {
                    i.e.mouse = point(l);
                    (i.e.down, i.e.released) = (false, true);
                });
                frame();
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => inbox(|i| i.e.down = false),
            WM_MOUSEWHEEL => {
                inbox(|i| i.e.wheel += (w.0 >> 16) as i16 as f32 / 120.0);
                return LRESULT(0);
            }
            // A new combination is being pressed in the settings. Escape and Alt+F4 work as ever.
            WM_KEYDOWN | WM_SYSKEYDOWN
                if crate::hotkey::RECORDING.load(Relaxed)
                    && w.0 != VK_ESCAPE.0 as usize
                    && !(m == WM_SYSKEYDOWN && w.0 == VK_F4.0 as usize) =>
            {
                if let Some(c) = crate::hotkey::pressed(w.0 as u16) {
                    inbox(|i| i.e.chord = Some((c.mods, c.key)));
                }
                return LRESULT(0);
            }
            WM_CHAR | WM_SYSCHAR if crate::hotkey::RECORDING.load(Relaxed) && w.0 != 27 => return LRESULT(0),
            // Alt let go on its own would otherwise start the menu we do not have.
            WM_SYSCOMMAND if w.0 as u32 & 0xfff0 == SC_KEYMENU && l.0 == 0 => return LRESULT(0),
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => {
                inbox(|i| i.e.escape = true);
                return LRESULT(0);
            }
            WM_KEYDOWN if w.0 == VK_UP.0 as usize || w.0 == VK_DOWN.0 as usize => {
                inbox(|i| i.e.arrows += if w.0 == VK_UP.0 as usize { -1 } else { 1 });
                return LRESULT(0);
            }
            // Ctrl+F, not AltGr+F.
            WM_KEYDOWN if w.0 == b'F' as usize && GetKeyState(VK_CONTROL.0 as i32) < 0 && GetKeyState(VK_MENU.0 as i32) >= 0 => {
                inbox(|i| i.e.find = true);
                return LRESULT(0);
            }
            WM_CHAR => {
                // Escape has its own message, and so has Ctrl+F; as a letter the first would begin what
                // it has just stopped.
                if let Some(c) = char::from_u32(w.0 as u32).filter(|c| *c != '\u{1b}' && *c != '\u{6}') {
                    crate::typing::stamp(c);
                    inbox(|i| i.e.chars.push(c));
                }
                return LRESULT(0);
            }
            WM_SETCURSOR if (l.0 & 0xffff) as u32 == HTCLIENT => {
                let c = if HAND.get() { IDC_HAND } else { IDC_ARROW };
                SetCursor(LoadCursorW(None, c).ok());
                return LRESULT(1);
            }
            WM_ACTIVATE => {
                FOCUSED.store(w.0 & 0xffff != 0, SeqCst);
                if w.0 & 0xffff == 0 {
                    crate::hotkey::record(false);
                }
                inbox(|_| {});
            }
            WM_CLOSE => {
                inbox(|i| i.close = true);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_always_fits_the_window() {
        assert_eq!(scale_of(96, 1.0, (1080, 740)), 1.0);
        assert_eq!(scale_of(144, 1.0, (1620, 1110)), 1.5);
        assert_eq!(scale_of(96, 1.5, (1620, 1110)), 1.5);
        // Too large for this window: only as large as fits. Smaller is always possible.
        assert_eq!(scale_of(96, 1.5, (1080, 740)), 1.2);
        assert_eq!(scale_of(96, 0.8, (768, 512)), 0.8);
        // The smallest window at the usual size stays as it was.
        assert_eq!(scale_of(96, 1.0, (960, 640)), 1.0);
        assert_eq!(scale_of(0, 1.0, (1, 1)), 1.0);
    }

    #[test]
    fn only_a_slow_computer_is_spared() {
        // Twenty late frames of a movement in a row; a fast computer with a few stalls is not slow.
        let mut m = Meter::default();
        assert!((0..19).all(|_| !m.add(Duration::from_millis(60))));
        assert!(m.add(Duration::from_millis(60)));
        let mut m = Meter::default();
        for i in 0..2000 {
            assert!(!m.add(Duration::from_millis(if i % 50 < 3 { 300 } else { 9 })));
        }
        assert!(PACE.as_secs_f64() * 120.0 > 0.999 && ECO_PACE.as_secs_f64() * 60.0 > 0.999);
    }
}
