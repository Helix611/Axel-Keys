//! The window of the setup: what the program does, the start with Windows and one button. The
//! glass, the letters and the controls are the program's own.
use crate::gfx::Gfx;
use crate::install;
use crate::tr;
use crate::ui::{Events, L, Rect, Ui, id, rect};
use std::cell::{Cell, RefCell};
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

const SIZE: (f32, f32) = (760.0, 520.0);
const BAR: f32 = 44.0;

#[derive(Clone, Copy, PartialEq)]
enum Act {
    None,
    Close,
    Minimize,
}

#[derive(Default)]
struct Inbox {
    e: Events,
    size: Option<(u32, u32)>,
    dpi: Option<u32>,
    close: bool,
    exposed: bool,
    last: Option<Instant>,
}

thread_local! {
    static INBOX: RefCell<Inbox> = RefCell::default();
    static HAND: Cell<bool> = const { Cell::new(false) };
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
}

/// Text for Ctrl+V in a field: the setup has no fields.
pub fn pasted() -> String {
    String::new()
}
/// Nothing but the window itself changes what it shows.
pub fn updates_changed() {}

struct Page {
    autostart: bool,
    started: Option<Instant>,
    /// The installed program has been told to open.
    launched: bool,
}

impl Page {
    fn new() -> Self {
        // An update keeps the choice that was made before.
        Self { autostart: !install::installed() || install::autostart(), started: None, launched: false }
    }

    fn start(&mut self) {
        self.started = Some(Instant::now());
        install::install_in_background(self.autostart);
    }

    fn show(&mut self, ui: &mut Ui) -> Act {
        let mut act = window_buttons(ui);
        if ui.e.escape && self.started.is_none() {
            act = Act::Close;
        }
        let k = ui.spring_from(id("in"), 1.0, 90.0, 0.0);
        ui.alpha = k.clamp(0.0, 1.0);
        let r = rect(48.0, 56.0 + (1.0 - k) * 30.0, ui.w - 96.0, ui.h - 104.0);
        ui.pane(r, 34.0);
        logo(ui, rect(r.x + 44.0, r.y + 42.0, 64.0, 64.0));
        ui.text(L::Ink, "Axel Keys", r.x + 128.0, r.y + 76.0, 34.0, 680.0, 1.0);
        ui.text(
            L::Ink,
            tr("Исправляет опечатки и дописывает слова", "Fixes typos and finishes words"),
            r.x + 129.0,
            r.y + 102.0,
            14.5,
            450.0,
            0.72,
        );
        let lines = [
            tr("Русский и английский, в любых программах", "Russian and English, in any program"),
            tr("Подсказки можно дообучать на этом компьютере", "Suggestions can be trained on this computer"),
            tr("Молчит в играх и в полях паролей. Обновляется сама", "Silent in games and password fields. Updates itself"),
        ];
        for (i, l) in lines.iter().enumerate() {
            let y = r.y + 156.0 + i as f32 * 32.0;
            let c = ui.ink(0.9);
            ui.icon(L::Ink, '\u{E73E}', r.x + 54.0, y - 5.0, 14.0, c);
            ui.text(L::Ink, l, r.x + 76.0, y, 14.5, 480.0, 0.92);
        }
        let y = r.bottom() - 56.0;
        match install::progress() {
            install::Progress::Idle => {
                ui.toggle(id("auto"), r.x + 44.0, y, &mut self.autostart);
                ui.text(
                    L::Ink,
                    tr("Запускать вместе с Windows", "Start with Windows"),
                    r.x + 102.0,
                    y + 5.0,
                    14.0,
                    500.0,
                    0.92,
                );
                let label = if install::installed() { tr("Обновить", "Update") } else { tr("Установить", "Install") };
                let w = ui.button_width(label);
                if ui.button(id("go"), r.right() - 44.0 - w, y, label, true) {
                    self.start();
                }
            }
            install::Progress::Failed(why) => {
                ui.paragraph(
                    &format!("{} {why}", tr("Не удалось установить:", "Could not install:")),
                    r.x + 44.0,
                    y - 6.0,
                    r.w - 260.0,
                    13.5,
                    500.0,
                    0.95,
                );
                let label = tr("Повторить", "Try again");
                let w = ui.button_width(label);
                if ui.button(id("again"), r.right() - 44.0 - w, y, label, true) {
                    self.start();
                }
            }
            p => {
                let done = p == install::Progress::Done;
                let v = ui.spring_from(id("bar"), if done { 1.0 } else { 0.7 }, if done { 120.0 } else { 14.0 }, 0.0);
                let bar = rect(r.x + 44.0, y + 8.0, r.w - 88.0, 8.0);
                let c = ui.ink(0.14);
                ui.fill(L::Ink, bar, 4.0, c);
                let c = ui.ink(1.0);
                ui.fill(L::Ink, rect(bar.x, bar.y, bar.w * v.clamp(0.02, 1.0), 8.0), 4.0, c);
                ui.drop(L::Lens, rect(bar.x + bar.w * v.clamp(0.0, 1.0) - 18.0, bar.y - 6.0, 36.0, 20.0), 1.2);
                let t = if done { tr("Готово, запускаю", "Done, starting") } else { tr("Устанавливаю", "Installing") };
                ui.text(L::Ink, t, r.x + 44.0, y - 8.0, 14.0, 560.0, 1.0);
                ui.moving = true;
                if done && v > 0.985 && self.started.is_none_or(|t| t.elapsed() > Duration::from_millis(1300)) {
                    install::start(Some("--open"));
                    (self.launched, act) = (true, Act::Close);
                }
            }
        }
        act
    }
}

/// Close and minimize: the setup has one size only.
fn window_buttons(ui: &mut Ui) -> Act {
    let mut act = Act::None;
    let buttons = [('\u{E8BB}', Act::Close), ('\u{E921}', Act::Minimize)];
    for (i, (icon, a)) in buttons.into_iter().enumerate() {
        let r = rect(ui.w - 46.0 - i as f32 * 44.0, 6.0, 38.0, 32.0);
        let key = id(("window", i));
        let (_, click) = ui.press(key, r);
        let o = ui.spring(key, if ui.hover(r) { 1.0 } else { 0.0 }, crate::ui::QUICK).clamp(0.0, 1.0);
        if o > 0.01 {
            ui.alpha = o;
            ui.drop(L::Lens, r, 0.8);
            ui.alpha = 1.0;
        }
        let c = ui.ink(0.65 + 0.35 * o);
        ui.icon(L::Top, icon, r.x + r.w / 2.0, r.y + r.h / 2.0, 10.0, c);
        if click {
            act = a;
        }
    }
    act
}

/// The key cap from the program's icon.
fn logo(ui: &mut Ui, r: Rect) {
    let k = r.w / 34.0;
    let (a, b) = (ui.ink(1.0), ui.ink(0.82));
    ui.shade(L::Ink, r, 10.0 * k, a, b);
    let c = ui.paper(1.0);
    ui.center(L::Ink, "A", r.x + r.w / 2.0, r.y + r.h / 2.0 + 6.4 * k, 20.0 * k, 700.0, c);
    let c = ui.paper(0.9);
    ui.fill(L::Ink, rect(r.x + 10.0 * k, r.bottom() - 6.4 * k, 14.0 * k, 1.8 * k), 0.9 * k, c);
}

struct Win {
    w: HWND,
    ui: Ui,
    page: Page,
    frame: Instant,
    covered: bool,
}

impl Win {
    /// Draw one frame. Returns how long the next one may wait; none when the window is to close.
    fn frame(&mut self) -> Option<Duration> {
        if unsafe { IsIconic(self.w) }.as_bool() {
            // The installation goes on; the window closes itself only when it is looked at.
            return INBOX.with(|i| (!i.borrow().close).then_some(Duration::from_millis(400)));
        }
        let (e, size, dpi, recent, close, exposed) = INBOX.with(|i| {
            let mut i = i.borrow_mut();
            let keep = Events { mouse: i.e.mouse, down: i.e.down, ..Default::default() };
            let e = std::mem::replace(&mut i.e, keep);
            let recent = i.last.is_some_and(|t| t.elapsed() < Duration::from_millis(250));
            (e, i.size.take(), i.dpi.take(), recent, i.close, std::mem::take(&mut i.exposed))
        });
        if close {
            return None;
        }
        if exposed {
            self.ui.g.expose();
        }
        if let Some(d) = dpi {
            self.ui.scale = d as f32 / 96.0;
            SCALE.set(self.ui.scale);
        }
        if let Some(s) = size {
            self.ui.g.resize(s.0, s.1);
        }
        let dt = self.frame.elapsed().as_secs_f32();
        self.frame = Instant::now();
        let k = self.ui.scale;
        let mut c = RECT::default();
        unsafe {
            let _ = GetClientRect(self.w, &mut c);
        }
        self.ui.begin(c.right as f32 / k, c.bottom as f32 / k, e, dt);
        let act = self.page.show(&mut self.ui);
        HAND.set(self.ui.hand);
        self.covered = !self.ui.end();
        match act {
            Act::None => {}
            Act::Close => return None,
            Act::Minimize => unsafe {
                let _ = ShowWindow(self.w, SW_MINIMIZE);
            },
        }
        Some(if self.covered {
            Duration::from_millis(250)
        } else if self.ui.moving || recent {
            Duration::ZERO
        } else if self.ui.g.moves() {
            Duration::from_millis(33)
        } else {
            Duration::from_millis(200)
        })
    }
}

/// Show the window until it is closed. False when no window or no graphics could be made.
pub fn run() -> bool {
    let Some(mut win) = open() else { return false };
    unsafe {
        let _ = ShowWindow(win.w, SW_SHOW);
        let _ = SetForegroundWindow(win.w);
        'shown: loop {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    break 'shown;
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            let Some(wait) = win.frame() else { break };
            if !wait.is_zero() {
                MsgWaitForMultipleObjectsEx(None, wait.as_millis() as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
        let (w, launched) = (win.w, win.page.launched);
        drop(win);
        let _ = DestroyWindow(w);
        // Closed before the end: the installation is completed and the program goes to the tray.
        install::finish();
        if !launched && install::progress() == install::Progress::Done {
            install::start(None);
        }
    }
    true
}

fn open() -> Option<Win> {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: hinst.into(),
            lpszClassName: w!("AxelKeysSetup"),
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
        let k = dx as f32 / 96.0;
        let work = mi.rcWork;
        let (ww, wh) = (work.right - work.left, work.bottom - work.top);
        let (cw, ch) = (((SIZE.0 * k) as i32).min(ww), ((SIZE.1 * k) as i32).min(wh));
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("AxelKeysSetup"),
            w!("Axel Keys"),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            work.left + (ww - cw) / 2,
            work.top + (wh - ch) / 2,
            cw,
            ch,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .ok()?;
        let on: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        // One pixel of real frame keeps the system shadow and the opening animation.
        let m = MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 };
        let _ = DwmExtendFrameIntoClientArea(h, &m);
        let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, flags);
        SCALE.set(k);
        let mut c = RECT::default();
        let _ = GetClientRect(h, &mut c);
        let Some(g) = Gfx::new(h.0 as isize, hinst.0 as isize, c.right as u32, c.bottom as u32, false) else {
            let _ = DestroyWindow(h);
            return None;
        };
        // Without a graphics card the background is drawn simpler, as in the program.
        INBOX.with(|i| *i.borrow_mut() = Inbox { last: Some(Instant::now()), ..Default::default() });
        let mut win = Win { w: h, ui: Ui::new(g, k, 0.0, false), page: Page::new(), frame: Instant::now(), covered: false };
        // The first picture is ready before the window appears.
        win.frame()?;
        Some(win)
    }
}

fn inbox(f: impl FnOnce(&mut Inbox)) {
    INBOX.with(|i| {
        if let Ok(mut i) = i.try_borrow_mut() {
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
            // The whole window is ours.
            WM_NCCALCSIZE if w.0 != 0 => return LRESULT(0),
            WM_NCHITTEST => {
                let mut p = POINT { x: (l.0 & 0xffff) as i16 as i32, y: (l.0 >> 16 & 0xffff) as i16 as i32 };
                let _ = ScreenToClient(h, &mut p);
                let mut c = RECT::default();
                let _ = GetClientRect(h, &mut c);
                let k = SCALE.get();
                let bar = p.y < (BAR * k) as i32 && p.x < c.right - (104.0 * k) as i32;
                return LRESULT(if bar { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_SIZE if w.0 as u32 != SIZE_MINIMIZED => {
                inbox(|i| i.size = Some(((l.0 & 0xffff) as u32, (l.0 >> 16 & 0xffff) as u32)));
            }
            WM_DPICHANGED => {
                inbox(|i| i.dpi = Some((w.0 & 0xffff) as u32));
                let r = &*(l.0 as *const RECT);
                let (wide, high) = (r.right - r.left, r.bottom - r.top);
                let _ = SetWindowPos(h, None, r.left, r.top, wide, high, SWP_NOZORDER | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(h), None);
                inbox(|i| i.exposed = true);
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
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                inbox(|i| {
                    i.e.mouse = point(l);
                    (i.e.down, i.e.released) = (false, true);
                });
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => inbox(|i| i.e.down = false),
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => {
                inbox(|i| i.e.escape = true);
                return LRESULT(0);
            }
            WM_SETCURSOR if (l.0 & 0xffff) as u32 == HTCLIENT => {
                let c = if HAND.get() { IDC_HAND } else { IDC_ARROW };
                SetCursor(LoadCursorW(None, c).ok());
                return LRESULT(1);
            }
            WM_ACTIVATE => inbox(|_| {}),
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

    /// The first page of the setup on a window that is never shown, saved as plain BGRA pixels into
    /// the file AXELKEYS_CAPTURE names.
    #[test]
    #[ignore = "needs DirectX 12 and AXELKEYS_CAPTURE"]
    fn render_page() {
        let to = std::env::var_os("AXELKEYS_CAPTURE").expect("AXELKEYS_CAPTURE");
        unsafe {
            let inst = GetModuleHandleW(None).unwrap();
            let (w, h) = (SIZE.0 as i32, SIZE.1 as i32);
            let h_ = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                w,
                h,
                None,
                None,
                Some(inst.into()),
                None,
            )
            .unwrap();
            let g = Gfx::new(h_.0 as isize, inst.0 as isize, w as u32, h as u32, false).unwrap();
            let mut ui = Ui::new(g, 1.0, 0.0, false);
            let mut page = Page::new();
            for _ in 0..90 {
                ui.begin(SIZE.0, SIZE.1, Events { mouse: [-1000.0; 2], ..Default::default() }, 1.0 / 30.0);
                assert!(page.show(&mut ui) == Act::None);
                assert!(ui.end());
            }
            std::fs::write(to, ui.g.bgra()).unwrap();
            drop(ui);
            let _ = DestroyWindow(h_);
        }
    }
}
