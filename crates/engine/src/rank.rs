//! Features shared between the offline neural ranker and the native engine.
use super::*;

impl Engine {
    pub(super) fn rank_features(
        &self,
        typed: &str,
        named: bool,
        place: &Place,
        stay: f32,
        choices: &mut [(f32, u32, f32)],
    ) -> Vec<(String, Vec<f32>)> {
        const K: usize = 12;
        let order = |a: &(f32, u32, f32), b: &(f32, u32, f32)| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1));
        if choices.len() > K {
            choices.select_nth_unstable_by(K, order);
        }
        let len = K.min(choices.len());
        let top = &mut choices[..len];
        top.sort_unstable_by(order);
        let best = top[0].0;
        let nearest = top.iter().map(|x| x.2).fold(f32::MAX, f32::min);
        let a: Vec<_> = typed.chars().map(code).collect();
        let n = a.len() as f32;
        let spelling = self.vocab.spelling(typed);
        let typed_count = self.vocab.id(typed).map_or(0., |i| self.vocab.log_count(i));
        let flag = |x: bool| if x { 1.0 } else { 0.0 };
        top.iter()
            .map(|&(s, id, cost)| {
                let w = self.vocab.word(id);
                let b: Vec<_> = w.chars().map(code).collect();
                let m = b.len() as f32;
                let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
                let suffix = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
                let mut diff = 0;
                let mut near = 0;
                let mut sound = 0;
                if a.len() == b.len() {
                    for (&x, &y) in a.iter().zip(&b).filter(|(x, y)| x != y) {
                        diff += 1;
                        near += self.slips.is_near(x, y) as usize;
                        sound += self.slips.sounds_like(x, y) as usize;
                    }
                }
                let swap = diff == 2
                    && prefix + suffix + 2 == a.len()
                    && a[prefix] == b[prefix + 1]
                    && a[prefix + 1] == b[prefix];
                let lm = (s + cost) / self.rules.lm_weight;
                let count = self.vocab.log_count(id);
                let features = vec![
                    (s + 20.) / 8.,
                    (s - best).max(-16.) / 4.,
                    lm / 8.,
                    (count - 10.) / 4.,
                    (lm - count + 20.) / 5.,
                    cost / 7.,
                    (cost - nearest) / 5.,
                    ((s - stay) / 10.).clamp(-3., 3.),
                    place.unk / 6.,
                    spelling / n / 4.,
                    typed_count / 8.,
                    flag(named),
                    flag(place.prev.is_none()),
                    flag(self.vocab.flag(id) != 0),
                    n / 8.,
                    (n - m).abs(),
                    n - m,
                    prefix as f32 / n,
                    suffix as f32 / n,
                    flag(prefix == 0),
                    flag(suffix == 0),
                    flag(swap),
                    flag(diff == 1),
                    near as f32,
                    sound as f32,
                    flag(self.vocab.habit(typed) == Some(w)),
                    flag(ending(typed, w)),
                    flag(a.windows(2).any(|p| p[0] == p[1])),
                    flag(b.windows(2).any(|p| p[0] == p[1])),
                    flag(n <= 3.),
                    (self.vocab.spelling(w) - spelling) / 8.,
                    flag(n == m),
                ];
                (w.to_string(), features)
            })
            .collect()
    }
}

// One score per candidate and a fixed zero score for keeping the input.
// Same affine layers, ReLU and listwise softmax as train/rank.py.
const WEIGHTS: &[u8; 1601 * 4] = include_bytes!("rank.bin");

fn logit(features: &[f32]) -> f32 {
    static NETWORK: std::sync::OnceLock<[f32; 1601]> = std::sync::OnceLock::new();
    let params = NETWORK
        .get_or_init(|| std::array::from_fn(|i| f32::from_le_bytes(WEIGHTS[i * 4..i * 4 + 4].try_into().unwrap())));
    let mut weights = params.as_slice();
    let mut layer = |input: &[f32], output: &mut [f32]| {
        let (w, rest) = weights.split_at(input.len() * output.len());
        let (bias, rest) = rest.split_at(output.len());
        weights = rest;
        crate::simd::matvec(w, input, output);
        for (x, b) in output.iter_mut().zip(bias) {
            *x = (*x + b).max(0.);
        }
    };
    let mut h = [0.; 32];
    let mut z = [0.; 16];
    layer(features, &mut h);
    layer(&h, &mut z);
    crate::simd::dot(&weights[..16], &z) + weights[16]
}

pub(super) fn choose(rows: &[(String, Vec<f32>)]) -> (usize, f32) {
    let mut scores = [0.; 12];
    let mut best = 0;
    for (i, (_, x)) in rows.iter().enumerate() {
        scores[i] = logit(x);
        if scores[i] > scores[best] {
            best = i;
        }
    }
    let m = scores[best].max(0.);
    let total = (-m).exp() + scores[..rows.len()].iter().map(|s| (s - m).exp()).sum::<f32>();
    (best, (scores[best] - m).exp() / total)
}
