//! The number of a mended word agrees with the word before it: `новый ключ`, not `новый ключи`,
//! and `новые ключи`, not `новые ключ`.
//! It only weighs the readings of a mistyped word; a word typed correctly is never touched.
use super::*;

/// Pronouns and numerals that stand before one thing only.
const ONE: &[&str] = &[
    "этот", "эта", "эту", "тот", "та", "ту", "моя", "мою", "мое", "твой", "твоя", "твою", "твое", "наш", "наша",
    "нашу", "наше", "ваш", "ваша", "вашу", "ваше", "свой", "своя", "свою", "свое", "один", "одна", "одну", "каждый",
    "каждая", "каждую",
];
/// Before several things only.
const SEVERAL: &[&str] = &["эти", "мои", "твои", "наши", "ваши", "свои"];
/// `мой` is also "wash": `мой руки`.
const WASHED: &[&str] = &["руки", "ноги", "полы", "тарелки", "чашки", "кружки", "фрукты", "овощи", "ягоды", "уши"];
/// The same in the genitive, where one thing may end in `ы` or `и` too: `моего дедушки`.
const ONE_OF: &[&str] = &["моего", "твоего", "нашего", "вашего", "своего", "одного", "каждого"];
/// Often stand on their own, so say nothing about the next word: `из-за этого цены растут`.
const ALONE: &[&str] = &["этого", "того", "всего", "чего", "кого", "него", "его", "ничего", "некого"];
/// Endings of an adjective before one thing. `-ой` is not here: `молодой девушки`.
const ADJECTIVE: &[&str] = &["ый", "ий", "ая", "яя", "ое", "ее", "ую", "юю", "ым", "им"];
/// Endings of an adjective before several.
const ADJECTIVES: &[&str] = &["ые", "ие"];
/// Only adjectives and surnames end like this, so the dictionary need not know them: `нетфликсовский`.
const SURE: &[&str] = &["ский", "ская", "скую", "ское", "ским", "цкий", "цкая", "цкую", "цкое", "цким"];
/// Words that end in a consonant and may follow `эти` without being one thing.
const NOT_ONE: &[&str] = &["так", "вот", "там", "тут", "как", "раз", "пол", "сам", "сорок", "лет", "уж", "блин", "тип", "нет"];
/// Verbs that look like adjectives: `целую ручки`.
const VERBS: &[&str] = &["целую", "милую"];
/// End in `ы` or `и` but are no nouns in the plural, or do not change for number.
const NOT_MANY: &[&str] = &[
    "или", "при", "если", "почти", "три", "они", "одни", "эти", "мои", "твои", "свои", "наши", "ваши", "чтобы", "среди",
    "посреди", "внутри", "впереди", "позади", "вблизи", "вдали", "ради", "пути", "такси", "хобби", "жюри", "леди",
    "идти", "найти", "пройти", "уйти", "зайти", "выйти", "прийти", "подойти", "перейти", "обойти", "дойти", "войти",
    "нести", "вести", "везти", "спасти",
];

/// What the word before asks of the next one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum One {
    /// Not many: `новый`, `эту`.
    Thing,
    /// Not many of a masculine noun: `нового`, `моего`.
    Genitive,
    /// Not many, but things that are washed: `мой`.
    Mine,
    /// Not one of a masculine noun: `эти`, `новые`.
    Several,
}

/// The word right before, when nothing stands between: no sign and no number.
pub(crate) fn before_word<'a>(tokens: &[u32], prev: Option<&'a str>) -> Option<&'a str> {
    prev.filter(|_| tokens.last().is_some_and(|&t| t >= FIRST_WORD || t == UNK))
}

impl Engine {
    pub(crate) fn asks_one(&self, word: &str) -> Option<One> {
        let w = fold(word);
        if ONE.contains(&w.as_str()) {
            return Some(One::Thing);
        }
        if w == "мой" {
            return Some(One::Mine);
        }
        if SEVERAL.contains(&w.as_str()) {
            return Some(One::Several);
        }
        if ONE_OF.contains(&w.as_str()) {
            return Some(One::Genitive);
        }
        let c: Vec<char> = w.chars().collect();
        if c.len() < 4 || !c.iter().all(|&x| is_ru(x)) || VERBS.contains(&w.as_str()) {
            return None;
        }
        let with = |cut: usize, ends: &[&str]| {
            let stem: String = c[..c.len() - cut].iter().collect();
            ends.iter().any(|e| self.vocab.is_valid(&format!("{stem}{e}")))
        };
        // An adjective has other cases of its own; `санаторий` and `читая` do not.
        if SURE.iter().any(|e| w.ends_with(e)) || ADJECTIVE.iter().any(|e| w.ends_with(e)) && with(2, &["ого", "его"]) {
            return Some(One::Thing);
        }
        if ADJECTIVES.iter().any(|e| w.ends_with(e)) && with(2, &["ого", "его"]) {
            return Some(One::Several);
        }
        let genitive = c.len() >= 5 && (w.ends_with("ого") || w.ends_with("его")) && !ALONE.contains(&w.as_str());
        (genitive && with(3, &["ый", "ий", "ой"])).then_some(One::Genitive)
    }

    /// Looks like the wrong number to follow such a word: many of something after `новый`, one
    /// after `новые`.
    pub(crate) fn wrong_number(&self, w: &str, asked: One) -> bool {
        if w.chars().count() < 3 || w.contains('-') {
            return false;
        }
        if asked == One::Several {
            // `ключ`, `стол`: it ends in a consonant and has a plural. Verbs in `-л` are left alone.
            return w.ends_with(['б', 'в', 'г', 'д', 'ж', 'з', 'к', 'м', 'н', 'п', 'р', 'с', 'т', 'ф', 'х', 'ц', 'ч', 'ш', 'щ'])
                && !NOT_ONE.contains(&w)
                && ["ы", "и"].iter().any(|e| self.vocab.is_valid(&format!("{w}{e}")));
        }
        if !w.ends_with(['ы', 'и']) || NOT_MANY.contains(&w) || asked == One::Mine && WASHED.contains(&w) {
            return false;
        }
        let stem = &w[..w.len() - 'ы'.len_utf8()];
        // `купили`, `смотри`.
        if w.ends_with("ли") && self.vocab.is_valid(stem) || self.vocab.is_valid(&format!("{w}те")) {
            return false;
        }
        // `ключи`, `столы`: a masculine noun, whose genitive plural tells it apart from `цены`.
        asked != One::Genitive || ["ов", "ев", "ей"].iter().any(|e| self.vocab.is_valid(&format!("{stem}{e}")))
    }
}
