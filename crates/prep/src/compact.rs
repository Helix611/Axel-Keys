//! Turn the file training leaves into the one inside the program: int8 matrices, words in
//! alphabetical order, everything the search asks about them worked out beforehand, and the
//! vectors of rare words in four bits a number.
use engine::pack::{Pack, Sec, write};
use engine::simd::LEVELS;
use engine::{Engine, Field};
use rayon::prelude::*;

const KEEP: [Sec; 13] = [
    Sec::Words,
    Sec::WordOffsets,
    Sec::Flags,
    Sec::LogCount,
    Sec::Sorted,
    Sec::Emb,
    Sec::EmbScale,
    Sec::Bias,
    Sec::Dense,
    Sec::Valid,
    Sec::Yo,
    Sec::Trigram,
    Sec::Forced,
];

/// int8 rows with the step that loses least: cutting a lone peak may save the rest.
fn matrix(w: &[f32], width: usize, out: &mut Vec<u8>) {
    let mut rows = vec![];
    for row in w.chunks_exact(width) {
        let top = row.iter().fold(1e-12f32, |m, v| m.max(v.abs()));
        let round = |step: f32| row.iter().map(move |v| (v / step).round().clamp(-127.0, 127.0));
        let loss = |step: f32| round(step).zip(row).map(|(q, v)| (q * step - v).powi(2)).sum::<f32>();
        let step = (60..=100)
            .map(|cut| top * cut as f32 / 100.0 / 127.0)
            .min_by(|a, b| loss(*a).total_cmp(&loss(*b)))
            .unwrap();
        out.extend(step.to_le_bytes());
        rows.extend(round(step).map(|q| q as i8 as u8));
    }
    out.extend(rows);
}

/// What the network's answers look like: the mean of h * h' over real messages. An error in a word
/// vector only matters in the directions these answers point in.
fn answers(data: &'static [u8], text: &str, d: usize) -> Vec<f64> {
    let lines: Vec<&str> = text.lines().take(6000).collect();
    let sum = lines
        .par_chunks(500)
        .map(|part| {
            let e = Engine::open(data).unwrap();
            let mut st = e.lm.state();
            let mut sum = vec![0f64; d * d + 1];
            for l in part {
                let words: Vec<(String, String)> = serde_json::from_str(l).unwrap();
                let line = words.iter().map(|w| w.1.as_str()).collect::<Vec<_>>().join(" ");
                let (tokens, _) = e.tokens(&Field { before: &line, from_start: true, troll: false });
                for i in 1..=tokens.len().min(60) {
                    let h = e.lm.read(&mut st, &tokens[..i]);
                    for r in 0..d {
                        for c in 0..d {
                            sum[r * d + c] += (h[r] * h[c]) as f64;
                        }
                    }
                    sum[d * d] += 1.0;
                }
            }
            sum
        })
        .reduce(|| vec![0.0; d * d + 1], |a, b| a.iter().zip(&b).map(|(x, y)| x + y).collect());
    sum[..d * d].iter().map(|v| v / sum[d * d]).collect()
}

/// Lower Cholesky factor.
fn cholesky(a: &[f64], d: usize) -> Vec<f64> {
    let mut l = vec![0.0; d * d];
    for i in 0..d {
        for j in 0..=i {
            let s = a[i * d + j] - (0..j).map(|k| l[i * d + k] * l[j * d + k]).sum::<f64>();
            l[i * d + j] = if i == j { s.max(1e-12).sqrt() } else { s / l[j * d + j] };
        }
    }
    l
}

fn inverse(a: &[f64], d: usize) -> Vec<f64> {
    let l = cholesky(a, d);
    let columns: Vec<Vec<f64>> = (0..d)
        .into_par_iter()
        .map(|c| {
            let mut x = vec![0.0; d];
            for i in 0..d {
                let s = (i == c) as u8 as f64 - (0..i).map(|k| l[i * d + k] * x[k]).sum::<f64>();
                x[i] = s / l[i * d + i];
            }
            for i in (0..d).rev() {
                let s = x[i] - (i + 1..d).map(|k| l[k * d + i] * x[k]).sum::<f64>();
                x[i] = s / l[i * d + i];
            }
            x
        })
        .collect();
    columns.concat()
}

/// Four bits a number. Every rounding error is made up for by the numbers after it, as far as
/// the network's answers can tell (Frantar et al., 2022, with the word vectors as the weights).
/// Returns the step and which of the `LEVELS` each number takes.
fn quarter(row: &[f32], after: &[f32], h: &[f32]) -> (f32, Vec<u8>) {
    let d = row.len();
    let spread = (row.iter().map(|v| v * v).sum::<f32>() / d as f32).sqrt().max(1e-12);
    let mut best = (f32::MAX, 0.0, vec![]);
    for cut in [2.0, 2.2, 2.4, 2.6, 2.8, 3.0, 3.3] {
        let step = spread * cut / 127.0;
        let mut w = row.to_vec();
        let mut q = vec![0u8; d];
        let mut off = vec![0.0; d];
        for i in 0..d {
            let x = w[i] / step;
            q[i] = LEVELS.windows(2).filter(|l| x > (l[0] as f32 + l[1] as f32) / 2.0).count() as u8;
            let z = LEVELS[q[i] as usize] as f32 * step;
            off[i] = z - row[i];
            for (v, a) in w[i + 1..].iter_mut().zip(&after[i * d + i + 1..(i + 1) * d]) {
                *v -= (x * step - z) * a;
            }
        }
        let loss = (0..d)
            .map(|r| off[r] * h[r * d..(r + 1) * d].iter().zip(&off).map(|(a, b)| a * b).sum::<f32>())
            .sum::<f32>();
        if loss < best.0 {
            best = (loss, step, q);
        }
    }
    (best.1, best.2)
}

/// Words with full vectors. They make up 98 % of ordinary text.
const COMMON: usize = 48_000;

/// compact <model from training> <messages.jsonl> <out>
pub fn compact(from: &str, text: &str, to: &str) {
    let common: usize = std::env::var("COMMON").map_or(COMMON, |v| v.parse().unwrap());
    let data: &'static [u8] = Box::leak(std::fs::read(from).unwrap().into_boxed_slice());
    let p = Pack::open(data).expect("bad model file");
    let mut config = p.u32s(Sec::Config);
    let (d, layers, ff, ctx) = (config[1] as usize, config[2] as usize, config[4] as usize, config[5] as usize);
    let dense = p.f32s(Sec::Dense);
    let (mut rest, mut packed) = (dense.as_slice(), vec![]);
    let mut take = |n: usize, width: usize| {
        let (now, later) = rest.split_at(n);
        rest = later;
        if width == 0 {
            packed.extend(now.iter().flat_map(|v| v.to_le_bytes()));
        } else {
            if std::env::var_os("FULL").is_some() { packed.extend(now.iter().flat_map(|v| v.to_le_bytes())); } else { matrix(now, width, &mut packed); }
        }
    };
    take(ctx * d, 0);
    for _ in 0..layers {
        take(2 * d, 0);
        take(3 * d * d, d);
        take(d * d, d);
        take(ff * d, d);
        take(ff, 0);
        take(d * ff, ff);
    }
    take(d, 0);
    assert!(rest.is_empty());
    config.truncate(6);
    if std::env::var_os("FULL").is_none() { config.push(8); }
    let mut sections: Vec<(Sec, Vec<u8>)> = KEEP.iter().map(|&s| (s, p.raw(s).to_vec())).collect();
    sections.push((Sec::Config, config.iter().flat_map(|v| v.to_le_bytes()).collect()));
    sections.iter_mut().find(|s| s.0 == Sec::Dense).unwrap().1 = packed;
    let whole: &'static [u8] = Box::leak(write(&sections).into_boxed_slice());
    let mut h = answers(whole, &std::fs::read_to_string(text).unwrap(), d);
    // The vectors are also read in as words of the text, where every direction counts a little.
    let mean = (0..d).map(|i| h[i * d + i]).sum::<f64>() / d as f64;
    (0..d).for_each(|i| h[i * d + i] += mean * 0.05);
    let u = cholesky(&inverse(&h, d), d);
    // How the error of number `i` is spread over the later ones.
    let after: Vec<f32> = (0..d * d).map(|n| (u[n % d * d + n / d] / u[n / d * d + n / d]) as f32).collect();
    let h: Vec<f32> = h.iter().map(|v| *v as f32).collect();
    let (emb, scale) = (p.raw(Sec::Emb), p.f32s(Sec::EmbScale));
    let rare: Vec<(f32, Vec<u8>)> = (common..scale.len())
        .into_par_iter()
        .map(|i| {
            let row: Vec<f32> = emb[i * d..(i + 1) * d].iter().map(|&v| v as i8 as f32 * scale[i]).collect();
            quarter(&row, &after, &h)
        })
        .collect();
    let mut scale = scale;
    scale.iter_mut().skip(common).zip(&rare).for_each(|(s, r)| *s = r.0);
    let small: Vec<u8> =
        rare.iter().flat_map(|r| r.1.chunks_exact(2).map(|p| p[0] | p[1] << 4)).collect();
    for (s, v) in &mut sections {
        match s {
            Sec::Emb => v.truncate(common * d),
            Sec::EmbScale => *v = scale.iter().flat_map(|v| v.to_le_bytes()).collect(),
            _ => {}
        }
    }
    sections.push((Sec::Emb4, small));
    let bytes = write(&sections);
    println!("{:.1} MB -> {:.1} MB", data.len() as f64 / 1e6, bytes.len() as f64 / 1e6);
    std::fs::write(to, bytes).unwrap();
}
