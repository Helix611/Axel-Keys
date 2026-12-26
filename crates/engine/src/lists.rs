//! What the person wrote down in the settings: words of their own, words they never want to see,
//! and abbreviations.
use crate::token::fold;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lists {
    /// Never corrected, and written with the capitals given here.
    pub own: Vec<String>,
    /// Never suggested and never put in place of anything. `слово*` stands for every ending.
    pub banned: Vec<String>,
    /// What is typed and what it turns into.
    pub short: Vec<(String, String)>,
    /// Shortcuts that wait for Tab instead of being written out at once.
    #[serde(default)]
    pub tab_only: Vec<String>,
}

/// The same, ready for lookups.
#[derive(Default)]
pub struct Lookup {
    own: FxHashMap<String, String>,
    short: FxHashMap<String, String>,
}

/// Offered by the program itself, off until the person turns them on.
pub const READY: &[(&str, &str)] = &[
    ("спс", "спасибо"),
    ("пж", "пожалуйста"),
    ("пжл", "пожалуйста"),
    ("пжлст", "пожалуйста"),
    ("плз", "пожалуйста"),
    ("оч", "очень"),
    ("мб", "может быть"),
    ("дб", "должно быть"),
    ("кст", "кстати"),
    ("крч", "короче"),
    ("нзч", "не за что"),
    ("др", "день рождения"),
    ("прив", "привет"),
    ("дз", "домашнее задание"),
    ("лан", "ладно"),
    ("кнч", "конечно"),
    ("кнчн", "конечно"),
    ("всм", "в смысле"),
    ("тк", "так как"),
    ("пон", "понятно"),
    ("пнтн", "понятно"),
    ("нпр", "например"),
    ("ессн", "естественно"),
    ("соотв", "соответственно"),
    ("инет", "интернет"),
    ("взмн", "взаимно"),
    ("обяз", "обязательно"),
    ("мня", "меня"),
    ("тя", "тебя"),
    ("тб", "тебе"),
    ("сдн", "сегодня"),
    ("звтр", "завтра"),
    ("чтнб", "что-нибудь"),
    ("ктнб", "кто-нибудь"),
    ("лс", "личные сообщения"),
    ("thx", "thanks"),
    ("ty", "thank you"),
    ("pls", "please"),
    ("plz", "please"),
    ("btw", "by the way"),
    ("idk", "I don't know"),
    ("imo", "in my opinion"),
    ("asap", "as soon as possible"),
    ("tbh", "to be honest"),
    ("rn", "right now"),
    ("tmrw", "tomorrow"),
    ("ppl", "people"),
    ("omw", "on my way"),
    ("np", "no problem"),
    ("hbu", "how about you"),
];

impl Lists {
    pub fn lookup(&self) -> Lookup {
        let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        Lookup {
            own: self.own.iter().map(|w| (fold(w.trim()), w.trim().to_string())).filter(|w| !w.0.is_empty()).collect(),
            short: self
                .short
                .iter()
                .map(|(a, b)| (fold(a.trim()), clean(b)))
                .filter(|(a, b)| !a.is_empty() && !b.is_empty() && !a.contains(char::is_whitespace))
                .collect(),
        }
    }
}

impl Lookup {
    pub fn own(&self, folded: &str) -> Option<&str> {
        self.own.get(folded).map(String::as_str)
    }
    pub fn own_words(&self) -> impl Iterator<Item = &str> {
        self.own.keys().map(String::as_str)
    }
    /// Written by the person this way on purpose, so nothing around may change it.
    pub fn keeps(&self, folded: &str, ready: bool) -> bool {
        self.own.contains_key(folded) || self.short(folded, ready).is_some()
    }
    pub fn has_shortcuts(&self, ready: bool) -> bool {
        ready || !self.short.is_empty()
    }
    pub fn short(&self, folded: &str, ready: bool) -> Option<&str> {
        let theirs = self.short.get(folded).map(String::as_str);
        if !ready || theirs.is_some() {
            return theirs;
        }
        READY.iter().find(|r| r.0 == folded).map(|r| r.1)
    }
    /// The person's own word that was meant by something no list of words has: one slip away.
    pub fn meant(&self, typed: &str) -> Option<&str> {
        if self.own.is_empty() {
            return None;
        }
        let t: Vec<char> = typed.chars().collect();
        if t.len() < 4 {
            return None;
        }
        let mut near = self.own.keys().filter(|w| one_slip(&t, &w.chars().collect::<Vec<_>>()));
        let first = near.next()?;
        near.next().is_none().then_some(first)
    }
}

/// One letter wrong, missing, extra, or two neighbours swapped.
pub(crate) fn one_slip(a: &[char], b: &[char]) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if long.len() - short.len() > 1 || short.len() < 3 {
        return false;
    }
    let at = short.iter().zip(long).take_while(|(x, y)| x == y).count();
    if short.len() < long.len() {
        return short[at..] == long[at + 1..];
    }
    at < short.len()
        && (short[at + 1..] == long[at + 1..]
            || at + 1 < short.len()
                && short[at] == long[at + 1]
                && short[at + 1] == long[at]
                && short[at + 2..] == long[at + 2..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_slip_away() {
        let l = Lists { own: vec!["Кирюха".into(), "AxelKeys".into()], ..Default::default() }.lookup();
        for w in ["кирюхв", "кирюх", "кирюхаа", "икрюха"] {
            assert_eq!(l.meant(w), Some("кирюха"), "{w}");
        }
        for w in ["кирюха", "кирпич", "кир", "икрюхаа"] {
            assert_eq!(l.meant(w), None, "{w}");
        }
        assert_eq!(l.own("axelkeys"), Some("AxelKeys"));
    }

    #[test]
    fn abbreviations() {
        let l = Lists { short: vec![(" НН ".into(), "безымянный  палец".into()), ("спс".into(), "спасибочки".into())], ..Default::default() };
        let l = l.lookup();
        assert_eq!(l.short("нн", false), Some("безымянный палец"));
        assert_eq!(l.short("спс", true), Some("спасибочки"));
        assert_eq!((l.short("пж", false), l.short("пж", true)), (None, Some("пожалуйста")));
        let mut keys: Vec<_> = READY.iter().map(|r| r.0).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), READY.len());
        assert!(READY.iter().all(|r| fold(r.0) == r.0));
    }
}
