//! Glass drawn over other programs: the suggestion bubble and the effect on a corrected word.
//!
//! The glass appearance photographs the patch of screen beneath it and bends it on the CPU.
//! Economy mode draws a solid suggestion bubble and skips correction effects.
use crate::fx::{self, Canvas, Lens, Photo, Word, glass};
use crate::probe::{self, Caret, Place};
use crate::shared::*;
use crate::store::{AcceptKey, Effect, Theme};
use crate::text::{Face, Style, Text};
use crate::toast::{self, Toast};
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const MSG_SHOW: u32 = WM_APP + 20;
static THREAD: AtomicU32 = AtomicU32::new(0);

/// Hand something to the overlay thread.
pub fn send(s: Show) {
    let t = THREAD.load(SeqCst);
    let p = Box::into_raw(Box::new(s));
    unsafe {
        if t == 0 || PostThreadMessageW(t, MSG_SHOW, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

/// Photograph a part of the screen.
fn photograph(x: i32, y: i32, w: i32, h: i32) -> Option<Photo> {
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let pic = dib(mem, w, h).and_then(|(bmp, bits)| {
            let old = SelectObject(mem, bmp.into());
            let ok = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY).is_ok();
            let src = std::slice::from_raw_parts(bits, (w * h) as usize);
            let sharp = src.iter().map(|p| [0, 8, 16].map(|s| (p >> s & 255) as f32 / 255.0)).collect();
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            ok.then_some(sharp)
        });
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        Some(Photo::new(w, h, pic?))
    }
}

unsafe fn dib(dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u32)> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let b = unsafe { CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()? };
    (!bits.is_null()).then_some((b, bits as *mut u32))
}

struct Layer {
    w: HWND,
    shown: std::cell::Cell<bool>,
    /// The bitmap the frames are handed over in, kept while something is on the screen.
    bitmap: std::cell::RefCell<Option<Bitmap>>,
    /// The canvas the frames are drawn on, kept the same way.
    canvas: std::cell::RefCell<Canvas>,
}

/// A memory picture Windows can read, made once for all frames of a size.
struct Bitmap {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}
impl Bitmap {
    fn new(screen: HDC, w: i32, h: i32) -> Option<Bitmap> {
        unsafe {
            let dc = CreateCompatibleDC(Some(screen));
            let Some((bmp, bits)) = dib(dc, w, h) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let old = SelectObject(dc, bmp.into());
            Some(Bitmap { dc, bmp, old, bits, w, h })
        }
    }
    fn fill(&self, c: &Canvas) {
        unsafe { c.write(std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)) }
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Layer {
    unsafe fn new() -> Layer {
        unsafe {
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let h = GetModuleHandleW(None).unwrap_or_default();
            let w = CreateWindowExW(
                style,
                w!("AxelKeysGlass"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(h.into()),
                None,
            );
            Layer {
                w: w.unwrap_or_default(),
                shown: Default::default(),
                bitmap: Default::default(),
                canvas: std::cell::RefCell::new(Canvas::new(0, 0)),
            }
        }
    }
    /// Draw a frame of this size and show it at this place.
    fn draw(&self, x: i32, y: i32, w: i32, h: i32, f: impl FnOnce(&mut Canvas)) {
        let mut c = self.canvas.borrow_mut();
        c.clear(w, h);
        f(&mut c);
        self.put(x, y, &c);
    }
    fn put(&self, x: i32, y: i32, c: &Canvas) {
        unsafe {
            let screen = GetDC(None);
            let mut kept = self.bitmap.borrow_mut();
            if kept.as_ref().is_none_or(|b| (b.w, b.h) != (c.w, c.h)) {
                *kept = Bitmap::new(screen, c.w, c.h);
            }
            if let Some(b) = kept.as_ref() {
                b.fill(c);
                let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
                let (at, size, zero) = (POINT { x, y }, SIZE { cx: c.w, cy: c.h }, POINT::default());
                let _ = UpdateLayeredWindow(
                    self.w,
                    Some(screen),
                    Some(&at),
                    Some(&size),
                    Some(b.dc),
                    Some(&zero),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                if !self.shown.replace(true) {
                    // Above other always-on-top windows too, not only above ordinary ones.
                    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
                    let _ = SetWindowPos(self.w, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
                }
            }
            ReleaseDC(None, screen);
        }
    }
    /// Do something while pictures of the screen leave this window out; the person goes on seeing it.
    /// Nothing on systems that cannot do that (before Windows 10 2004).
    fn unseen<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        unsafe {
            SetWindowDisplayAffinity(self.w, WDA_EXCLUDEFROMCAPTURE).ok()?;
            let _ = DwmFlush();
            let out = f();
            let _ = SetWindowDisplayAffinity(self.w, WDA_NONE);
            Some(out)
        }
    }
    fn hide(&self) {
        self.shown.set(false);
        // Nothing is kept while nothing is shown: the memory in the background stays as it was.
        *self.bitmap.borrow_mut() = None;
        *self.canvas.borrow_mut() = Canvas::new(0, 0);
        unsafe {
            let _ = ShowWindow(self.w, SW_HIDE);
        }
    }
}

struct Bubble {
    key: &'static str,
    rest: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    pad: i32,
    photo: Option<Photo>,
    since: Instant,
    settled: bool,
    /// Where the text cursor was, and how often it has been looked at again.
    caret: RECT,
    looks: usize,
}

/// A program may still be drawing the last letters when the bubble comes, and then tells an old place
/// of its cursor. Milliseconds after which the place is checked once more.
const LOOKS: [u64; 3] = [50, 120, 260];

struct Flash {
    at: Instant,
    now: String,
    after: usize,
    ready: Option<FlashOn>,
    /// The field was photographed for a program without a cursor; once is enough.
    searched: bool,
}
struct FlashOn {
    word: Word,
    x: i32,
    y: i32,
    photo: Photo,
    since: Instant,
    /// Where it was found: the program told the place of the word, or the picture did.
    told: Option<RECT>,
    caret: Option<RECT>,
    keys: u32,
    looked: Instant,
    /// Found in the field itself: nothing tells where it goes, and it stays where it was.
    still: bool,
}

impl FlashOn {
    /// After more keys the line may have wrapped, scrolled or been sent. Follow the word, and
    /// return false when it is not there any more.
    fn follow(&mut self, now: &str, caret: &Caret) -> bool {
        let keys = crate::input::KEYS.load(Relaxed);
        // Words typed after it do not move it, and a message sent takes the effect with `Gone`.
        if self.still || keys == self.keys || self.looked.elapsed() < Duration::from_millis(50) {
            return true;
        }
        (self.keys, self.looked) = (keys, Instant::now());
        if let Some(was) = self.told {
            let Place::At(r) = caret.word(now) else { return false };
            let (dx, dy) = (r.left - was.left, r.top - was.top);
            // The letters are photographed: they can be moved, but not grown or cut.
            if (r.right - r.left - (was.right - was.left)).abs() > 3 || (r.bottom - r.top - (was.bottom - was.top)).abs() > 3 {
                return false;
            }
            (self.x, self.y, self.told) = (self.x + dx, self.y + dy, Some(r));
            return true;
        }
        let (Some(was), Some(r)) = (self.caret, caret.find()) else { return false };
        self.caret = Some(r);
        // On the same line the cursor goes on; if it stands still the text itself has scrolled.
        (r.top - was.top).abs() <= 3 && (r.right - was.right).abs() >= 2
    }
}

unsafe extern "system" fn plain(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(w, m, a, b) }
}

pub fn run() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let class = WNDCLASSW {
            lpfnWndProc: Some(plain),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: w!("AxelKeysGlass"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let (tip, fx) = (Layer::new(), Layer::new());
        let note = Layer::new();
        let mut toast: Option<Toast> = None;
        let caret = Caret::new();
        let mut text = Text::default();
        let mut bubble: Option<Bubble> = None;
        let mut flash: Option<Flash> = None;
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), SeqCst);
        loop {
            let moving = flash.is_some()
                || bubble.as_ref().is_some_and(|b| !b.settled || b.looks < LOOKS.len())
                || toast.as_ref().is_some_and(Toast::moving);
            let got = if moving {
                PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool()
            } else if let Some(t) = &toast {
                // It stands still: sleep until it is time to go, or until called.
                MsgWaitForMultipleObjectsEx(None, t.rest(), QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool()
            } else {
                // Nothing to animate: sleep until called.
                let r = GetMessageW(&mut m, None, 0, 0);
                if r.0 <= 0 {
                    return;
                }
                true
            };
            if got {
                if m.message == WM_QUIT {
                    return;
                }
                if m.message == MSG_SHOW {
                    match *Box::from_raw(m.lParam.0 as *mut Show) {
                        Show::Suggest { rest, version } => {
                            if hushed() || !shared().gate.open() || shared().gate.address.load(SeqCst)
                                || lock(&shared().suggestion).as_ref().is_none_or(|s| s.version != version) {
                                continue;
                            }
                            bubble = None;
                            tip.hide();
                            if let Some(r) = calm(&caret) {
                                let b = make_bubble(&mut text, rest, r);
                                let mut g = lock(&shared().suggestion);
                                if let Some(g) = g.as_mut().filter(|g| g.version == version) {
                                    g.shown = true;
                                    bubble = Some(b);
                                }
                            }
                        }
                        Show::Hide => {
                            bubble = None;
                            tip.hide();
                        }
                        Show::Fixed { now, after } => {
                            let set = read(&shared().settings).clone();
                            if set.sound {
                                crate::sound::play();
                            }
                            fx.hide();
                            // Of `, что` only the word lights up; a word taken away leaves nothing to light.
                            let now = now.trim().trim_start_matches([',', ' ']).to_string();
                            let drawn = !set.eco && set.effect != Effect::Off && !now.is_empty() && !hushed();
                            flash = drawn.then(|| Flash { at: Instant::now(), now, after, ready: None, searched: false });
                        }
                        Show::Gone => {
                            if flash.take().is_some() {
                                fx.hide();
                            }
                        }
                        Show::Undone => {
                            flash = None;
                            fx.hide();
                        }
                        Show::Switched(on) => {
                            toast = if hushed() {
                                note.hide();
                                None
                            } else {
                                announce(&mut text, &note, toast.take(), on)
                            }
                        }
                    }
                } else {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                continue;
            }
            if let Some(b) = &mut bubble {
                if LOOKS.get(b.looks).is_some_and(|ms| b.since.elapsed() > Duration::from_millis(*ms)) {
                    b.looks += 1;
                    let r = caret.find().unwrap_or(b.caret);
                    // The place is judged by what is on the screen under the bubble, not by the word
                    // of the program alone: some tell the old place of their cursor for good.
                    if let Some(new) = tip.unseen(|| make_bubble(&mut text, b.rest.clone(), r))
                        && ((new.x - b.x).abs() > 2 || (new.y - b.y).abs() > 2)
                    {
                        *b = Bubble { since: b.since, looks: b.looks, ..new };
                    }
                }
                if !b.settled {
                    draw_bubble(&mut text, &tip, b);
                }
            }
            if let Some(t) = &mut toast {
                if t.age() >= toast::LIFE {
                    toast = None;
                    note.hide();
                } else if t.moving() || !t.drawn {
                    draw_toast(&mut text, &note, t);
                }
            }
            if flash.is_some() && read(&shared().settings).eco {
                flash = None;
                fx.hide();
            }
            if let Some(f) = &mut flash {
                // The program needs a moment to redraw its text before we photograph it.
                if f.ready.is_none() && f.at.elapsed() > Duration::from_millis(32) {
                    // A slow one gets more looks; after that the moment has passed.
                    let last = f.at.elapsed() > Duration::from_millis(160);
                    f.ready = match caret.word(&f.now) {
                        Place::At(r) => flash_at(r).map(|o| FlashOn { told: Some(r), ..o }),
                        Place::NotYet if !last => None,
                        // Without words from the program its picture must be fresh for sure.
                        Place::Unknown if f.at.elapsed() < Duration::from_millis(60) => None,
                        _ => match caret.find() {
                            Some(r) => seek(&mut text, f, r),
                            // No cursor is told (Discord): the word is looked for in the field.
                            None if !std::mem::replace(&mut f.searched, true) => {
                                caret.field(&f.now).and_then(|(r, sure)| seek_field(&mut text, f, r, sure))
                            }
                            None => None,
                        },
                    };
                    if f.ready.is_none() && last {
                        flash = None;
                        continue;
                    }
                }
                let there = f.ready.as_mut().is_none_or(|o| o.follow(&f.now, &caret));
                if !there || f.ready.is_some() && !draw_flash(&fx, f) {
                    flash = None;
                    fx.hide();
                }
            }
            let busy = flash.is_some()
                || bubble.as_ref().is_some_and(|b| !b.settled || b.looks < LOOKS.len())
                || toast.as_ref().is_some_and(Toast::moving);
            if busy && DwmFlush().is_err() {
                std::thread::sleep(Duration::from_millis(12));
            }
        }
    }
}

/// A game is in front and the person has not asked for drawings over games: nothing is shown and
/// no picture of the screen is taken.
fn hushed() -> bool {
    probe::in_game() && !read(&shared().settings).game_overlay
}

fn light_theme() -> bool {
    match read(&shared().settings).theme {
        Theme::Dark => false,
        Theme::Light => true,
        Theme::System => crate::system_is_light(),
    }
}

/// The screen the person is working on: of the window in front, or else of the mouse.
fn their_screen() -> (RECT, f32) {
    unsafe {
        let w = GetForegroundWindow();
        let mut class = [0u16; 64];
        let n = GetClassNameW(w, &mut class) as usize;
        let taskbar = String::from_utf16_lossy(&class[..n]).ends_with("TrayWnd");
        let screen = if !w.is_invalid() && IsWindowVisible(w).as_bool() && !taskbar {
            MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST)
        } else {
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST)
        };
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(screen, &mut m);
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (m.rcWork, x.max(96) as f32 / 96.0)
    }
}

/// The bubble about the switch, at the bottom middle just above the taskbar.
fn announce(t: &mut Text, layer: &Layer, was: Option<Toast>, on: bool) -> Option<Toast> {
    let eco = read(&shared().settings).eco;
    let (work, k) = their_screen();
    let (w, h) = toast::size(t, k);
    let (x, y) = ((work.left + work.right - w) / 2, work.bottom - h - (4.0 * k) as i32);
    // Switched again while it is up: the same bubble says the new thing.
    let mut b = match was.filter(|b| (b.x, b.y, b.w, b.h) == (x, y, w, h) && b.still == eco) {
        Some(mut b) => {
            if eco {
                b.since = Instant::now();
            } else {
                b.here();
            }
            b
        }
        None => {
            layer.hide();
            unsafe {
                let _ = DwmFlush();
            }
            // No picture of the screen in economy mode; a solid bubble also covers a failed one.
            let photo = if eco { None } else { photograph(x, y, w, h) };
            Toast { on, x, y, w, h, scale: k, photo, since: Instant::now(), still: eco, drawn: false }
        }
    };
    (b.on, b.drawn) = (on, false);
    Some(b)
}

fn draw_toast(t: &mut Text, layer: &Layer, b: &mut Toast) {
    let accent = read(&shared().settings).accent;
    let moving = b.moving();
    let c = toast::draw(t, b, b.age(), light_theme(), accent);
    layer.put(b.x, b.y, &c);
    b.drawn = !moving;
}

fn make_bubble(t: &mut Text, rest: String, r: RECT) -> Bubble {
    let (accept, eco) = {
        let s = read(&shared().settings);
        (s.accept, s.eco)
    };
    let key = match accept {
        AcceptKey::Tab => "Tab",
        AcceptKey::Right => "→",
        AcceptKey::RightAlt => "RAlt",
    };
    place_bubble(t, rest, r, key, eco)
}

fn place_bubble(t: &mut Text, rest: String, r: RECT, key: &'static str, eco: bool) -> Bubble {
    let line = (r.bottom - r.top).clamp(14, 60) as f32;
    let st = bubble_style(line);
    let tw = t.width(rest.trim_start(), st);
    let tab = t.width(key, tab_style(line));
    let pad = 6;
    let h = (line * 1.22).round() as i32 + pad * 2;
    let w = (tw + tab + line * 1.45).round() as i32 + pad * 2;
    let (x, mut y) = (r.right + 5 - pad, (r.top + r.bottom) / 2 - h / 2);
    let mut photo = photograph(x, y, w, h);
    // Letters right of the cursor stay readable: the bubble goes under the line, or over it when
    // there is no room below.
    if photo.as_ref().is_some_and(|p| written(p, pad)) {
        let below = r.bottom + 3 - pad / 2;
        y = if below + h < bottom_of_screen(r) { below } else { r.top - h - 3 + pad / 2 };
        photo = photograph(x, y, w, h);
    }
    // No blur in economy mode. A solid bubble also covers capture failure.
    let photo = photo.filter(|_| !eco);
    Bubble { key, rest, x, y, w, h, pad, photo, since: Instant::now(), settled: false, caret: r, looks: 0 }
}

/// The place of the text cursor once the program has finished drawing: right after a correction or
/// an accepted suggestion the letters come to the screen a little later than to us.
fn calm(caret: &Caret) -> Option<RECT> {
    let mut last: Option<(RECT, Photo)> = None;
    for _ in 0..5 {
        let r = caret.find()?;
        let line = (r.bottom - r.top).clamp(14, 60);
        let now = photograph(r.left - line * 3, r.top, line * 8, line)?;
        if let Some((was, old)) = &last {
            // A blinking cursor changes about one part in a hundred.
            let other = now.sharp.iter().zip(&old.sharp).filter(|(a, b)| (a[1] - b[1]).abs() > 0.1).count();
            if (was.left, was.top) == (r.left, r.top) && other * 40 < now.sharp.len() {
                return Some(r);
            }
        }
        last = Some((r, now));
        std::thread::sleep(Duration::from_millis(16));
    }
    last.map(|l| l.0)
}

/// Is there something like text on this piece of screen?
fn written(p: &Photo, pad: i32) -> bool {
    let light = |c: &[f32; 3]| c[0] * 0.1 + c[1] * 0.6 + c[2] * 0.3;
    // The first few columns may show the text cursor itself.
    let (left, top) = ((pad + 4).min(p.w - 1), p.h / 5);
    let inside = || (top..p.h - top).flat_map(move |y| (left..p.w).map(move |x| (y * p.w + x) as usize));
    let mut steps = [0u32; 32];
    inside().for_each(|i| steps[(light(&p.sharp[i]) * 31.0) as usize & 31] += 1);
    let paper = (0..32).max_by_key(|&i| steps[i]).unwrap_or(0) as f32 / 31.0;
    let (mut ink, mut all) = (0, 0);
    inside().for_each(|i| {
        all += 1;
        ink += ((light(&p.sharp[i]) - paper).abs() > 0.25) as u32;
    });
    // A lone line or edge is less than this, a few letters are more.
    ink * 50 > all
}

fn bottom_of_screen(r: RECT) -> i32 {
    unsafe {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let at = MonitorFromPoint(POINT { x: r.left, y: r.top }, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(at, &mut m).as_bool() { m.rcMonitor.bottom } else { i32::MAX }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_word_is_found_in_a_field_or_left_alone() {
        let mut t = Text::default();
        let field = |lines: &[&str]| {
            let mut t = Text::default();
            let st = Style { face: Face::Text, px: 16.0, weight: 400.0 };
            let mut c = Canvas::new(600, 24 + 22 * lines.len() as i32);
            c.px.fill([0.22, 0.22, 0.22, 1.0]);
            for (i, line) in lines.iter().enumerate() {
                c.text(&mut t, line, st, 14.0, 28.0 + 22.0 * i as f32, [0.86; 3], 1.0);
            }
            Photo::new(c.w, c.h, c.px.iter().map(|p| [p[0], p[1], p[2]]).collect())
        };
        let one = field(&["ну и как твои дела "]);
        let (a, b, _, h) = in_field(&mut t, &one, "дела", false, 1.0).expect("found");
        assert!(b - a > 20.0 && b - a < 50.0 && (19.0..30.0).contains(&h), "{a}..{b} {h}");
        // A word that is not what ends the line: nothing is lit.
        assert!(in_field(&mut t, &one, "достопримечательность", true, 1.0).is_none());
        // Several lines only with the program's word for it.
        let two = field(&["первая строка", "и как дела "]);
        assert!(in_field(&mut t, &two, "дела", false, 1.0).is_none());
        assert!(in_field(&mut t, &two, "дела", true, 1.0).is_some());
        assert!(in_field(&mut t, &field(&[""]), "дела", true, 1.0).is_none());
    }

    /// Time of handing a frame of the bubble or of an effect to Windows, with a bitmap made anew
    /// and with a kept one; nothing is shown. `cargo test -- --ignored --nocapture handing`
    #[test]
    #[ignore = "a measurement"]
    fn handing_over_a_frame() {
        let c = Canvas::new(260, 90);
        unsafe {
            let screen = GetDC(None);
            let time = |f: &dyn Fn()| {
                (0..5)
                    .map(|_| {
                        let start = Instant::now();
                        (0..200).for_each(|_| f());
                        start.elapsed().as_secs_f64() * 1000.0 / 200.0
                    })
                    .fold(f64::MAX, f64::min)
            };
            let anew = time(&|| {
                let mut fresh = Canvas::new(c.w, c.h);
                fresh.px[0] = [1.0; 4];
                Bitmap::new(screen, c.w, c.h).unwrap().fill(std::hint::black_box(&fresh));
            });
            let bitmap = Bitmap::new(screen, c.w, c.h).unwrap();
            let canvas = std::cell::RefCell::new(Canvas::new(c.w, c.h));
            let kept = time(&|| {
                let mut used = canvas.borrow_mut();
                used.clear(c.w, c.h);
                used.px[0] = [1.0; 4];
                bitmap.fill(std::hint::black_box(&used));
            });
            println!("anew {anew:.3} ms, kept {kept:.3} ms");
            ReleaseDC(None, screen);
        }
    }

    #[test]
    fn letters_under_the_bubble_are_noticed() {
        let paper = |v: f32| Photo::new(120, 36, vec![[v; 3]; 120 * 36]);
        assert!(!written(&paper(0.1), 6) && !written(&paper(0.95), 6));
        for (back, ink) in [(0.12, [0.95; 3]), (0.98, [0.1; 3])] {
            let mut c = Canvas::new(120, 36);
            c.px.fill([back, back, back, 1.0]);
            c.text(&mut Text::default(), "ивет", bubble_style(24.0), 30.0, 25.0, ink, 1.0);
            let p = Photo::new(120, 36, c.px.iter().map(|p| [p[0], p[1], p[2]]).collect());
            assert!(written(&p, 6));
        }
        // The cursor alone is no text.
        let mut v = vec![[0.1; 3]; 120 * 36];
        (0..36).for_each(|y| v[y * 120 + 7] = [1.0; 3]);
        assert!(!written(&Photo::new(120, 36, v), 6));
    }

    /// Shows two small windows in a corner for a moment, without taking the focus: a line of text
    /// and a bubble over it. `cargo test -- --ignored under_the_line`
    #[test]
    #[ignore = "draws on the screen"]
    fn a_bubble_over_text_goes_under_the_line() {
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(plain),
                hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
                lpszClassName: w!("AxelKeysGlass"),
                ..Default::default()
            };
            RegisterClassW(&class);
        }
        let (page, tip) = unsafe { (Layer::new(), Layer::new()) };
        let mut t = Text::default();
        let mut line = |words: &str| {
            let mut c = Canvas::new(420, 120);
            c.px.fill([0.12, 0.12, 0.12, 1.0]);
            c.text(&mut t, words, bubble_style(24.0), 20.0, 44.0, [0.95; 3], 1.0);
            page.put(40, 40, &c);
            unsafe {
                let _ = DwmFlush();
                let _ = DwmFlush();
            }
        };
        // The program tells that its cursor is still after the second letter.
        let caret = RECT { left: 85, top: 64, right: 86, bottom: 90 };
        let mut own = Text::default();
        let mut make = |r| place_bubble(&mut own, "как дела".into(), r, "Tab", false);
        line("Пр");
        let early = make(caret);
        assert!((early.y + early.h / 2 - 77).abs() < 3, "beside the text while there is room");
        tip.put(early.x, early.y, &{
            let mut c = Canvas::new(early.w, early.h);
            c.px.fill([0.0, 0.0, 0.0, 1.0]);
            c
        });
        // The rest of the word arrives under the bubble, and only a picture without it can tell.
        line("Привет, друзья");
        assert!(written(&photograph(early.x, early.y, early.w, early.h).unwrap(), early.pad) == false, "covered by the bubble");
        let late = tip.unseen(|| make(caret)).expect("Windows 10 2004 or newer");
        assert!(late.y > caret.bottom - 6, "{} is not under the line", late.y);
        tip.hide();
        page.hide();
    }
}
fn bubble_style(line: f32) -> Style {
    Style { face: Face::Text, px: (line * 0.78).clamp(12.0, 40.0), weight: 450.0 }
}
fn tab_style(line: f32) -> Style {
    Style { face: Face::Text, px: (line * 0.5).clamp(9.0, 22.0), weight: 600.0 }
}

/// A spring that overshoots a little and settles.
fn spring(t: f32) -> f32 {
    1.0 - (-9.0 * t).exp() * (11.0 * t).cos()
}

fn draw_bubble(t: &mut Text, layer: &Layer, b: &mut Bubble) {
    layer.draw(b.x, b.y, b.w, b.h, |c| paint_bubble(t, c, b));
}

fn paint_bubble(t: &mut Text, c: &mut Canvas, b: &mut Bubble) {
    let (hw, hh) = ((b.w - b.pad * 2) as f32 / 2.0, (b.h - b.pad * 2) as f32 / 2.0);
    let light = light_theme();
    let (ink, tint) = if light { ([0.05; 3], [1.0; 3]) } else { ([0.97; 3], [0.04; 3]) };
    let (eco, speed) = {
        let set = read(&shared().settings);
        (set.eco, set.effect_speed.clamp(0.5, 5.0))
    };
    let fade = if let Some(photo) = b.photo.as_ref().filter(|_| !eco) {
        let s = b.since.elapsed().as_secs_f32() * speed;
        b.settled = s > 0.6;
        let k = if b.settled { 1.0 } else { spring(s * 1.3) };
        let fade = (s * 11.0).min(1.0);
        let hw_now = hw * (0.82 + 0.18 * k);
        glass(
            c,
            photo,
            &Lens {
                cx: b.pad as f32 + hw_now,
                cy: b.h as f32 / 2.0,
                hw: hw_now,
                hh: hh * (0.9 + 0.1 * k),
                r: hh,
                bend: 9.0,
                split: 0.0,
                zoom: 1.0,
                soft: 1.0,
                tint,
                tint_a: if light { 0.72 } else { 0.88 },
                rim: 1.0,
                alpha: fade,
            },
        );
        fade
    } else {
        b.settled = true;
        let fill = if light { [0.91; 3] } else { [0.10; 3] };
        let (cx, cy) = (b.w as f32 * 0.5, b.h as f32 * 0.5);
        for y in b.pad..(b.h - b.pad) {
            let dy = y as f32 + 0.5 - cy;
            let half = hw - hh + (hh * hh - dy * dy).max(0.0).sqrt();
            for x in b.pad..(b.w - b.pad) {
                let a = (half - (x as f32 + 0.5 - cx).abs() + 0.5).clamp(0.0, 1.0);
                c.over(x, y, fill, a);
            }
        }
        1.0
    };
    let line = hh * 2.0 / 1.22;
    let st = bubble_style(line);
    let x = b.pad as f32 + line * 0.42;
    let base = b.h as f32 / 2.0 + st.px * 0.35;
    let shown = b.rest.trim_start();
    c.text(t, shown, st, x, base, ink, fade * 0.95);
    let w = t.width(shown, st);
    let ts = tab_style(line);
    c.text(t, b.key, ts, x + w + line * 0.5, b.h as f32 / 2.0 + ts.px * 0.36, ink, fade * 0.5);
}

/// Find the corrected word left of the cursor. The picture itself tells where the letters are:
/// every program has its own font and spacing.
fn seek(t: &mut Text, f: &Flash, caret: RECT) -> Option<FlashOn> {
    let line = (caret.bottom - caret.top) as f32;
    // Fonts differ by a sixth or so; this is only the starting guess.
    let st = Style { face: Face::Text, px: line * 0.80, weight: 400.0 };
    let guess = t.width(&f.now, st).max(line * 0.2);
    let tail = line * 0.28 * f.after as f32;
    let room = (guess * 1.7 + line * 2.0) as i32;
    let strip = photograph(caret.left - room, caret.top, room, line as i32)?;
    let end = (room - 1) as f32;
    let found = fx::find(&strip, 0.0, line, end, end - tail, guess, f.now.matches(' ').count());
    if cfg!(debug_assertions) {
        eprintln!("word {:?} guess {guess:.0} found {found:?} in {room}", f.now);
    }
    // Nothing that looks like a word, for example after a jump to the next line.
    let (a, b) = found?;
    let left = caret.left - room;
    flash_at(RECT { left: left + a as i32, right: left + b as i32, ..caret }).map(|o| FlashOn { caret: Some(caret), ..o })
}

/// Find the corrected word at the end of the last line of the focused field. Better nothing than
/// light in a wrong place: the word has to end where the text ends and be about as wide as it
/// should, and without the program's word for it (`sure`) the field may hold one line only.
fn seek_field(t: &mut Text, f: &Flash, field: RECT, sure: bool) -> Option<FlashOn> {
    let photo = photograph(field.left, field.top, field.right - field.left, field.bottom - field.top)?;
    let (a, b, top, h) = in_field(t, &photo, &f.now, sure, their_screen().1)?;
    let at = RECT {
        left: field.left + a as i32,
        top: field.top + top as i32,
        right: field.left + b as i32,
        bottom: field.top + (top + h) as i32,
    };
    flash_at(at).map(|o| FlashOn { still: true, ..o })
}

/// Left and right end, top and height of the word on the picture of a field; `k` is the scale of
/// the screen.
fn in_field(t: &mut Text, photo: &Photo, now: &str, sure: bool, k: f32) -> Option<(f32, f32, f32, f32)> {
    let line = fx::last_line(photo)?;
    if !sure && line.lines != 1 {
        return None;
    }
    // The line of a chat is at least this high, also when a word has no tall or hanging letters.
    let h = ((line.bottom - line.top) as f32 * 1.25).max(19.0 * k);
    let y = ((line.top + line.bottom) as f32 / 2.0 - h / 2.0).max(0.0);
    let guess = t.width(now, Style { face: Face::Text, px: h * 0.80, weight: 400.0 });
    let right = line.right as f32;
    let (a, b) = fx::find(photo, y, h, right + 1.0, right, guess, now.matches(' ').count())?;
    ((right - b).abs() < h * 0.45 && (0.8..1.25).contains(&((b - a) / guess))).then_some((a, b, y, h))
}

fn flash_at(r: RECT) -> Option<FlashOn> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let m = (h as f32 * 1.1) as i32;
    let (x, y) = (r.left - m, r.top - m);
    let photo = photograph(x, y, w + m * 2, h + m * 2)?;
    let word = Word::new(&photo, m as f32, m as f32, w as f32, h as f32);
    let (since, looked) = (Instant::now(), Instant::now());
    let keys = crate::input::KEYS.load(Relaxed);
    Some(FlashOn { word, x, y, photo, since, told: None, caret: None, keys, looked, still: false })
}

/// False when the effect is over.
fn draw_flash(layer: &Layer, f: &Flash) -> bool {
    let Some(o) = &f.ready else { return false };
    let (effect, speed, look) = {
        let s = read(&shared().settings);
        (s.effect, s.effect_speed, fx::Look::new(&s))
    };
    let s = o.since.elapsed().as_secs_f32() * speed.clamp(0.3, 5.0) / fx::length(effect);
    if s >= 1.0 || effect == Effect::Off {
        return false;
    }
    layer.draw(o.x, o.y, o.photo.w, o.photo.h, |c| fx::draw(effect, c, &o.photo, &o.word, s, &look));
    true
}
