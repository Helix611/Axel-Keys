use crate::tr;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering::*};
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
            Refuse::System => tr("Это сочетание занято системой. Выберите другое", "The system keeps this one. Choose another"),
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
    let key = c.key;
    let (escape, f12, delete, pause, scroll, z, back) = (27,123,46,19,145,90,8);
    if c.key == 0 || is_modifier(c.key) {
        return Err(Refuse::Typing);
    }
    if key == escape || key == f12 || has(CTRL) && has(ALT) && key == delete {
        return Err(Refuse::System);
    }
    let alone = matches!(c.key, 0x70..=0x87) || key == pause || key == scroll;
    let many = (c.mods & (CTRL | ALT | SHIFT | WIN)).count_ones() >= 2;
    if !alone && !(many && c.mods & (CTRL | ALT | WIN) != 0) {
        return Err(Refuse::Typing);
    }
    if c.mods == CTRL | ALT && (key == z || key == back) {
        return Err(Refuse::Undo);
    }
    if has(CTRL) && has(ALT) && !has(WIN) && types(c) {
        return Err(Refuse::Letter);
    }
    Ok(())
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
pub fn apply() {}
pub fn types_a_character(_:Chord)->bool {false}
pub fn record(on: bool) {
    if RECORDING.swap(on, SeqCst) != on {
        apply();
    }
}
