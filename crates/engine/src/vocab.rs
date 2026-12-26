//! Words the model knows, every valid word form, and lookups between them.
use crate::pack::{Pack, Sec};
use crate::token::*;

/// Lines `key<tab>value` in the order of their keys. Nothing is kept in memory: the line is
/// found by halving the text.
struct Pairs(&'static [u8]);

impl Pairs {
    fn get(&self, key: &str) -> Option<&'static str> {
        let (mut a, mut b) = (0, self.0.len());
        while a < b {
            let m = (a + b) / 2;
            let from = self.0[a..m].iter().rposition(|&c| c == b'\n').map_or(a, |i| a + i + 1);
            let to = self.0[m..b].iter().position(|&c| c == b'\n').map_or(b, |i| m + i);
            let line = &self.0[from..to];
            let tab = line.iter().position(|&c| c == b'\t')?;
            match line[..tab].cmp(key.as_bytes()) {
                std::cmp::Ordering::Less => a = to + 1,
                std::cmp::Ordering::Greater => b = from,
                std::cmp::Ordering::Equal => return std::str::from_utf8(&line[tab + 1..]).ok(),
            }
        }
        None
    }
}

type Numbers = std::borrow::Cow<'static, [u32]>;

/// Everything here lies ready in the file: Windows reads the pages that are touched and may
/// drop them again.
pub struct Vocab {
    /// The words one after another in alphabetical order, and where each begins.
    words: &'static [u8],
    offs: Numbers,
    /// From the place in that order to the id and back.
    pub sorted: Numbers,
    rank: Numbers,
    flags: &'static [u8],
    logcnt: &'static [u8],
    valid: fst::Set<&'static [u8]>,
    yo: Pairs,
    forced: Pairs,
    trigram: &'static [u8],
    /// By alphabetical place: which letters the word has, one bit each, and how many in all.
    pub(crate) letters: Numbers,
    pub(crate) lens: &'static [u8],
    marks: &'static [u8],
    /// Where Russian words start in `sorted`; English words sort first.
    pub ru_start: usize,
    /// Words the person never wants to see: known ones, and beginnings or whole spellings.
    banned: rustc_hash::FxHashSet<u32>,
    banned_words: Vec<(String, bool)>,
}

/// Marks of a word.
pub(crate) const RUDE: u8 = 1;
pub(crate) const VALID: u8 = 2;
/// A frequent misspelling.
pub(crate) const HABIT: u8 = 4;

pub(crate) fn valid<D: AsRef<[u8]>>(set: &fst::Set<D>, folded: &str) -> bool {
    // The list of forms leaves out a few of the shortest words.
    matches!(folded, "те" | "та" | "ту" | "ад" | "аж" | "хм" | "ха")
        || set.contains(folded)
        || folded.contains('-') && folded.split('-').all(|p| set.contains(p))
}

pub const CAPITALISED: u8 = 1;
pub const ALL_CAPS: u8 = 2;
/// A name that is an ordinary word too: `вера`, `роман`.
pub const PERHAPS_NAME: u8 = 4;
/// A slur: left alone when typed, never suggested.
pub const NEVER_OFFER: u8 = 3;

/// The bit of a letter. A hyphen shares its bit with a rare letter.
pub(crate) fn bit(code: u8) -> u32 {
    1 << (if code == 64 { 26 } else { code % 32 })
}

/// Letter code: English 1..=27, Russian 32..=64.
pub fn code(c: char) -> u8 {
    match c {
        'a'..='z' => c as u8 - b'a' + 1,
        '\'' => 27,
        'а'..='я' => (c as u32 - 'а' as u32) as u8 + 32,
        '-' => 64,
        _ => 0,
    }
}

pub const TRI: usize = 35;
/// Column in the letter trigram table; 0 is the word edge.
pub fn tri(c: u8) -> usize {
    if c >= 32 { (c - 31) as usize } else { c as usize }
}

impl Vocab {
    pub fn load(p: &Pack) -> Vocab {
        let words = p.raw(Sec::Words);
        let index = |section| Pack::numbers(p.raw(section), |v| u32::from_le_bytes(v.try_into().unwrap()));
        let offs = index(Sec::WordOffsets);
        let sorted = index(Sec::Sorted);
        let ru_start = offs[..sorted.len()].partition_point(|&at| words[at as usize] < 128);
        Vocab {
            banned: Default::default(),
            banned_words: vec![],
            words,
            flags: p.raw(Sec::Flags),
            logcnt: p.raw(Sec::LogCount),
            valid: fst::Set::new(p.raw(Sec::Valid)).unwrap(),
            yo: Pairs(p.raw(Sec::Yo)),
            forced: Pairs(p.raw(Sec::Forced)),
            trigram: p.raw(Sec::Trigram),
            rank: index(Sec::Rank),
            letters: index(Sec::Letters),
            lens: p.raw(Sec::Lens),
            marks: p.raw(Sec::Marks),
            offs,
            sorted,
            ru_start,
        }
    }

    pub fn len(&self) -> usize {
        self.offs.len() - 1
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn word(&self, id: u32) -> &'static str {
        self.at(self.rank[(id - FIRST_WORD) as usize] as usize)
    }
    /// The word at a place in alphabetical order.
    pub(crate) fn at(&self, place: usize) -> &'static str {
        std::str::from_utf8(&self.words[self.offs[place] as usize..self.offs[place + 1] as usize]).unwrap_or_default()
    }
    /// RUDE, VALID and HABIT at a place in alphabetical order.
    pub(crate) fn marks(&self, place: usize) -> u8 {
        self.marks[place]
    }
    pub fn flag(&self, id: u32) -> u8 {
        self.flags[(id - FIRST_WORD) as usize]
    }
    /// Known misspellings and words that are never put in by the program.
    pub(crate) fn unfit(&self, folded: &str) -> bool {
        self.id(folded).is_some_and(|id| self.unfit_id(id)) || self.is_banned(folded)
    }
    pub(crate) fn unfit_id(&self, id: u32) -> bool {
        self.flag(id) == NEVER_OFFER || !self.banned.is_empty() && self.banned.contains(&id)
    }
    fn is_banned(&self, folded: &str) -> bool {
        self.banned_words.iter().any(|(w, start)| if *start { folded.starts_with(w.as_str()) } else { folded == w })
    }
    /// `слово` or `слов*`.
    pub(crate) fn ban(&mut self, words: &[String]) {
        self.banned.clear();
        self.banned_words.clear();
        for w in words {
            let w = fold(w.trim());
            let (w, start) = w.strip_suffix('*').map_or((w.as_str(), false), |x| (x, true));
            // One letter and a star would ban half of the dictionary.
            if w.is_empty() || start && w.chars().count() < 3 {
                continue;
            }
            if start {
                let ids: Vec<u32> = self.sorted[self.prefix(w)].iter().map(|i| i + FIRST_WORD).collect();
                self.banned.extend(ids);
            } else {
                self.banned.extend(self.id(w));
            }
            self.banned_words.push((w.to_string(), start));
        }
    }
    /// Rude words are never suggested out of the blue and are left out of suggestion training.
    pub fn restricted_word(&self, folded: &str) -> bool {
        crate::style::sensitive(folded) || self.unfit(folded)
    }
    pub(crate) fn restricted_id(&self, id: u32) -> bool {
        self.unfit_id(id) || self.marks[self.rank[(id - FIRST_WORD) as usize] as usize] & RUDE > 0
    }
    pub(crate) fn preserve_typed_style(&self, folded: &str) -> bool {
        // Flag 3 restricts output; it also marks some genuine misspellings on input.
        crate::style::familiar_chat_word(folded)
            || crate::style::sensitive(folded) && (self.is_valid(folded) || self.id(folded).is_some())
    }
    /// Natural log of how often the word was seen in training text.
    pub fn log_count(&self, id: u32) -> f32 {
        self.logcnt[(id - FIRST_WORD) as usize] as f32 / 8.0
    }
    pub fn id(&self, folded: &str) -> Option<u32> {
        self.rank(folded).map(|n| self.sorted[n] + FIRST_WORD)
    }
    /// Place of a word in `sorted`.
    pub(crate) fn rank(&self, folded: &str) -> Option<usize> {
        let (mut a, mut b) = (0, self.sorted.len());
        while a < b {
            let m = (a + b) / 2;
            match self.at(m).cmp(folded) {
                std::cmp::Ordering::Less => a = m + 1,
                std::cmp::Ordering::Greater => b = m,
                std::cmp::Ordering::Equal => return Some(m),
            }
        }
        None
    }
    /// Range in `sorted` of the words that start with `prefix`.
    pub fn prefix(&self, prefix: &str) -> std::ops::Range<usize> {
        let first = |from: usize, before: &dyn Fn(&str) -> bool| {
            let (mut a, mut b) = (from, self.sorted.len());
            while a < b {
                let m = (a + b) / 2;
                if before(self.at(m)) { a = m + 1 } else { b = m }
            }
            a
        };
        let a = first(0, &|w| w < prefix);
        a..first(a, &|w| w.starts_with(prefix))
    }
    pub fn is_valid(&self, folded: &str) -> bool {
        valid(&self.valid, folded)
    }
    /// The spelling with ё, when only one reading exists.
    pub fn yo(&self, folded: &str) -> Option<&'static str> {
        self.yo.get(folded)
    }
    /// Well-known misspellings with one right answer.
    pub fn forced(&self, folded: &str) -> Option<&'static str> {
        // A phrase that holds the word itself (`навряд` -> `навряд ли`) would double what follows.
        self.forced.get(folded).filter(|f| !f.starts_with('~') && !(f.contains(' ') && f.split(' ').any(|w| w == folded)))
    }
    /// A frequent misspelling and what it usually stands for.
    pub fn habit(&self, folded: &str) -> Option<&'static str> {
        self.forced.get(folded)?.strip_prefix('~')
    }
    /// Log-probability that a word the model does not know is spelled like this.
    pub fn spelling(&self, folded: &str) -> f32 {
        let (mut a, mut b) = (0, 0);
        let mut s = 0.0;
        let ru = folded.chars().next().is_some_and(is_ru);
        let base = if ru { TRI * TRI * TRI } else { 0 };
        for c in folded.chars().map(|c| tri(code(c)).min(TRI - 1)).chain([0]) {
            s -= self.trigram[base + (a * TRI + b) * TRI + c] as f32 / 16.0;
            (a, b) = (b, c);
        }
        s
    }
}
