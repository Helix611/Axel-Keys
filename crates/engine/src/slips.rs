//! How people mistype: a weighted edit distance in nats, and the search for close words.
use crate::habits::{Habits, Slip};
use crate::vocab::{HABIT, VALID, Vocab, bit, code};

fn letters(v: &Vocab, sorted: usize) -> impl Iterator<Item = u8> {
    v.at(sorted).chars().map(code)
}

/// Costs are minus log-probabilities of one slip of each kind.
#[derive(Clone, Debug)]
pub struct Costs {
    pub near_sub: f32,
    pub far_sub: f32,
    pub sound_sub: f32,
    pub swap: f32,
    pub omit: f32,
    pub omit_double: f32,
    pub extra_near: f32,
    pub extra_double: f32,
    pub extra_far: f32,
    /// Added for the second and later slips in one word.
    pub again: f32,
    /// Whole price of the next slip when a word is spelled by ear.
    pub ear: f32,
}
impl Default for Costs {
    fn default() -> Self {
        Costs {
            near_sub: 6.4,
            far_sub: 9.6,
            sound_sub: 6.6,
            swap: 6.2,
            omit: 6.9,
            omit_double: 5.1,
            extra_near: 6.8,
            extra_double: 5.8,
            extra_far: 8.8,
            again: -1.0,
            ear: 4.6,
        }
    }
}

const N: usize = 65;
/// The longest word that is searched.
const DEEP: usize = 40;
pub struct Slips {
    pub costs: Costs,
    near: [[bool; N]; N],
    sound: [[bool; N]; N],
    own: Own,
}

/// How much cheaper a slip is for this very person, in nats.
struct Own {
    sub: [[f32; N]; N],
    omit: [f32; N],
    extra: [f32; N],
    swap: f32,
}
const NOBODY: Own = Own { sub: [[0.0; N]; N], omit: [0.0; N], extra: [0.0; N], swap: 0.0 };

const ROWS: [[&str; 3]; 2] = [["qwertyuiop", "asdfghjkl'", "zxcvbnm"], ["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю"]];
const SOUNDS: [&str; 24] = [
    "оа", "еи", "еа", "ия", "ея", "ыи", "шщ", "зс", "тд", "ьъ", "эе", "бп", "вф", "гк", "жш", "ую", "ию", "ei", "ea",
    "ao", "sc", "sz", "iy", "ck",
];

impl Slips {
    pub fn new(costs: Costs) -> Slips {
        let (mut near, mut sound) = ([[false; N]; N], [[false; N]; N]);
        for rows in ROWS {
            let keys: Vec<(u8, f32, f32)> = rows
                .iter()
                .enumerate()
                .flat_map(|(y, r)| {
                    r.chars().enumerate().map(move |(x, c)| (code(c), x as f32 + 0.35 * y as f32, y as f32))
                })
                .collect();
            for a in &keys {
                for b in &keys {
                    near[a.0 as usize][b.0 as usize] =
                        a.0 != b.0 && (a.1 - b.1).abs() <= 1.05 && (a.2 - b.2).abs() <= 1.0;
                }
            }
        }
        for s in SOUNDS {
            let v: Vec<usize> = s.chars().map(|c| code(c) as usize).collect();
            sound[v[0]][v[1]] = true;
            sound[v[1]][v[0]] = true;
        }
        Slips { costs, near, sound, own: NOBODY }
    }

    /// Take the person's usual slips into account. A slip seen more often than people make it on
    /// average becomes cheaper; the average itself weighs as much as `PRIOR` corrections.
    pub fn suit(&mut self, h: &Habits) {
        self.suit_within(h, 200.0, 0.0, 2.0, 1.0);
    }

    /// The same with other bounds: slips of many people may also make a rare slip dearer.
    pub fn suit_within(&mut self, h: &Habits, prior: f32, lo: f32, hi: f32, scale: f32) {
        self.own = NOBODY;
        let all = h.slips.values().map(|&n| n as f32).sum::<f32>();
        for (&(kind, want, got), &n) in &h.slips {
            let usual = match kind {
                Slip::Sub => 0.003,
                Slip::Omit => 0.006,
                Slip::Extra => 0.004,
                Slip::Swap => 0.12,
            };
            let gain = scale * ((n as f32 + prior * usual) / ((all + prior) * usual)).ln().clamp(lo, hi);
            let (w, g) = (code(want) as usize, code(got) as usize);
            match kind {
                Slip::Sub => self.own.sub[w][g] = gain,
                Slip::Omit => self.own.omit[w] = gain,
                Slip::Extra => self.own.extra[g] = gain,
                Slip::Swap => self.own.swap = gain,
            }
        }
    }

    pub fn is_near(&self, a: u8, b: u8) -> bool {
        self.near[a as usize][b as usize]
    }
    pub(crate) fn sounds_like(&self, a: u8, b: u8) -> bool {
        self.sound[a as usize][b as usize]
    }

    fn sub(&self, want: u8, got: u8) -> f32 {
        let (w, g) = (want as usize, got as usize);
        if w == g {
            return 0.0;
        }
        let usual = if self.sound[w][g] {
            self.costs.sound_sub.min(if self.near[w][g] { self.costs.near_sub } else { f32::MAX })
        } else if self.near[w][g] {
            self.costs.near_sub
        } else {
            self.costs.far_sub
        };
        usual - self.own.sub[w][g]
    }
    /// `got[j-1]` was typed but not wanted.
    fn extra(&self, got: &[u8], j: usize) -> f32 {
        let c = got[j - 1];
        let around = [j.checked_sub(2).map(|i| got[i]), got.get(j).copied()];
        let usual = if around.contains(&Some(c)) {
            self.costs.extra_double
        } else if around.iter().flatten().any(|&o| self.is_near(o, c)) {
            self.costs.extra_near
        } else {
            self.costs.extra_far
        };
        usual - self.own.extra[c as usize]
    }
    fn omit(&self, want: &[u8], i: usize) -> f32 {
        let usual = if i >= 2 && want[i - 2] == want[i - 1] { self.costs.omit_double } else { self.costs.omit };
        usual - self.own.omit[want[i - 1] as usize]
    }

    /// Every word that may be offered within `limit` nats of `typed`: (index into `vocab.sorted`, cost).
    pub fn close(&self, v: &Vocab, typed: &[u8], limit: f32, out: &mut Vec<(usize, f32)>) {
        let ru = typed[0] >= 32;
        self.search(v, typed, limit, if ru { v.ru_start..v.sorted.len() } else { 0..v.ru_start }, false, out);
    }

    /// The same by the usual prices, whatever this person mistypes: for a word that is typed
    /// correctly, which their own slips must not talk into being another one.
    pub fn close_as_usual(&mut self, v: &Vocab, typed: &[u8], limit: f32, out: &mut Vec<(usize, f32)>) {
        let own = std::mem::replace(&mut self.own, NOBODY);
        self.close(v, typed, limit, out);
        self.own = own;
    }

    /// The cost of typing `typed` instead of one known word.
    pub fn between(&self, v: &Vocab, typed: &[u8], word: &str, limit: f32) -> Option<f32> {
        let i = v.rank(word)?;
        let mut found = vec![];
        self.search(v, typed, limit, i..i + 1, true, &mut found);
        found.first().map(|x| x.1)
    }

    fn search(
        &self,
        v: &Vocab,
        typed: &[u8],
        limit: f32,
        range: std::ops::Range<usize>,
        every: bool,
        out: &mut Vec<(usize, f32)>,
    ) {
        let w = typed.len() + 1;
        let again = self.costs.again;
        let swap = self.costs.swap - self.own.swap;
        let mut extra = vec![0.0; w];
        for j in 1..w {
            extra[j] = self.extra(typed, j);
        }
        // The same key pair occurs in thousands of paths. Prices of a first and of a later slip.
        let mut prices = vec![[(0.0, 0.0); N]; w];
        let (mut least, mut later) = (f32::MAX, f32::MAX);
        for (j, &g) in typed.iter().enumerate() {
            for (c, cost) in prices[j + 1].iter_mut().enumerate() {
                *cost = self.swaps(c as u8, g);
                if c != g as usize {
                    least = least.min(cost.0);
                    later = later.min(cost.1);
                }
            }
        }
        let spare = extra[1..].iter().copied().fold(f32::MAX, f32::min);
        let kind = self.own.omit.iter().copied().fold(0.0, f32::max);
        // Slips that take a letter away or bring a new one, first and later in a word.
        let (gone, gone_later) = (least.min(spare), later.min(spare + again).max(0.5));
        let (new, new_later) = (least.min(self.costs.omit - kind), later.min(self.costs.omit - kind + again).max(0.5));
        // And of any kind at all.
        let any = gone.min(new).min(swap).min(self.costs.omit_double - kind);
        let slips = |first: f32, later: f32| if limit < first { 0 } else { 1 + ((limit - first) / later) as u32 };
        let any_later = gone_later.min(new_later).min(any + again).max(0.5);
        if limit < any {
            // Only the word itself is this near.
            out.extend(range.filter(|&i| v.lens[i] as usize == typed.len() && letters(v, i).eq(typed.iter().copied())).map(|i| (i, 0.0)));
            return;
        }
        // A slip deals with one letter typed and one letter wanted at most. So a word that lacks
        // more of the typed letters than there can be slips is out, and most words are.
        let (most, most_new, most_all) = (slips(gone, gone_later), slips(new, new_later), slips(any, any_later));
        let mask = typed.iter().fold(0, |m, &c| m | bit(c));
        // What it takes at least to get rid of every typed `letter`: for each price, the letters of
        // the word that allow it. Letters that share a bit are told apart by the table later.
        let mut rid = [const { (0.0f32, vec![]) }; 32];
        for (j, &g) in typed.iter().enumerate() {
            let e = &mut rid[bit(g).trailing_zeros() as usize];
            e.0 += 1.0;
            let mut put = |price: f32, letters: u32| match e.1.iter_mut().find(|x: &&mut (f32, u32)| x.0 == price) {
                Some(x) => x.1 |= letters,
                None => e.1.push((price, letters)),
            };
            put(extra[j + 1] + again, u32::MAX);
            for c in 1..N as u8 {
                if c != g && (c >= 32) == (g >= 32) {
                    put(prices[j + 1][c as usize].1, bit(c));
                }
            }
        }
        rid.iter_mut().for_each(|e| e.1.sort_by(|a, b| a.0.total_cmp(&b.0)));

        let mut dp = vec![1e9f32; w * (DEEP + 1)];
        dp[0] = 0.0;
        for j in 1..w {
            dp[j] = dp[j - 1] + extra[j];
        }
        let mut minimum = [0.0f32; DEEP + 1];
        let slack = self.slack(limit);
        // The word the table was last filled for, how far it is filled, and where it got too dear.
        let (mut word, mut size) = ([0u8; DEEP], 0usize);
        let (mut have, mut dead) = (0usize, usize::MAX);
        let mut next = [0u8; DEEP];
        let far = most_all.min(DEEP as u32) as usize;
        let sieve = crate::simd::Sieve {
            letters: mask,
            lacks: most,
            others: most_new,
            from: typed.len().saturating_sub(far) as u8,
            to: (typed.len() + far).min(DEEP) as u8,
        };
        crate::simd::sift(&v.letters[range.clone()], &v.lens[range.clone()], &sieve, &mut |i| {
            let idx = range.start + i;
            // What is no word by itself is never offered.
            if !every && v.marks(idx) & (VALID | HABIT) != VALID {
                return;
            }
            let len = v.lens[idx] as usize;
            let has = v.letters[idx];
            let fresh = (has & !mask).count_ones();
            let (mut gone, mut sum, mut slips) = (mask & !has, 0.0, 0.0);
            while gone != 0 {
                let (times, prices) = &rid[gone.trailing_zeros() as usize];
                gone &= gone - 1;
                slips += times;
                sum += times * prices.iter().find(|p| p.1 & has != 0).map_or(0.0, |p| p.0);
            }
            // Each of those slips brings in one new letter at most; the rest come on their own.
            // The first slip of a word has no discount.
            sum += (fresh as f32 - slips).max(0.0) * new_later;
            if sum > 0.0 && sum + (-again).max(0.0) > limit + 1e-3 {
                return;
            }
            next.iter_mut().zip(letters(v, idx)).for_each(|(n, c)| *n = c);
            let same = word[..size].iter().zip(&next[..len]).take_while(|(a, b)| a == b).count();
            if same >= dead {
                return;
            }
            (word, size) = (next, len);
            dead = usize::MAX;
            have = have.min(same);
            for i in have + 1..=size {
                let c = word[i - 1];
                let (before, row) = dp.split_at_mut(i * w);
                let up = &before[(i - 1) * w..];
                let omit = self.omit(&word, i);
                // Cells outside this band are initialised to infinity and never written.
                let lo = i.saturating_sub(slack);
                let hi = w.min(i + slack + 1);
                let mut best = f32::MAX;
                if lo == 0 {
                    row[0] = up[0] + omit + if up[0] > 0.0 { again } else { 0.0 };
                    best = row[0];
                }
                let prev_c = if i > 1 { word[i - 2] } else { 255 };
                for j in lo.max(1)..hi {
                    let mut x = up[j] + omit + if up[j] > 0.0 { again } else { 0.0 };
                    let (initial, later) = prices[j][c as usize];
                    x = x.min(up[j - 1] + if up[j - 1] > 0.0 { later } else { initial });
                    let e = row[j - 1];
                    x = x.min(e + extra[j] + if e > 0.0 { again } else { 0.0 });
                    if typed[j - 1] == prev_c && j > 1 && typed[j - 2] == c && prev_c != c && i > 1 {
                        let b = before[(i - 2) * w + j - 2];
                        x = x.min(b + swap + if b > 0.0 { again } else { 0.0 });
                    }
                    row[j] = x;
                    best = best.min(x);
                }
                minimum[i] = best;
                have = i;
                if best.min(minimum[i - 1] + swap + again.min(0.)) > limit {
                    dead = i;
                    return;
                }
            }
            let c = dp[size * w + w - 1];
            if c <= limit {
                out.push((idx, c));
            }
        });
    }

    /// How far apart the lengths may drift.
    fn slack(&self, limit: f32) -> usize {
        (limit / self.costs.omit_double) as usize + 1
    }

    /// Price of typing `got` for `want` as the first slip of a word and as a later one.
    fn swaps(&self, want: u8, got: u8) -> (f32, f32) {
        let (s, again) = (self.sub(want, got), self.costs.again);
        if s <= 0.0 {
            return (0.0, 0.0);
        }
        (s, if self.sound[want as usize][got as usize] { (s + again).min(self.costs.ear) } else { s + again })
    }

    /// Valid forms outside the vocabulary: one slip of any kind away, or two misheard letters.
    pub fn forms(&self, v: &Vocab, typed: &str, out: &mut Vec<(f32, String)>) {
        let t: Vec<char> = typed.chars().collect();
        let codes: Vec<u8> = t.iter().map(|&c| code(c)).collect();
        let mut w = String::with_capacity(typed.len() + 4);
        let mut put = |c: f32, it: &mut dyn Iterator<Item = char>| {
            w.clear();
            w.extend(it);
            if v.id(&w).is_none() && v.is_valid(&w) && !out.iter().any(|o| o.1 == w) {
                out.push((c, w.clone()));
            }
        };
        let (n, k) = (t.len(), &self.costs);
        for i in 0..=n {
            for l in 'а'..='я' {
                let double = i > 0 && t[i - 1] == l || i < n && t[i] == l;
                let c = if double { k.omit_double } else { k.omit };
                put(c, &mut t[..i].iter().copied().chain([l]).chain(t[i..].iter().copied()));
                if i < n && l != t[i] {
                    let c = self.sub(code(l), codes[i]);
                    put(c, &mut t[..i].iter().copied().chain([l]).chain(t[i + 1..].iter().copied()));
                }
            }
            if i < n {
                put(self.extra(&codes, i + 1), &mut t[..i].iter().chain(&t[i + 1..]).copied());
            }
            if i + 1 < n && t[i] != t[i + 1] {
                put(k.swap, &mut t[..i].iter().copied().chain([t[i + 1], t[i]]).chain(t[i + 2..].iter().copied()));
            }
        }
        let heard = |i: usize| {
            let g = codes[i] as usize;
            ('а'..='я').filter(move |&l| self.sound[code(l) as usize][g])
        };
        for i in 0..n {
            for j in i + 1..n {
                for a in heard(i) {
                    for b in heard(j) {
                        let mut x = t.iter().enumerate().map(|(q, &c)| {
                            if q == i {
                                a
                            } else if q == j {
                                b
                            } else {
                                c
                            }
                        });
                        put(k.sound_sub + k.ear, &mut x);
                    }
                }
            }
        }
    }
}
