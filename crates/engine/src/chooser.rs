//! The last word on which reading of a typed word stands: a tiny network over the numbers the word
//! model, the price of the slips and the rules have about each reading, trained by
//! train/chooser.py on messages with made-up slips.
use super::*;
use look::Before;

pub const FEATURES: usize = 32;
/// Readings weighed besides the typed one.
const MANY: usize = 11;
const HIDDEN: usize = 32;
/// Inputs: the numbers of a reading, and the same against the best of all readings of the word.
const WEIGHTS: &[u8] = include_bytes!("choose.bin");

#[derive(Debug, Clone, Serialize)]
pub struct Choice {
    pub word: String,
    pub features: Vec<f32>,
}

/// One score per reading; only their differences mean anything.
fn scores(choices: &[Choice]) -> Vec<f32> {
    const IN: usize = 2 * FEATURES;
    static NETWORK: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    let all = NETWORK.get_or_init(|| WEIGHTS.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect());
    let (w1, rest) = all.split_at(IN * HIDDEN);
    let (b1, rest) = rest.split_at(HIDDEN);
    let (w2, b2) = rest.split_at(HIDDEN);
    let top: Vec<f32> =
        (0..FEATURES).map(|i| choices.iter().map(|c| c.features[i]).fold(f32::MIN, f32::max)).collect();
    choices
        .iter()
        .map(|c| {
            let mut x = [0.0; IN];
            for i in 0..FEATURES {
                x[i] = c.features[i];
                x[FEATURES + i] = c.features[i] - top[i];
            }
            let mut h = [0.0; HIDDEN];
            crate::simd::matvec(w1, &x, &mut h);
            h.iter_mut().zip(b1).for_each(|(h, b)| *h = (*h + b).max(0.0));
            crate::simd::dot(w2, &h) + b2[0]
        })
        .collect()
}

impl Engine {
    /// The typed word first, then the most believable readings of it. `now` is what stands there
    /// if not the typed word, `next` the word typed after it, if there is one yet.
    #[allow(clippy::too_many_arguments)]
    fn choices(
        &mut self,
        tokens: &[u32],
        p: &Place,
        typed: &str,
        named: bool,
        now: Option<&str>,
        next: Option<&str>,
        me: &Personal,
    ) -> Vec<Choice> {
        let n = typed.chars().count();
        let valid = self.vocab.is_valid(typed);
        let r = self.rules.clone();
        let codes: Vec<u8> = typed.chars().map(code).collect();
        let habit = self.vocab.habit(typed);
        // (score, price of the slips, word)
        let mut list: Vec<(f32, f32, String)> = vec![];
        if n >= 2 {
            let reach = match (valid, n) {
                (true, _) => 8.5,
                (_, ..=3) => 10.0,
                _ => r.reach + (r.long_reach * n.saturating_sub(8) as f32).min(5.0),
            };
            let mut found = self.near(&codes, reach, reach, valid);
            if found.len() < 3 && !valid && n >= 4 {
                found = self.near(&codes, r.far_reach, r.far_reach, valid);
            }
            if found.len() > 900 {
                let rank = |&(i, c): &(usize, f32)| self.vocab.log_count(self.vocab.sorted[i] + FIRST_WORD) * 0.5 - c;
                found.select_nth_unstable_by(900, |a, b| rank(b).total_cmp(&rank(a)));
                found.truncate(900);
            }
            for (i, mut c) in found {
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
                list.push((r.lm_weight * self.lp_id(p, me, id, w) - c, c, w.to_string()));
            }
        }
        list.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
        list.truncate(MANY);
        if let Some(now) = now
            && !list.iter().any(|x| x.2 == now)
        {
            let c = self.slips.between(&self.vocab, &codes, now, 40.0).unwrap_or(r.split_cost);
            let lp: f32 = now.split(' ').map(|w| self.lp(p, me, w)).fold(0.0, f32::min);
            list.truncate(MANY - 1);
            list.push((r.lm_weight * lp - c, c, now.to_string()));
        }
        let mut seen = self.lp(p, me, typed);
        if habit.is_some() || !valid && self.vocab.id(typed).is_some() {
            seen = seen.min(p.unk + self.vocab.spelling(typed));
        }
        list.insert(0, (r.lm_weight * seen, 0.0, typed.to_string()));

        // How well each reading goes on into the next word.
        let right: Vec<Option<f32>> = match next.and_then(|w| self.vocab.id(w)) {
            Some(id) => {
                let words: Vec<String> =
                    list.iter().map(|x| x.2.rsplit(' ').next().unwrap_or("").to_string()).collect();
                self.followed(tokens, &words, id, me).into_iter().map(Some).collect()
            }
            None => vec![None; list.len()],
        };
        let best = list.iter().map(|x| x.0).fold(f32::MIN, f32::max);
        let (keep, keep_right) = (list[0].0, right[0]);
        let spelling = self.vocab.spelling(typed);
        let typed_count = self.vocab.id(typed).map_or(0.0, |i| self.vocab.log_count(i));
        let a: Vec<char> = typed.chars().collect();
        let flag = |x: bool| x as u8 as f32;
        list.iter()
            .zip(&right)
            .enumerate()
            .map(|(k, ((s, c, w), next))| {
                let b: Vec<char> = w.chars().collect();
                let m = b.len();
                let count = w.split(' ').map(|w| self.vocab.id(w).map_or(0.0, |i| self.vocab.log_count(i))).fold(30.0, f32::min);
                let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
                let suffix = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
                let diff = if a.len() == m { a.iter().zip(&b).filter(|(x, y)| x != y).count() } else { 0 };
                let swap = diff == 2 && prefix + suffix + 2 == m && a[prefix] == b[prefix + 1] && a[prefix + 1] == b[prefix];
                let lm = (s + c) / r.lm_weight;
                let stands = match now {
                    Some(now) => now == w,
                    None => k == 0,
                };
                let features = vec![
                    ((s - best) / 4.0).max(-6.0),
                    ((s - keep) / 8.0).clamp(-3.0, 3.0),
                    lm / 8.0,
                    c / 7.0,
                    (count - 10.0) / 4.0,
                    (lm - count + 20.0) / 5.0,
                    next.map_or(0.0, |x| x / 6.0),
                    next.zip(keep_right).map_or(0.0, |(x, y)| ((x - y) / 4.0).clamp(-4.0, 4.0)),
                    flag(next.is_some()),
                    flag(k == 0),
                    flag(stands),
                    flag(valid),
                    flag(w.split(' ').all(|w| self.vocab.is_valid(w))),
                    flag(named),
                    flag(p.prev.is_none()),
                    p.unk / 6.0,
                    spelling / n.max(1) as f32 / 4.0,
                    typed_count / 8.0,
                    n as f32 / 8.0,
                    m as f32 - n as f32,
                    prefix as f32 / n.max(1) as f32,
                    suffix as f32 / n.max(1) as f32,
                    flag(swap),
                    flag(diff == 1),
                    flag(ending(typed, w)),
                    flag(a.first() == b.first()),
                    flag(w.contains(' ')),
                    flag(habit == Some(w.as_str())),
                    (self.vocab.spelling(w) - spelling) / 8.0,
                    flag(self.vocab.id(typed).is_some()),
                    flag(self.vocab.id(w).is_some_and(|i| self.vocab.flag(i) != 0)),
                    flag(now.is_some()),
                ];
                Choice { word: w.clone(), features }
            })
            .collect()
    }

    /// Whether the person or a list has already settled what this word is.
    pub(super) fn settled_word(&self, typed: &str, me: &Personal) -> bool {
        super::recovery::technical(typed)
            || me.knows(typed)
            || me.habits.swap(typed).is_some()
            || me.habits.doubts(typed)
            || self.lists.own(typed).is_some()
            || self.lists.meant(typed).is_some()
            || self.vocab.forced(typed).is_some()
    }

    /// The reading that should stand: the chooser's favourite if it beats what stands now by
    /// `margin`, else what stands.
    fn pick<'a>(&self, choices: &'a [Choice], now: &str, margin: f32) -> Option<&'a str> {
        let at = choices.iter().position(|c| c.word == now)?;
        let s = scores(choices);
        let best = (0..s.len()).max_by(|&a, &b| s[a].total_cmp(&s[b]))?;
        Some(&choices[if s[best] - s[at] > margin { best } else { at }].word)
    }

    /// What should stand for the word just typed, given what the rules found.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn chosen(
        &mut self,
        tokens: &[u32],
        p: &Place,
        typed: &str,
        lang: Lang,
        named: bool,
        found: Option<(String, Kind)>,
        me: &Personal,
        o: &Options,
    ) -> Option<(String, Kind)> {
        if !o.typos
            || lang != Lang::Ru
            || !typed.chars().all(|c| is_ru(c) || c == '-')
            || typed.chars().count() > 24
            || named && o.protect_names
            || self.settled_word(typed, me)
            // Words run together are the splitter's own business.
            || found.as_ref().is_some_and(|x| x.0.contains(' '))
        {
            return found;
        }
        let old = found.as_ref().map(|x| x.0.as_str()).filter(|&w| w != typed);
        // A rule of its own found it (a piece typed twice, a rare form): the numbers the chooser
        // was taught with do not speak of such a change.
        let codes: Vec<u8> = typed.chars().map(code).collect();
        if let Some(old) = old
            && (self.vocab.id(old).is_none() || self.slips.between(&self.vocab, &codes, old, self.rules.reach).is_none())
        {
            return found;
        }
        let choices = self.choices(tokens, p, typed, named, old, None, me);
        if choices.len() < 2 {
            return found;
        }
        let margin = self.rules.choose_now
            + 2.0 * (0.25 - o.boldness)
            + if named { 0.5 } else { 0.0 }
            + if old.is_none() { self.rules.choose_new } else { 0.0 };
        let Some(word) = self.pick(&choices, old.unwrap_or(typed), margin) else { return found };
        if word == typed {
            return None;
        }
        if Some(word) == old {
            return found;
        }
        let kind = if word.contains(' ') { Kind::Split } else { Kind::Typo };
        (o.split || kind != Kind::Split).then(|| (word.to_string(), kind))
    }

    /// The same question about the word before, now that the next one is known. `last.shown` is
    /// what stands there; the answer is what should stand instead, if anything.
    pub(super) fn chosen_again(&mut self, f: &Field, last: Before, next: &str, me: &Personal, o: &Options) -> Option<String> {
        let (typed, shown, next) = (fold(last.typed), fold(last.shown), fold(next));
        let named = case_of(last.typed) == Case::Title && !self.sentence_start(f);
        if !typed.chars().all(|c| is_ru(c) || c == '-')
            || typed.chars().count() > 24
            || !shown.chars().all(|c| is_ru(c) || c == '-')
            // Two words joined with a hyphen are not a slip in the second of them.
            || shown.contains('-') && !typed.contains('-')
            || next.is_empty()
            || !next.chars().all(is_ru)
            || case_of(last.typed) == Case::Upper && typed.chars().count() > 1
            || named && o.protect_names
            || self.settled_word(&typed, me)
            || self.vocab.preserve_typed_style(&typed)
        {
            return None;
        }
        let (tokens, prev) = self.tokens(f);
        let p = self.place(&tokens, prev, me);
        let old = (shown != typed).then_some(shown.as_str());
        let choices = self.choices(&tokens, &p, &typed, named, old, Some(&next), me);
        if choices.len() < 2 {
            return None;
        }
        let margin = self.rules.choose_later + 2.0 * (0.25 - o.boldness) + if named { 0.5 } else { 0.0 };
        let word = self.pick(&choices, &shown, margin)?;
        // `неправославный` says the opposite of `православный`.
        let opposite = typed.chars().count() >= 7 && typed.strip_prefix("не") == Some(word);
        if word == shown || opposite {
            return None;
        }
        let starts = o.capitals && self.sentence_start(f);
        if word == typed {
            let lower = case_of(last.typed) == Case::Lower;
            return Some(if starts && lower { title(last.typed) } else { last.typed.to_string() });
        }
        if !self.known(me, &typed) && self.rude_for_a_name(&typed, word, case_of(last.typed), starts) {
            return None;
        }
        // The capital letter stays where it stood.
        let shape = if case_of(last.shown) == Case::Title { Case::Title } else { case_of(last.typed) };
        let mut out = self.dress(word, shape, o);
        if o.yo
            && let Some(y) = self.vocab.yo(word)
        {
            out = recase(y, &out);
        }
        self.safe_automatic_text(&out).then_some(out)
    }

    /// What the chooser would be asked about this word, for training it offline.
    pub fn choose_examples(&mut self, f: &Field, word: &str, next: Option<&str>, o: &Options) -> Vec<Choice> {
        let typed = fold(word);
        if word_lang(word) != Some(Lang::Ru)
            || typed.chars().count() > 24
            || !typed.chars().all(|c| is_ru(c) || c == '-')
            || case_of(word) == Case::Mixed
            || case_of(word) == Case::Upper && typed.chars().count() > 1
            || self.vocab.preserve_typed_style(&typed)
        {
            return vec![];
        }
        let me = Personal::default();
        let (tokens, prev) = self.tokens(f);
        let p = self.place(&tokens, prev, &me);
        let named = case_of(word) == Case::Title && !self.sentence_start(f);
        let old = self.better(&tokens, &p, &typed, Lang::Ru, named, &me, o, None).map(|x| x.0).filter(|w| *w != typed);
        self.choices(&tokens, &p, &typed, named, old.as_deref(), next, &me)
    }
}
