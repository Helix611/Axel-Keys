//! Decides what to do with a word that was just finished, and what is likely to come next.
use crate::habits::{Lesson, SURE};
use crate::keys;
use crate::lists::{Lists, Lookup};
use crate::lm::{Lm, LmState};
use crate::pack::Pack;
use crate::personal::{Example, OWN_AFTER, Personal, Tuned, log_sum};
use crate::secrets::looks_secret;
use crate::simd::Whole;
use crate::slips::{Costs, Slips};
use crate::token::*;
use crate::vocab::*;
use serde::{Deserialize, Serialize};

#[path = "chooser.rs"]
pub mod chooser;
#[path = "grammar.rs"]
mod grammar;
#[path = "look.rs"]
pub mod look;
#[path = "number.rs"]
mod number;
#[path = "rank.rs"]
mod rank;
#[path = "recovery.rs"]
mod recovery;
#[path = "spacing.rs"]
mod spacing;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Options {
    /// 0 = only when certain, 1 = fix almost everything.
    pub boldness: f32,
    pub typos: bool,
    pub layout: bool,
    pub mixed_layout: bool,
    pub protect_names: bool,
    /// `саша` -> `Саша`.
    pub names: bool,
    pub caps_slip: bool,
    pub capitals: bool,
    pub split: bool,
    pub yo: bool,
    /// Reconsider the previous word when the next one shows it was wrong.
    pub second_look: bool,
    /// `он он` -> `он`.
    pub doubles: bool,
    pub commas: bool,
    /// `он приехала`, `одеть куртку`, `хочем`.
    pub grammar: bool,
    pub english_grammar: bool,
    /// The abbreviations that came with the program.
    pub common_short: bool,
    /// Suggest several words at once when they are very likely.
    pub phrases: bool,
    /// Legacy settings key, no longer selects an application mode.
    pub troll: bool,
    /// `кто то` -> `кто-то`, `что нибудь`, `всё таки`, `во первых`.
    pub hyphens: bool,
    /// Ukrainian words written with Russian letters are left as typed: `дякую` is no `дикую`.
    pub ukrainian: bool,
}
impl Default for Options {
    fn default() -> Self {
        Options {
            boldness: 0.25,
            typos: true,
            layout: true,
            mixed_layout: true,
            protect_names: false,
            names: true,
            caps_slip: true,
            capitals: true,
            split: true,
            yo: true,
            second_look: true,
            doubles: true,
            commas: true,
            grammar: true,
            english_grammar: false,
            common_short: false,
            phrases: true,
            troll: false,
            hyphens: true,
            ukrainian: true,
        }
    }
}

/// Text typed in the current field before the word in question.
#[derive(Clone, Copy)]
pub struct Field<'a> {
    pub before: &'a str,
    /// `before` begins where the message itself begins.
    pub from_start: bool,
    /// Explicit style override for offline model comparisons; the app uses automatic context.
    pub troll: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Typo,
    Layout,
    Split,
    CapsSlip,
    Capital,
    Yo,
    /// An abbreviation written out.
    Short,
    Double,
    Comma,
    Grammar,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fix {
    /// How many characters of `Field::before` are replaced too.
    pub back: usize,
    pub text: String,
    pub kind: Kind,
    /// The layout the person meant to be in.
    pub layout: Option<Lang>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Completion {
    /// What to type after what is already there.
    pub rest: String,
    pub probability: f32,
}

/// Numbers fitted on held-out text, never on the benchmark.
#[derive(Clone, Debug)]
pub struct Rules {
    pub lm_weight: f32,
    pub reach: f32,
    pub valid_bonus: f32,
    pub name_bonus: f32,
    pub known_margin: f32,
    pub split_cost: f32,
    pub layout_cost: f32,
    pub tsya_cost: f32,
    pub miss_cost: f32,
    pub unk_prefix: f32,
    pub heat: f32,
    /// A valid word is never less likely than this below "some unknown word".
    pub valid_floor: f32,
    /// Two words without a common one among them are rarely glued by accident.
    pub rare_split: f32,
    /// An unknown word whose ending alone differs is probably another form of the same word.
    pub ending: f32,
    pub habit_cost: f32,
    /// The person often puts one real word instead of another by mistake.
    pub mixed_cost: f32,
    /// When the typed thing is surely no word, the best guess needs this much less confidence.
    pub nonword_ease: f32,
    /// A long word may hold more slips: extra reach for each letter past the eighth.
    pub long_reach: f32,
    /// Price of believing in a word that only the big list of forms knows.
    pub rare_cost: f32,
    /// Something no list of words has is a mangled word sooner than a new one.
    pub nonword: f32,
    /// Second look for badly mangled words, when the first finds nothing convincing.
    pub far_reach: f32,
    /// How sure the second look must be to change the previous word.
    pub look_need: f32,
    /// How far behind a reading may start and still be weighed at the second look.
    pub look_slack: f32,
    /// How much better a text must read with a comma, or with the verb agreeing with its subject.
    pub comma_margin: f32,
    pub agree_margin: f32,
    /// The price of a form of the wrong number after the word before: `новый ключи`.
    pub number_cost: f32,
    /// How sure the rank head must be to fix a word of up to three letters, one simple slip, or more.
    pub rank_short: f32,
    pub rank_simple: f32,
    pub rank_far: f32,
    /// By how much the chooser must prefer another reading to the one that stands, for the word
    /// just typed and for the one before it.
    pub choose_now: f32,
    pub choose_later: f32,
    /// Added to the margin when the rules would leave the word as typed.
    pub choose_new: f32,
    /// How likely a whole phrase must be to be suggested past its first word.
    pub phrase_floor: f32,
    /// How far ahead of the next reading a badly mangled word's one must be (recovery.rs), and by how
    /// much more in a word of up to eight letters and of up to six.
    pub recover: f32,
    pub recover_mid: f32,
    pub recover_short: f32,
    /// More still when the letters follow each other as in an ordinary word: `криптан`, `webhook`.
    pub recover_plain: f32,
    /// Below this frequency a word does not replace another form of itself.
    pub rare_form: f32,
    /// More than one slip in an unknown word with a capital inside a sentence: 1 leaves it alone.
    pub far_names: f32,
}
impl Default for Rules {
    fn default() -> Self {
        Rules {
            lm_weight: 1.05,
            reach: 13.5,
            valid_bonus: 5.0,
            name_bonus: 3.5,
            known_margin: 3.1,
            split_cost: 8.5,
            layout_cost: 3.5,
            tsya_cost: 2.7,
            miss_cost: 2.2,
            unk_prefix: 1.06,
            heat: 0.96,
            valid_floor: -13.0,
            rare_split: 4.0,
            ending: 0.5,
            habit_cost: 2.5,
            mixed_cost: 2.0,
            nonword_ease: 0.35,
            long_reach: 0.8,
            rare_cost: 0.0,
            nonword: 2.0,
            far_reach: 28.0,
            look_need: 0.7,
            look_slack: 0.0,
            comma_margin: 0.0,
            agree_margin: 0.0,
            number_cost: 3.0,
            rank_short: 0.84,
            rank_simple: 0.64,
            rank_far: 0.76,
            choose_now: 1.0,
            choose_later: 1.0,
            choose_new: 2.0,
            phrase_floor: 0.3,
            recover: 1.0,
            recover_mid: 1.5,
            recover_short: 1.0,
            recover_plain: 4.0,
            rare_form: 4.5,
            far_names: 1.0,
        }
    }
}

pub struct Engine {
    pub vocab: Vocab,
    pub lm: Lm,
    pub slips: Slips,
    pub rules: Rules,
    /// The trained layer that came with the program, for people without one of their own.
    pub base: Option<Tuned>,
    pub lists: Lookup,
    state: LmState,
    /// The places asked about last, newest at the end: a word is looked at again together with the next.
    cached: Vec<CachedHead>,
    /// The last searches for similar words: what was typed, how far, what was found.
    searches: Vec<Search>,
}

struct Search {
    typed: Vec<u8>,
    reach: f32,
    found: Vec<(usize, f32)>,
}

/// The projected state and the exact bias table together determine the output.
/// A new personal layer cannot accidentally reuse logits from the previous one.
struct CachedHead {
    h: Vec<f32>,
    bias: Option<rustc_hash::FxHashMap<u32, f32>>,
    whole: std::sync::Arc<Whole>,
    head: std::sync::Arc<[f32]>,
    z: f32,
}

/// The most frequent tokens stand in for the whole vocabulary when probabilities are normalised.
pub const HEAD: usize = 12_000;

/// The model's view of one place in the text.
struct Place {
    head: std::sync::Arc<[f32]>,
    h: std::sync::Arc<Whole>,
    z: f32,
    unk: f32,
    prev: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Lower,
    Title,
    Upper,
    Mixed,
}

fn case_of(w: &str) -> Case {
    let (mut up, mut low) = (0, 0);
    for c in w.chars() {
        up += c.is_uppercase() as u32;
        low += c.is_lowercase() as u32;
    }
    let first = w.chars().next().is_some_and(|c| c.is_uppercase());
    match (up, low) {
        (0, _) => Case::Lower,
        (1, _) if first => Case::Title,
        (_, 0) => Case::Upper,
        _ => Case::Mixed,
    }
}

fn title(w: &str) -> String {
    if let Some(city) = w.strip_prefix("санкт-") {
        return format!("Санкт-{}", title(city));
    }
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Split a chunk into what stands before the last word, the word, and the signs after it.
fn core(chunk: &str) -> (&str, &str, &str) {
    let inside = |c: char| c.is_alphanumeric() || c == '-' || is_apostrophe(c);
    let end = chunk.trim_end_matches(|c: char| !c.is_alphanumeric()).len();
    let start = chunk[..end].char_indices().rev().take_while(|&(_, c)| inside(c)).last().map_or(end, |(i, _)| i);
    let word = &chunk[start..end];
    let lead = word.len() - word.trim_start_matches(|c: char| !c.is_alphanumeric()).len();
    (&chunk[..start + lead], &chunk[start + lead..end], &chunk[end..])
}

/// Copy the capital letters of `like` onto `w` (same length, only ё differs).
fn recase(w: &str, like: &str) -> String {
    w.chars()
        .zip(like.chars())
        .map(|(a, b)| if b.is_uppercase() { a.to_uppercase().next().unwrap_or(a) } else { a })
        .collect()
}

/// Same word up to its last two letters.
fn ending(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    same + 2 >= a.len().max(b.len()) && same + 1 <= a.len().min(b.len())
}

/// Two forms of one Russian noun: a stem of five letters or more with the usual endings.
fn same_stem(a: &str, b: &str) -> bool {
    const ENDS: &[&str] = &[
        "", "а", "у", "ы", "и", "е", "ов", "ом", "ам", "ами", "ах", "ой", "ей", "ев", "ем", "я", "ю", "ям", "ями", "ях",
    ];
    let same: usize = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    a[..same].chars().count() >= 5 && ENDS.contains(&&a[same..]) && ENDS.contains(&&b[same..])
}

/// Words that take `-то`, `-либо` and `-нибудь`.
const INDEFINITE: &[&str] = &[
    "кто",
    "кого",
    "кому",
    "кем",
    "ком",
    "что",
    "чего",
    "чему",
    "чем",
    "где",
    "куда",
    "откуда",
    "когда",
    "как",
    "какой",
    "какая",
    "какое",
    "какие",
    "какого",
    "какому",
    "каким",
    "каком",
    "какую",
    "какой",
    "каких",
    "какими",
    "чей",
    "чья",
    "чьё",
    "чье",
    "чьи",
    "чьего",
    "чьей",
    "почему",
    "зачем",
    "сколько",
    "отчего",
];
/// Words that take `-ка`.
const URGING: &[&str] = &[
    "ну",
    "давай",
    "давайте",
    "смотри",
    "посмотри",
    "подожди",
    "погоди",
    "дай",
    "скажи",
    "глянь",
    "слушай",
    "иди",
    "покажи",
];

/// After `по` these are one word with it, unless a noun they agree with follows: `по-моему`,
/// but `по моему мнению`.
const PO_AGREEING: &[&str] = &[
    "моему",
    "твоему",
    "нашему",
    "вашему",
    "своему",
    "ихнему",
    "другому",
    "новому",
    "старому",
    "прежнему",
    "настоящему",
    "хорошему",
    "плохому",
    "разному",
    "любому",
    "всякому",
    "умному",
    "крупному",
    "быстрому",
    "тихому",
];
/// After `по` these are always one word with it.
const PO_ALWAYS: &[&str] = &[
    "русски",
    "английски",
    "украински",
    "белорусски",
    "немецки",
    "французски",
    "испански",
    "итальянски",
    "польски",
    "китайски",
    "японски",
    "корейски",
    "турецки",
    "арабски",
    "казахски",
    "татарски",
    "братски",
    "человечески",
    "пацански",
    "дружески",
    "мужски",
    "женски",
    "детски",
    "свойски",
    "царски",
    "зверски",
    "свински",
    "дурацки",
];

/// Two words that are one with a hyphen: `из за`, `кое что`, `кто то`. Returns how far back the first
/// one begins, the first one, and whether the model must agree (`что то` may be `что то место`).
/// `closed`: a sign stands right after the second word, so no noun can follow it.
fn hyphen<'a>(before: &'a str, word: &str, closed: bool) -> Option<(usize, &'a str, bool)> {
    let first = before.strip_suffix(' ')?;
    let at = first.char_indices().rev().take_while(|(_, c)| c.is_alphanumeric() || *c == '-').last()?.0;
    let first = &first[at..];
    if first.contains('-') {
        return None;
    }
    let f = fold(first);
    let pair = match f.as_str() {
        "из" => matches!(word, "за" | "под"),
        "кое" => matches!(
            word,
            "что"
                | "кто"
                | "как"
                | "где"
                | "чего"
                | "какие"
                | "какой"
                | "кого"
                | "кому"
                | "куда"
                | "какая"
                | "каких"
        ),
        "по" => PO_ALWAYS.contains(&word) || closed && PO_AGREEING.contains(&word),
        "во" => matches!(word, "первых" | "вторых" | "третьих" | "четвёртых" | "четвертых" | "пятых"),
        "всё" | "все" | "так" | "опять" | "довольно" | "наконец" | "верно" => {
            word == "таки"
        }
        w if URGING.contains(&w) => word == "ка",
        // `если что то звони`: most often `если что` and a `то` of its own; left as typed.
        "что" if word == "то" && fold(before[..at].trim_end().rsplit([' ', '\n']).next().unwrap_or("")) == "если" => {
            false
        }
        w if INDEFINITE.contains(&w) => matches!(word, "то" | "либо" | "нибудь" | "нибуть"),
        _ => false,
    };
    // `что то` and `чем то` are often a word and `то` of its own: `знаю, что то место`.
    // `во вторых` that does not open a clause may be `сидим во вторых рядах`.
    let lead = before[..at].trim_end();
    let opens = lead.is_empty()
        || lead.ends_with(['.', ',', '!', '?', ':', ';', '…', '(', '\n'])
        || matches!(
            fold(lead.rsplit([' ', '\n']).next().unwrap_or("")).as_str(),
            "а" | "и" | "ну" | "но" | "вот" | "так"
        );
    let ask = word == "то" && matches!(f.as_str(), "что" | "чем" | "чему" | "как" | "когда") || f == "во" && !opens;
    pair.then(|| (first.chars().count() + 1, first, ask))
}

/// The word before is Russian, and so is most of the line.
fn among_russian(before: &str) -> bool {
    let line = before.rsplit('\n').next().unwrap_or("");
    let script = |w: &str| (w.chars().any(is_ru), w.chars().any(is_en));
    let last = line.split_whitespace().next_back().map(script);
    let (ru, en) = line.split_whitespace().map(script).fold((0, 0), |n, s| (n.0 + s.0 as u32, n.1 + s.1 as u32));
    last == Some((true, false)) && ru >= en
}

/// A word after these is somebody's name.
const CALLED: &[&str] = &[
    "зовут",
    "звали",
    "звать",
    "зовите",
    "дядя",
    "дяди",
    "дяде",
    "дядю",
    "дядей",
    "тетя",
    "тети",
    "тете",
    "тетю",
    "тетей",
    "баба",
    "бабы",
    "бабе",
    "бабу",
    "дед",
    "деда",
    "деду",
    "сестра",
    "сестры",
    "сестре",
    "сестру",
    "брат",
    "брата",
    "брату",
    "братом",
    "подруга",
    "подруги",
    "подруге",
    "подругу",
    "подругой",
    "госпожа",
    "господин",
    "девушку",
    "сына",
    "дочку",
    "дочь",
    "мужа",
    "жену",
    "внучка",
    "внук",
];

/// Mean log-probability of a letter above which a word nobody knows reads like a name.
const NAME_LIKE: f32 = -3.5;

/// How much better a text must read without the comma for it to be taken away again.
const STRAY: f32 = 4.0;

/// How unlikely it is to type a piece of a word twice.
const REPEAT_COST: f32 = 5.5;

/// The word without a piece of two to five letters that stands in it twice in a row.
fn unrepeat(typed: &str) -> Vec<String> {
    let c: Vec<char> = typed.chars().collect();
    let mut v: Vec<String> = vec![];
    for k in 2..=5 {
        for i in 0..(c.len() + 1).saturating_sub(2 * k) {
            // `мммм` is said on purpose, and a doubled letter is an ordinary slip handled elsewhere.
            if c[i..i + k] == c[i + k..i + 2 * k] && c[i..i + k].iter().any(|&x| x != c[i]) {
                let w: String = c[..i].iter().chain(&c[i + k..]).collect();
                if !v.contains(&w) {
                    v.push(w);
                }
            }
        }
    }
    v
}

/// `учится` and `учиться`.
fn tsya(a: &str, b: &str) -> bool {
    fn cut(s: &str) -> Option<(&str, bool)> {
        s.strip_suffix("ться").map(|x| (x, true)).or(s.strip_suffix("тся").map(|x| (x, false)))
    }
    matches!((cut(a), cut(b)), (Some(x), Some(y)) if x.0 == y.0 && x.1 != y.1)
}

impl Engine {
    pub fn open(data: &'static [u8]) -> Option<Engine> {
        let p = Pack::open(data)?;
        let lm = Lm::load(&p);
        Some(Engine {
            vocab: Vocab::load(&p),
            state: lm.state(),
            cached: vec![],
            searches: vec![],
            lm,
            slips: Slips::new(Costs::default()),
            rules: Rules::default(),
            base: None,
            lists: Lookup::default(),
        })
    }

    /// The person's own words, unwanted words and abbreviations.
    pub fn set_lists(&mut self, lists: &Lists) {
        self.lists = lists.lookup();
        self.vocab.ban(&lists.banned);
    }

    /// Tokens of the text so far and the spelling of the last word.
    pub fn tokens(&self, f: &Field) -> (Vec<u32>, Option<String>) {
        let mut v = vec![];
        let mut prev = None;
        let lines: Vec<&str> = f.before.split('\n').collect();
        for (i, line) in lines.iter().enumerate() {
            // Two start marks in a row have a meaning of their own, so empty lines are skipped.
            if i + 1 < lines.len() && line.trim().is_empty() {
                continue;
            }
            if i > 0 || f.from_start || v.is_empty() {
                v.push(BOS);
                if f.troll || crate::style::casual_line(line) {
                    // The model was taught that a doubled start mark means this style.
                    v.push(BOS);
                }
                prev = None;
            }
            tokenize(line, |t| {
                v.push(match t {
                    Tok::Word(w, _) => {
                        let w = fold(w);
                        let id = self.vocab.id(&w).unwrap_or(UNK);
                        prev = Some(w);
                        id
                    }
                    Tok::Num => NUM,
                    Tok::Punct(p) => p,
                    Tok::Other => OTHER,
                })
            });
        }
        (v, prev)
    }

    fn place(&mut self, tokens: &[u32], prev: Option<String>, me: &Personal) -> Place {
        let mut h = self.lm.read(&mut self.state, tokens).to_vec();
        let layer = me.tuned.as_ref().or(self.base.as_ref());
        if let Some(t) = layer {
            t.apply(&mut h);
        }
        let bias = layer.map(|t| &t.bias);
        if let Some(i) = self.cached.iter().rposition(|c| c.h == h && c.bias.as_ref() == bias) {
            let cache = self.cached.remove(i);
            self.cached.push(cache);
            let cache = &self.cached[self.cached.len() - 1];
            let z = cache.z;
            return Place {
                unk: cache.head[UNK as usize] - z,
                h: cache.whole.clone(),
                head: cache.head.clone(),
                z,
                prev,
            };
        }
        let whole = std::sync::Arc::new(self.lm.whole(&h));
        let mut head = self.lm.head(&whole, HEAD);
        if let Some(t) = layer {
            t.shift(&mut head);
        }
        let z = log_sum(&head);
        let head: std::sync::Arc<[f32]> = head.into();
        let bias = bias.cloned();
        if self.cached.len() > 2 {
            self.cached.remove(0);
        }
        self.cached.push(CachedHead { h, whole: whole.clone(), head: head.clone(), bias, z });
        Place { unk: head[UNK as usize] - z, h: whole, head, z, prev }
    }

    /// Words within `reach` of what was typed. A word is looked at again together with the next one,
    /// so the last searches are kept; one that went as far as `enough` serves too.
    /// `real`: the typed word is a correct one.
    pub(super) fn near(&mut self, typed: &[u8], reach: f32, enough: f32, real: bool) -> Vec<(usize, f32)> {
        let kept = self.searches.iter().filter(|s| s.typed == typed && s.reach >= enough);
        if let Some(s) = kept.max_by(|a, b| a.reach.total_cmp(&b.reach)) {
            return s.found.iter().copied().filter(|x| x.1 <= reach).collect();
        }
        let mut found = vec![];
        if real {
            self.slips.close_as_usual(&self.vocab, typed, reach, &mut found);
        } else {
            self.slips.close(&self.vocab, typed, reach, &mut found);
        }
        if self.searches.len() > 3 {
            self.searches.remove(0);
        }
        self.searches.push(Search { typed: typed.to_vec(), reach, found: found.clone() });
        found
    }

    /// How likely each of `words` makes `next`, right after `tokens`.
    fn followed(&mut self, tokens: &[u32], words: &[String], next: u32, me: &Personal) -> Vec<f32> {
        if words.is_empty() {
            return vec![];
        }
        let ids: Vec<u32> = words.iter().map(|w| self.vocab.id(w).unwrap_or(UNK)).collect();
        let mut h = self.lm.peek(&mut self.state, tokens, &ids);
        let layer = me.tuned.as_ref().or(self.base.as_ref());
        if let Some(t) = layer {
            h.chunks_exact_mut(self.lm.d).for_each(|h| t.apply(h));
        }
        let h = self.lm.whole(&h);
        let n = HEAD.min(self.lm.vocab);
        let mut heads = self.lm.part(&h, 0, n);
        let far = if (next as usize) < n { vec![] } else { self.lm.part(&h, next as usize, 1) };
        heads
            .chunks_exact_mut(n)
            .enumerate()
            .map(|(k, head)| {
                if let Some(t) = layer {
                    t.shift(head);
                }
                let score = match head.get(next as usize) {
                    Some(s) => *s,
                    None => far[k] + layer.map_or(0.0, |t| t.bias(next)),
                };
                score - log_sum(head)
            })
            .collect()
    }

    fn lp_id(&self, p: &Place, me: &Personal, id: u32, w: &str) -> f32 {
        me.mix(self.score(p, me, id), p.prev.as_deref(), w)
    }

    fn lp(&self, p: &Place, me: &Personal, w: &str) -> f32 {
        me.mix(self.lp_alone(p, me, w), p.prev.as_deref(), w)
    }

    fn score(&self, p: &Place, me: &Personal, id: u32) -> f32 {
        if let Some(score) = p.head.get(id as usize) {
            return score - p.z;
        }
        self.lm.logit(&p.h, id) + me.tuned.as_ref().or(self.base.as_ref()).map_or(0.0, |t| t.bias(id)) - p.z
    }

    /// What the model says without the person's counts.
    fn lp_alone(&self, p: &Place, me: &Personal, w: &str) -> f32 {
        if let Some(id) = self.vocab.id(w) {
            return self.score(p, me, id);
        }
        let s = self.vocab.spelling(w);
        let known = self.vocab.is_valid(w);
        p.unk + if known { (s + self.rules.valid_bonus).max(self.rules.valid_floor) } else { s }
    }

    /// The model is asked whether `что-то` is meant rather than `что` and a `то` of its own: the
    /// joined word must be at least a third as likely as the first word alone, where it stands.
    fn hyphen_likely(&mut self, f: &Field, first: &str, second: &str, me: &Personal) -> bool {
        let joined = format!("{}-{second}", fold(first));
        let (tokens, _) = self.tokens(f);
        if tokens.len() < 2 || self.vocab.id(&joined).is_none() {
            return false;
        }
        let p = self.place(&tokens[..tokens.len() - 1], None, me);
        let gain = self.lp(&p, me, &joined) - self.lp(&p, me, &fold(first));
        // At the start of a clause, where `то` of its own would be a rare next word, a rarer joined word
        // is still the better reading: `что то случилось`. Further in it may be `помню, как то было`.
        let lead = f.before.trim_end();
        let lead = lead[..lead.len() - first.len()].trim_end();
        if !lead.is_empty() && !lead.ends_with(['.', '!', '?', '…', '(', '\n']) {
            return gain > -2.0;
        }
        let after = self.place(&tokens, None, me);
        gain > self.lp(&after, me, second).min(-2.0)
    }

    /// A Ukrainian word, or a word of a line written in Ukrainian.
    pub(super) fn ukrainian(&self, before: &str, folded: &str) -> bool {
        let cyrillic = folded.chars().next().is_some_and(is_ru);
        cyrillic && (crate::ukrainian::word(folded) && !self.vocab.is_valid(folded) || crate::ukrainian::line(before))
    }

    fn known(&self, me: &Personal, w: &str) -> bool {
        self.vocab.is_valid(w) || me.knows(w) || self.lists.own(w).is_some()
    }

    fn safe_automatic_text(&self, text: &str) -> bool {
        let mut safe = true;
        tokenize(text, |token| {
            if let Tok::Word(word, _) = token {
                safe &= !self.vocab.unfit(&fold(word));
            }
        });
        safe
    }

    /// Live automatic edits use only the shipped model. An undo still applies to its current
    /// edit, but old corrections or a locally trained suggestion layer cannot force a replacement.
    pub fn correct_base(&mut self, f: &Field, chunk: &str, o: &Options) -> Option<Fix> {
        self.correct(f, chunk, &Personal::default(), o)
    }

    /// What should replace `chunk` (everything since the last space), if anything.
    pub fn correct(&mut self, f: &Field, chunk: &str, me: &Personal, o: &Options) -> Option<Fix> {
        if chunk.is_empty() || chunk.chars().count() > 34 {
            return None;
        }
        if let Some(text) = self.written_out(f, chunk, o) {
            return (text != chunk).then_some(Fix { back: 0, text, kind: Kind::Short, layout: None });
        }
        if looks_secret(chunk) || is_junk_chunk(chunk) {
            return None;
        }
        let (lead, word, tail) = core(chunk);
        let folded = fold(word);
        if let Some(own) = self.lists.own(&folded) {
            // Never corrected; only the capitals the person gave it are put back.
            let clean = lead.chars().all(|c| !c.is_alphanumeric());
            let text = if case_of(word) != Case::Lower || !clean {
                return None;
            } else if case_of(own) != Case::Lower {
                own.to_string()
            } else if o.capitals && self.sentence_start(f) {
                title(word)
            } else {
                return None;
            };
            return Some(Fix { back: 0, text: format!("{lead}{text}{tail}"), kind: Kind::Capital, layout: None });
        }
        if me.keep.contains_key(&folded) {
            return None;
        }
        // `ну of я`: no Russian text means `of`; it is `ща`, typed before the layout was switched.
        if o.layout
            && folded == "of"
            && case_of(word) != Case::Upper
            && among_russian(f.before)
            && self.safe_automatic_text("ща")
        {
            let start = o.capitals && self.sentence_start(f);
            let shch = if start || case_of(word) == Case::Title { "Ща" } else { "ща" };
            return Some(Fix {
                back: 0,
                text: format!("{lead}{shch}{tail}"),
                kind: Kind::Layout,
                layout: Some(Lang::Ru),
            });
        }
        if o.layout
            && o.mixed_layout
            && !lead.chars().any(char::is_alphanumeric)
            && let Some((mut text, layout)) = self.partial_layout(word, o)
        {
            if o.capitals && self.sentence_start(f) {
                text = title(&text);
            }
            return Some(Fix { back: 0, text: format!("{lead}{text}{tail}"), kind: Kind::Layout, layout });
        }
        if self.vocab.preserve_typed_style(&folded) || o.ukrainian && self.ukrainian(f.before, &folded) {
            // Slang, rude and Ukrainian words keep their spelling, but a sentence still starts with a capital.
            let start = o.capitals
                && case_of(word) == Case::Lower
                && lead.chars().all(|c| !c.is_alphanumeric())
                && self.sentence_start(f);
            return start.then(|| Fix {
                back: 0,
                text: format!("{lead}{}{tail}", title(word)),
                kind: Kind::Capital,
                layout: None,
            });
        }
        if o.split
            && lead.is_empty()
            && let Some(fix) = self.fix_spacing(f, word, tail, me, o)
            && self.safe_automatic_text(&fix.text)
        {
            return Some(fix);
        }
        // Very frequent unambiguous words don't need a dictionary scan or a transformer step.
        // Leave rare real-word confusions and intentional corrections to the context model.
        let n = folded.chars().count();
        let common = folded.starts_with(is_ru)
            && self.vocab.is_valid(&folded)
            && self.vocab.id(&folded).is_some_and(|id| self.vocab.log_count(id) >= if n < 4 { 12.5 } else { 9.0 })
            && (!o.layout || n >= 4 || !self.known(me, &keys::to_en(&folded)))
            && self.vocab.habit(&folded).is_none()
            && self.vocab.forced(&folded).is_none()
            && !folded.ends_with("тся")
            && !folded.ends_with("ться")
            && me.habits.swap(&folded).is_none()
            && me.total == 0;
        let context = (!common).then(|| {
            let (tokens, prev) = self.tokens(f);
            let place = self.place(&tokens, prev, me);
            (tokens, place)
        });
        if o.layout
            && let Some((_, place)) = &context
            && let Some(fix) = self.wrong_layout(f, place, chunk, word, me, o).or_else(|| {
                // Comma and period can be letters on the other keyboard. Prefer the complete
                // word, then retry with literal punctuation only if that reading failed.
                let bare = chunk.trim_end_matches([',', '.', '!', '?', ':', ';', '…']);
                // In `fh,ep.` the typed thing is `fh,ep`, not the `ep` after the comma.
                let all = fold(bare.trim_matches(|c: char| !c.is_alphanumeric()));
                if bare.len() == chunk.len()
                    || all.chars().filter(|c| c.is_alphabetic()).count() < 3
                    || self.known(me, &all)
                {
                    return None;
                }
                let mut fix = self.wrong_layout(f, place, bare, word, me, o)?;
                fix.text.push_str(&chunk[bare.len()..]);
                Some(fix)
            })
            && self.safe_automatic_text(&fix.text)
        {
            // A common misspelling can itself be known to the language model.
            // Check the spelling of that reading without allowing a second layout flip.
            if fix.back == 0
                && o.typos
                && let Some(lang) = fix.layout
            {
                let (a, w, b) = core(&fix.text);
                if (!self.known(me, &fold(w)) || self.vocab.forced(&fold(w)).is_some())
                    && let Some(t) = self.respell(f, w, lang, me, o)
                {
                    return Some(Fix { text: format!("{a}{t}{b}"), ..fix });
                }
            }
            return Some(fix);
        }
        if o.layout
            && o.typos
            && !common
            && o.boldness >= 0.1
            && let Some(fix) = self.layout_slip(f, chunk, me, o)
        {
            return Some(fix);
        }
        let lang = word_lang(word)?;
        if o.typos
            && o.hyphens
            && lead.is_empty()
            && let Some((back, joined, ask)) =
                hyphen(f.before, &folded, tail.starts_with([',', '.', '!', '?', '…', ')']))
            && (!ask || self.hyphen_likely(f, joined, &folded, me))
        {
            let word = if folded == "нибуть" { "нибудь" } else { word };
            // `Скажи, что` + `нибудь`: the comma stood before a conjunction that is not one any more.
            let cut = f.before.char_indices().rev().nth(back - 1).map_or(0, |(i, _)| i);
            let rest = &f.before[..cut];
            // Only a comma the program itself could have put, and only where the model does not
            // want one: `Когда устанешь, кто-нибудь поможет` keeps it.
            // `Если увидишь, что-нибудь скажи`: after a condition the comma stands anyway.
            let stray = matches!(folded.as_str(), "нибудь" | "нибуть" | "либо")
                && matches!(fold(joined).as_str(), "что" | "где" | "когда")
                && rest.strip_suffix(", ").is_some_and(|r| {
                    r.ends_with(char::is_alphabetic)
                        && !grammar::conditional(r)
                        && self.comma_worth(f, r, &[&format!("{}-{word}", fold(joined))], me) < -STRAY
                });
            let (back, lead) = if stray { (back + 2, " ") } else { (back, "") };
            return Some(Fix { back, text: format!("{lead}{joined}-{word}{tail}"), kind: Kind::Typo, layout: None });
        }
        let clean_lead = lead.chars().all(|c| !c.is_alphanumeric());
        let starts = clean_lead && self.sentence_start(f);
        let mut kind = None;
        let mut out = word.to_string();

        if case_of(word) == Case::Mixed {
            if !o.caps_slip || !self.slipped_caps(word, &folded, me) {
                return None;
            }
            out = title(&word.to_lowercase());
            kind = Some(Kind::CapsSlip);
        }
        let shape = case_of(&out);
        let acronym = shape == Case::Upper && n <= 4;

        // `yt` before `pyf`: a short Latin word that is a frequent Russian one in the other layout is
        // left for the next word to decide, not turned into `It`.
        let other_reading = n <= 2
            && lang == Lang::En
            && o.layout
            && self.vocab.id(&keys::to_ru(&folded)).is_some_and(|id| self.vocab.log_count(id) >= 10.0);
        if !acronym
            && !other_reading
            && (o.typos || o.split)
            && let Some((tokens, place)) = &context
        {
            let named = shape == Case::Title && !starts;
            let protected = recovery::technical(&folded);
            // A misspelt stem with a known right form: `щастье`, `сдесь`, `seperate`.
            let family = (!protected && !named && shape != Case::Upper && clean_lead && o.typos && o.boldness >= 0.2)
                .then(|| self.stem(&folded, lang, me))
                .flatten();
            let chosen = if let Some(w) = family {
                Some((w, Kind::Typo))
            } else if protected {
                None
            } else {
                let found = self.better(tokens, place, &folded, lang, named, me, o, None);
                self.chosen(tokens, place, &folded, lang, named, found, me, o)
            };
            let review = chosen.as_ref().is_none_or(|(w, k)| {
                *k == Kind::Typo
                    && !w.contains(' ')
                    && self.lists.own(w).is_none()
                    && self.vocab.id(w).is_some_and(|id| {
                        self.vocab.log_count(id) < 7.
                            || n >= 9
                                && w.chars().count() < n
                                && self.vocab.forced(&folded).is_none()
                                && self.lists.meant(&folded).is_none()
                                && me.habits.swap(&folded).is_none()
                    })
                    && !crate::lists::one_slip(&folded.chars().collect::<Vec<_>>(), &w.chars().collect::<Vec<_>>())
            });
            let chosen = if review
                && !protected
                && !named
                && shape != Case::Upper
                && clean_lead
                && o.typos
                && o.boldness >= 0.1
                && (5..=32).contains(&n)
                && !self.known(me, &folded)
                && !self.settled_word(&folded, me)
                && self.vocab.habit(&folded).is_none()
            {
                self.recover(place, &folded, lang, me, o, chosen.as_ref().map(|x| x.0.as_str()))
                    .map(|w| (w, Kind::Typo))
                    .or(chosen)
            } else {
                chosen
            };
            if let Some((mut w, k)) = chosen {
                if k == Kind::Typo
                    && o.typos
                    && !named
                    && let Some(normal) =
                        recovery::normalize(&w).map(str::to_owned).or_else(|| self.spelling_family(&w, lang))
                    && !me.knows(&folded)
                    && !me.habits.doubts(&folded)
                    && me.habits.swap(&folded).is_none()
                    && self.lists.own(&folded).is_none()
                    && self.lists.meant(&folded).is_none()
                    && !me.knows(&w)
                    && !me.habits.doubts(&w)
                    && self.lists.own(&w).is_none()
                    && self.safe_automatic_text(&normal)
                {
                    w = normal;
                }
                // `wsl`, `wgpu`: a short name of something nobody's list has, not a slip in `SSL`.
                let acronym_of = |w: &str| self.vocab.id(w).is_some_and(|id| self.vocab.flag(id) == ALL_CAPS);
                let unknown = !self.vocab.is_valid(&folded) && !self.known(me, &folded);
                // `привет как fltfkf`: in a Russian line a Latin jumble is no English word typed
                // with slips; only one slip is believed there.
                let russian_before = f
                    .before
                    .trim_end()
                    .rsplit(char::is_whitespace)
                    .next()
                    .is_some_and(|x| x.chars().any(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')));
                let far = !crate::lists::one_slip(&folded.chars().collect::<Vec<_>>(), &w.chars().collect::<Vec<_>>());
                let jumble = lang == Lang::En && unknown && russian_before && far;
                let rude = unknown && self.rude_for_a_name(&folded, &w, shape, starts && o.capitals);
                // Don't silently reverse a productive negative into its positive form.
                let stripped = unknown
                    && n >= 7
                    && k == Kind::Typo
                    && folded.strip_prefix(if lang == Lang::En { "un" } else { "не" }).is_some_and(|stem| {
                        stem == w || lang == Lang::Ru && n >= 10 && w.strip_prefix("об") == Some(stem)
                    })
                    && !self.settled_word(&folded, me);
                // `лайфтаймы`, `магнетары`: the vocabulary may have a rare word in one form only.
                let inflected = unknown
                    && lang == Lang::Ru
                    && n >= 6
                    && k == Kind::Typo
                    && !self.settled_word(&folded, me)
                    && self.vocab.habit(&folded).is_none()
                    && self.vocab.id(&w).is_none_or(|id| self.vocab.log_count(id) < self.rules.rare_form)
                    && same_stem(&folded, &w);
                // A capital inside a sentence and more than one slip: a name that no list has.
                let name = named && unknown && far && self.rules.far_names > 0.0 && !self.settled_word(&folded, me);
                if !stripped
                    && !inflected
                    && !name
                    && !jumble
                    && !rude
                    && !(lang == Lang::En && shape == Case::Lower && n <= 5 && unknown && acronym_of(&w))
                {
                    out = self.dress(&w, shape, o);
                    kind = Some(k);
                }
            }
        }
        if o.yo && !acronym && !out.contains(['ё', 'Ё']) {
            let words: Vec<String> =
                out.split(' ').map(|w| self.vocab.yo(&fold(w)).map_or(w.to_string(), |y| recase(y, w))).collect();
            let y = words.join(" ");
            if y != out {
                out = y;
                kind = kind.or(Some(Kind::Yo));
            }
        }
        if o.capitals && case_of(&out) == Case::Lower {
            let abbreviation = tail.starts_with('.') && n <= 2;
            if folded == "i" || folded.starts_with("i'") || starts && !abbreviation {
                out = title(&out);
                kind = kind.or(Some(Kind::Capital));
            }
        }
        if o.names && case_of(&out) == Case::Lower && clean_lead && self.is_name(f, &fold(&out)) {
            out = title(&out);
            kind = kind.or(Some(Kind::Capital));
        }
        // A capital alone writes nothing the person did not write.
        (out != word && (out.to_lowercase() == word.to_lowercase() || self.safe_automatic_text(&out))).then(|| Fix {
            back: 0,
            text: format!("{lead}{out}{tail}"),
            kind: kind.unwrap_or(Kind::Typo),
            layout: None,
        })
    }

    /// An abbreviation, whole: `спс!` -> `спасибо!`.
    fn written_out(&self, f: &Field, chunk: &str, o: &Options) -> Option<String> {
        if !self.lists.has_shortcuts(o.common_short) {
            return None;
        }
        let (lead, word, tail, full) = match self.lists.short(&fold(chunk), o.common_short) {
            Some(full) => ("", chunk, "", full),
            None => {
                let (lead, word, tail) = core(chunk);
                if word == chunk || lead.chars().any(char::is_alphanumeric) {
                    return None;
                }
                (lead, word, tail, self.lists.short(&fold(word), o.common_short)?)
            }
        };
        let text = match case_of(word) {
            Case::Upper if word.chars().count() > 1 => full.to_uppercase(),
            Case::Title | Case::Upper => title(full),
            _ if o.capitals && self.sentence_start(f) => title(full),
            _ => full.to_string(),
        };
        Some(format!("{lead}{text}{tail}"))
    }

    /// `ПРивет` or `пРИВЕТ`, but not `iPhone`, `PCs` or an unknown name.
    fn slipped_caps(&self, word: &str, folded: &str, me: &Personal) -> bool {
        let c: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).collect();
        if c.len() < 3 || !self.known(me, folded) {
            return false;
        }
        let two = c[0].is_uppercase() && c[1].is_uppercase() && c[2..].iter().all(|c| c.is_lowercase());
        let inverted = c[0].is_lowercase() && c[1..].iter().all(|c| c.is_uppercase());
        // `СПб`, `PCs`: short for something, unlike `ПРо`.
        two && !(c.len() == 3 && (c[2] == 's' || folded == "спб")) || inverted && c.len() >= 4
    }

    fn dress(&self, w: &str, shape: Case, o: &Options) -> String {
        if let Some(own) = self.lists.own(w)
            && case_of(own) != Case::Lower
        {
            return own.to_string();
        }
        let flag = self.vocab.id(w).map_or(0, |id| self.vocab.flag(id));
        match shape {
            Case::Upper => w.to_uppercase(),
            Case::Title => title(w),
            _ if o.capitals && flag == ALL_CAPS => w.to_uppercase(),
            _ if o.names && flag == CAPITALISED => title(w),
            _ => w.to_string(),
        }
    }

    /// `Бодикам` is no `Додикам`: a word that no list knows and that is or will be written with a
    /// capital is a name sooner than a rude word with a slip in it.
    fn rude_for_a_name(&self, typed: &str, w: &str, shape: Case, starts: bool) -> bool {
        let n = typed.chars().count();
        let first = w.chars().next() != typed.chars().next();
        // A name reads like a word, `Еабть` and `Гоовно` do not. At the start of a sentence, where
        // the program puts the capital itself, only a long word with another first letter is doubted.
        let named = shape == Case::Title && (first || self.vocab.spelling(typed) / n as f32 > NAME_LIKE)
            || starts && n >= 7 && first;
        let rude =
            |w: &str| crate::style::sensitive(w) || self.vocab.id(w).is_some_and(|id| self.vocab.restricted_id(id));
        // Someone who already types a rude word means one.
        named && !crate::style::sensitive(typed) && w.split([' ', '-']).any(rude)
    }

    /// Forget the searches made with the old prices of slips.
    pub fn clear_searches(&mut self) {
        self.searches.clear();
    }

    /// Weigh this person's own slips in the search for the meant word.
    pub fn suit_slips(&mut self, h: &crate::Habits) {
        self.slips.suit(h);
        self.searches.clear();
    }

    /// Offline training uses the same candidate search and context as live correction.
    pub fn rank_examples(&mut self, f: &Field, word: &str, o: &Options) -> Vec<(String, Vec<f32>)> {
        let mut rows = Vec::new();
        let typed = fold(word);
        if word_lang(word) == Some(Lang::Ru)
            && typed.chars().count() <= 34
            && case_of(word) != Case::Mixed
            && !self.vocab.preserve_typed_style(&typed)
        {
            let me = Personal::default();
            let (tokens, prev) = self.tokens(f);
            let p = self.place(&tokens, prev, &me);
            let named = case_of(word) == Case::Title && !self.sentence_start(f);
            self.better(&tokens, &p, &typed, Lang::Ru, named, &me, o, Some(&mut rows));
        }
        rows
    }

    /// The most frequent ordinary words, for typing practice.
    pub fn frequent(&self, ru: bool, count: usize) -> Vec<String> {
        let mut out = vec![];
        self.frequent_part(ru, count, 0, u32::MAX, &mut out);
        out
    }

    /// The same in pieces, so that a long list does not keep the engine to itself: words are added
    /// to `out` until it has `count`, looking at `most` places from place `from` on. The place to go
    /// on from, or None when the list is complete.
    pub fn frequent_part(&self, ru: bool, count: usize, from: u32, most: u32, out: &mut Vec<String>) -> Option<u32> {
        let all = self.vocab.len() as u32;
        let end = from.saturating_add(most).min(all);
        let mut at = from;
        while at < end && out.len() < count {
            let id = FIRST_WORD + at;
            at += 1;
            let w = self.vocab.word(id);
            let fine = w.chars().next().is_some_and(is_ru) == ru
                && self.vocab.flag(id) == 0
                && self.vocab.is_valid(w)
                && self.vocab.habit(w).is_none()
                && !self.vocab.restricted_id(id)
                && w.chars().all(char::is_alphabetic)
                && (w.chars().count() > 1 || "яивскоуаi".contains(w));
            if fine {
                out.push(self.vocab.yo(w).unwrap_or(w).to_string());
            }
        }
        (at < all && out.len() < count).then_some(at)
    }

    /// The most likely intended word, if it clearly beats what was typed.
    #[allow(clippy::too_many_arguments)]
    fn better(
        &mut self,
        tokens: &[u32],
        p: &Place,
        typed: &str,
        lang: Lang,
        named: bool,
        me: &Personal,
        o: &Options,
        examples: Option<&mut Vec<(String, Vec<f32>)>>,
    ) -> Option<(String, Kind)> {
        let n = typed.chars().count();
        let valid = self.vocab.is_valid(typed);
        let mut wish = me
            .habits
            .swap(typed)
            .filter(|(w, _)| o.typos && self.safe_automatic_text(w))
            .map(|(w, n)| (w.to_string(), n));
        if valid {
            // Two real words: the text around decides, and only when the person mixes them up often.
            wish = wish.filter(|w| w.1 >= SURE);
        } else if let Some((w, n)) = &wish
            && (*n >= SURE || self.known(me, w))
        {
            return Some((w.clone(), Kind::Typo));
        }
        // A word the person uses is only weighed against what they themselves put instead of it.
        let known = me.knows(typed);
        if known && wish.is_none() {
            return None;
        }
        if !valid
            && o.typos
            && let Some(own) = self.lists.meant(typed)
        {
            return Some((own.to_string(), Kind::Typo));
        }
        if !known && let Some(f) = self.vocab.forced(typed) {
            // Disabling a rule also blocks competing spellings of this exact correction.
            let split = f.contains(' ');
            let enabled = if split { o.split } else { o.typos };
            return (enabled && self.safe_automatic_text(f))
                .then(|| (f.to_string(), if split { Kind::Split } else { Kind::Typo }));
        }
        if named && o.protect_names && wish.is_none() && self.vocab.habit(typed).is_none() {
            return None;
        }
        let r = self.rules.clone();
        let habit = self.vocab.habit(typed);
        let mut seen = self.lp(p, me, typed);
        if habit.is_some() || !valid && self.vocab.id(typed).is_some() {
            // The model met this misspelling or scrap (`th`, `ot`) often, but that does not make it a word.
            seen = seen.min(p.unk + self.vocab.spelling(typed));
        }
        let mut stay = r.lm_weight * seen;
        if valid {
            stay += r.known_margin * (1.6 - 1.2 * o.boldness);
        }
        if !valid && n >= 4 {
            stay -= r.nonword;
        }
        if named {
            stay += r.name_bonus;
        }
        if me.habits.doubts(typed) {
            // Brought back once: only a very clear slip is fixed again.
            stay += 3.0;
        }
        // Nothing can win against a word this expected here.
        let cheapest = self.slips.costs.omit_double.min(r.tsya_cost);
        if stay > -cheapest || n < 2 && lang == Lang::En {
            return None;
        }
        let mut best: (f32, String, Kind) = (f32::MIN, String::new(), Kind::Typo);
        let mut total = stay.exp();
        let rankable = lang == Lang::Ru && !valid && n >= 2 && wish.is_none() && !me.habits.doubts(typed);
        // After `новый` or `эту` the word meant is one thing, not many; after `новые` the reverse.
        // A word typed correctly is left to the model alone.
        let one = (o.grammar && lang == Lang::Ru && !valid)
            .then(|| number::before_word(tokens, p.prev.as_deref()).and_then(|w| self.asks_one(w)))
            .flatten();
        let mut choices = Vec::new();
        if o.typos && !known && (n >= 3 || !valid && n == 2) {
            let codes: Vec<u8> = typed.chars().map(code).collect();
            // Correctly spelled words only compete with very near neighbours.
            let reach = match (valid, n) {
                (true, _) => 8.0,
                (_, ..=3) => 9.5,
                _ if lang == Lang::Ru && n >= 10 && r.far_reach > r.reach => r.reach.min(10.2),
                _ => r.reach + (r.long_reach * n.saturating_sub(8) as f32).min(5.0),
            };
            let wide = if valid || n < 4 { 0.0 } else { r.far_reach };
            for (pass, reach) in [reach, wide].into_iter().enumerate() {
                if pass == 1 && (wide == 0.0 || best.0.exp() / total.max(1e-38) >= 0.9) {
                    break;
                }
                if pass == 1 {
                    choices.clear();
                    best.0 = f32::MIN;
                    total = stay.exp();
                }
                let mut close = self.near(&codes, reach, reach, valid);
                // The exact model score is only worth computing for plausible ones.
                const MANY: usize = 900;
                if close.len() > MANY {
                    let rank =
                        |&(i, c): &(usize, f32)| self.vocab.log_count(self.vocab.sorted[i] + FIRST_WORD) * 0.5 - c;
                    close.select_nth_unstable_by(MANY, |a, b| rank(b).total_cmp(&rank(a)));
                    close.truncate(MANY);
                }
                for (i, mut c) in close {
                    let id = self.vocab.sorted[i] + FIRST_WORD;
                    let w = self.vocab.at(i);
                    if w == typed || self.vocab.unfit_id(id) || self.vocab.marks(i) & (VALID | HABIT) != VALID {
                        continue;
                    }
                    if habit == Some(w) {
                        c = c.min(r.habit_cost);
                    }
                    if tsya(w, typed) {
                        c = r.tsya_cost;
                    }
                    if lang == Lang::Ru && n >= 6 && ending(w, typed) {
                        c += r.ending;
                    }
                    if one.is_some_and(|x| self.wrong_number(w, x)) {
                        c += r.number_cost;
                    }
                    let s = r.lm_weight * self.lp_id(p, me, id, w) - c;
                    if rankable {
                        choices.push((s, id, c));
                    }
                    total += s.exp();
                    if s > best.0 {
                        best = (s, w.to_string(), Kind::Typo);
                    }
                }
            }
        }
        if let Some((w, _)) = wish {
            // Written by hand instead of this before.
            let cost = if valid { r.mixed_cost } else { r.habit_cost };
            let s = r.lm_weight * self.lp(p, me, &w) - cost;
            total += s.exp();
            if s > best.0 {
                best = (s, w, Kind::Typo);
            }
        }
        // `ответветственности`: a piece of the word typed twice.
        if o.typos && !valid && n >= 6 {
            for w in unrepeat(typed) {
                let Some(id) = self.vocab.id(&w) else { continue };
                if self.vocab.unfit_id(id) || self.vocab.habit(&w).is_some() || !self.vocab.is_valid(&w) {
                    continue;
                }
                let s = r.lm_weight * self.lp_id(p, me, id, &w) - REPEAT_COST;
                if w == best.1 {
                    if s > best.0 {
                        total += s.exp() - best.0.exp();
                        best.0 = s;
                    }
                    continue;
                }
                total += s.exp();
                if s > best.0 {
                    best = (s, w, Kind::Typo);
                }
            }
        }
        // `частнопредпринемательская`: too rare for the model, but the list of forms has it.
        if o.typos && !valid && lang == Lang::Ru && n >= 9 && best.0 < stay.max(-30.0) {
            let mut rare: Vec<(f32, String)> = vec![];
            self.slips.forms(&self.vocab, typed, &mut rare);
            for (c, w) in rare {
                if self.vocab.unfit(&w) {
                    continue;
                }
                let s = r.lm_weight * self.lp(p, me, &w) - c - r.rare_cost;
                total += s.exp();
                if s > best.0 {
                    best = (s, w, Kind::Typo);
                }
            }
        }
        if o.split && !valid && n >= 4 {
            let mut pairs: Vec<(f32, u32, u32)> = typed
                .char_indices()
                .skip(1)
                .filter_map(|(i, _)| {
                    let (x, y) = typed.split_at(i);
                    let (a, b) = (self.vocab.id(x)?, self.vocab.id(y)?);
                    if self.vocab.unfit_id(a) || self.vocab.unfit_id(b) {
                        return None;
                    }
                    let fine = |w: &str, id| {
                        self.vocab.is_valid(w)
                            && self.vocab.habit(w).is_none()
                            && (w.chars().count() > 2 || self.vocab.log_count(id) > 11.5)
                    };
                    (fine(x, a) && fine(y, b)).then(|| (self.vocab.log_count(a) + self.vocab.log_count(b), a, b))
                })
                .collect();
            pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, a, b) in pairs.into_iter().take(2) {
                let (wa, wb) = (self.vocab.word(a), self.vocab.word(b));
                let first = self.lp_id(p, me, a, wa);
                let mut t = tokens.to_vec();
                t.push(a);
                let next = self.place(&t, Some(wa.to_string()), me);
                let common = |id| self.vocab.log_count(id) > 13.0;
                let mut cost = r.split_cost;
                // `font tools`, `test cases`; and `невыдуманные` is one word in its own right.
                if !common(a) && !common(b) || wa == "не" && wb.ends_with(['й', 'е', 'я', 'о']) {
                    cost += r.rare_split;
                }
                let s = r.lm_weight * (first + self.lp_id(&next, me, b, wb)) - cost;
                total += s.exp();
                if s > best.0 {
                    best = (s, format!("{wa} {wb}"), Kind::Split);
                }
            }
        }
        if o.split
            && lang == Lang::Ru
            && (8..=24).contains(&n)
            && !named
            && best.0 < -19.
            && (!valid || self.vocab.id(typed).is_none() && !known)
            && let Some((s, text)) = self.three_words(tokens, p, typed, me)
        {
            // A few entire phrases occur in the fallback forms list. Require two very
            // predictable transitions before overriding such an entry.
            if valid && s > -22. && s > best.0 + 3. {
                return Some((text, Kind::Split));
            }
            if !valid {
                total += s.exp();
                if s > best.0 {
                    best = (s, text, Kind::Split);
                }
            }
        }
        if rankable && !choices.is_empty() && best.2 == Kind::Typo && choices.iter().any(|&(s, _, _)| s == best.0) {
            let rows = self.rank_features(typed, named, p, stay, &mut choices);
            if let Some(examples) = examples {
                *examples = rows;
            } else if !named && self.lm.vocab >= 200_000 && n <= 20 && stay < best.0 {
                let (which, probability) = rank::choose(&rows);
                let simple = choices[which].2 <= 9.65;
                let baseline = best.0.exp() / total.max(1e-38);
                // Keep an unambiguous single edit. A synthetic multi-error example must not
                // teach us to replace an obvious omission with a more distant form.
                if choices[0].2 <= 9.65
                    && baseline >= 0.86
                    && (n >= 5 || habit.is_some())
                    && (which == 0 || choices[which].2 > 9.65)
                {
                    return Some((best.1, Kind::Typo));
                }
                let threshold = if n <= 3 {
                    r.rank_short
                } else if simple {
                    r.rank_simple
                } else {
                    r.rank_far
                } - 0.4 * o.boldness;
                if probability >= threshold {
                    return Some((rows[which].0.clone(), Kind::Typo));
                }
                if !simple || which != 0 || (n < 5 && baseline < 0.94) {
                    return None;
                }
            }
        }
        let mut need = 0.97 - 0.45 * o.boldness;
        if !valid && n >= 4 && stay.exp() / total.max(1e-38) < 0.03 {
            need -= r.nonword_ease;
        }
        (best.0.exp() / total.max(1e-38) >= need).then_some((best.1, best.2))
    }

    /// Layout changed once inside a word. Both pieces must be substantial and the result
    /// must be a frequent dictionary word. Leave mixed-case product names alone.
    fn partial_layout(&self, word: &str, o: &Options) -> Option<(String, Option<Lang>)> {
        if !(word.chars().any(is_ru) && word.chars().any(is_en))
            || !matches!(case_of(word), Case::Title | Case::Lower)
            || !word.chars().all(|c| is_ru(c) || is_en(c))
        {
            return None;
        }
        let first_ru = is_ru(word.chars().next()?);
        // One foreign glyph can be a visually identical letter or a layout slip.
        // Check both readings before applying the frequency threshold. A rare
        // valid alternative is still a reason not to guess between two words.
        let ru_count = word.chars().filter(|&c| is_ru(c)).count();
        let n = word.chars().count();
        if n >= 5 && ru_count.min(n - ru_count) == 1 {
            let ru = ru_count > 1;
            let (src, dst) =
                if ru { ("aceopxykmtb", "асеорхукмтв") } else { ("асеорхукмтв", "aceopxykmtb") };
            let visual: String = word
                .chars()
                .map(|c| {
                    let lower = c.to_lowercase().next().unwrap_or(c);
                    src.chars()
                        .position(|a| a == lower)
                        .and_then(|i| dst.chars().nth(i))
                        .map(|x| if c.is_uppercase() { x.to_uppercase().next().unwrap_or(x) } else { x })
                        .unwrap_or(c)
                })
                .collect();
            let physical = if ru { keys::to_ru(word) } else { keys::to_en(word) };
            let lang = if ru { Lang::Ru } else { Lang::En };
            let mut found = None;
            for text in [&visual, &physical] {
                let w = fold(text);
                if !text.chars().all(char::is_alphabetic) || word_lang(text) != Some(lang) || !self.vocab.is_valid(&w) {
                    continue;
                }
                let Some(id) = self.vocab.id(&w) else { continue };
                if self.vocab.flag(id) != 0 || self.vocab.restricted_id(id) || self.vocab.habit(&w).is_some() {
                    return None;
                }
                if found.is_some_and(|old| old != text) {
                    return None;
                }
                found = Some(text);
            }
            let text = found?;
            let min_count = if o.boldness < 0.1 {
                8.5
            } else if n == 5 {
                5.5
            } else {
                4.0
            };
            let id = self.vocab.id(&fold(text))?;
            return (self.vocab.log_count(id) >= min_count).then(|| (text.clone(), None));
        }
        let cut = word.find(|c| is_ru(c) != first_ru)?;
        let (a, b) = word.split_at(cut);
        if a.chars().count().min(b.chars().count()) < 2 || b.chars().any(|c| is_ru(c) == first_ru) {
            return None;
        }
        let mut result = None;
        for (lang, mut text) in [(Lang::Ru, keys::to_ru(word)), (Lang::En, keys::to_en(word))] {
            let folded = fold(&text);
            let Some(id) = self.vocab.id(&folded) else { continue };
            if word_lang(&text) != Some(lang)
                || !self.vocab.is_valid(&folded)
                || self.vocab.log_count(id) < 9.0
                || self.vocab.flag(id) != 0
                || self.vocab.restricted_id(id)
                || self.vocab.habit(&folded).is_some()
            {
                continue;
            }
            if result.is_some() {
                return None;
            }
            if o.yo
                && let Some(y) = self.vocab.yo(&folded)
            {
                text = recase(y, &text);
            }
            result = Some((text, ((lang == Lang::Ru) == first_ru).then_some(lang)));
        }
        result
    }

    /// `ghbdtn` -> `привет`, together with a short word before it that went the same way.
    // Reuse exactly the normal typo search, including its confidence, dictionary
    // and feedback checks. Only one spelling pass; never expand shortcuts here.
    fn respell(&mut self, f: &Field, word: &str, lang: Lang, me: &Personal, o: &Options) -> Option<String> {
        let shape = case_of(word);
        let base = fold(word);
        if word_lang(word) != Some(lang)
            || shape == Case::Mixed
            || !word.chars().all(char::is_alphabetic)
            || self.lists.own(&base).is_some()
            || self.lists.meant(&base).is_some()
            || me.knows(&base)
            || me.habits.doubts(&base)
        {
            return None;
        }
        let options = Options {
            layout: false,
            split: false,
            capitals: false,
            names: false,
            hyphens: false,
            common_short: false,
            ..o.clone()
        };
        let result = self.correct(f, &word.to_lowercase(), me, &options)?;
        if result.back != 0
            || result.kind != Kind::Typo
            || word_lang(&result.text) != Some(lang)
            || !result.text.chars().all(char::is_alphabetic)
            || !self.safe_automatic_text(&result.text)
        {
            return None;
        }
        let mut text = match shape {
            Case::Upper => result.text.to_uppercase(),
            Case::Title => title(&result.text),
            _ => result.text,
        };
        if o.capitals && shape == Case::Lower && self.sentence_start(f) {
            text = title(&text)
        }
        Some(text)
    }

    fn layout_slip(&mut self, f: &Field, chunk: &str, me: &Personal, o: &Options) -> Option<Fix> {
        let body = chunk.trim_start_matches(['«', '“', '"', '(']);
        let raw = body.trim_end_matches(['.', ',', '!', '?', ':', ';', '…', '»', '”', '"', ')']);
        let n = raw.chars().count();
        if !(3..=32).contains(&n) || case_of(raw) == Case::Mixed || n <= 5 && case_of(raw) == Case::Upper {
            return None;
        }
        let ru = raw.chars().all(is_ru);
        if !ru
            && (!raw.chars().any(is_en) || !raw.chars().all(|c| is_en(c) || matches!(c, ',' | ';' | '[' | ']' | '\'')))
        {
            return None;
        }
        let source = fold(raw);
        if self.known(me, &source)
            || recovery::technical(&source)
            || self.vocab.id(&source).is_some_and(|id| self.vocab.log_count(id) >= 7.0)
            || self.vocab.forced(&source).is_some()
            || self.vocab.habit(&source).is_some()
            || self.lists.meant(&source).is_some()
            || me.habits.doubts(&source)
            || me.habits.swap(&source).is_some()
        {
            return None;
        }
        let (alt, lang) = if ru { (keys::to_en(raw), Lang::En) } else { (keys::to_ru(raw), Lang::Ru) };
        if !alt.chars().all(char::is_alphabetic) {
            return None;
        }
        let mapped = fold(&alt);
        let near = f.before.split_whitespace().next_back().is_some_and(|s| word_lang(core(s).1) == Some(lang));
        let gain = self.vocab.spelling(&mapped) - self.vocab.spelling(&source);
        let needed = if n <= 4 { 3.0 } else { 1.5 } - if near { 2.0 } else { 0.0 };
        if gain < needed {
            return None;
        }
        let text = self.respell(f, &alt, lang, me, o)?;
        let target = fold(&text);
        // Layout changes affect subsequent input too. When too little of the
        // mapped word survives, leave it to the same-language typo search.
        let distance = recovery::layout_distance(&mapped, &target);
        if distance > (n / 3).clamp(1, 4) {
            return None;
        }
        // A one-key repair in the current language normally beats changing two
        // things at once (e.g. legth → length, not дупер → супер). Compare
        // only plausible short forms; avoid doubling the long-word search.
        let count = self.vocab.id(&target).map_or(0., |i| self.vocab.log_count(i));
        if !near
            && n <= 9
            && raw.chars().all(char::is_alphabetic)
            && let Some(local) = self.respell(f, raw, if ru { Lang::Ru } else { Lang::En }, me, o)
        {
            let local = fold(&local);
            let edits = recovery::layout_distance(&source, &local);
            let local_count = self.vocab.id(&local).map_or(0., |i| self.vocab.log_count(i));
            // Two changes in a four- or five-letter word can fabricate a very
            // frequent unrelated word. Don't let it veto a one-key repair.
            if edits == 1 || edits == 2 && n >= 6 && distance >= 2 && local_count >= count + 0.75 {
                return None;
            }
        }
        if n <= 5
            && (count < if n == 3 { 11. } else { 8. }
                || !crate::lists::one_slip(&mapped.chars().collect::<Vec<_>>(), &target.chars().collect::<Vec<_>>()))
        {
            return None;
        }
        let lead = &chunk[..chunk.len() - body.len()];
        let tail = &body[raw.len()..];
        Some(Fix { back: 0, text: format!("{lead}{text}{tail}"), kind: Kind::Layout, layout: Some(lang) })
    }

    fn wrong_layout(
        &mut self,
        f: &Field,
        p: &Place,
        chunk: &str,
        word: &str,
        me: &Personal,
        o: &Options,
    ) -> Option<Fix> {
        let ru = chunk.chars().any(is_ru);
        if ru && chunk.chars().any(is_en) || !chunk.chars().any(char::is_alphabetic) {
            return None;
        }
        // Do not remap literal sentence punctuation. On QWERTY comma and
        // period may still encode б and ю, so the caller retries those.
        let bare = chunk.trim_end_matches(|c| {
            matches!(c, '!' | '?' | ':' | '…' | '»' | '”' | ')' | '"') || ru && matches!(c, '.' | ',' | ';')
        });
        let mut other = if ru { keys::to_en(bare) } else { keys::to_ru(bare) };
        other.push_str(&chunk[bare.len()..]);
        let (_, alt, _) = core(&other);
        let lang = word_lang(alt)?;
        if (lang == Lang::Ru) == ru || case_of(alt) == Case::Mixed {
            return None;
        }
        // `fh,ep`: the comma hides a letter, so the typed thing is all of it, not the `ep` after the comma.
        let letters_before = core(chunk).0.chars().any(char::is_alphanumeric);
        let typed_f =
            if letters_before { fold(chunk.trim_matches(|c: char| !c.is_alphanumeric())) } else { fold(word) };
        let alt_f = fold(alt);
        let n = alt_f.chars().count();
        // A Russian word that people do write: `ща`, `уж`.
        let solid = ru
            && (self.vocab.is_valid(&typed_f)
                || self.vocab.id(&typed_f).is_some_and(|id| self.vocab.log_count(id) >= 8.5));
        // Its letters on the `[ ] ; ' , .` keys would turn into signs: `уж` is no `e;`.
        let letters = |s: &str| s.chars().filter(|&c| c.is_alphabetic() || is_apostrophe(c)).count();
        if ru && letters(&other) < chunk.chars().filter(|c| c.is_alphabetic()).count() {
            return None;
        }
        // `nt,z`: letters before the comma mean the typed thing is no word, whatever `z` alone is.
        let whole = word_lang(word).is_some() && !letters_before;
        let before = f.before.trim_end().rsplit([' ', '\n']).next().unwrap_or("");
        let near = before.chars().any(char::is_alphabetic)
            && before.chars().filter(|c| c.is_alphabetic()).all(|c| is_ru(c) == !ru);
        // Chat words like `ща` are in no dictionary, but frequent; next to a word of their language
        // they are taken.
        let chat = near && self.vocab.id(&alt_f).is_some_and(|id| self.vocab.log_count(id) >= 8.5);
        if whole && me.knows(&typed_f) || !self.known(me, &alt_f) && !chat {
            return None;
        }
        // Letters hidden behind punctuation keys must all be part of the word.
        if other.chars().filter(|c| c.is_alphabetic()).count() != alt_f.chars().filter(|c| c.is_alphabetic()).count() {
            return None;
        }
        if n == 1 && (alt_f.contains(['ъ', 'ь', 'ы']) || case_of(word) == Case::Upper) {
            return None;
        }
        let alt_lp = self.lp(p, me, &alt_f);
        // The word before is in the language of the other reading: `ну ye` is Russian. A Russian
        // word after an English name stays: `запусти Chrome ща`.
        let along = near && !solid;
        let typed_lp = if whole {
            let acronym = if case_of(word) == Case::Upper && n <= 5 { 6.0 } else { 0.0 };
            // Only a word of one or two letters gives its bonus up there: `cvc` stays `cvc`.
            let valid = if self.vocab.is_valid(&typed_f) && !(along && n <= 2) { 3.0 } else { 0.0 };
            self.lp(p, me, &typed_f) + acronym + valid
        } else {
            p.unk + self.vocab.spelling(&typed_f) - 4.0
        };
        let alone = f.before.split('\n').next_back().is_none_or(|l| l.trim().is_empty());
        // At the start of a line, a short Latin typo can map to a rare Russian
        // form outside the language model. Avoid switching subsequent input on that alone.
        // The person's own words are never that doubt.
        if alone
            && !ru
            && n == 3
            && word.chars().all(is_en)
            && self.vocab.id(&alt_f).is_none()
            && !me.knows(&alt_f)
            && self.lists.own(&alt_f).is_none()
        {
            return None;
        }
        let short = match n {
            1 => 4.0 + if alone { 100.0 } else { 0.0 },
            2 => (if along { 0.5 } else { 2.0 }) + if alone { 3.0 } else { 0.0 },
            _ => 0.0,
        };
        // Gibberish in one layout and a frequent word in the other: `ckjdj` is `слово`.
        let gibberish = n >= 4
            && !self.vocab.is_valid(&typed_f)
            && !me.knows(&typed_f)
            && self.vocab.id(&alt_f).is_some_and(|id| self.vocab.log_count(id) >= 9.0);
        // No vowel at all: no English word looks like `ckjdj`.
        let voiceless = !ru && n >= 4 && !typed_f.chars().any(|c| "aeiouy".contains(c));
        let short = short - if gibberish { 3.0 } else { 0.0 } - if gibberish && voiceless { 5.0 } else { 0.0 };
        let base = if along && n <= 3 { 0.5 } else { 3.0 };
        if alt_lp - typed_lp < self.rules.layout_cost + short + base - 2.0 * o.boldness {
            return None;
        }
        // A layout match may be an obscure inflection. A familiar one-key
        // correction outranks it unless the previous word backs the switch.
        if o.typos
            && whole
            && !near
            && (5..=9).contains(&n)
            && !self.known(me, &typed_f)
            && self.vocab.id(&alt_f).is_none_or(|i| self.vocab.log_count(i) < 6.0)
            && let Some(local) = self.respell(f, word, if ru { Lang::Ru } else { Lang::En }, me, o)
            && self.vocab.id(&fold(&local)).is_some_and(|i| self.vocab.log_count(i) >= 8.0)
            && recovery::layout_distance(&typed_f, &fold(&local)) == 1
        {
            return None;
        }
        // `правило ещк`: among words of its own language a slip in a very common word is likelier
        // than one short word of the other language.
        if o.typos
            && whole
            && n == 3
            && !near
            && !before.is_empty()
            && !self.known(me, &typed_f)
            && let Some(local) = self.respell(f, word, if ru { Lang::Ru } else { Lang::En }, me, o)
            && self.vocab.id(&fold(&local)).is_some_and(|i| self.vocab.log_count(i) >= 11.0)
            && recovery::layout_distance(&typed_f, &fold(&local)) == 1
        {
            return None;
        }
        let mut text = other.clone();
        let mut back = 0;
        // A one or two letter word just before was too short to judge; now it is clear.
        if let Some(b) = f.before.strip_suffix(' ') {
            let w = b.rsplit([' ', '\n']).next().unwrap_or("");
            let len = w.chars().count();
            let same = (1..=2).contains(&len) && w.chars().all(|c| if ru { is_ru(c) } else { is_en(c) });
            // A longer word left as it was, which is no word here and a known one in the other
            // layout: `rfrbt` before `aherns` is `какие` before `фрукты`.
            let lost = len >= 3
                && w.chars().all(|c| if ru { is_ru(c) } else { is_en(c) })
                && !self.vocab.is_valid(&fold(w))
                && self.vocab.id(&fold(w)).is_none_or(|i| self.vocab.log_count(i) < 8.5)
                && self.lists.own(&fold(w)).is_none()
                && self.vocab.is_valid(&fold(&if ru { keys::to_en(w) } else { keys::to_ru(w) }));
            if lost && !me.knows(&fold(w)) {
                back = len + 1;
                text = format!("{} {text}", if ru { keys::to_en(w) } else { keys::to_ru(w) });
            } else if same && !me.knows(&fold(w)) {
                let x = if ru { keys::to_en(w) } else { keys::to_ru(w) };
                let count = |w: &str| self.vocab.id(&fold(w)).map_or(0.0, |i| self.vocab.log_count(i));
                // A frequent word of its own counts too when it began the message: `of слово`.
                let first = b[..b.len() - w.len()].trim().is_empty();
                if (count(&x) > 10.0 || first && n >= 3 && count(&x) > 8.5)
                    && (len == 1 || count(w) < 10.0 || first && n >= 3)
                {
                    back = len + 1;
                    text = format!("{x} {text}");
                }
            }
        }
        if o.yo
            && let Some(y) = self.vocab.yo(&alt_f)
        {
            let (a, w, t) = core(&text);
            text = format!("{a}{}{t}", recase(y, w));
        }
        // The word taken back began the message: it gets the capital.
        let rest: String = f.before.chars().take(f.before.chars().count().saturating_sub(back)).collect();
        let starts = self.sentence_start(&Field { before: &rest, ..*f });
        if o.capitals && starts {
            text = title(&text);
        }
        Some(Fix { back, text, kind: Kind::Layout, layout: Some(lang) })
    }

    /// A name by itself, or a word that is one after `дядя` or `зовут`.
    fn is_name(&self, f: &Field, word: &str) -> bool {
        match self.vocab.id(word).map_or(0, |id| self.vocab.flag(id)) {
            CAPITALISED => true,
            PERHAPS_NAME => {
                let line = f.before.rsplit('\n').next().unwrap_or("");
                line.strip_suffix(' ')
                    .and_then(|l| l.rsplit(' ').next())
                    .is_some_and(|w| CALLED.contains(&fold(w).as_str()))
            }
            _ => false,
        }
    }

    fn sentence_start(&self, f: &Field) -> bool {
        let line = f.before.rsplit('\n').next().unwrap_or("");
        let t = line.trim_end();
        if t.is_empty() {
            return f.from_start || f.before.contains('\n');
        }
        if line.len() == t.len() {
            return false;
        }
        match t.chars().next_back() {
            Some('!' | '?') => true,
            Some('.') if !t.ends_with("..") => {
                // `г.`, `т.д.`, `ул.`: short things before a dot are usually abbreviations.
                let w = t[..t.len() - 1].rsplit([' ', '.']).next().unwrap_or("");
                let n = w.chars().count();
                n > 3 || n > 1 && self.vocab.id(&fold(w)).is_some_and(|i| self.vocab.log_count(i) > 10.0)
            }
            _ => false,
        }
    }

    /// The rest of the word being typed, or the next word when `chunk` is empty.
    pub fn complete(&mut self, f: &Field, chunk: &str, me: &Personal, o: &Options) -> Option<Completion> {
        if looks_secret(chunk) || is_junk_chunk(chunk) {
            return None;
        }
        let (mut tokens, prev) = self.tokens(f);
        if f.before.trim().is_empty() && chunk.is_empty() {
            return None;
        }
        let mut place = self.place(&tokens, prev, me);
        let rude = self.rude(f, chunk);
        let miss = self.rules.miss_cost;
        let gain = |p: f32, len: usize| p * (len as f32 - 1.0) - (1.0 - p) * miss;
        let mut best: Option<(f32, String, f32)> = None;
        let mut rest = String::new();
        let mut p_all = 1.0;
        if !chunk.is_empty() {
            let inside = |c: char| c.is_alphabetic() || c == '-' || is_apostrophe(c);
            let start = chunk.char_indices().rev().take_while(|&(_, c)| inside(c)).last()?.0;
            let word = &chunk[start..];
            if chunk[..start].ends_with(|c: char| c.is_alphanumeric()) || case_of(word) == Case::Mixed {
                return None;
            }
            word_lang(word)?;
            let folded = fold(word);
            let (w, p) = self.finish(&place, &folded, me, rude)?;
            rest = match self.lists.own(&w) {
                Some(own) if own.len() == w.len() => own[folded.len()..].to_string(),
                _ => w[folded.len()..].to_string(),
            };
            if case_of(word) == Case::Upper && folded.chars().count() > 1 {
                rest = rest.to_uppercase();
            }
            p_all = p;
            let k = rest.chars().count();
            if k > 0 {
                best = Some((gain(p, k), rest.clone(), p));
            }
            let id = self.vocab.id(&w);
            if p < 0.55 || !o.phrases || id.is_none() {
                return best.filter(|b| b.0 > 0.0).map(|b| Completion { rest: b.1, probability: b.2 });
            }
            tokens.extend(id);
            place = self.place(&tokens, Some(w), me);
        }
        let steps = if o.phrases { 3 } else { 1 };
        for step in 0..steps {
            let head = &place.head;
            let top = (0..head.len()).max_by(|&a, &b| head[a].total_cmp(&head[b]))? as u32;
            if top < FIRST_WORD {
                break;
            }
            // `suit suit suit`: a word the model has just seen is no phrase.
            if self.withheld(top, rude) || tokens.last() == Some(&top) {
                break;
            }
            let w = self.vocab.word(top);
            p_all *= self.lp_id(&place, me, top, w).exp();
            if p_all < self.rules.phrase_floor {
                break;
            }
            if !rest.is_empty() || !chunk.is_empty() {
                rest.push(' ');
            }
            rest.push_str(&if self.vocab.flag(top) == CAPITALISED { title(w) } else { w.to_string() });
            let g = gain(p_all, rest.chars().count());
            if best.as_ref().is_none_or(|b| g > b.0) {
                best = Some((g, rest.clone(), p_all));
            }
            if step + 1 == steps {
                break;
            }
            tokens.push(top);
            place = self.place(&tokens, Some(w.to_string()), me);
        }
        best.filter(|b| b.0 > 0.0).map(|b| Completion { rest: b.1, probability: b.2 })
    }

    /// Whether the person is already writing rudely: in the word being typed or earlier on the line.
    fn rude(&self, f: &Field, chunk: &str) -> bool {
        let word = fold(chunk.trim_matches(|c: char| !c.is_alphabetic()));
        f.troll
            || crate::style::rude_line(f.before.rsplit('\n').next().unwrap_or(""))
            || word.chars().count() > 2 && crate::style::sensitive(&word)
    }

    /// Words that must not be suggested here.
    fn withheld(&self, id: u32, rude: bool) -> bool {
        if rude { self.vocab.unfit_id(id) } else { self.vocab.restricted_id(id) }
    }

    /// Most likely word that starts with `prefix` and its share among everything that could.
    fn finish(&self, p: &Place, prefix: &str, me: &Personal, rude: bool) -> Option<(String, f32)> {
        let heat = self.rules.heat;
        let mut sum = ((p.unk + self.vocab.spelling(prefix) * self.rules.unk_prefix) * heat).exp();
        let range = self.vocab.prefix(prefix);
        // One letter leaves tens of thousands of words. Their bare scores tell whether any of them
        // can earn a suggestion; the spellings and the rest are looked at only then.
        if range.len() > 4000 && prefix.chars().count() == 1 && me.words.is_empty() && me.tuned.is_none() {
            let mut mass = sum;
            let mut top = 0.0_f32;
            let mut length = 0;
            for &i in &self.vocab.sorted[range.clone()] {
                let id = i + FIRST_WORD;
                let q = (self.score(p, me, id) * heat).exp();
                mass += q;
                if q > top && !self.withheld(id, rude) {
                    top = q;
                    length = self.vocab.word(id).chars().count();
                }
            }
            let miss = self.rules.miss_cost;
            if top < 0.55 * mass && top * (length as f32 - 2.0) <= (mass - top) * miss {
                return None;
            }
        }
        let mut best: Option<(&str, f32)> = None;
        // A rude word the person has not asked for, kept aside until it is clear they are typing it.
        let mut held: Option<(&str, f32)> = None;
        let mut offer = |w, lp: f32, restricted: bool| {
            let q = (lp * heat).exp();
            sum += q;
            let place = if restricted { &mut held } else { &mut best };
            if place.is_none_or(|b| q > b.1) {
                *place = Some((w, q));
            }
        };
        let mut unfit = 0.0;
        for &i in &self.vocab.sorted[range] {
            let id = i + FIRST_WORD;
            let w = self.vocab.word(id);
            if !self.vocab.unfit_id(id) {
                offer(w, self.lp_id(p, me, id, w), self.withheld(id, rude));
            } else {
                unfit += (self.lp_id(p, me, id, w) * heat).exp();
            }
        }
        for (w, &c) in &me.words {
            if w.len() > prefix.len()
                && w.starts_with(prefix)
                && (c >= OWN_AFTER || me.keep.contains_key(w))
                && self.vocab.id(w).is_none()
            {
                offer(w, self.lp(p, me, w), !rude && self.vocab.restricted_word(w));
            }
        }
        // Rare words by their nature, but the person took the trouble to write them down.
        for w in self.lists.own_words() {
            if w.len() > prefix.len() && w.starts_with(prefix) && self.vocab.id(w).is_none() {
                offer(w, self.lp(p, me, w).max(-7.5), false);
            }
        }
        sum += unfit;
        if let Some(h) = held
            && h.1 > 0.5 * sum
            && prefix.chars().count() > 2
        {
            best = Some(h);
        }
        best.map(|(w, q)| (w.to_string(), q / sum.max(1e-30)))
    }

    /// How likely each letter is to be the next key, for the live keyboard. A space stands for
    /// the end of the word.
    pub fn next_keys(&mut self, f: &Field, chunk: &str, me: &Personal) -> Vec<(char, f32)> {
        let (tokens, prev) = self.tokens(f);
        let place = self.place(&tokens, prev, me);
        let rude = self.rude(f, chunk);
        let folded = fold(chunk);
        let mut m = std::collections::BTreeMap::<char, f32>::new();
        if folded.is_empty() {
            for (i, s) in place.head.iter().enumerate().skip(FIRST_WORD as usize) {
                if self.withheld(i as u32, rude) {
                    continue;
                }
                if let Some(c) = self.vocab.word(i as u32).chars().next() {
                    *m.entry(c).or_default() += (s - place.z).exp();
                }
            }
        } else {
            for &i in &self.vocab.sorted[self.vocab.prefix(&folded)] {
                if self.withheld(i + FIRST_WORD, rude) {
                    continue;
                }
                let w = self.vocab.word(i + FIRST_WORD);
                let c = w[folded.len()..].chars().next().unwrap_or(' ');
                *m.entry(c).or_default() += (self.lm.logit(&place.h, i + FIRST_WORD) - place.z).exp();
            }
        }
        let z: f32 = m.values().sum::<f32>().max(1e-9);
        let mut v: Vec<_> = m.into_iter().map(|(c, p)| (c, p / z)).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    }

    /// Learn from what the person did with a fix or with their own word.
    pub fn lesson(&mut self, l: &Lesson, me: &mut Personal) {
        use crate::habits::{BACK, bare, draft, near};
        match l {
            Lesson::Returned { typed, offered } => {
                if typed.contains(char::is_whitespace) || looks_secret(typed) {
                    return;
                }
                let (typed, offered) = (bare(typed), bare(offered));
                if typed.is_empty() || typed == offered {
                    return; // Only capitals or signs.
                }
                // The person's own earlier replacement is not wanted any more.
                if me.habits.swap(&typed).is_some_and(|s| s.0 == offered) {
                    me.habits.swaps.remove(&typed);
                }
                let n = me.habits.back.entry(typed.clone()).or_default();
                *n = n.saturating_add(1);
                // Typed before and left like that: one refusal is enough.
                if *n >= BACK || me.words.get(&typed).is_some_and(|&c| c >= 2) {
                    me.keep.insert(typed, ());
                }
            }
            Lesson::Rewrote { typed, offered, wanted } if bare(typed) == bare(wanted) => {
                self.lesson(&Lesson::Returned { typed: typed.clone(), offered: offered.clone() }, me)
            }
            Lesson::Rewrote { typed, wanted, .. } => {
                if [typed, wanted].iter().any(|w| w.contains(char::is_whitespace) || looks_secret(w)) {
                    return;
                }
                let (typed, wanted) = (bare(typed), bare(wanted));
                if word_lang(&wanted).is_none() || word_lang(&typed) != word_lang(&wanted) || !near(&typed, &wanted) {
                    return;
                }
                if self.vocab.is_valid(&typed) {
                    // Another real word may be another thought: noted, but used with care.
                    if typed.chars().count() < 3 || !self.vocab.is_valid(&wanted) {
                        return;
                    }
                } else {
                    // Not a word of their own after all.
                    me.forget(&typed);
                    if self.vocab.is_valid(&wanted) {
                        me.habits.slipped(&wanted, &typed);
                        self.slips.suit(&me.habits);
                        self.searches.clear();
                    }
                }
                if me.habits.swap(&wanted).is_some_and(|s| s.0 == typed) {
                    me.habits.swaps.remove(&wanted);
                }
                me.habits.add_swap(typed, wanted);
            }
            Lesson::Draft { typed, wanted } => {
                if [typed, wanted].iter().any(|w| w.contains(char::is_whitespace) || looks_secret(w)) {
                    return;
                }
                let (typed, wanted) = (bare(typed), bare(wanted));
                if word_lang(&typed) != word_lang(&wanted)
                    || self.vocab.is_valid(&typed)
                    || !self.vocab.is_valid(&wanted)
                {
                    return;
                }
                let Some(part) = draft(&wanted, &typed) else { return };
                me.habits.slipped(&part, &typed);
                self.slips.suit(&me.habits);
                self.searches.clear();
                // The whole word was there, only wrong.
                if typed.chars().count() >= 4 && part == wanted {
                    me.habits.add_swap(typed, wanted);
                }
            }
            Lesson::Accepted { typed, wanted } => {
                if [typed, wanted].iter().any(|w| w.contains(char::is_whitespace) || looks_secret(w)) {
                    return;
                }
                let (typed, wanted) = (bare(typed), bare(wanted));
                if word_lang(&typed) == word_lang(&wanted) && !self.vocab.is_valid(&typed) && near(&typed, &wanted) {
                    me.habits.slipped(&wanted, &typed);
                    self.slips.suit(&me.habits);
                    self.searches.clear();
                }
            }
        }
    }

    /// Count the words of a finished phrase as the person's own, and weigh the person's counts
    /// against the model by how well each foresaw them.
    pub fn learn(&mut self, phrase: &str, me: &mut Personal) {
        for line in phrase.split('\n') {
            let mut at = 0;
            let mut after_secret = false;
            for chunk in line.split_whitespace() {
                at += line[at..].find(chunk).unwrap_or(0);
                let before = &line[..at];
                at += chunk.len();
                if looks_secret(chunk) {
                    after_secret = true;
                    continue;
                }
                let mut words = vec![];
                tokenize(chunk, |t| match t {
                    Tok::Word(w, _) if w.chars().count() <= 24 => words.push(Some(fold(w))),
                    _ => words.push(None),
                });
                let (tokens, mut prev) = self.tokens(&Field { before, from_start: true, troll: false });
                if std::mem::take(&mut after_secret) {
                    prev = None;
                }
                if let Some(Some(w)) = words.first() {
                    let p = self.place(&tokens, None, me);
                    let lp = self.lp_alone(&p, me, w);
                    me.judge(lp, prev.as_deref(), w);
                }
                for w in words {
                    if let Some(w) = &w {
                        me.saw(prev.as_deref(), w);
                    }
                    prev = w;
                }
            }
        }
    }

    /// How surprising the known words of a phrase are to the model together with the person's
    /// habits: the sum of negative log-probabilities and the number of words.
    pub fn surprise(&mut self, phrase: &str, me: &Personal) -> (f32, u32) {
        let (t, _) = self.tokens(&Field { before: phrase, from_start: true, troll: false });
        let (mut sum, mut n, mut prev) = (0.0, 0, None);
        for i in 1..t.len() {
            // Here every word of the vocabulary takes part, also the rare ones.
            if t[i] >= FIRST_WORD {
                let w = self.vocab.word(t[i]);
                let mut p = self.place(&t[..i], prev.take(), me);
                p.z = log_sum(&self.lm.head(&p.h, usize::MAX));
                sum -= self.lp_id(&p, me, t[i], w);
                n += 1;
                prev = Some(w.to_string());
            } else {
                prev = None;
            }
        }
        (sum, n)
    }

    /// Training examples for the personal layer.
    pub fn examples(&mut self, phrase: &str) -> Vec<Example> {
        let (t, _) = self.tokens(&Field { before: phrase, from_start: true, troll: false });
        Self::training_examples(&self.lm, &mut self.state, &t)
    }

    /// The worker uses its own attention cache so training never overwrites the live context.
    pub fn training_examples(lm: &Lm, state: &mut LmState, t: &[u32]) -> Vec<Example> {
        let mut v = vec![];
        // The same phrase always falls on the same side.
        let test = t.iter().fold(7u32, |h, &i| (h ^ i).wrapping_mul(0x0100_0193)).rotate_left(11) % 6 == 0;
        for i in 1..t.len() {
            if t[i] != UNK && t[i] != OTHER {
                let h = lm.read(state, &t[..i]).to_vec();
                v.push(Example { h, next: t[i], test });
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capitals() {
        assert_eq!(title("санкт-петербург"), "Санкт-Петербург");
        assert_eq!(title("привет"), "Привет");
        assert_eq!(title(""), "");
    }

    #[test]
    fn finds_a_piece_typed_twice() {
        for (typed, want) in [("ответветственности", "ответственности"), ("полностьюью", "полностью")]
        {
            assert!(unrepeat(typed).iter().any(|w| w == want), "{typed}");
        }
        assert!(unrepeat("привет").is_empty() && unrepeat("дом").is_empty() && unrepeat("").is_empty());
        assert!(unrepeat("мммммм").is_empty());
    }

    #[test]
    fn hyphens() {
        let h = |before, word| hyphen(before, word, false);
        assert_eq!(h("ушёл Из ", "за"), Some((3, "Из", false)));
        assert_eq!(h("кое ", "что"), Some((4, "кое", false)));
        assert_eq!(h("вылез ", "за"), None);
        assert_eq!(h("По ", "русски"), Some((3, "По", false)));
        assert_eq!(h("кто ", "то"), Some((4, "кто", false)));
        assert_eq!(h("Скажи что ", "то"), Some((4, "что", true)));
        assert_eq!(h("купи что ", "нибудь"), Some((4, "что", false)));
        assert_eq!(h("всё ", "таки"), Some((4, "всё", false)));
        assert_eq!(h("во ", "первых"), Some((3, "во", false)));
        assert_eq!(h("ну во ", "первых"), Some((3, "во", false)));
        assert_eq!(h("сидим во ", "вторых"), Some((3, "во", true)));
        assert_eq!(h("ну ", "ка"), Some((3, "ну", false)));
        assert_eq!(h("он ", "то"), None);
        assert_eq!(h("кто-то ", "то"), None);
        assert_eq!(h("по ", "моему"), None);
        assert_eq!(hyphen("по ", "моему", true), Some((3, "по", false)));
        assert_eq!(h("из,", "за"), None);
        assert_eq!(h("", "за"), None);
    }

    #[test]
    fn russian_around() {
        assert!(among_russian("ну ") && among_russian("Могут написать ") && among_russian("привет, "));
        assert!(among_russian("открой Telegram и напиши "));
        assert!(!among_russian("") && !among_russian("one ") && !among_russian("I love борщ "));
        assert!(!among_russian("привет\n") && !among_russian("ну of "));
    }
}
