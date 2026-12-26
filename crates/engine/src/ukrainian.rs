//! Ukrainian written with Russian letters looks like Russian typed with slips: `дякую` would
//! become `дикую`, `що ти` would become `що ты`. Such words are left as typed.

/// Frequent Ukrainian words that have no letters of their own and are not Russian words. A word
/// Russians often type by mistake (`буде`, `мене`, `щастя`) is not here.
const WORDS: &[&str] = &[
    "вибач", "вибачте", "гаразд", "гарний", "гарно", "дитина", "допоможи", "допомогти", "дуже", "дякую",
    "жартую", "звичайно", "зробив", "зробити", "зроблю", "кохаю", "кохання", "мабуть", "навчаюся", "немає",
    "перепрошую", "працюю", "працювати", "робить", "робиш", "роблю", "смачного", "трохи", "тримай", "хлопець",
    "цей", "це", "чекаю", "чому", "чудово", "щиро", "щодо", "щоб", "щойно", "щось", "що", "якась",
    "якщо", "вчитися", "будинок",
];

/// Letters that are on no Russian keyboard.
fn own_letter(c: char) -> bool {
    matches!(c, 'і' | 'ї' | 'є' | 'ґ' | 'І' | 'Ї' | 'Є' | 'Ґ')
}

/// Whether the word is one of the list, written in any case.
pub(crate) fn word(folded: &str) -> bool {
    WORDS.contains(&folded)
}

/// Whether the last few words of the line are Ukrainian.
pub(crate) fn line(before: &str) -> bool {
    let line = before.rsplit('\n').next().unwrap_or("");
    line.split_whitespace().rev().take(4).any(|raw| {
        let w = raw.trim_matches(|c: char| !c.is_alphabetic());
        w.chars().any(own_letter) || word(&crate::token::fold(w))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_ukrainian_line() {
        for l in ["дякую ", "Привіт, як ", "ну що ти ", "це дуже "] {
            assert!(line(l), "{l}");
        }
        for l in ["", "привет как ", "дякую\nпривет ", "дякую раз два три четыре "] {
            assert!(!line(l), "{l}");
        }
        let mut all: Vec<_> = WORDS.to_vec();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), WORDS.len());
    }
}
