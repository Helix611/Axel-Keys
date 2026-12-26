//! The same physical keys read in the other layout (US QWERTY <-> Russian ЙЦУКЕН).
const EN: &str = "`qwertyuiop[]asdfghjkl;'zxcvbnm,./~QWERTYUIOP{}ASDFGHJKL:\"ZXCVBNM<>?@#$^&";
const RU: &str = "ёйцукенгшщзхъфывапролджэячсмитьбю.ЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮ,\"№;:?";

pub fn to_ru(s: &str) -> String {
    swap(s, EN, RU)
}
pub fn to_en(s: &str) -> String {
    swap(s, RU, EN)
}
fn swap(s: &str, from: &str, to: &str) -> String {
    s.chars().map(|c| from.chars().position(|f| f == c).and_then(|i| to.chars().nth(i)).unwrap_or(c)).collect()
}

/// Keys that print punctuation in English but letters in Russian. In the English layout they may
/// be part of a Russian word typed by mistake, so a word is not finished until a space.
pub fn letter_in_ru(c: char) -> bool {
    matches!(c, '`' | '[' | ']' | ';' | '\'' | ',' | '.' | '~' | '{' | '}' | ':' | '"' | '<' | '>')
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_ways() {
        assert_eq!(EN.chars().count(), RU.chars().count());
        assert_eq!(to_ru("ghbdtn"), "привет");
        assert_eq!(to_en("руддщ"), "hello");
        assert_eq!(to_ru("[jhjij"), "хорошо");
    }
}
