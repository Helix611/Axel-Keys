//! What the person does with corrections: which ones they take back, what they write instead by
//! hand, and how well training has gone so far.
use crate::token::fold;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

/// What happened to one word before the message was finished.
#[derive(Clone, Debug, PartialEq)]
pub enum Lesson {
    /// The fix was taken back and the word stayed as it was typed.
    Returned { typed: String, offered: String },
    /// The word was erased and written anew.
    Rewrote { typed: String, offered: String, wanted: String },
    /// An unfinished word was erased, in whole or in part, and written otherwise.
    Draft { typed: String, wanted: String },
    /// Our fix stayed in the finished text.
    Accepted { typed: String, wanted: String },
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Habits {
    /// How many times the person brought a word back.
    pub back: FxHashMap<String, u8>,
    /// What the person wrote by hand instead of a word, and how often.
    pub swaps: FxHashMap<String, (String, u8)>,
    /// Training sessions: error before, error after, kept.
    pub sessions: Vec<(f32, f32, bool)>,
    /// Which slips this person makes: kind, wanted letter, typed letter.
    pub slips: FxHashMap<(Slip, char, char), u16>,
    pub trust: Trust,
}

/// Who foretells this person's next word best: the model, the count of words, or the count of
/// pairs. Every word typed is a test for all three, taken before the word is counted, so the
/// person's own counts weigh only as much as they have earned. One row per how well the word
/// before is known.
#[derive(Serialize, Deserialize, Clone)]
pub struct Trust([[f32; 3]; 4]);
impl Default for Trust {
    fn default() -> Self {
        Trust([[59.5, 0.5, 0.0], [58.5, 0.5, 1.0], [56.0, 0.5, 3.5], [54.0, 0.5, 5.5]])
    }
}
impl Trust {
    fn row(seen: u32) -> usize {
        match seen {
            0 => 0,
            1..=3 => 1,
            4..=15 => 2,
            _ => 3,
        }
    }
    /// The three probabilities as one. `seen` counts the word before.
    pub fn mix(&self, seen: u32, p: [f32; 3]) -> f32 {
        let w = &self.0[Self::row(seen)];
        w.iter().zip(p).map(|(w, p)| w * p).sum::<f32>() / w.iter().sum::<f32>()
    }
    pub fn judge(&mut self, seen: u32, p: [f32; 3]) {
        let w = &mut self.0[Self::row(seen)];
        let all = w.iter().zip(p).map(|(w, p)| w * p).sum::<f32>();
        if all <= 1e-30 {
            return;
        }
        for (w, p) in w.iter_mut().zip(p) {
            *w += *w * p / all;
        }
        // The last few thousand words matter, not everything ever typed.
        if w.iter().sum::<f32>() > 4000.0 {
            w.iter_mut().for_each(|w| *w /= 2.0);
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Slip {
    Sub,
    Omit,
    Extra,
    Swap,
}

/// A word brought back this many times is the person's own. Once may be an accident.
pub const BACK: u8 = 2;
/// A replacement made by hand this many times is made by the program from then on.
pub const SURE: u8 = 2;

impl Habits {
    pub fn swap(&self, typed: &str) -> Option<(&str, u8)> {
        self.swaps.get(typed).map(|(w, n)| (w.as_str(), *n))
    }
    /// Remember how a word went wrong.
    pub fn slipped(&mut self, wanted: &str, typed: &str) {
        for s in slips(wanted, typed) {
            let n = self.slips.entry(s).or_default();
            *n = n.saturating_add(1);
        }
        // Old ways fade, so the profile follows the person.
        if self.slips.values().map(|&n| n as u32).sum::<u32>() > 4000 {
            self.slips.retain(|_, n| {
                *n /= 2;
                *n > 0
            });
        }
    }
    pub fn doubts(&self, typed: &str) -> bool {
        self.back.contains_key(typed)
    }
    pub fn add_swap(&mut self, typed: String, wanted: String) {
        if self.swaps.len() > 3000 {
            self.swaps.retain(|_, s| s.1 >= SURE);
        }
        let e = self.swaps.entry(typed).or_insert((wanted.clone(), 0));
        if e.0 == wanted {
            e.1 = e.1.saturating_add(1);
        } else if e.1 > 1 {
            e.1 -= 1;
        } else {
            *e = (wanted, 1);
        }
    }
    /// Error now against the error before the very first session, as a share.
    pub fn progress(&self) -> f32 {
        self.sessions.iter().filter(|s| s.2).map(|s| s.1 / s.0.max(1e-6)).product()
    }
    pub fn session(&mut self, before: f32, after: f32, kept: bool) {
        self.sessions.push((before, after, kept));
        if self.sessions.len() > 400 {
            self.sessions.remove(0);
        }
    }
}

/// The word itself, without signs around it, folded.
pub fn bare(w: &str) -> String {
    fold(w.trim().trim_matches(|c: char| !c.is_alphanumeric()))
}

/// The single slips that turn `wanted` into `typed`; empty when there are more than two.
pub fn slips(wanted: &str, typed: &str) -> Vec<(Slip, char, char)> {
    let (a, b): (Vec<char>, Vec<char>) = (wanted.chars().collect(), typed.chars().collect());
    let d = table(&a, &b);
    let (mut i, mut j, mut v) = (a.len(), b.len(), vec![]);
    if d[i][j] > 2 {
        return v;
    }
    while i > 0 || j > 0 {
        let now = d[i][j];
        if i > 0 && j > 0 && a[i - 1] == b[j - 1] && d[i - 1][j - 1] == now {
            (i, j) = (i - 1, j - 1);
        } else if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] && d[i - 2][j - 2] + 1 == now {
            v.push((Slip::Swap, ' ', ' '));
            (i, j) = (i - 2, j - 2);
        } else if i > 0 && j > 0 && d[i - 1][j - 1] + 1 == now {
            v.push((Slip::Sub, a[i - 1], b[j - 1]));
            (i, j) = (i - 1, j - 1);
        } else if i > 0 && d[i - 1][j] + 1 == now {
            v.push((Slip::Omit, a[i - 1], ' '));
            i -= 1;
        } else {
            v.push((Slip::Extra, ' ', b[j - 1]));
            j -= 1;
        }
    }
    v
}

/// The same for an unfinished word: the beginning of `wanted` that it best agrees with. Only a
/// single clear slip counts.
pub fn draft(wanted: &str, typed: &str) -> Option<String> {
    let (a, b): (Vec<char>, Vec<char>) = (wanted.chars().collect(), typed.chars().collect());
    if b.len() < 3 || a.starts_with(&b) {
        return None;
    }
    let d = table(&a, &b);
    let n = [b.len(), b.len() + 1, b.len() - 1].into_iter().find(|&n| n <= a.len() && d[n][b.len()] == 1)?;
    Some(a[..n].iter().collect())
}

/// Is `b` the same word as `a` with slips, and not another thought?
pub fn near(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let n = a.len().max(b.len());
    if n < 2 {
        return false;
    }
    let d = table(&a, &b)[a.len()][b.len()];
    d > 0 && d <= if a[0] == b[0] { (n / 2).max(1) } else { (n / 3).max(1) }
}

fn table(a: &[char], b: &[char]) -> Vec<Vec<usize>> {
    // Edits: insert, delete, change, swap of neighbours.
    let mut rows = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            rows[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let mut v = (rows[i - 1][j] + 1).min(rows[i][j - 1] + 1);
                v = v.min(rows[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    v = v.min(rows[i - 2][j - 2] + 1);
                }
                v
            };
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slips_are_near() {
        for (a, b) in [("првиет", "привет"), ("прмвте", "привет"), ("тольок", "только"), ("зщавтра", "завтра")]
        {
            assert!(near(a, b), "{a} {b}");
        }
        for (a, b) in [("привет", "здравствуй"), ("дом", "кот"), ("привет", "привет"), ("я", "ты")]
        {
            assert!(!near(a, b), "{a} {b}");
        }
    }
    #[test]
    fn slips_are_named() {
        assert_eq!(slips("привет", "првиет"), [(Slip::Swap, ' ', ' ')]);
        assert_eq!(slips("привет", "прмвет"), [(Slip::Sub, 'и', 'м')]);
        assert_eq!(slips("привет", "привт"), [(Slip::Omit, 'е', ' ')]);
        assert_eq!(slips("привет", "привеет").len(), 1);
        assert!(slips("привет", "пока").is_empty());
    }
    #[test]
    fn unfinished_words_tell_slips_too() {
        assert_eq!(draft("привет", "први").as_deref(), Some("прив"));
        assert_eq!(draft("привет", "прив"), None);
        assert_eq!(draft("сегодня", "сейчас"), None);
    }
    #[test]
    fn the_last_choice_wins() {
        let mut h = Habits::default();
        h.add_swap("превед".into(), "привет".into());
        h.add_swap("превед".into(), "превет".into());
        assert_eq!(h.swap("превед"), Some(("превет", 1)));
    }
}
