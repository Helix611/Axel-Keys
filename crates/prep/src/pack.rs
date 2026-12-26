//! Join trained weights, vocabulary, valid forms, ё list and fixed misspellings into one file.
//! `compact` then makes of it what goes into the program.
use engine::pack::{Sec, write_raw};
use engine::vocab::{TRI, code, tri};
use rustc_hash::{FxHashMap, FxHashSet};

fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// pack <weights dir> <data dir> <counts.tsv> <out>
/// weights dir: config.u32 emb.i8 scale.f32 bias.f32 dense.f32
/// data dir: vocab.tsv valid.txt yo.tsv forced.tsv
pub fn pack(w: &str, d: &str, counts: &str, out: &str) {
    let rd = |p: String| std::fs::read(&p).unwrap_or_else(|_| panic!("{p}"));
    let text = |p: String| String::from_utf8(rd(p)).unwrap();
    let vocab = text(format!("{d}/vocab.tsv"));
    let rows: Vec<(&str, f64, u8)> = vocab
        .lines()
        .map(|l| {
            let mut p = l.split('\t');
            (p.next().unwrap(), p.next().unwrap().parse().unwrap(), p.next().unwrap().parse().unwrap())
        })
        .collect();
    let (mut words, mut offs) = (String::new(), vec![0u32]);
    for r in &rows {
        words.push_str(r.0);
        offs.push(words.len() as u32);
    }
    let mut sorted: Vec<u32> = (0..rows.len() as u32).collect();
    sorted.sort_by_key(|&i| rows[i as usize].0);

    let valid_text = text(format!("{d}/valid.txt"));
    let mut valid: Vec<&str> = valid_text.lines().filter(|l| !l.is_empty()).collect();
    valid.sort_unstable();
    valid.dedup();
    let mut set = fst::SetBuilder::memory();
    for v in &valid {
        set.insert(v).unwrap();
    }

    // Spelling model for unknown words: letter trigrams over rare and unknown forms, so that
    // names and slang look plausible and key mashing does not.
    let known: FxHashSet<&str> = rows.iter().map(|r| r.0).collect();
    let mut tri3 = FxHashMap::<(usize, usize, usize, usize), f32>::default();
    let mut tri2 = FxHashMap::<(usize, usize, usize), f32>::default();
    let counts = text(counts.to_string());
    for l in counts.lines() {
        let mut p = l.split('\t');
        let (word, n) = (p.next().unwrap(), p.next().unwrap().parse::<f32>().unwrap());
        let weight = if known.contains(word) { 0.15 } else { n.ln().max(0.5) };
        let ru = word.chars().next().is_some_and(engine::token::is_ru) as usize;
        let (mut a, mut b) = (0, 0);
        for c in word.chars().map(|c| tri(code(c)).min(TRI - 1)).chain([0]) {
            *tri3.entry((ru, a, b, c)).or_default() += weight;
            *tri2.entry((ru, b, c)).or_default() += weight;
            (a, b) = (b, c);
        }
    }
    let mut table = vec![0u8; 2 * TRI * TRI * TRI];
    for ru in 0..2 {
        for a in 0..TRI {
            for b in 0..TRI {
                let n3: f32 = (0..TRI).filter_map(|c| tri3.get(&(ru, a, b, c))).sum();
                let n2: f32 = (0..TRI).filter_map(|c| tri2.get(&(ru, b, c))).sum();
                for c in 0..TRI {
                    let p2 = (tri2.get(&(ru, b, c)).copied().unwrap_or(0.0) + 0.5) / (n2 + 0.5 * TRI as f32);
                    let p3 = (tri3.get(&(ru, a, b, c)).copied().unwrap_or(0.0) + 5.0 * p2) / (n3 + 5.0);
                    table[((ru * TRI + a) * TRI + b) * TRI + c] = (-p3.ln() * 16.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    let sections = vec![
        (Sec::Config, rd(format!("{w}/config.u32"))),
        (Sec::Words, words.into_bytes()),
        (Sec::WordOffsets, u32s(&offs)),
        (Sec::Flags, rows.iter().map(|r| r.2).collect()),
        (Sec::LogCount, rows.iter().map(|r| (r.1.max(1.0).ln() * 8.0).round().min(255.0) as u8).collect()),
        (Sec::Sorted, u32s(&sorted)),
        (Sec::Emb, rd(format!("{w}/emb.i8"))),
        (Sec::EmbScale, rd(format!("{w}/scale.f32"))),
        (Sec::Bias, rd(format!("{w}/bias.f32"))),
        (Sec::Dense, rd(format!("{w}/dense.f32"))),
        (Sec::Valid, set.into_inner().unwrap()),
        (Sec::Yo, rd(format!("{d}/yo.tsv"))),
        (Sec::Trigram, table),
        (Sec::Forced, rd(format!("{d}/forced.tsv"))),
    ];
    for (s, b) in &sections {
        println!("{s:?}: {:.2} MB", b.len() as f64 / 1e6);
    }
    let bytes = write_raw(&sections);
    println!("total {:.1} MB", bytes.len() as f64 / 1e6);
    std::fs::write(out, bytes).unwrap();
}
