//! The word model: a small causal transformer that remembers what it already read,
//! so each new word costs one step instead of a whole pass.
use crate::pack::{Pack, Sec};
use crate::simd::*;
use std::sync::Arc;
type Weights = std::borrow::Cow<'static, [f32]>;

fn weights(bytes: &'static [u8]) -> Weights {
    Pack::numbers(bytes, |v| f32::from_le_bytes(v.try_into().unwrap()))
}

/// Full numbers of the older files, or int8 rows with a step of their own.
enum Matrix {
    Full(Weights),
    Small(&'static [i8], Weights),
}

impl Matrix {
    /// Several inputs at once, one after another in `input`.
    fn apply(&self, input: &[f32], width: usize, output: &mut [f32]) {
        let many = input.len() / width;
        let rows = output.len() / many;
        match self {
            Self::Full(w) => {
                for (x, y) in input.chunks_exact(width).zip(output.chunks_exact_mut(rows)) {
                    matvec(w, x, y);
                }
            }
            Self::Small(w, step) => {
                matmul_i8(w, &Whole::new(input, width), output);
                for y in output.chunks_exact_mut(rows) {
                    y.iter_mut().zip(step.iter()).for_each(|(y, s)| *y *= s);
                }
            }
        }
    }
}

fn small(bytes: &'static [u8]) -> &'static [i8] {
    bytemuck::cast_slice(bytes)
}

/// A vector for every word: int8 for the frequent ones, half as many bits for the long tail.
#[derive(Clone)]
struct Vectors {
    d: usize,
    common: &'static [i8],
    /// Two numbers in a byte, the first in the low half. `LEVELS` says what they mean.
    rare: &'static [u8],
}

impl Vectors {
    /// How many words have full vectors.
    fn split(&self) -> usize {
        self.common.len() / self.d
    }

    fn unpack(&self, rows: std::ops::Range<usize>) -> Vec<i8> {
        let bytes = &self.rare[rows.start * self.d / 2..rows.end * self.d / 2];
        bytes.iter().flat_map(|b| [LEVELS[(b & 15) as usize], LEVELS[(b >> 4) as usize]]).collect()
    }

    /// Products of the words from `from` on with every hidden vector, as `matmul_i8` lays them.
    fn times(&self, from: usize, h: &Whole, out: &mut [f32]) {
        let n = out.len() / h.len();
        let (d, split) = (self.d, self.split());
        if from + n <= split {
            matmul_i8(&self.common[from * d..(from + n) * d], h, out);
        } else if from >= split {
            matmul_i8(&self.unpack(from - split..from - split + n), h, out);
        } else {
            let mut rows = self.common[from * d..].to_vec();
            rows.extend(self.unpack(0..from + n - split));
            matmul_i8(&rows, h, out);
        }
    }
}

#[derive(Clone)]
pub struct Lm {
    pub vocab: usize,
    pub d: usize,
    layers: usize,
    heads: usize,
    ff: usize,
    pub ctx: usize,
    emb: Vectors,
    // Training borrows the frozen network from another thread, without copying these buffers.
    scale: Arc<Weights>,
    bias: Arc<Weights>,
    pos: Arc<Weights>,
    blocks: Arc<Vec<Block>>,
    norm: Arc<Weights>,
}
struct Block {
    n1: Weights,
    n2: Weights,
    qkv: Matrix,
    out: Matrix,
    up: Matrix,
    up_bias: Weights,
    down: Matrix,
}

/// Cached keys and values for the words read so far.
pub struct LmState {
    origin: usize,
    tokens: Vec<u32>,
    k: Vec<Vec<f32>>,
    v: Vec<Vec<f32>>,
    hidden: Vec<f32>,
}

fn rms(x: &[f32], g: &[f32], out: &mut [f32]) {
    let s = (dot(x, x) / x.len() as f32 + 1e-5).sqrt().recip();
    for ((o, v), g) in out.iter_mut().zip(x).zip(g) {
        *o = v * s * g;
    }
}

impl Lm {
    pub fn load(p: &Pack) -> Lm {
        let c = p.u32s(Sec::Config);
        let (vocab, d, layers, heads, ff, ctx) =
            (c[0] as usize, c[1] as usize, c[2] as usize, c[3] as usize, c[4] as usize, c[5] as usize);
        let dense = p.raw(Sec::Dense);
        let mut at = 0;
        let compact = c.get(6) == Some(&8);
        let mut take = |bytes: usize| {
            at += bytes;
            &dense[at - bytes..at]
        };
        let pos = weights(take(ctx * d * 4));
        let matrix = |take: &mut dyn FnMut(usize) -> &'static [u8], rows: usize, width: usize| {
            if compact {
                let step = weights(take(rows * 4));
                Matrix::Small(small(take(rows * width)), step)
            } else {
                Matrix::Full(weights(take(rows * width * 4)))
            }
        };
        let blocks = (0..layers)
            .map(|_| Block {
                n1: weights(take(d * 4)),
                n2: weights(take(d * 4)),
                qkv: matrix(&mut take, 3 * d, d),
                out: matrix(&mut take, d, d),
                up: matrix(&mut take, ff, d),
                up_bias: weights(take(ff * 4)),
                down: matrix(&mut take, d, ff),
            })
            .collect();
        let norm = weights(take(d * 4));
        let emb = Vectors { d, common: small(p.raw(Sec::Emb)), rare: p.raw(Sec::Emb4) };
        Lm {
            vocab,
            d,
            layers,
            heads,
            ff,
            ctx,
            emb,
            scale: Arc::new(weights(p.raw(Sec::EmbScale))),
            bias: Arc::new(weights(p.raw(Sec::Bias))),
            pos: Arc::new(pos),
            blocks: Arc::new(blocks),
            norm: Arc::new(norm),
        }
    }

    pub fn state(&self) -> LmState {
        LmState {
            origin: 0,
            tokens: vec![],
            k: vec![vec![0.0; self.ctx * self.d]; self.layers],
            v: vec![vec![0.0; self.ctx * self.d]; self.layers],
            hidden: vec![0.0; self.ctx * self.d],
        }
    }

    pub fn vector(&self, id: u32, out: &mut [f32]) {
        let (i, s) = (id as usize, self.scale[id as usize]);
        let split = self.emb.split();
        if i < split {
            for (o, &q) in out.iter_mut().zip(&self.emb.common[i * self.d..]) {
                *o = q as f32 * s;
            }
        } else {
            for (o, q) in out.iter_mut().zip(self.emb.unpack(i - split..i - split + 1)) {
                *o = q as f32 * s;
            }
        }
    }

    /// Hidden vectors, ready to be asked about words.
    pub fn whole(&self, h: &[f32]) -> Whole {
        Whole::new(h, self.d)
    }

    pub fn logit(&self, h: &Whole, id: u32) -> f32 {
        let i = id as usize;
        let split = self.emb.split();
        let y = if i < split {
            let mut y = [0.0];
            self.emb.times(i, h, &mut y);
            y[0]
        } else {
            dot_i4(&self.emb.rare[(i - split) * self.d / 2..(i - split + 1) * self.d / 2], h)
        };
        y * self.scale[i] + self.bias[i]
    }

    /// Scores of ids 0..n (the most frequent ones).
    pub fn head(&self, h: &Whole, n: usize) -> Vec<f32> {
        self.part(h, 0, n.min(self.vocab))
    }

    /// Scores of `n` words starting at id `from`, for each of the hidden vectors.
    pub fn part(&self, h: &Whole, from: usize, n: usize) -> Vec<f32> {
        let mut y = vec![0.0; n * h.len()];
        self.emb.times(from, h, &mut y);
        for y in y.chunks_exact_mut(n) {
            for ((y, s), b) in y.iter_mut().zip(&self.scale[from..]).zip(&self.bias[from..]) {
                *y = *y * s + b;
            }
        }
        y
    }

    /// Hidden vector after the last of `tokens`. Only words not seen last time are computed.
    pub fn read<'s>(&self, st: &'s mut LmState, tokens: &[u32]) -> &'s [f32] {
        assert!(!tokens.is_empty());
        let len = tokens.len();
        let same = st.tokens.len().min(len.saturating_sub(st.origin));
        let keep = if st.origin < len && len - st.origin <= self.ctx {
            (0..same).take_while(|&i| st.tokens[i] == tokens[st.origin + i]).count()
        } else {
            0
        };
        if keep == 0 {
            st.origin = if len <= self.ctx { 0 } else { len - self.ctx / 2 };
        }
        let want = &tokens[st.origin..];
        if keep == want.len() {
            // Seen before. What was read after it stays: it is often asked for next.
            return &st.hidden[(keep - 1) * self.d..keep * self.d];
        }
        st.tokens.truncate(keep);
        if want.len() - keep > 1 {
            // Many words at once, after a jump of the window: every pass over the weights serves all.
            self.fill(st, keep, &want[keep..]);
        } else {
            for &t in &want[keep..] {
                self.step(st, t);
            }
        }
        let n = st.tokens.len();
        &st.hidden[(n - 1) * self.d..n * self.d]
    }

    fn step(&self, st: &mut LmState, token: u32) {
        let t = st.tokens.len();
        let h = self.after(st, t, &[token], true);
        st.hidden[t * self.d..(t + 1) * self.d].copy_from_slice(&h);
        st.tokens.push(token);
    }

    /// Read `tokens` in at places `t0..`, all in one go: each sees itself and those before it.
    fn fill(&self, st: &mut LmState, t0: usize, tokens: &[u32]) {
        let (d, many) = (self.d, tokens.len());
        let hd = d / self.heads;
        let mut x = vec![0.0; many * d];
        let s = (d as f32).sqrt();
        for (j, (x, &token)) in x.chunks_exact_mut(d).zip(tokens).enumerate() {
            self.vector(token, x);
            for (x, p) in x.iter_mut().zip(&self.pos[(t0 + j) * d..]) {
                *x = *x * s + p;
            }
        }
        let (mut n, mut a, mut o) = (vec![0.0; many * d], vec![0.0; many * d], vec![0.0; many * d]);
        let (mut qkv, mut up) = (vec![0.0; many * 3 * d], vec![0.0; many * self.ff]);
        let mut w = vec![0.0; t0 + many];
        let root = (hd as f32).sqrt().recip();
        let norm = |x: &[f32], g: &[f32], n: &mut [f32]| {
            x.chunks_exact(d).zip(n.chunks_exact_mut(d)).for_each(|(x, n)| rms(x, g, n))
        };
        for (l, b) in self.blocks.iter().enumerate() {
            norm(&x, &b.n1, &mut n);
            b.qkv.apply(&n, d, &mut qkv);
            for (j, qkv) in qkv.chunks_exact(3 * d).enumerate() {
                let t = (t0 + j) * d;
                st.k[l][t..t + d].copy_from_slice(&qkv[d..2 * d]);
                st.v[l][t..t + d].copy_from_slice(&qkv[2 * d..]);
            }
            a.fill(0.0);
            for (j, (qkv, a)) in qkv.chunks_exact(3 * d).zip(a.chunks_exact_mut(d)).enumerate() {
                let q = &qkv[..d];
                for h in 0..self.heads {
                    let r = h * hd..(h + 1) * hd;
                    let (k, v) = (&st.k[l], &st.v[l]);
                    let word = |i: usize| (&k[i * d + r.start..i * d + r.end], &v[i * d + r.start..i * d + r.end]);
                    attend(&q[r.clone()], &mut w[..t0 + j + 1], root, word, &mut a[r.clone()]);
                }
            }
            b.out.apply(&a, d, &mut o);
            axpy(1.0, &o, &mut x);
            norm(&x, &b.n2, &mut n);
            b.up.apply(&n, d, &mut up);
            for up in up.chunks_exact_mut(self.ff) {
                for (u, b) in up.iter_mut().zip(b.up_bias.iter()) {
                    let r = (*u + b).max(0.0);
                    *u = r * r;
                }
            }
            b.down.apply(&up, self.ff, &mut o);
            axpy(1.0, &o, &mut x);
        }
        norm(&x, &self.norm, &mut n);
        st.hidden[t0 * d..(t0 + many) * d].copy_from_slice(&n);
        st.tokens.extend_from_slice(tokens);
    }

    /// Hidden vectors after `tokens` followed by each of `next` in turn, without reading them in.
    /// Much cheaper than one by one: they share the text and every pass over the weights.
    pub fn peek(&self, st: &mut LmState, tokens: &[u32], next: &[u32]) -> Vec<f32> {
        if next.is_empty() {
            return vec![];
        }
        self.read(st, tokens);
        let t = tokens.len() - st.origin;
        if t < self.ctx {
            return self.after(st, t, next, false);
        }
        // The window is full: it has to move, as it would for a word that is read in.
        let mut longer = tokens.to_vec();
        longer.push(next[0]);
        st.origin = usize::MAX;
        self.read(st, &longer);
        self.after(st, longer.len() - 1 - st.origin, next, false)
    }

    /// One word more at place `t`, for several words at once.
    fn after(&self, st: &mut LmState, t: usize, tokens: &[u32], keep: bool) -> Vec<f32> {
        let (d, many) = (self.d, tokens.len());
        let hd = d / self.heads;
        let mut x = vec![0.0; many * d];
        let s = (d as f32).sqrt();
        for (x, &token) in x.chunks_exact_mut(d).zip(tokens) {
            self.vector(token, x);
            for (x, p) in x.iter_mut().zip(&self.pos[t * d..]) {
                *x = *x * s + p;
            }
        }
        let (mut n, mut a, mut o) = (vec![0.0; many * d], vec![0.0; many * d], vec![0.0; many * d]);
        let (mut qkv, mut up) = (vec![0.0; many * 3 * d], vec![0.0; many * self.ff]);
        let mut w = vec![0.0; t + 1];
        let root = (hd as f32).sqrt().recip();
        let norm = |x: &[f32], g: &[f32], n: &mut [f32]| {
            x.chunks_exact(d).zip(n.chunks_exact_mut(d)).for_each(|(x, n)| rms(x, g, n))
        };
        for (l, b) in self.blocks.iter().enumerate() {
            norm(&x, &b.n1, &mut n);
            b.qkv.apply(&n, d, &mut qkv);
            a.fill(0.0);
            for (qkv, a) in qkv.chunks_exact(3 * d).zip(a.chunks_exact_mut(d)) {
                let (q, kv) = qkv.split_at(d);
                let (k, v) = kv.split_at(d);
                if keep {
                    st.k[l][t * d..(t + 1) * d].copy_from_slice(k);
                    st.v[l][t * d..(t + 1) * d].copy_from_slice(v);
                }
                for h in 0..self.heads {
                    let r = h * hd..(h + 1) * hd;
                    let word = |i: usize| {
                        if i == t {
                            (&k[r.clone()], &v[r.clone()])
                        } else {
                            let r = i * d + r.start..i * d + r.end;
                            (&st.k[l][r.clone()], &st.v[l][r])
                        }
                    };
                    attend(&q[r.clone()], &mut w, root, word, &mut a[r.clone()]);
                }
            }
            b.out.apply(&a, d, &mut o);
            axpy(1.0, &o, &mut x);
            norm(&x, &b.n2, &mut n);
            b.up.apply(&n, d, &mut up);
            for up in up.chunks_exact_mut(self.ff) {
                for (u, b) in up.iter_mut().zip(b.up_bias.iter()) {
                    let r = (*u + b).max(0.0);
                    *u = r * r;
                }
            }
            b.down.apply(&up, self.ff, &mut o);
            axpy(1.0, &o, &mut x);
        }
        norm(&x, &self.norm, &mut n);
        n
    }
}

/// One head of attention over the words so far. `kv` gives the key and the value of word `i`.
fn attend<'a>(q: &[f32], w: &mut [f32], root: f32, kv: impl Fn(usize) -> (&'a [f32], &'a [f32]), out: &mut [f32]) {
    let mut top = f32::MIN;
    for (i, w) in w.iter_mut().enumerate() {
        *w = dot(q, kv(i).0) * root;
        top = top.max(*w);
    }
    let mut z = 0.0;
    for w in w.iter_mut() {
        *w = (*w - top).exp();
        z += *w;
    }
    for (i, w) in w.iter().enumerate() {
        axpy(w / z, kv(i).1, out);
    }
}

#[cfg(test)]
mod fill_tests {
    #[test]
    #[ignore = "requires the release language model"]
    fn many_at_once_reads_like_one_by_one() {
        let bytes = std::fs::read(std::env::var("MODEL").unwrap()).unwrap();
        let e = crate::Engine::open(Box::leak(bytes.into_boxed_slice())).unwrap();
        let lm = &e.lm;
        let tokens: Vec<u32> = (0..lm.ctx as u32 + 40).map(|i| 50 + (i * 7919) % 5000).collect();
        let mut a = lm.state();
        let t = std::time::Instant::now();
        let fast = lm.read(&mut a, &tokens).to_vec();
        let took = t.elapsed();
        let mut b = lm.state();
        b.origin = tokens.len() - lm.ctx / 2;
        let t = std::time::Instant::now();
        for &x in &tokens[b.origin..] {
            lm.step(&mut b, x);
        }
        eprintln!("together {took:?}, one by one {:?}", t.elapsed());
        let slow = &b.hidden[(b.tokens.len() - 1) * lm.d..b.tokens.len() * lm.d];
        let gap = fast.iter().zip(slow).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        assert!(gap < 1e-3, "{gap}");
    }
}
