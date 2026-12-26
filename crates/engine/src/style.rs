//! Style cues are detected from what the person already typed.
//! Typos in rude words are fixed like any others, but such words are only suggested to someone who
//! is already writing them.
use crate::token::{fold, word_lang};
use rustc_hash::FxHashSet;
use std::sync::OnceLock;

static CHAT_WORDS: OnceLock<FxHashSet<&'static str>> = OnceLock::new();

pub(crate) fn familiar_chat_word(w: &str) -> bool {
    CHAT_WORDS
        .get_or_init(|| include_str!("../../../train/slang.txt").lines().map(str::trim).filter(|s| !s.is_empty()).collect())
        .contains(w)
        || casual_cue(w)
}

fn casual_cue(w: &str) -> bool {
    matches!(
        w,
        "лол" | "рофл" | "рофлю" | "рофлить" | "кринж" | "имхо" | "изи" | "чилл" | "вайб" | "сорян" |
        "щас" | "чот" | "lol" | "lmao" | "imho"
    )
}

pub(crate) fn casual_line(line: &str) -> bool {
    // Look only at whole, already completed words on this line, never an unfinished prefix.
    line.split_whitespace().rev().take(12).any(|raw| {
        let w = raw.trim_matches(|c: char| !c.is_alphabetic());
        if w.len() > 48 || word_lang(w).is_none() {
            return false;
        }
        let w = fold(w);
        casual_cue(&w) || sensitive(&w)
    })
}

/// The person already writes rudely on this line, so rude words may be completed too.
pub(crate) fn rude_line(line: &str) -> bool {
    line.split_whitespace().rev().take(12).any(|raw| {
        let w = raw.trim_matches(|c: char| !c.is_alphabetic());
        w.len() <= 48 && word_lang(w).is_some() && sensitive(&fold(w))
    })
}

pub(crate) fn sensitive(word: &str) -> bool {
    if word.contains('-') {
        return word.split('-').any(sensitive);
    }
    if word.as_bytes().first().is_some_and(u8::is_ascii) {
        let w = word.split('\'').next().unwrap_or(word);
        return !w.starts_with("retarda") && (matches!(w, "ass" | "asses" | "dick" | "cock" | "twat" | "crap" | "jerk")
            || ["fuck", "motherfuck", "shit", "bullshit", "dickhead", "bitch", "cunt", "whor", "wank",
                "asshol", "piss", "bastard", "slut", "dumbass", "idiot", "moron", "retard", "nigg",
                "fagg", "kike", "dyke"]
             .iter().any(|p| w.starts_with(*p)));
    }
    let has_prefix = |prefixes: &[&str]| prefixes.iter().any(|p| word.starts_with(*p));
    // Ordinary words that only begin like the rude ones below.
    if has_prefix(&["лохмат", "лохмот", "лоханк", "чмок", "бляшк", "бляшек", "твардов", "хохлат", "хохлом",
        "москален", "москальк", "чуркин", "дегенератив", "уродлив", "дурачит", "дурачил", "дурачат"])
    {
        return false;
    }
    if has_prefix(&["хуй", "хуя", "хуе", "хуи", "хуйн", "пизд", "пезд", "бля", "говн", "гавн", "дерьм",
        "жоп", "мудак", "мудил", "мудоз", "гандон", "гондон", "дебил", "дегенерат", "идиот", "кретин",
        "дурак", "дурач", "дуроч", "урод", "ублюд", "мраз", "залуп", "шлюх", "долбоеб", "лох", "чмо",
        "чмыр", "придур", "тупиц", "говно", "сволоч", "сран", "ссан", "задрот", "дроч", "обосс",
        "обоср", "подсос", "куколд", "лошар", "твар", "пидор", "пидар", "пидр", "ниггер", "кацап",
        "чурк", "москал", "хохл", "черножоп", "додик", "чушпан"]) || matches!(word, "сука" | "суки" | "суке" | "суку" | "сукой")
    {
        return true;
    }
    if ["", "на", "по", "вы", "за", "до", "от", "у", "про", "раз", "пере", "под", "об", "при", "в",
        "вз", "с", "о", "отъ", "подъ", "разъ", "съ", "въ"]
        .iter()
        .filter_map(|p| word.strip_prefix(*p))
        .any(|w| ["ебан", "ебат", "ебаш", "ебал", "ебет", "ебут", "ебл", "ебн", "хуй", "хуя", "хуе",
            "пизд", "пезд"].iter().any(|p| w.starts_with(*p)))
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{Sec, write};
    use crate::token::{BOS, FIRST_WORD};
    use crate::vocab::{NEVER_OFFER, TRI};
    use crate::{Engine, Field, Options, Personal};

    #[test]
    fn needs_an_explicit_chat_cue() {
        assert!(casual_line("ну это реально Кринж! "));
        assert!(casual_line("lol, good one"));
        assert!(!casual_line("картина корабля колебалась"));
        assert!(!casual_line("обычный разговор"));
        assert!(!casual_line("это ло"));
    }

    #[test]
    fn recognizes_profanity_without_overmatching_common_words() {
        for w in ["ебать", "наебал", "нахуй", "говноед", "мать-блядь", "fucking", "bitch's"] {
            assert!(sensitive(w), "{w}");
        }
        for w in ["колебалась", "корабля", "учебник", "school", "assembly", "classic", "ship", "retardant",
            "лохматый", "лохмотья", "чмокнуть", "бляшки", "хохлатый", "хохлома", "дегенеративный", "уродливый"] {
            assert!(!sensitive(w), "{w}");
        }
    }

    fn model() -> Engine {
        let words = ["hello", "hellp", "nextword", "ship", "shit", "shiver", "кринж"];
        let mut offsets = vec![0u32];
        for w in words {
            offsets.push(offsets.last().unwrap() + w.len() as u32);
        }
        let n = FIRST_WORD as usize + words.len();
        let mut bias = vec![-10.0f32; n];
        bias[FIRST_WORD as usize + 4] = 9.0; // An offensive model candidate with highest score.
        let valid = fst::Set::from_iter(words).unwrap().into_fst().into_inner();
        let u32s = |xs: &[u32]| xs.iter().flat_map(|x| x.to_le_bytes()).collect();
        let f32s = |xs: &[f32]| xs.iter().flat_map(|x| x.to_le_bytes()).collect();
        let data = write(&[
            (Sec::Config, u32s(&[n as u32, 8, 0, 1, 0, 16])),
            (Sec::Words, words.join("").into_bytes()),
            (Sec::WordOffsets, u32s(&offsets)),
            (Sec::Flags, vec![0, NEVER_OFFER, NEVER_OFFER, 0, 0, 0, 0]),
            (Sec::LogCount, vec![120; words.len()]),
            (Sec::Sorted, u32s(&(0..words.len() as u32).collect::<Vec<_>>())),
            (Sec::Emb, vec![0; n * 8]),
            (Sec::EmbScale, f32s(&vec![1.; n])),
            (Sec::Bias, f32s(&bias)),
            (Sec::Dense, f32s(&[0.; 17 * 8])),
            (Sec::Valid, valid),
            (Sec::Trigram, vec![0; 2 * TRI * TRI * TRI]),
            (Sec::Forced, b"hellp\thello\nwordd\tshit\n".to_vec()),
        ]);
        Engine::open(Box::leak(data.into_boxed_slice())).unwrap()
    }

    #[test]
    fn flagged_misspelling_can_still_be_fixed_to_neutral_text() {
        let mut e = model();
        let f = Field { before: "", from_start: true, troll: false };
        let opts = Options { capitals: false, ..Options::default() };
        assert!(e.vocab.restricted_word("hellp"));
        assert_eq!(e.correct(&f, "hellp", &Personal::default(), &opts).unwrap().text, "hello");
    }

    #[test]
    fn adaptive_mode_preserves_input_and_filters_output() {
        let mut e = model();
        let field = |before| Field { before, from_start: true, troll: false };
        let opts = Options { capitals: false, ..Options::default() };
        let mut me = Personal::default();
        me.words.insert("nextword".to_string(), 25);
        assert_eq!(e.tokens(&field("ну кринж ")).0[..2], [BOS, BOS]);
        assert_ne!(e.tokens(&field("привет ")).0[..2], [BOS, BOS]);
        for word in ["кринж", "shit", "nextword"] {
            assert!(e.correct(&field(""), word, &me, &opts).is_none(), "{word}");
        }
        assert_eq!(e.correct(&field(""), "hellp", &me, &opts).unwrap().text, "hello");
        // A slip in a rude word is a slip like any other.
        assert_eq!(e.correct(&field(""), "wordd", &me, &opts).unwrap().text, "shit");
        let mut offered = |before, chunk: &str| {
            e.complete(&field(before), chunk, &me, &opts).map(|c| format!("{chunk}{}", c.rest)).unwrap_or_default()
        };
        for before in ["hello ", "кринж ", "shit "] {
            assert!(!offered(before, "next").contains("nextword"), "{before}");
        }
        // Not out of the blue, not from two letters, but to someone who writes it.
        for (before, chunk) in [("hello ", ""), ("кринж ", ""), ("hello ", "sh")] {
            assert!(!offered(before, chunk).contains("shit"), "{before}{chunk}");
        }
        assert!(offered("shit ", "sh").starts_with("shit"));
        // One missing letter is not worth a suggestion, so the choice itself is checked here.
        assert!(!offered("hello ", "shi").contains("shiver"));
    }
}
