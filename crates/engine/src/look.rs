//! A second look at the previous word once the next one is known. `я е знаю`: to the left of `е`
//! nothing tells `не` from `те`, but `знаю` does.
use super::*;

/// What a person typed as the previous word, and what stands there now.
#[derive(Clone, Copy, Debug)]
pub struct Before<'a> {
    pub typed: &'a str,
    pub shown: &'a str,
}

/// How many readings of the previous word are weighed.
const READINGS: usize = 7;
pub const FEATURES: usize = 24;

pub struct Reading {
    pub word: String,
    pub features: [f32; FEATURES],
}

/// `watch` and `watches`, `use` and `used`, `city` and `cities`: two forms of one word. The word after
/// them fits both about as well, so it is no reason to take one for the other.
fn same_english_word(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    matches!(long.strip_prefix(short), Some("s" | "es" | "d" | "ed"))
        || short.strip_suffix('y').is_some_and(|stem| matches!(long.strip_prefix(stem), Some("ies" | "ied")))
}

impl Engine {
    /// The readings of the previous word, the one on screen first. Nothing when there is no doubt.
    pub fn readings(&mut self, f: &Field, last: Before, next: &str, me: &Personal, grammar: bool) -> Vec<Reading> {
        let (typed, shown, next) = (fold(last.typed), fold(last.shown), fold(next));
        let n = typed.chars().count();
        let english = typed.is_ascii();
        if english {
            // Only reconsider an automatic replacement of an unknown English word.
            if !(3..=20).contains(&n)
                || typed == shown
                || self.vocab.is_valid(&typed)
                || !self.vocab.is_valid(&shown)
                || [&typed, &shown, &next].iter().any(|w| w.is_empty() || !w.bytes().all(|b| b.is_ascii_lowercase()))
            {
                return vec![];
            }
        } else if !(1..=20).contains(&n) || !typed.chars().all(is_ru) || !shown.chars().all(is_ru) || !next.chars().all(is_ru) {
            return vec![];
        }
        let Some(right) = self.vocab.id(&next) else { return vec![] };
        // Short forms of `же` and `бы`, and abbreviations: no slips.
        if matches!(typed.as_str(), "ж" | "б") || case_of(last.typed) == Case::Upper && n > 1 {
            return vec![];
        }
        if [&typed, &shown].iter().any(|w| me.knows(w) || self.vocab.preserve_typed_style(w))
            || self.vocab.forced(&typed).is_some()
            || self.vocab.habit(&typed).is_some_and(|w| w == shown)
        {
            return vec![];
        }
        let valid = self.vocab.is_valid(&typed);
        let seen = self.vocab.id(&typed).map_or(0.0, |i| self.vocab.log_count(i));
        // A longer word that everybody uses hardly ever turns out to be a slip for another one:
        // under one mend in a hundred, for half of the work.
        let sure = match n {
            ..=2 => f32::MAX,
            3 => 13.0,
            4 | 5 => 12.0,
            _ => 9.0,
        };
        if valid && typed == shown && seen >= sure {
            return vec![];
        }
        let (tokens, prev) = self.tokens(f);
        let p = self.place(&tokens, prev, me);
        let weight = self.rules.lm_weight;
        let left_shown = self.lp(&p, me, &shown);
        // What the text after a word says about it. The word on screen was just read.
        let mut with = tokens.clone();
        with.push(self.vocab.id(&shown).unwrap_or(UNK));
        let q = self.place(&with, Some(shown.clone()), me);
        let right_shown = self.score(&q, me, right);
        // An expected word followed by an expected word needs no other reading.
        let calm = if valid { -9.0 } else { -3.0 };
        if self.known(me, &shown) && (left_shown + right_shown > calm || right_shown > -2.5) {
            return vec![];
        }
        let codes: Vec<u8> = typed.chars().map(code).collect();
        // After `новый` the word is one thing, not many, after `новые` the reverse: see `number_cost`.
        let one = (grammar && !english && !valid)
            .then(|| number::before_word(&tokens, p.prev.as_deref()).and_then(|w| self.asks_one(w)))
            .flatten();
        let reach: f32 = match (valid, n) {
            (true, _) => 8.0,
            (_, ..=3) => 10.0,
            _ => 14.0,
        };
        let cost_shown = if shown == typed {
            0.0
        } else {
            self.slips.between(&self.vocab, &codes, &shown, 16.0).unwrap_or(16.0)
        };
        // The next word can only take from a reading. One that is worse than the word on screen
        // even before that is not worth asking about, nor worth looking for.
        let bar = weight * (left_shown + right_shown) - cost_shown - self.rules.look_slack;
        let top = p.head.iter().copied().fold(f32::MIN, f32::max) - p.z;
        let reach = reach.min(weight * top - bar);
        if shown == typed && reach < 0.5 {
            return vec![];
        }
        // The search made when the word was typed is nearly always far enough.
        let close = self.near(&codes, reach, if valid { reach } else { reach.min(9.0) }, valid);
        let mut list: Vec<(f32, f32, String)> = vec![];
        for (i, c) in close {
            let id = self.vocab.sorted[i] + FIRST_WORD;
            let w = self.vocab.at(i);
            if w == shown || w == typed || self.vocab.unfit_id(id) || self.vocab.marks(i) & (VALID | HABIT) != VALID {
                continue;
            }
            let c = if tsya(w, &typed) { self.rules.tsya_cost } else { c };
            let c = if one.is_some_and(|x| self.wrong_number(w, x)) { c + self.rules.number_cost } else { c };
            list.push((weight * self.lp_id(&p, me, id, w) - c, c, w.to_string()));
        }
        // The first pass knows only the left side, so the frequent words must not push out the rest.
        list.sort_by(|a, b| b.0.total_cmp(&a.0));
        list.truncate(READINGS);
        if shown != typed {
            list.insert(0, (weight * self.lp(&p, me, &typed), 0.0, typed.clone()));
        }
        list.insert(0, (weight * left_shown - cost_shown, cost_shown, shown.clone()));
        let mut i = 0;
        list.retain(|x| {
            i += 1;
            i == 1 || x.0 > bar
        });
        if list.len() < 2 {
            return vec![];
        }
        let others: Vec<String> = list[1..].iter().map(|x| x.2.clone()).collect();
        let mut rights = self.followed(&tokens, &others, right, me);
        rights.insert(0, right_shown);
        let whole: Vec<f32> = list.iter().zip(&rights).map(|(x, r)| x.0 + weight * r).collect();
        let top = whole.iter().copied().fold(f32::MIN, f32::max);
        let top_left = list.iter().map(|x| x.0).fold(f32::MIN, f32::max);
        let spelling = self.vocab.spelling(&typed) / n as f32;
        let flag = |b: bool| b as u8 as f32;
        let count = |w: &str| self.vocab.id(w).map_or(0.0, |i| self.vocab.log_count(i));
        let (typed_count, right_count) = (count(&typed), self.vocab.log_count(right));
        list.iter()
            .enumerate()
            .map(|(i, (s, c, w))| {
                let m = w.chars().count() as f32;
                let r = rights[i];
                let first = w.chars().next() == typed.chars().next();
                Reading {
                    features: [
                        (whole[i] - top).max(-20.0) / 4.0,
                        (whole[i] - whole[0]).clamp(-20.0, 20.0) / 4.0,
                        (s - top_left).max(-20.0) / 4.0,
                        (s + c) / weight / 8.0,
                        r / 6.0,
                        (r - right_shown) / 4.0,
                        c / 7.0,
                        (count(w) - 10.0) / 4.0,
                        (r - right_count + 20.0) / 5.0,
                        (s / weight + c / weight - count(w) + 20.0) / 5.0,
                        typed_count / 8.0,
                        spelling / 4.0,
                        n as f32 / 8.0,
                        n as f32 - m,
                        flag(i == 0),
                        flag(*w == typed),
                        flag(valid),
                        flag(self.vocab.is_valid(w)),
                        flag(first),
                        flag(ending(&typed, w)),
                        flag(p.prev.is_none()),
                        p.unk / 6.0,
                        flag(n <= 2),
                        whole.len() as f32 / 8.0,
                    ],
                    word: w.clone(),
                }
            })
            .collect()
    }
}

// Features to one score per reading, the same layers as train/look.py.
const JUDGE: &[u8] = include_bytes!("look.bin");
const SIZES: [usize; 4] = [FEATURES, 32, 16, 1];

fn judge(rows: &[Reading]) -> (usize, f32) {
    static NETWORK: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    let all = NETWORK.get_or_init(|| JUDGE.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect());
    let scores: Vec<f32> = rows
        .iter()
        .map(|r| {
            let (mut weights, mut x) = (all.as_slice(), r.features.to_vec());
            for (i, size) in SIZES.windows(2).enumerate() {
                let (w, rest) = weights.split_at(size[0] * size[1]);
                let (bias, rest) = rest.split_at(size[1]);
                weights = rest;
                let mut y = vec![0.0; size[1]];
                crate::simd::matvec(w, &x, &mut y);
                y.iter_mut().zip(bias).for_each(|(y, b)| *y = if i == 2 { *y + b } else { (*y + b).max(0.0) });
                x = y;
            }
            x[0]
        })
        .collect();
    let best = (0..scores.len()).max_by(|&a, &b| scores[a].total_cmp(&scores[b])).unwrap_or(0);
    let total: f32 = scores.iter().map(|s| (s - scores[best]).exp()).sum();
    (best, 1.0 / total)
}

impl Engine {
    /// The word that should stand in place of the previous one, now that the next is known.
    pub(super) fn second_look(
        &mut self,
        f: &Field,
        last: Before,
        next: &str,
        me: &Personal,
        o: &Options,
    ) -> Option<String> {
        if case_of(last.typed) == Case::Mixed || case_of(last.shown) == Case::Mixed {
            return None;
        }
        let named = case_of(last.typed) == Case::Title && !self.sentence_start(f);
        if named && o.protect_names {
            return None;
        }
        let rows = self.readings(f, last, next, me, o.grammar);
        if rows.len() < 2 {
            return None;
        }
        let (i, p) = judge(&rows);
        // Feature 5 is the gain in next-word log probability divided by four.
        // Require independent evidence from the right and never restore a raw typo.
        if last.typed.is_ascii() {
            let candidate = &rows[i];
            let shown = &rows[0].word;
            // A following word often fits both singular and plural equally well.
            if candidate.features[5] < 0.25
                || candidate.word == fold(last.typed)
                || same_english_word(&candidate.word, shown)
            {
                return None;
            }
        }
        let need = self.rules.look_need - 0.3 * (o.boldness - 0.25) + if named { 0.2 } else { 0.0 };
        if i == 0 || p < need {
            return None;
        }
        let word = &rows[i].word;
        let typed = fold(last.typed);
        if *word == typed {
            return Some(last.typed.to_string());
        }
        let starts = o.capitals && self.sentence_start(f);
        if !self.known(me, &typed) && self.rude_for_a_name(&typed, word, case_of(last.typed), starts) {
            return None;
        }
        // The capital letter stays where it stood, whoever put it there.
        let shape = if case_of(last.shown) == Case::Title { Case::Title } else { case_of(last.typed) };
        let mut out = self.dress(word, shape, o);
        if o.yo
            && let Some(y) = self.vocab.yo(word)
        {
            out = recase(y, &out);
        }
        self.safe_automatic_text(&out).then_some(out)
    }
}
