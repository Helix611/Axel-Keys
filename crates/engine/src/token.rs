//! Text to tokens. Training data and live typing go through the same code.

/// Fixed ids at the start of every vocabulary.
pub const UNK: u32 = 0;
pub const BOS: u32 = 1;
pub const NUM: u32 = 2;
pub const OTHER: u32 = 3;
/// Punctuation tokens follow the specials, in this order.
pub const PUNCT: [char; 11] = ['.', ',', '!', '?', ':', ';', '-', '(', ')', '"', '…'];
pub const FIRST_WORD: u32 = 4 + PUNCT.len() as u32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Ru,
    En,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Tok<'a> {
    /// A clean one-script word, original case.
    Word(&'a str, Lang),
    Num,
    Punct(u32),
    /// Links, mail, code, mixed scripts, other alphabets.
    Other,
}

pub fn is_ru(c: char) -> bool {
    matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')
}
pub fn is_en(c: char) -> bool {
    c.is_ascii_alphabetic()
}
pub fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’')
}

pub fn punct_id(c: char) -> Option<u32> {
    let c = match c {
        '«' | '»' | '“' | '”' | '„' => '"',
        '—' | '–' => '-',
        c => c,
    };
    PUNCT.iter().position(|&p| p == c).map(|i| 4 + i as u32)
}

/// Lower case, ё folded to е, typographic apostrophe folded.
pub fn fold(word: &str) -> String {
    word.chars().flat_map(|c| c.to_lowercase()).map(fold_char).collect()
}
pub fn fold_char(c: char) -> char {
    match c {
        'ё' => 'е',
        '’' => '\'',
        c => c,
    }
}

/// Script of a clean word: one alphabet, with inner hyphens (Russian) or apostrophes (English).
pub fn word_lang(w: &str) -> Option<Lang> {
    let (mut ru, mut en, mut prev_joint) = (false, false, true);
    for c in w.chars() {
        if is_ru(c) {
            ru = true;
            prev_joint = false;
        } else if is_en(c) {
            en = true;
            prev_joint = false;
        } else if (c == '-' || is_apostrophe(c)) && !prev_joint {
            prev_joint = true;
        } else {
            return None;
        }
    }
    if prev_joint || ru == en {
        return None;
    }
    if ru && w.chars().any(is_apostrophe) {
        return None;
    }
    if en && w.contains('-') {
        return None;
    }
    Some(if ru { Lang::Ru } else { Lang::En })
}

/// A chunk that must never be read as words: links, mail, handles, paths, snake_case.
pub fn is_junk_chunk(s: &str) -> bool {
    let b = s.as_bytes();
    s.contains('/')
        || s.starts_with("--")
        || s.starts_with('+')
        || s.contains("::")
        || s.starts_with("www.")
        || b.iter().any(|c| {
            matches!(
                c,
                b'@' | b'#'
                    | b'_'
                    | b'\\'
                    | b'='
                    | b'<'
                    | b'>'
                    | b'{'
                    | b'}'
                    | b'~'
                    | b'`'
                    | b'|'
                    | b'$'
                    | b'%'
                    | b'^'
                    | b'&'
                    | b'*'
            )
        })
        || inner_dot(s)
}

/// Domain names and file extensions may contain Cyrillic, digits or capitals. A small letter, a
/// dot and a Russian capital with small letters after it is a forgotten space: `торговле.Теперь`.
fn inner_dot(s: &str) -> bool {
    let mut prev2 = ' ';
    let mut prev = ' ';
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        let sentence = is_ru(prev2) && prev2.is_lowercase() && is_ru(c) && c.is_uppercase()
            && chars.peek().is_none_or(|n| is_ru(*n) && n.is_lowercase());
        if prev == '.' && !sentence && prev2.is_alphanumeric() && c.is_alphanumeric() && (prev2.is_alphabetic() || c.is_alphabetic()) {
            return true;
        }
        prev2 = prev;
        prev = c;
    }
    false
}

/// Offset immediately after the last whitespace, including non-breaking spaces.
pub fn chunk_start(text: &str) -> usize {
    text.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8())
}

pub fn tokenize<'a>(line: &'a str, mut emit: impl FnMut(Tok<'a>)) {
    for chunk in line.split_whitespace() {
        if is_junk_chunk(chunk) {
            emit(Tok::Other);
            continue;
        }
        let mut it = chunk.char_indices().peekable();
        while let Some((start, c)) = it.next() {
            if c.is_alphanumeric() {
                let mut end = start + c.len_utf8();
                while let Some(&(i, n)) = it.peek() {
                    let joins = n.is_alphanumeric()
                        || ((n == '-' || is_apostrophe(n) || (n == '.' || n == ',') && prev_digit(chunk, i))
                            && chunk[i + n.len_utf8()..].chars().next().is_some_and(|x| {
                                if n == '.' || n == ',' { x.is_ascii_digit() } else { x.is_alphabetic() }
                            }));
                    if !joins {
                        break;
                    }
                    end = i + n.len_utf8();
                    it.next();
                }
                emit_run(&chunk[start..end], &mut emit);
            } else if c == '.' && chunk[start..].starts_with("...") {
                while it.peek().is_some_and(|&(_, n)| n == '.') {
                    it.next();
                }
                emit(Tok::Punct(punct_id('…').unwrap()));
            } else if let Some(id) = punct_id(c) {
                emit(Tok::Punct(id));
            } else if !is_apostrophe(c) {
                emit(Tok::Other);
            }
        }
    }
}

fn prev_digit(s: &str, i: usize) -> bool {
    s[..i].chars().next_back().is_some_and(|c| c.is_ascii_digit())
}

fn emit_run<'a>(run: &'a str, emit: &mut impl FnMut(Tok<'a>)) {
    if let Some(l) = word_lang(run) {
        emit(Tok::Word(run, l));
    } else if run.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') {
        emit(Tok::Num);
    } else if run.contains('-') {
        for (i, part) in run.split('-').enumerate() {
            if i > 0 {
                emit(Tok::Punct(punct_id('-').unwrap()));
            }
            if !part.is_empty() {
                match word_lang(part) {
                    Some(l) => emit(Tok::Word(part, l)),
                    None if part.chars().all(|c| c.is_ascii_digit()) => emit(Tok::Num),
                    None => emit(Tok::Other),
                }
            }
        }
    } else {
        emit(Tok::Other);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn show(s: &str) -> String {
        let mut v = vec![];
        tokenize(s, |t| {
            v.push(match t {
                Tok::Word(w, _) => fold(w),
                Tok::Num => "<n>".into(),
                Tok::Punct(p) => PUNCT[p as usize - 4].to_string(),
                Tok::Other => "<o>".into(),
            })
        });
        v.join(" ")
    }
    #[test]
    fn protects_literal_chunks() {
        for s in ["site.RU", "сайт.рф", "foo/bar", "/cmd", "--config", "dir/a", "std::path", "Данные.CSV", "отчёт.ДОК"] {
            assert!(is_junk_chunk(s), "{s}");
        }
        for s in ["да.", "всё...", "«Слово»", "can't", "торговле.Теперь", "пошёл.Я"] {
            assert!(!is_junk_chunk(s), "{s}");
        }
    }

    #[test]
    fn splits() {
        assert_eq!(show("Привет, как-то ещё раз..."), "привет , как-то еще раз …");
        assert_eq!(show("Don't go to site.ru at 12.30!"), "don't go to <o> at <n> !");
        assert_eq!(show("well-known ab12 мой_код «да»"), "well - known <o> <o> \" да \"");
        assert_eq!(show("їжа a@b.com ok"), "<o> <o> ok");
    }
}
