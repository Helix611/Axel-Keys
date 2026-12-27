//! A bounded second pass on unknown words. The common path and the model stay unchanged.
//! The thresholds are fitted on the dev sets.
use super::*;

// Some computing terms have no entry in this snapshot of the vocabulary: leave them as typed.
const TERMS: &[&str] = &[
    "автокоррект",
    "автозаполнением",
    "автозаполнения",
    "дебажить",
    "задебажить",
    "дебажу",
    "вебхук",
    "webhook",
    "webhooks",
    "bitbucket",
    "автокорректа",
    "автокорректом",
    "автокорректор",
    "автокорректора",
    "автокоррекция",
    "автокоррекции",
    "автокоррекцию",
    "автодополнение",
    "автодополнения",
    "микросервис",
    "микросервиса",
    "автозаполнение",
    "автозамена",
    "автозамену",
    "автокорректу",
    "автокорректе",
    "автокоррекцией",
    "автокорректором",
    "автоисправление",
    "автоисправления",
    "автоисправлений",
    "автоисправлением",
    "автозамены",
    "автозапуск",
    "автозапуска",
    "оптимизация",
    "оптимизацию",
    "оптимизации",
    "интерфейса",
    "интерфейс",
    "интерфейсе",
    "производительность",
    "производительности",
    "видеокарта",
    "видеокарты",
    "видеокарту",
    "видеопамять",
    "многопоточность",
    "многопоточный",
    "нейросеть",
    "нейросети",
    "нейросетей",
    "фризит",
    "фризы",
    "фризов",
    "фризить",
    "автосохранение",
    "автосохранения",
    "авторизация",
    "переустановка",
    "переустановить",
    "autocorrect",
    "autocorrection",
    "autocomplete",
    "autocompletion",
    "microservice",
    "multithreading",
    "multithreaded",
];

pub(super) fn technical(w: &str) -> bool {
    matches!(
        w,
        "systemd"
            | "wayland"
            | "xorg"
            | "rustfmt"
            | "rustup"
            | "vscode"
            | "opencode"
            | "vesktop"
            | "vencord"
            | "libreoffice"
            | "flatpak"
            | "pipewire"
            | "pulseaudio"
            | "appimage"
    ) || TERMS.contains(&w)
}

/// A term with exactly one inner letter left out: `автокорект`. Two such terms cancel each other, and
/// the beginning of a term is a word still being typed.
pub(super) fn omission(typed: &str) -> Option<&'static str> {
    if typed.chars().count() < 9 || TERMS.iter().any(|w| w.starts_with(typed)) {
        return None;
    }
    let lacks = |w: &str| {
        w.char_indices().skip(1).any(|(i, c)| {
            let rest = &w[i + c.len_utf8()..];
            !rest.is_empty() && typed.strip_prefix(&w[..i]) == Some(rest)
        })
    };
    let mut found = TERMS.iter().copied().filter(|w| lacks(w));
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

// The frequency table also contains common misspellings. Do not finish a
// correction halfway if there is an unambiguous standard spelling.
pub(super) fn normalize(w: &str) -> Option<&'static str> {
    Some(match w {
        "здраствуйте" | "здравстуйте" => "здравствуйте",
        "пожалуста" | "пожалуйсто" => "пожалуйста",
        "програмирование" => "программирование",
        "извените" => "извините",
        "обизательно" | "обезательно" => "обязательно",
        "независемо" => "независимо",
        _ => return None,
    })
}

// Bit-parallel optimal string alignment distance. One bit per input letter, including
// the last one. A swap uses the previous column, never an already swapped letter.
struct Pattern {
    masks: [u64; 65],
    n: usize,
}
impl Pattern {
    fn new(a: &[u8]) -> Self {
        let mut masks = [0; 65];
        for (i, &c) in a.iter().enumerate() {
            masks[c as usize] |= 1 << i;
        }
        Self { masks, n: a.len() }
    }
    fn distance(&self, b: &[u8]) -> usize {
        let mut d = self.n;
        let end = 1u64 << (d - 1);
        let (mut pos, mut neg, mut prev, mut last) = (!0u64, 0u64, 0u64, 0u64);
        for &c in b {
            let eq = self.masks[c as usize];
            let swap = ((!last & eq) << 1) & prev;
            let same = ((eq & pos).wrapping_add(pos) ^ pos) | eq | neg | swap;
            let up = neg | !(same | pos);
            let down = pos & same;
            d += usize::from(up & end != 0);
            d -= usize::from(down & end != 0);
            let pushed = (up << 1) | 1;
            neg = pushed & same;
            pos = (down << 1) | !(same | pushed);
            prev = eq;
            last = same;
        }
        d
    }
}

pub(super) fn layout_distance(mapped: &str, target: &str) -> usize {
    let codes = |s: &str| s.chars().map(crate::vocab::code).collect::<Vec<_>>();
    let input = codes(mapped);
    if !(1..=32).contains(&input.len()) {
        return usize::MAX;
    }
    Pattern::new(&input).distance(&codes(target))
}

// Re-score only the shortlist. Costs in hundredths of an edit. Swaps and repeated
// keys are characteristic typing errors, and should not cost two substitutions.
fn cost(slips: &Slips, a: &[u8], b: &[u8], contextual: bool) -> f32 {
    let mut dp = [[0u16; 33]; 3];
    for j in 1..=a.len() {
        dp[0][j] = 105 * j as u16;
    }
    for (i, &c) in b.iter().enumerate() {
        let r = (i + 1) % 3;
        let prev = i % 3;
        let omit = if i > 0 && c == b[i - 1] { 62 } else { 98 };
        dp[r][0] = dp[prev][0] + omit;
        for (j, &x) in a.iter().enumerate() {
            let sub = if c == x {
                0
            } else if slips.sounds_like(c, x) {
                75
            } else if slips.is_near(c, x) {
                74
            } else if contextual {
                125
            } else {
                132
            };
            let extra = if j > 0 && x == a[j - 1] {
                36
            } else if contextual {
                137
            } else {
                125
            };
            let mut v = (dp[prev][j] + sub).min(dp[prev][j + 1] + omit).min(dp[r][j] + extra);
            if i > 0 && j > 0 && a[j - 1] == c && b[i - 1] == x {
                v = v.min(dp[(i + 2) % 3][j - 1] + 50);
            }
            dp[r][j + 1] = v;
        }
    }
    f32::from(dp[b.len() % 3][a.len()]) / 100.
}

// Only an extra cue on top of the edit distance. Never replace based on sound alone.
fn sound(w: &str) -> impl Iterator<Item = char> + '_ {
    let mut prev = ' ';
    w.chars().filter_map(move |c| {
        let c = match c {
            'ь' | 'ъ' => return None,
            'о' | 'я' => 'а',
            'е' | 'ы' => 'и',
            'ф' => 'в',
            'п' => 'б',
            'д' => 'т',
            'ж' => 'ш',
            'с' => 'з',
            'к' => 'г',
            _ => c,
        };
        let repeat = prev == c;
        prev = c;
        (!repeat).then_some(c)
    })
}

impl Engine {
    /// The right form of a word with a known mistake in its stem, unless the person or a list has
    /// already settled the word.
    pub(super) fn stem(&self, typed: &str, lang: Lang, me: &Personal) -> Option<String> {
        if !(5..=32).contains(&typed.chars().count()) || self.settled_word(typed, me) {
            return None;
        }
        self.spelling_family(typed, lang).or_else(|| omission(typed).map(str::to_owned)).filter(|w| self.vocab.habit(typed).is_none_or(|h| h == w))
    }

    // Productive misspellings of stems. Preserve the rest of the word verbatim,
    // and require the resulting inflected form to exist in the model.
    pub(super) fn spelling_family(&self, typed: &str, lang: Lang) -> Option<String> {
        let stems: &[(&str, &str)] = if lang == Lang::Ru {
            &[
                ("бессониц", "бессонниц"),
                ("безсон", "бессон"),
                ("бесонниц", "бессонниц"),
                ("коммис", "комис"),
                ("комиси", "комисси"),
                ("професи", "професси"),
                ("одногрупник", "одногруппник"),
                ("однокласник", "одноклассник"),
                ("искуств", "искусств"),
                ("исскуств", "искусств"),
                ("исскусств", "искусств"),
                ("расказ", "рассказ"),
                ("разказ", "рассказ"),
    ("отвествен", "ответствен"),
                ("расчит", "рассчит"),
                ("расматрив", "рассматрив"),
                ("расмотр", "рассмотр"),
                ("подержк", "поддержк"),
                ("обьясн", "объясн"),
                ("обьяв", "объяв"),
                ("обьект", "объект"),
                ("съэконом", "сэконом"),
                ("съимитир", "сымитир"),
                ("здела", "сдела"),
                ("здава", "сдава"),
                ("переодич", "периодич"),
                ("сумашедш", "сумасшедш"),
                ("землятресен", "землетрясен"),
                ("землетресен", "землетрясен"),
                ("щитаю", "считаю"),
                ("щитае", "считае"),
                ("щасть", "счасть"),
                ("лутч", "лучш"),
                ("мозайк", "мозаик"),
                ("коктел", "коктейл"),
                ("компютер", "компьютер"),
                ("компъютер", "компьютер"),
                ("сдесь", "здесь"),
                ("адресс", "адрес"),
                ("безплат", "бесплат"),
                ("празник", "праздник"),
                ("чуств", "чувств"),
                ("учавств", "участв"),
                ("счаслив", "счастлив"),
                ("сщаст", "счаст"),
                ("следущ", "следующ"),
                ("будующ", "будущ"),
                ("пожалуста", "пожалуйста"),
                ("сожелени", "сожалени"),
                ("извен", "извин"),
                ("удевл", "удивл"),
                ("ненавидить", "ненавидеть"),
                ("зарание", "заранее"),
                ("интирес", "интерес"),
                ("конешн", "конечн"),
                ("эксперемент", "эксперимент"),
                ("паралел", "параллел"),
            ]
        } else {
            &[
                ("accomod", "accommod"),
                ("acommod", "accommod"),
                ("acomod", "accommod"),
                ("embarass", "embarrass"),
                ("embarrasment", "embarrassment"),
                ("seperat", "separat"),
                ("definat", "definit"),
                ("difinat", "definit"),
                ("neccess", "necess"),
                ("necesar", "necessar"),
                ("recomend", "recommend"),
                ("pronounciat", "pronunciat"),
                ("reciev", "receiv"),
                ("beleiv", "believ"),
                ("acheiv", "achiev"),
                ("wierd", "weird"),
                ("goverment", "government"),
                ("enviroment", "environment"),
                ("succesful", "successful"),
                ("sucessful", "successful"),
                ("occurence", "occurrence"),
                ("begining", "beginning"),
                ("buisness", "business"),
                ("tommor", "tomor"),
                ("tomorow", "tomorrow"),
                ("writting", "writing"),
                ("maintainance", "maintenance"),
                ("persistant", "persistent"),
                ("independant", "independent"),
                ("apparant", "apparent"),
                ("existance", "existence"),
                ("refering", "referring"),
                ("restaraunt", "restaurant"),
                ("similiar", "similar"),
                ("comming", "coming"),
            ]
        };
        for &(bad, good) in stems {
            if let Some(end) = typed.strip_prefix(bad) {
                let w = format!("{good}{end}");
                if w != typed
                    && self.vocab.is_valid(&w)
                    && !self.vocab.restricted_word(&w)
                    && self.vocab.id(&w).is_some_and(|id| !self.vocab.restricted_id(id) && self.vocab.flag(id) == 0)
                {
                    return Some(w);
                }
            }
        }
        None
    }

    pub(super) fn recover(
        &self,
        p: &Place,
        typed: &str,
        lang: Lang,
        me: &Personal,
        o: &Options,
        old: Option<&str>,
    ) -> Option<String> {
        let a: Vec<_> = typed.chars().map(code).collect();
        let n = a.len();
        if !(5..=32).contains(&n) || a.iter().any(|x| matches!(x, 0 | 27 | 64)) {
            return None;
        }
        let mask = a.iter().fold(0, |m, &c| m | bit(c));
        if mask.count_ones() < 4.min(n as u32 - 2) || !typed.contains(|c| "аеёиоуыэюяaeiouy".contains(c)) {
            return None;
        }
        let v = &self.vocab;
        let contextual = p.prev.is_some();
        // Average surprisal per letter, with both word boundaries. A new word
        // with ordinary letter sequences deserves more trust than keyboard noise.
        let surprise = -v.spelling(typed) / (n + 1) as f32;
        let noise = ((surprise - 2.62) * 1.8).clamp(0., 1.);
        let pat = Pattern::new(&a);
        let repeats = a.windows(2).filter(|p| p[0] == p[1]).count();
        let bold = o.boldness.clamp(0., 1.);
        let radius = ((n + 1) / 2).clamp(2, 6);
        let mut times = [0u8; 65];
        for &x in &a {
            times[x as usize] += 1;
        }
        let mut old_score = None;
        let mut best = (f32::NEG_INFINITY, "", 0usize, 0f32, 0f32, 0f32);
        let mut runner = f32::NEG_INFINITY;
        let mut consider = |w: &'static str, id: Option<u32>| {
            let mut buf = [0; 40];
            let mut len = 0;
            let mut left = times;
            let mut common_letters = 0;
            for c in w.chars() {
                let x = code(c);
                if len == buf.len() || matches!(x, 0 | 27 | 64) {
                    return;
                }
                buf[len] = x;
                len += 1;
                if left[x as usize] > 0 {
                    left[x as usize] -= 1;
                    common_letters += 1;
                }
            }
            if len < 4.max(n.saturating_sub(2).min(5)) || n.max(len) - common_letters > radius {
                return;
            }
            let b = &buf[..len];
            let d = pat.distance(b);
            if d == 0 || d > radius || d * 2 > n.max(len) {
                return;
            }
            let weight = cost(&self.slips, &a, b, contextual);
            let common = id.map_or(9., |id| v.log_count(id));
            let lm = id.map_or(-11., |id| self.lp_id(p, me, id, w)).clamp(-22., 0.);
            let edge = f32::from(a[0] == b[0]) * 0.65 + f32::from(a[n - 1] == b[len - 1]) * 0.65;
            let phonetic = lang == Lang::Ru && n >= 7 && sound(typed).eq(sound(w));
            // Frequency is already included in the contextual prediction. Do not
            // let it override several matching letters or the word ending.
            let prior = if contextual {
                0.60 * lm + 0.21 * common - 3.95 * weight
            } else if lang == Lang::En {
                0.58 * lm + 0.32 * common - 3.8 * weight
            } else {
                0.69 * lm + 0.45 * common - 3.55 * weight
            };
            // Use uninterrupted matches as evidence when several edits compete.
            // Ignore duplicated keys in the length penalty, but discourage losing
            // an entire part of a long word to a much shorter common neighbour.
            let fragments = if n >= 9 {
                let pairs = b.windows(2).filter(|pair| a.windows(2).any(|part| part == *pair)).count();
                let lost = n.saturating_sub(len + repeats);
                0.44 * pairs as f32 - 0.65 * lost as f32
            } else {
                0.
            };
            let score = prior + edge + fragments - 0.55 * d as f32 + if phonetic { 4.6 } else { 0. };
            if Some(w) == old {
                old_score = Some(score);
            }
            if score > best.0 {
                runner = best.0;
                best = (score, w, d, weight, common, lm);
            } else if score > runner {
                runner = score;
            }
        };
        let range = if lang == Lang::Ru { v.ru_start..v.sorted.len() } else { 0..v.ru_start };
        let sieve = crate::simd::Sieve {
            letters: mask,
            lacks: radius as u32,
            others: radius as u32,
            from: (n - radius).max(4) as u8,
            to: (n + radius) as u8,
        };
        crate::simd::sift(&v.letters[range.clone()], &v.lens[range.clone()], &sieve, &mut |i| {
            let k = range.start + i;
            if v.marks(k) & (VALID | HABIT | RUDE) != VALID {
                return;
            }
            let has = v.letters[k];
            let m = v.lens[k] as usize;
            if (has & !mask).count_ones() as usize + n.saturating_sub(m) > radius
                || (mask & !has).count_ones() as usize + m.saturating_sub(n) > radius
            {
                return;
            }
            let id = v.sorted[k] + FIRST_WORD;
            if v.flag(id) & (CAPITALISED | ALL_CAPS) != 0 || v.restricted_id(id) {
                return;
            }
            consider(v.at(k), Some(id));
        });
        let (s, w, d, weight, count, lm) = best;
        if w.is_empty() || v.restricted_word(w) || w.starts_with("сиськ") {
            return None;
        }
        let m = w.chars().count();
        let len = n.max(m) as f32;
        let phonetic = lang == Lang::Ru && sound(typed).eq(sound(w));
        // Don't erase negation, reflexive endings or rare inflections just because a
        // shorter, more common word shares the same stem.
        if lang == Lang::Ru && !phonetic {
            let prefix = typed.chars().zip(w.chars()).take_while(|(a, b)| a == b).count();
            if typed.starts_with("не")
                && !w.starts_with("не")
                && typed.chars().rev().zip(w.chars().rev()).take_while(|(a, b)| a == b).count() >= 4
            {
                return None;
            }
            if prefix >= 5 && prefix + 3 >= n.max(m) && m <= n && !technical(w) {
                return None;
            }
        }
        if let Some(previous) = old {
            if m < previous.chars().count() || s - old_score? < 1.8 || count < 6.2 || n < 9 && count < 11.5 {
                return None;
            }
        }
        // The regular search has already rejected close neighbours. Avoid overriding
        // that decision on an uncommon inflection just because boldness is high.
        let bold = if d <= 2 && !technical(w) { bold.min(0.25) } else { bold };
        let r = &self.rules;
        let need = r.recover - 1.2 * bold
            + if n < 7 {
                r.recover_short
            } else if n < 9 && !phonetic {
                r.recover_mid
            } else {
                0.
            }
            + if phonetic { 0. } else { r.recover_plain * (1. - noise) };
        // `интерфейсик` is no slip in `интерфейс`: an ending is not typed by accident.
        if m + 2 <= n && typed.starts_with(w) {
            return None;
        }
        // A much shorter, frequent word can easily win by deleting the distinctive letters.
        // Retain the original unless context supplies strong evidence for such a deletion.
        if m + 2 <= n && lm < -7. && d >= 3 && s - runner < 4. - 2. * bold {
            return None;
        }
        // A vague preference for a shorter word is not evidence that the user
        // added an ending in error. Require a wider lead for such replacements.
        if d >= 3 && n >= 9 && m <= n && !phonetic && lm < -7. && s - runner < need + 0.75 {
            return None;
        }
        if n <= 8 && d >= 3 && lm < -8. && bold < 0.6 && !phonetic {
            return None;
        }
        let density = weight / len;
        if !technical(w) && !phonetic {
            if d >= 3 && surprise < 2.48 && lm < -6.5 {
                return None;
            }
            // A plausible long stem followed by the same inflection can be a
            // different verb. Do not rewrite its middle on frequency alone.
            if d >= 2
                && surprise < 2.20
                && lm < -6.
                && !a.windows(2).any(|p| p[0] == p[1])
                && (weight > 2.3
                    || typed.chars().take(2).eq(w.chars().take(2))
                        && typed.chars().rev().zip(w.chars().rev()).take_while(|(a, b)| a == b).count() >= 4)
            {
                return None;
            }
        }
        if s - runner < need || density > 0.395 + (0.105 + 0.050 * noise) * bold || d == 1 && !technical(w) {
            return None;
        }
        let evidence =
            if d >= 3 && (contextual || n >= 10) { (s - runner - need).clamp(0., 5.) * 0.48 * noise } else { 0. };
        if d >= 3 && !phonetic && lm < -10. && count < 7.5 && weight >= d as f32 + noise * 0.9 && !technical(w) {
            return None;
        }
        if d >= 2 && count + 0.37 * lm + evidence < -0.9 + 6.0 * density - 2.5 * bold {
            return None;
        }
        Some(w.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reference(a: &[u8], b: &[u8]) -> usize {
        let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
        for i in 0..=a.len() {
            for j in 0..=b.len() {
                d[i][j] = if i == 0 || j == 0 {
                    i + j
                } else {
                    let val =
                        (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
                    if i > 1 && j > 1 && a[i - 2] == b[j - 1] && a[i - 1] == b[j - 2] {
                        val.min(d[i - 2][j - 2] + 1)
                    } else {
                        val
                    }
                };
            }
        }
        d[a.len()][b.len()]
    }
    #[test]
    fn one_letter_left_out_of_a_term() {
        assert_eq!(omission("автокорект"), Some("автокоррект"));
        assert_eq!(omission("автокоректу"), Some("автокорректу"));
        assert_eq!(omission("autocorect"), Some("autocorrect"));
        assert_eq!(omission("оптимизаци"), None);
        assert_eq!(omission("автокоррект"), None);
    }
    #[test]
    fn bit_distance_matches_table() {
        let mut seed = 12345u32;
        let mut letters = |n: usize| -> Vec<u8> {
            (0..n)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    ((seed >> 24) % 5) as u8 + 1
                })
                .collect()
        };
        for i in 0..6000 {
            let a = letters(1 + i % 32);
            let b = letters((i / 32) % 39);
            assert_eq!(Pattern::new(&a).distance(&b), reference(&a, &b), "{a:?} {b:?}");
        }
    }
}
