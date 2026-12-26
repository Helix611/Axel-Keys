//! What the program learns about one person: word and pair counts, their own words, words never
//! to correct, and a small trainable layer on top of the model.
use crate::decide::HEAD;
use crate::lm::Lm;
use crate::simd::{axpy, dot, matvec};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

pub const RANK: usize = 16;

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Personal {
    /// Counts of everything typed, by folded spelling.
    pub words: FxHashMap<String, u32>,
    /// Counts of pairs, keyed by hash of both spellings.
    pub pairs: FxHashMap<u64, u16>,
    pub total: u32,
    /// Words to leave alone: the person brought them back after a fix more than once.
    pub keep: FxHashMap<String, ()>,
    pub tuned: Option<Tuned>,
    /// How many examples the tuned layer has seen.
    pub tuned_on: u32,
    /// Saved apart, so files of older versions still open.
    #[serde(skip)]
    pub habits: crate::habits::Habits,
}

/// h' = h + B(A h), plus small per-word offsets.
#[derive(Serialize, Deserialize, Clone)]
pub struct Tuned {
    a: Vec<f32>,
    b: Vec<f32>,
    pub(crate) bias: FxHashMap<u32, f32>,
}

fn pair(a: &str, b: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &c in a.as_bytes().iter().chain(&[0]).chain(b.as_bytes()) {
        h = (h ^ c as u64).wrapping_mul(0x100000001b3);
    }
    h
}

/// Times a new word must be typed before it counts as the person's own.
pub const OWN_AFTER: u32 = 3;

impl Personal {
    pub fn knows(&self, w: &str) -> bool {
        self.keep.contains_key(w) || self.words.get(w).is_some_and(|&c| c >= OWN_AFTER)
    }

    pub fn saw(&mut self, prev: Option<&str>, w: &str) {
        *self.words.entry(w.to_string()).or_default() += 1;
        self.total += 1;
        if let Some(p) = prev {
            let e = self.pairs.entry(pair(p, w)).or_default();
            *e = e.saturating_add(1);
        }
        if self.words.len() > 60_000 || self.pairs.len() > 250_000 {
            self.fade();
        }
    }

    /// Halve every count, so old habits fade and the file stays small.
    fn fade(&mut self) {
        self.words.retain(|_, c| {
            *c /= 2;
            *c > 0
        });
        self.pairs.retain(|_, c| {
            *c /= 2;
            *c > 0
        });
        self.total = self.words.values().sum();
    }

    pub fn forget(&mut self, w: &str) {
        if let Some(c) = self.words.remove(w) {
            self.total = self.total.saturating_sub(c);
        }
        self.keep.remove(w);
        self.habits.back.remove(w);
    }

    /// How likely the three sources find `w`: the model, the person's words, the person's pairs.
    fn sources(&self, lp: f32, prev: Option<&str>, w: &str) -> (u32, [f32; 3]) {
        let seen = prev.and_then(|p| self.words.get(p)).copied().unwrap_or(0);
        let one = self.words.get(w).copied().unwrap_or(0) as f32 / self.total.max(1) as f32;
        let two = match prev {
            Some(p) if seen > 0 => {
                (self.pairs.get(&pair(p, w)).copied().unwrap_or(0) as f32 / seen as f32).min(1.0)
            }
            _ => 0.0,
        };
        (seen, [lp.exp(), one, two])
    }

    /// Mix the model's log-probability with the person's own habits.
    pub fn mix(&self, lp: f32, prev: Option<&str>, w: &str) -> f32 {
        if self.total < 20 {
            return lp;
        }
        let (seen, p) = self.sources(lp, prev, w);
        self.habits.trust.mix(seen, p).max(1e-30).ln()
    }

    /// The person wrote `w`, which the model alone gave `lp`: who foresaw it best?
    pub fn judge(&mut self, lp: f32, prev: Option<&str>, w: &str) {
        if self.total >= 20 {
            let (seen, p) = self.sources(lp, prev, w);
            self.habits.trust.judge(seen, p);
        }
    }
}

/// Only contiguous phrases of validated vocabulary words may be queued for local suggestion
/// tuning. An unknown word or a protected chunk ends the phrase; never join text around it.
pub fn contextual_training_phrases(phrase: &str, valid: impl Fn(&str) -> bool) -> Vec<String> {
    use crate::secrets::looks_secret;
    use crate::token::{Tok, fold, tokenize};

    let mut phrases = Vec::new();
    for line in phrase.lines() {
        let mut words = 0;
        let mut current = String::new();
        let flush = |phrases: &mut Vec<String>, current: &mut String, words: &mut usize| {
            if *words >= 2 {
                phrases.push(std::mem::take(current));
            } else {
                current.clear();
            }
            *words = 0;
        };
        for chunk in line.split_whitespace() {
            let mut good = !looks_secret(chunk);
            let mut count = 0;
            tokenize(chunk, |tok| match tok {
                Tok::Word(word, _) => {
                    good &= valid(&fold(word));
                    count += 1;
                }
                Tok::Punct(_) => {}
                _ => good = false,
            });
            if good && count > 0 {
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(chunk);
                words += count;
            } else {
                flush(&mut phrases, &mut current, &mut words);
            }
        }
        flush(&mut phrases, &mut current, &mut words);
    }
    phrases
}

#[cfg(test)]
mod context_tests {
    use super::contextual_training_phrases;

    #[test]
    fn suggestions_never_train_on_unknown_or_protected_chunks() {
        let phrase = "Привет, мир! првиет как дела a@b.ru как 12345 дела\nhello world";
        let known = |word: &str| matches!(word, "привет" | "мир" | "как" | "дела" | "hello" | "world");
        assert_eq!(
            contextual_training_phrases(phrase, known),
            ["Привет, мир!", "как дела", "hello world"],
        );
    }
}

impl Tuned {
    /// The bare layer, to be built into the program. It holds no words.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.a.iter().chain(&self.b).flat_map(|x| x.to_le_bytes()).collect()
    }
    pub fn from_bytes(b: &[u8], d: usize) -> Option<Tuned> {
        if b.len() != RANK * d * 8 {
            return None;
        }
        let v: Vec<f32> = b.as_chunks::<4>().0.iter().map(|x| f32::from_le_bytes(*x)).collect();
        let (a, b) = v.split_at(RANK * d);
        v.iter().all(|x| x.is_finite()).then(|| Tuned { a: a.to_vec(), b: b.to_vec(), bias: FxHashMap::default() })
    }
    fn new(d: usize) -> Tuned {
        // A fixed pseudo-random start keeps training repeatable.
        let mut s = 0x9e3779b97f4a7c15u64;
        let a = (0..RANK * d)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                ((s >> 40) as f32 / (1 << 24) as f32 - 0.5) * 0.1
            })
            .collect();
        Tuned { a, b: vec![0.0; RANK * d], bias: FxHashMap::default() }
    }
    /// The layer must fit the model it is used with (a new version may change its width).
    pub fn fits(&self, d: usize) -> bool {
        self.a.len() == RANK * d && self.b.len() == RANK * d
    }
    pub fn apply(&self, h: &mut [f32]) {
        let mut z = [0.0; RANK];
        matvec(&self.a, h, &mut z);
        for (z, row) in z.iter().zip(self.b.chunks_exact(h.len())) {
            axpy(*z, row, h);
        }
    }
    /// Add the per-word offsets to the scores of the first words.
    pub fn shift(&self, y: &mut [f32]) {
        for (&i, b) in &self.bias {
            if let Some(y) = y.get_mut(i as usize) {
                *y += b;
            }
        }
    }
    pub fn bias(&self, id: u32) -> f32 {
        self.bias.get(&id).copied().unwrap_or(0.0)
    }
}

/// One place in a phrase: the model's hidden vector and the word that really came next.
#[derive(Clone)]
pub struct Example {
    pub h: Vec<f32>,
    pub next: u32,
    /// Never trained on: such phrases only tell whether training helped.
    pub test: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct TuneReport {
    pub before: f32,
    pub after: f32,
    pub kept: bool,
}

/// Train the personal layer on fresh examples, against the whole vocabulary: what is measured here
/// is exactly what the person meets while typing. A part is held out, and the result is kept only
/// if it predicts that part better by more than chance. `go_on` lets the caller stop when the
/// person returns.
/// Whether there is enough to train on and to check the result against.
pub fn enough(ex: &[Example]) -> bool {
    let held = ex.iter().filter(|e| e.test).count();
    ex.len() >= 60 && held >= 10 && ex.len() - held >= 40
}

pub fn tune(
    lm: &Lm,
    start: Option<&Tuned>,
    ex: &[Example],
    mut go_on: impl FnMut() -> bool,
) -> Option<(TuneReport, Tuned)> {
    if !enough(ex) {
        return None;
    }
    let d = lm.d;
    let start = start.cloned().unwrap_or_else(|| Tuned::new(d));
    let is_test = |i: usize| ex[i].test;
    let mut seed = 0x2545F4914F6CDD1Du64 ^ ex.len() as u64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    // Frequent words are all compared. Rare ones are so many that a few random stretches of them
    // stand for the rest; without them training would quietly lift every rare word.
    let rare = lm.vocab.saturating_sub(HEAD);
    let many = if rare > STRETCH { 12 } else { 0 };
    let mut pick = || -> Vec<usize> { (0..many).map(|_| HEAD + (rnd() >> 20) as usize % (rare - STRETCH)).collect() };
    let weight = (rare as f32 / (many * STRETCH).max(1) as f32).max(1e-6).ln();
    // Scores by id, and the surprise at the word that really came.
    let look = |t: &Tuned, h: &[f32], next: u32, rest: &[usize]| {
        let h = &lm.whole(h);
        let mut y = lm.head(h, HEAD);
        t.shift(&mut y);
        let own = y.get(next as usize).copied().unwrap_or_else(|| lm.logit(h, next) + t.bias(next));
        let mut ids: Vec<u32> = (0..y.len() as u32).collect();
        for &from in rest {
            y.extend(lm.part(h, from, STRETCH).iter().map(|y| y + weight));
            ids.extend(from as u32..(from + STRETCH) as u32);
        }
        let z = log_sum(&y);
        (z - own, y, z, ids)
    };
    let fixed = pick();
    let test = |t: &Tuned, go_on: &mut dyn FnMut() -> bool| -> Option<Vec<f32>> {
        let mut v = vec![];
        for (_, e) in ex.iter().enumerate().filter(|(i, _)| is_test(*i)) {
            if !go_on() {
                return None;
            }
            let mut h = e.h.clone();
            t.apply(&mut h);
            v.push(look(t, &h, e.next, &fixed).0);
        }
        Some(v)
    };
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
    let first = test(&start, &mut go_on)?;
    let before = mean(&first);
    let mut t = start.clone();
    let mut best = (before, start.clone(), first.clone());
    let (mut ma, mut mb) = (vec![0f32; t.a.len()], vec![0f32; t.b.len()]);
    let (mut ga, mut gb) = (vec![0f32; t.a.len()], vec![0f32; t.b.len()]);
    let (mut da, mut db) = (vec![0f32; t.a.len()], vec![0f32; t.b.len()]);
    let mut v = vec![0.0; d];
    let (mut step, mut waiting, mut worse) = (0, 0, 0);
    for _ in 0..8 {
        for (_, e) in ex.iter().enumerate().filter(|(i, _)| !is_test(*i)) {
            if !go_on() {
                return None;
            }
            let mut z = [0.0; RANK];
            matvec(&t.a, &e.h, &mut z);
            let mut h = e.h.clone();
            for (z, row) in z.iter().zip(t.b.chunks_exact(d)) {
                axpy(*z, row, &mut h);
            }
            let (_, y, sum, ids) = look(&t, &h, e.next, &pick());
            // Gradient of the surprise with respect to h'.
            let mut g = vec![0.0; d];
            lm.vector(e.next, &mut v);
            axpy(-1.0, &v, &mut g);
            for (i, y) in y.iter().enumerate() {
                let p = (y - sum).exp();
                if p > 1e-4 {
                    lm.vector(ids[i], &mut v);
                    axpy(p, &v, &mut g);
                }
            }
            for r in 0..RANK {
                axpy(z[r], &g, &mut db[r * d..(r + 1) * d]);
                let bg = dot(&t.b[r * d..(r + 1) * d], &g);
                axpy(bg, &e.h, &mut da[r * d..(r + 1) * d]);
            }
            waiting += 1;
            if waiting == BATCH {
                waiting = 0;
                step += 1;
                let (c1, c2) = (1.0 - 0.9f32.powi(step), 1.0 - 0.99f32.powi(step));
                let walk = |w: &mut [f32], m: &mut [f32], s: &mut [f32], g: &mut [f32], from: &[f32]| {
                    for k in 0..w.len() {
                        // A light pull back to where the layer was, so one session changes a little.
                        let x = g[k] / BATCH as f32 + PULL * (w[k] - from[k]);
                        m[k] = 0.9 * m[k] + 0.1 * x;
                        s[k] = 0.99 * s[k] + 0.01 * x * x;
                        w[k] -= LEARN * (m[k] / c1) / ((s[k] / c2).sqrt() + 1e-6);
                        g[k] = 0.0;
                    }
                };
                walk(&mut t.a, &mut ma, &mut ga, &mut da, &start.a);
                walk(&mut t.b, &mut mb, &mut gb, &mut db, &start.b);
            }
        }
        let now = test(&t, &mut go_on)?;
        if mean(&now) < best.0 {
            best = (mean(&now), t.clone(), now);
            worse = 0;
        } else {
            worse += 1;
            if worse == 2 {
                break;
            }
        }
    }
    // Is the gain larger than its own uncertainty?
    let gain: Vec<f32> = first.iter().zip(&best.2).map(|(a, b)| a - b).collect();
    let m = mean(&gain);
    let spread = (gain.iter().map(|g| (g - m) * (g - m)).sum::<f32>() / gain.len().max(1) as f32).sqrt();
    let kept = m > 1e-3 && m > spread / (gain.len() as f32).sqrt();
    Some((TuneReport { before, after: best.0, kept }, best.1))
}

const BATCH: usize = 16;
const STRETCH: usize = 400;
const LEARN: f32 = 0.0001;
const PULL: f32 = 0.001;

pub fn log_sum(y: &[f32]) -> f32 {
    let m = y.iter().copied().fold(f32::MIN, f32::max);
    m + crate::simd::sum_exp(y, m).ln()
}
