//! The key combination that switches the help off and on. Windows itself watches for it, so
//! nothing of ours has to read the keyboard while the help is off.
use crate::shared::*;
use crate::tr;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering::*};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub const ALT: u8 = 1;
pub const CTRL: u8 = 2;
pub const SHIFT: u8 = 4;
pub const WIN: u8 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Chord {
    /// `ALT`, `CTRL`, `SHIFT`, `WIN`: the numbers Windows uses.
    pub mods: u8,
    /// Virtual key.
    pub key: u16,
}

/// Ctrl+Alt+J; in the Russian layout the key is О, as in «отключить». Ctrl+Alt+Z is already one
/// of the keys that undo a correction.
pub const USUAL: Chord = Chord { mods: CTRL | ALT, key: b'J' as u16 };

/// Why a combination cannot be taken.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refuse {
    /// It would get in the way of typing or of copying and pasting.
    Typing,
    /// It types a character in one of the installed layouts (AltGr).
    Letter,
    /// It undoes corrections.
    Undo,
    /// Windows keeps it for itself.
    System,
    /// Already used for the other thing.
    Twice,
}

impl Refuse {
    pub fn text(self) -> &'static str {
        match self {
            Refuse::Typing => tr(
                "Так нельзя: помешает набору. Нужны две клавиши из Ctrl, Alt, Shift, Win и ещё одна, или F1–F11",
                "That would get in the way of typing. Press two of Ctrl, Alt, Shift, Win and another key, or F1–F11",
            ),
            Refuse::Letter => tr(
                "Это сочетание печатает знак в одной из ваших раскладок. Выберите другое",
                "This combination types a character in one of your layouts. Choose another",
            ),
            Refuse::Undo => tr(
                "Это сочетание отменяет исправление. Выберите другое",
                "This combination undoes a correction. Choose another",
            ),
            Refuse::System => tr("Это сочетание занято Windows. Выберите другое", "Windows keeps this one. Choose another"),
            Refuse::Twice => tr("Это сочетание уже занято другим действием", "This combination already does something else"),
        }
    }
}

fn is_modifier(key: u16) -> bool {
    matches!(key, 0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0xA0..=0xA5 | 0xE5 | 0xE7)
}

/// `types`: does the key with Ctrl and Alt give a character in some layout?
pub fn check(c: Chord, types: impl Fn(Chord) -> bool) -> Result<(), Refuse> {
    let has = |m: u8| c.mods & m != 0;
    let key = VIRTUAL_KEY(c.key);
    if c.key == 0 || is_modifier(c.key) {
        return Err(Refuse::Typing);
    }
    if key == VK_ESCAPE || key == VK_F12 || has(CTRL) && has(ALT) && key == VK_DELETE {
        return Err(Refuse::System);
    }
    let alone = matches!(c.key, 0x70..=0x87) || key == VK_PAUSE || key == VK_SCROLL;
    let many = (c.mods & (CTRL | ALT | SHIFT | WIN)).count_ones() >= 2;
    if !alone && !(many && c.mods & (CTRL | ALT | WIN) != 0) {
        return Err(Refuse::Typing);
    }
    if c.mods == CTRL | ALT && (key == VK_Z || key == VK_BACK) {
        return Err(Refuse::Undo);
    }
    if has(CTRL) && has(ALT) && !has(WIN) && types(c) {
        return Err(Refuse::Letter);
    }
    Ok(())
}

/// Whether an installed layout types something with AltGr (and Shift) and this key.
pub fn types_a_character(c: Chord) -> bool {
    unsafe {
        let mut list = [HKL::default(); 16];
        let n = GetKeyboardLayoutList(Some(&mut list)) as usize;
        list[..n.min(16)].iter().any(|&layout| {
            let mut state = [0u8; 256];
            state[VK_CONTROL.0 as usize] = 0x80;
            state[VK_MENU.0 as usize] = 0x80;
            if c.mods & SHIFT != 0 {
                state[VK_SHIFT.0 as usize] = 0x80;
            }
            let mut out = [0u16; 8];
            let scan = MapVirtualKeyExW(c.key as u32, MAPVK_VK_TO_VSC, Some(layout));
            // Flag 4: the keyboard state is left alone. A negative number is a dead key.
            let n = ToUnicodeEx(c.key as u32, scan, &state, &mut out, 4, Some(layout));
            n < 0 || n > 0 && !char::from_u32(out[0] as u32).is_some_and(char::is_control)
        })
    }
}

/// The key just pressed in our window, with what is held down. Nothing for Ctrl and the like.
pub fn pressed(key: u16) -> Option<Chord> {
    if is_modifier(key) {
        return None;
    }
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
    let held = [(ALT, down(VK_MENU)), (CTRL, down(VK_CONTROL)), (SHIFT, down(VK_SHIFT)), (WIN, down(VK_LWIN) || down(VK_RWIN))];
    Some(Chord { mods: held.iter().filter(|h| h.1).map(|h| h.0).sum(), key })
}

impl Chord {
    pub fn name(self) -> String {
        let mut parts: Vec<String> = [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")]
            .iter()
            .filter(|m| self.mods & m.0 != 0)
            .map(|m| m.1.to_string())
            .collect();
        parts.push(match self.key {
            0x30..=0x39 | 0x41..=0x5A => (self.key as u8 as char).to_string(),
            0x60..=0x69 => format!("Num {}", self.key - 0x60),
            0x70..=0x87 => format!("F{}", self.key - 0x6F),
            0x08 => "Backspace".into(),
            0x09 => "Tab".into(),
            0x0D => "Enter".into(),
            0x13 => "Pause".into(),
            0x20 => tr("Пробел", "Space").into(),
            0x21 => "Page Up".into(),
            0x22 => "Page Down".into(),
            0x23 => "End".into(),
            0x24 => "Home".into(),
            0x25 => "←".into(),
            0x26 => "↑".into(),
            0x27 => "→".into(),
            0x28 => "↓".into(),
            0x2D => "Insert".into(),
            0x2E => "Delete".into(),
            0x6A => "Num *".into(),
            0x6B => "Num +".into(),
            0x6D => "Num -".into(),
            0x6E => "Num .".into(),
            0x6F => "Num /".into(),
            0x91 => "Scroll Lock".into(),
            0xBA => ";".into(),
            0xBB => "=".into(),
            0xBC => ",".into(),
            0xBD => "-".into(),
            0xBE => ".".into(),
            0xBF => "/".into(),
            0xC0 => "`".into(),
            0xDB => "[".into(),
            0xDC => "\\".into(),
            0xDD => "]".into(),
            0xDE => "'".into(),
            k => format!("#{k}"),
        });
        parts.join("+")
    }
}

/// The settings are waiting for a new combination.
pub static RECORDING: AtomicBool = AtomicBool::new(false);
/// Windows did not give us the combination: another program has it, or a layout types with it.
pub static TAKEN: AtomicBool = AtomicBool::new(false);
const ID: i32 = 1;
/// Capitals for the selection or the last word.
pub const CAPS_ID: i32 = 2;
pub static CAPS_TAKEN: AtomicBool = AtomicBool::new(false);

/// Ask Windows for the combination in the settings; none while a new one is being pressed.
/// Only on the thread of the main window, which then receives `WM_HOTKEY`.
pub fn apply() {
    let Some(s) = SHARED.get() else { return };
    let w = s.main_window.load(SeqCst);
    if w == 0 {
        return;
    }
    let w = Some(HWND(w as *mut _));
    let (chord, caps) = {
        let set = read(&s.settings);
        // Capitals only while the help is on: off, its keys are left to other programs.
        (set.hotkey, set.caps_hotkey.filter(|_| !set.paused))
    };
    for (id, chord, lost) in [(ID, chord, &TAKEN), (CAPS_ID, caps, &CAPS_TAKEN)] {
        unsafe {
            let _ = UnregisterHotKey(w, id);
            let mut taken = false;
            if let Some(c) = chord.filter(|_| !RECORDING.load(SeqCst)) {
                taken = check(c, types_a_character).is_err()
                    || RegisterHotKey(w, id, HOT_KEY_MODIFIERS(c.mods as u32) | MOD_NOREPEAT, c.key as u32).is_err();
            }
            lost.store(taken, SeqCst);
        }
    }
}

pub fn record(on: bool) {
    if RECORDING.swap(on, SeqCst) != on {
        apply();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(mods: u8, key: u16) -> Chord {
        Chord { mods, key }
    }

    #[test]
    fn combinations_that_would_break_typing_are_refused() {
        let none = |_| false;
        for bad in [c(0, b'A' as u16), c(SHIFT, b'A' as u16), c(CTRL, b'C' as u16), c(ALT, b'Z' as u16), c(WIN, b'D' as u16), c(0, 0x20), c(CTRL | ALT, 0x11)] {
            assert_eq!(check(bad, none), Err(Refuse::Typing), "{bad:?}");
        }
        assert_eq!(check(c(CTRL | ALT, b'Z' as u16), none), Err(Refuse::Undo));
        assert_eq!(check(c(CTRL | ALT, 0x08), none), Err(Refuse::Undo));
        assert_eq!(check(c(CTRL | ALT, 0x2E), none), Err(Refuse::System));
        assert_eq!(check(c(CTRL | ALT, b'E' as u16), |_| true), Err(Refuse::Letter));
        for good in [USUAL, c(CTRL | SHIFT, b'E' as u16), c(ALT | SHIFT, 0x20), c(CTRL | WIN, 0x20), c(0, 0x78), c(0, 0x13), c(CTRL | ALT | SHIFT, b'Z' as u16)] {
            assert_eq!(check(good, none), Ok(()), "{good:?}");
        }
    }

    #[test]
    fn the_usual_one_has_a_name_and_survives_saving() {
        assert_eq!(USUAL.name(), "Ctrl+Alt+J");
        let mut s = crate::store::Settings::default();
        assert_eq!(s.hotkey, Some(USUAL));
        for now in [Some(c(CTRL | SHIFT, 0x78)), None] {
            s.hotkey = now;
            let back: crate::store::Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
            assert_eq!(back.hotkey, now);
        }
        let old: crate::store::Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.hotkey, Some(USUAL));
        // Off means no training either.
        s.paused = true;
        assert!(!s.training_allowed());
    }
}
