//! Answers benchmark items with the real engine.
//! bench items <model> <in.jsonl> <out.jsonl>   their format: task complete | fix
//! bench speed <model>                          time and memory of typical calls
//! bench cycles <model> <text>                  learn one person's lines session by session and measure
//! bench try <model> <text...>                  type a line and show what happens
use engine::*;
use serde_json::{Value, json};
use std::io::Write;
use std::time::Instant;

fn load(p: &str) -> Engine {
    Engine::open(Box::leak(std::fs::read(p).unwrap().into_boxed_slice())).expect("bad model file")
}

fn from_env(k: &str) -> Option<f32> {
    std::env::var(k).ok().and_then(|s| s.parse().ok())
}

/// Start from the built-in numbers and change those that `get` knows.
fn set_rules(e: &mut Engine, get: &dyn Fn(&str) -> Option<f32>) {
    e.rules = Default::default();
    e.slips.costs = Default::default();
    // SLIPS=<file of `wanted<TAB>typed`>: slips of real people make those slips cheaper, as the
    // trainer does for one person.
    if let Ok(p) = std::env::var("SLIPS").map(|p| p.trim().to_string()) && !p.is_empty() {
        static H: std::sync::OnceLock<engine::Habits> = std::sync::OnceLock::new();
        let h = H.get_or_init(|| {
            let mut h = engine::Habits::default();
            for l in std::fs::read_to_string(&p).unwrap().lines() {
                let Some((w, t)) = l.split_once('\t') else { continue };
                let (w, t) = (engine::habits::bare(w), engine::habits::bare(t));
                if !w.is_empty() && !t.is_empty() && w != t && e.vocab.is_valid(&w) && !e.vocab.is_valid(&t) && engine::habits::near(&w, &t) {
                    h.slipped(&w, &t);
                }
            }
            eprintln!("slips {}", h.slips.values().map(|&n| n as u32).sum::<u32>());
            h
        });
        let g = |k: &str, d: f32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        e.slips.suit_within(h, g("GPRIOR", 200.0), g("GLO", 0.0), g("GHI", 2.0), g("GSCALE", 1.0));
        e.clear_searches();
    }
    let num = |k: &str, v: &mut f32| {
        if let Some(x) = get(k) {
            *v = x;
        }
    };
    let r = &mut e.rules;
    num("LM", &mut r.lm_weight);
    num("REACH", &mut r.reach);
    num("VALID", &mut r.valid_bonus);
    num("NAME", &mut r.name_bonus);
    num("MARGIN", &mut r.known_margin);
    num("SPLIT", &mut r.split_cost);
    num("LAYOUT", &mut r.layout_cost);
    num("TSYA", &mut r.tsya_cost);
    num("MISS", &mut r.miss_cost);
    num("UNKP", &mut r.unk_prefix);
    num("HEAT", &mut r.heat);
    num("VFLOOR", &mut r.valid_floor);
    num("RARE", &mut r.rare_split);
    num("ENDING", &mut r.ending);
    num("HABIT", &mut r.habit_cost);
    num("EASE", &mut r.nonword_ease);
    num("LONG", &mut r.long_reach);
    num("RAREW", &mut r.rare_cost);
    num("NONW", &mut r.nonword);
    num("FAR", &mut r.far_reach);
    num("NEED", &mut r.look_need);
    num("SLACK", &mut r.look_slack);
    num("PHRASE", &mut r.phrase_floor);
    num("NUMBER", &mut r.number_cost);
    num("RSHORT", &mut r.rank_short);
    num("RSIMPLE", &mut r.rank_simple);
    num("RFAR", &mut r.rank_far);
    num("CNOW", &mut r.choose_now);
    num("CNEW", &mut r.choose_new);
    num("CLATER", &mut r.choose_later);
    num("COMMA", &mut r.comma_margin);
    num("AGREE", &mut r.agree_margin);
    num("RECOVER", &mut r.recover);
    num("RECMID", &mut r.recover_mid);
    num("RECSHORT", &mut r.recover_short);
    num("RECPLAIN", &mut r.recover_plain);
    num("RAREFORM", &mut r.rare_form);
    num("FARNAMES", &mut r.far_names);
    let c = &mut e.slips.costs;
    let mut all = 0.0;
    num("COSTS", &mut all);
    for x in [
        &mut c.near_sub,
        &mut c.far_sub,
        &mut c.sound_sub,
        &mut c.swap,
        &mut c.omit,
        &mut c.omit_double,
        &mut c.extra_near,
        &mut c.extra_double,
        &mut c.extra_far,
    ] {
        *x += all;
    }
    num("SOUND", &mut c.sound_sub);
    num("DOUBLE", &mut c.omit_double);
    num("AGAIN", &mut c.again);
    num("EAR", &mut c.ear);
}

fn answer(e: &mut Engine, v: &Value, me: &Personal, o: &Options) -> Value {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let ctx = s("context");
    let troll = std::env::var("TROLL").is_ok();
    if s("task") == "fix" {
        let typed = s("typed");
        let before = ctx.trim_end().strip_suffix(typed.as_str()).unwrap_or("");
        let f = Field { before, from_start: true, troll };
        json!(e.correct(&f, &typed, me, o).map_or(typed.clone(), |f| f.text))
    } else {
        let cut = engine::token::chunk_start(&ctx);
        let f = Field { before: &ctx[..cut], from_start: true, troll };
        json!(e.complete(&f, &ctx[cut..], me, o).map(|c| c.rest))
    }
}

/// One person with habits of their own: most of their slips are the same few. The program sees how
/// each of them was set right, and must get better at words it has not seen.
fn hands(e: &mut Engine, text: &str) {
    let o = Options { capitals: false, yo: false, ..Options::default() };
    let words: Vec<(String, String)> = text
        .lines()
        .flat_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (0..w.len()).map(|i| (w[..i].join(" ") + " ", w[i].to_string())).collect::<Vec<_>>()
        })
        .filter(|(_, w)| w.chars().count() >= 4 && w.chars().all(|c| c.is_lowercase() && !c.is_ascii()))
        .filter(|(_, w)| e.vocab.is_valid(&engine::token::fold(w)))
        .collect();
    // Usual slips: these letters are mixed up; one is lost. One slip in four is of another kind.
    let usual = [('о', 'р'), ('е', 'н'), ('и', 'т'), ('а', 'к'), ('т', 'ь')];
    let slip = |w: &str, k: usize| -> Option<String> {
        let mut c: Vec<char> = w.chars().collect();
        let i = 1 + k * 7 % (c.len() - 2);
        if k % 4 == 3 {
            c.swap(i, i + 1);
        } else if k % 4 == 2 {
            let at = c.iter().skip(1).position(|&x| x == 'л')? + 1;
            c.remove(at);
        } else {
            let (a, b) = usual[(0..5).map(|q| (q + k) % 5).find(|&q| c[1..].contains(&usual[q].0))?];
            let at = c.iter().skip(1).position(|&x| x == a)? + 1;
            c[at] = b;
        }
        let s: String = c.into_iter().collect();
        (s != w).then_some(s)
    };
    let (learn, test) = words.split_at(words.len() * 7 / 10);
    let seen: std::collections::HashSet<&str> = learn.iter().map(|x| x.1.as_str()).collect();
    let mut me = Personal::default();
    let check = |e: &mut Engine, me: &Personal, name: usize| {
        let (mut good, mut all, mut wrong, mut spoilt, mut plain) = (0, 0, 0, 0, 0);
        for (k, (b, w)) in test.iter().enumerate().filter(|(_, x)| !seen.contains(x.1.as_str())) {
            let f = Field { before: b, from_start: true, troll: false };
            plain += 1;
            spoilt += e.correct(&f, w, me, &o).is_some() as u32;
            let Some(bad) = slip(w, k) else { continue };
            all += 1;
            match e.correct(&f, &bad, me, &o) {
                Some(x) if engine::token::fold(&x.text) == engine::token::fold(w) => good += 1,
                Some(_) => wrong += 1,
                None => {}
            }
        }
        let p = |a: u32, b: u32| a as f32 * 100.0 / b.max(1) as f32;
        println!(
            "after {name:>4} slips: fixed {:.2}%  wrong word {:.2}%  changed as written {:.2}%   ({all} unseen words)",
            p(good, all),
            p(wrong, all),
            p(spoilt, plain)
        );
    };
    check(e, &me, 0);
    let mut n = 0;
    for (k, (_, w)) in learn.iter().enumerate() {
        let Some(bad) = slip(w, k) else { continue };
        e.lesson(&Lesson::Rewrote { typed: bad.clone(), offered: bad, wanted: w.clone() }, &mut me);
        n += 1;
        if [20, 60, 150, 400, 1000].contains(&n) {
            check(e, &me, n);
        }
    }
    check(e, &me, n);
}


/// The program lives with one person: every 60 phrases it trains, and after every training it is
/// asked about the last part of the text, which it never learns from.
fn cycles(e: &mut Engine, text: &str) {
    let per = from_env("PER").unwrap_or(60.0) as usize;
    let lines: Vec<&str> = text.lines().filter(|l| l.split_whitespace().count() > 1).collect();
    let (train, test) = lines.split_at(lines.len() * 85 / 100);
    let o = Options { capitals: false, yo: false, ..Options::default() };
    // One slip per word, always the same ones: swapped letters, a lost letter, a neighbour key.
    let slip = |w: &str, k: usize| -> String {
        let mut c: Vec<char> = w.chars().collect();
        let i = 1 + k * 7 % (c.len() - 2);
        match k % 3 {
            0 => c.swap(i, i + 1),
            1 => drop(c.remove(i)),
            _ => {
                let row = "йцукенгшщзхъфывапролджэячсмитьбю";
                let r: Vec<char> = row.chars().collect();
                if let Some(p) = r.iter().position(|x| *x == c[i]) {
                    c[i] = r[if p + 1 < r.len() { p + 1 } else { p - 1 }];
                }
            }
        }
        c.into_iter().collect()
    };
    let check = |e: &mut Engine, me: &Personal, name: String| {
        let (mut s, mut n) = (0.0, 0);
        let (mut good, mut all, mut spoilt, mut plain, mut ended) = (0, 0, 0, 0, 0);
        for l in test {
            let (a, b) = e.surprise(l, me);
            s += a;
            n += b;
            let mut before = String::new();
            for w in l.split_whitespace() {
                let long = w.chars().count() >= 4 && w.chars().all(|c| c.is_lowercase() && !c.is_ascii());
                if long {
                    let f = Field { before: &before, from_start: true, troll: false };
                    plain += 1;
                    spoilt += e.correct(&f, w, me, &o).is_some() as u32;
                    if e.vocab.is_valid(&engine::token::fold(w)) {
                        let bad = slip(w, all);
                        all += 1;
                        let same = |x: &str| engine::token::fold(x) == engine::token::fold(w);
                        good += (same(&bad) || e.correct(&f, &bad, me, &o).is_some_and(|x| same(&x.text))) as usize;
                        let half: String = w.chars().take(2).collect();
                        let c = e.complete(&f, &half, me, &o);
                        ended += c.is_some_and(|c| same(&format!("{half}{}", c.rest))) as u32;
                    }
                }
                before.push_str(w);
                before.push(' ');
            }
        }
        println!(
            "{name:>14}: surprise {:.4}  fixed {:.2}%  finished from 2 letters {:.2}%  changed as written {:.2}%",
            s / n as f32,
            good as f32 * 100.0 / all as f32,
            ended as f32 * 100.0 / all as f32,
            spoilt as f32 * 100.0 / plain as f32
        );
    };
    let mut me = Personal::default();
    let replay = from_env("REPLAY").unwrap_or(0.0) as usize;
    let mut ex: Vec<engine::personal::Example> = vec![];
    println!("{} phrases to learn, {} to ask", train.len(), test.len());
    check(e, &me, "nothing learned".into());
    let every = from_env("EVERY").unwrap_or(5.0) as usize;
    let n = train.len().div_ceil(per);
    for (i, part) in train.chunks(per).enumerate() {
        ex.drain(..ex.len().saturating_sub(replay));
        for l in part {
            e.learn(l, &mut me);
            ex.extend(e.examples(l));
        }
        let start = Instant::now();
        let mut kept = "-".to_string();
        if std::env::var("COUNTS").is_err()
            && let Some((r, t)) = engine::personal::tune(&e.lm, me.tuned.as_ref(), &ex, || true)
        {
            if r.kept {
                me.tuned = Some(t);
            }
            kept = format!("{} {:.3}->{:.3} {:.1}s", r.kept, r.before, r.after, start.elapsed().as_secs_f32());
        }
        if i % every == every - 1 || i + 1 == n || i == 0 {
            check(e, &me, format!("session {}", i + 1));
            println!("{:>16}{kept}", "");
        }
    }
    if let (Ok(to), Some(t)) = (std::env::var("SAVE_LAYER"), &me.tuned) {
        std::fs::write(to, t.to_bytes()).unwrap();
    }
}

/// Type a message word by word and return what is left in the field.
/// A message typed word by word. `note` hears about every change.
fn message<'a>(
    e: &mut Engine,
    words: impl Iterator<Item = &'a str>,
    o: &Options,
    mut note: impl FnMut(&str, &str, &Fix),
) -> String {
    let me = Personal::default();
    let mut done = String::new();
    // The word before as it was typed, and as it stands there now.
    let mut last: Option<(String, String)> = None;
    for chunk in words {
        let f = Field { before: &done, from_start: true, troll: false };
        let before = last.as_ref().map(|(typed, shown)| Before { typed, shown });
        let fix = e.finish_word(&f, before, chunk, &me, o);
        let mut shown = chunk.to_string();
        if let Some(x) = fix {
            note(&done, chunk, &x);
            let keep = done.chars().count() - x.back;
            done = done.chars().take(keep).collect::<String>() + &x.text;
            shown = x.text.rsplit(' ').next().unwrap_or("").to_string();
        } else {
            done.push_str(chunk);
        }
        last = Some((chunk.to_string(), shown));
        done.push(' ');
    }
    done
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut e = load(&a[1]);
    set_rules(&mut e, &from_env);
    if let Ok(p) = std::env::var("LAYER") {
        e.base = engine::personal::Tuned::from_bytes(&std::fs::read(p).unwrap(), e.lm.d);
        assert!(e.base.is_some(), "the layer does not fit the model");
    }
    let me = Personal::default();
    let bold = std::env::var("BOLD").ok().and_then(|s| s.parse().ok()).unwrap_or(0.25);
    let typo =
        Options { boldness: bold, layout: false, capitals: false, names: false, yo: false, caps_slip: false, ..Options::default() };
    // OFF=commas,doubles: how much a rule of its own is worth.
    let off = std::env::var("OFF").unwrap_or_default();
    let on = |k: &str| !off.split(',').any(|x| x == k);
    let full = Options {
        boldness: bold,
        second_look: on("look"),
        commas: on("commas"),
        doubles: on("doubles"),
        grammar: on("grammar"),
        ..Options::default()
    };
    match a[0].as_str() {
        // Every item under many settings at once: the model reads each context only one time.
        "multi" => {
            let sets: Vec<Value> =
                std::fs::read_to_string(&a[4]).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
            let data: &'static [u8] = Box::leak(std::fs::read(&a[1]).unwrap().into_boxed_slice());
            let text = std::fs::read_to_string(&a[2]).unwrap();
            let lines: Vec<&str> = text.lines().collect();
            let threads = std::env::var("JOBS").ok().and_then(|s| s.parse().ok()).unwrap_or(10usize);
            let next = std::sync::atomic::AtomicUsize::new(0);
            let done = std::sync::Mutex::new(vec![String::new(); lines.len()]);
            std::thread::scope(|s| {
                for _ in 0..threads {
                    s.spawn(|| {
                        let mut e = Engine::open(data).unwrap();
                        let me = Personal::default();
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(l) = lines.get(i) else { break };
                            let v: Value = serde_json::from_str(l).unwrap();
                            let out: Vec<Value> = sets
                                .iter()
                                .map(|p| {
                                    let get = |k: &str| p[k].as_f64().map(|x| x as f32);
                                    set_rules(&mut e, &get);
                                    let o = Options { boldness: get("BOLD").unwrap_or(0.25), ..typo.clone() };
                                    answer(&mut e, &v, &me, &o)
                                })
                                .collect();
                            done.lock().unwrap()[i] = json!(out).to_string();
                        }
                    });
                }
            });
            std::fs::write(&a[3], done.into_inner().unwrap().join("\n")).unwrap();
        }
        "rank" | "items" => {
            let mut w = std::io::BufWriter::new(std::fs::File::create(&a[3]).unwrap());
            for l in std::fs::read_to_string(&a[2]).unwrap().lines() {
                let v: Value = serde_json::from_str(l).unwrap();
                let out = if a[0] == "rank" {
                    let typed = v["typed"].as_str().unwrap();
                    let before = v["context"].as_str().unwrap().trim_end().strip_suffix(typed).unwrap();
                    json!(e.rank_examples(&Field { before, from_start: true, troll: false }, typed, &typo))
                } else {
                    answer(&mut e, &v, &me, &typo)
                };
                writeln!(w, "{}", json!({"id": v["id"], "task": v["task"], "output": out})).unwrap();
            }
        }
        // The readings of words in typed messages, for training the chooser (train/chooser.py).
        // Each input line is [[typed, meant], ...]; the words before are the meant ones, as the
        // program leaves them. Every mistyped word is asked about, and one right word in `CLEAN`.
        "choices" => {
            let mut w = std::io::BufWriter::new(std::fs::File::create(&a[3]).unwrap());
            let clean = from_env("CLEAN").unwrap_or(1.0) as usize;
            let fold = |w: &str| engine::token::fold(w.trim_matches(|c: char| !c.is_alphanumeric()));
            let mut k = 0usize;
            for (line, l) in std::fs::read_to_string(&a[2]).unwrap().lines().enumerate() {
                let words: Vec<(String, String)> = serde_json::from_str(l).unwrap();
                let mut before = String::new();
                for (i, (typed, truth)) in words.iter().enumerate() {
                    let (t, y) = (fold(typed), fold(truth));
                    k += 1;
                    if !t.is_empty() && !y.is_empty() && (t != y || k % clean == 0) {
                        let core = typed.trim_matches(|c: char| !c.is_alphanumeric());
                        // A third of the words are asked about as when just typed.
                        let next = words.get(i + 1).filter(|_| (line + i) % 3 != 0 || std::env::var_os("RIGHT").is_some()).map(|x| fold(&x.0));
                        let f = Field { before: &before, from_start: true, troll: false };
                        let c = e.choose_examples(&f, core, next.as_deref(), &full);
                        if !c.is_empty() {
                            writeln!(w, "{}", json!({"l": before, "t": core, "y": y,
                                "c": c.iter().map(|x| &x.word).collect::<Vec<_>>(),
                                "x": c.iter().map(|x| x.features.iter().map(|v| (v * 1000.0).round() / 1000.0).collect::<Vec<f32>>()).collect::<Vec<_>>()}))
                            .unwrap();
                        }
                    }
                    before.push_str(truth);
                    before.push(' ');
                }
            }
        }
        // Whole messages typed word by word, as the program sees them. Each line of the input is
        // [[typed, meant], ...]; each line of the output is the text that ends up in the field.
        "lines" => {
            let mut w = std::io::BufWriter::new(std::fs::File::create(&a[3]).unwrap());
            for l in std::fs::read_to_string(&a[2]).unwrap().lines() {
                let words: Vec<(String, String)> = serde_json::from_str(l).unwrap();
                writeln!(w, "{}", message(&mut e, words.iter().map(|x| x.0.as_str()), &full, |_, _, _| ())).unwrap();
            }
        }
        // Every change made in those messages: its kind, the text before, the word, the change.
        "fixes" => {
            let mut w = std::io::BufWriter::new(std::fs::File::create(&a[3]).unwrap());
            for l in std::fs::read_to_string(&a[2]).unwrap().lines() {
                let words: Vec<(String, String)> = serde_json::from_str(l).unwrap();
                message(&mut e, words.iter().map(|x| x.0.as_str()), &full, |before, chunk, x| {
                    writeln!(w, "{}", json!([format!("{:?}", x.kind), before, chunk, x.back, x.text])).unwrap();
                });
            }
        }
        // How much the model wants a comma before each word that often has one. The comma the
        // writer put there, if any, is taken away first.
        "commas" => {
            let mut w = std::io::BufWriter::new(std::fs::File::create(&a[3]).unwrap());
            for l in std::fs::read_to_string(&a[2]).unwrap().lines() {
                let words: Vec<(String, String)> = serde_json::from_str(l).unwrap();
                let words: Vec<&str> = words.iter().map(|x| x.1.as_str()).collect();
                for i in 1..words.len() {
                    let long = matches!(words[i], "что" | "как") && i > 1 && matches!(words[i - 1], "потому" | "так");
                    let j = if long { i - 1 } else { i };
                    let there = words[j - 1].ends_with(',');
                    let mut line = words[..j].join(" ");
                    line.truncate(line.len() - there as usize);
                    for x in &words[j..i] {
                        line.push(' ');
                        line.push_str(x);
                    }
                    line.push(' ');
                    let f = Field { before: "", from_start: true, troll: false };
                    if let Some((at, _, gain)) = e.comma_gain(&f, "", &line, words[i], &me) {
                        let place = line[at..].trim_start();
                        let word = format!("{place}{}", words[i]).to_lowercase();
                        // `так что`: the comma may stand before the first or the second word.
                        writeln!(w, "{}", json!([word, there, gain, line])).unwrap();
                    }
                }
            }
        }
        // The same, writing down every doubt about a previous word for training the judge of it.
        "looks" => {
            let mut w = std::io::BufWriter::new(std::fs::File::create(&a[3]).unwrap());
            for l in std::fs::read_to_string(&a[2]).unwrap().lines() {
                let words: Vec<(String, String)> = serde_json::from_str(l).unwrap();
                let mut done = String::new();
                let mut last: Option<(usize, usize)> = None;
                for (i, (typed, _)) in words.iter().enumerate() {
                    let f = Field { before: &done, from_start: true, troll: false };
                    let fix = e.correct(&f, typed, &me, &full);
                    let (back, text) = fix.map_or((0, typed.clone()), |x| (x.back, x.text));
                    if back == 0
                        && let Some((at, j)) = last
                    {
                        let shown = done[at..].trim_end().to_string();
                        let f = Field { before: &done[..at], from_start: true, troll: false };
                        let rows = e.readings(&f, look::Before { typed: &words[j].0, shown: &shown }, &text, &me, true);
                        if !rows.is_empty() {
                            let rows: Vec<_> = rows.iter().map(|r| (&r.word, r.features)).collect();
                            writeln!(w, "{}", json!({"typed": words[j].0, "meant": words[j].1, "next": text, "rows": rows})).unwrap();
                        }
                    }
                    let keep = done.chars().count() - back;
                    done = done.chars().take(keep).collect();
                            last = (back == 0).then_some((done.len(), i));
                    done.push_str(&text);
                    done.push(' ');
                }
            }
        }
        "speed" => {
            let ctx = "Привет, я вчера смотрел новый фильм, и мне он очень понравился, потому что там ";
            let f = Field { before: ctx, from_start: true, troll: std::env::var("TROLL").is_ok() };
            e.complete(&f, "", &me, &full);
            let mut st = e.lm.state();
            let (tokens, _) = e.tokens(&f);
            let h = e.lm.read(&mut st, &tokens).to_vec();
            let h = e.lm.whole(&h);
            let y = e.lm.head(&h, HEAD);
            let mut t = |name: &str, n: u32, g: &mut dyn FnMut(&mut Engine)| {
                let s = Instant::now();
                for _ in 0..n {
                    g(&mut e);
                }
                println!("{name}: {:.3} ms", s.elapsed().as_secs_f64() * 1000.0 / n as f64);
            };
            t("  one step", 200, &mut |e| drop(e.lm.peek(&mut st, &tokens, &[900])));
            t("  eight at once", 100, &mut |e| drop(e.lm.peek(&mut st, &tokens, &[900, 901, 902, 903, 904, 905, 906, 907])));
            t("  head", 200, &mut |e| drop(e.lm.head(&h, HEAD)));
            t("  sum", 200, &mut |_| {
                std::hint::black_box(personal::log_sum(&y));
            });
            for (w, reach) in [("интересный", 8.0), ("интерсеный", 14.0), ("безотвецтвеный", 19.0)] {
                let codes: Vec<u8> = w.chars().map(vocab::code).collect();
                t(&format!("  close {w} {reach}"), 20, &mut |e| e.slips.close(&e.vocab, &codes, reach, &mut vec![]));
            }
            t("right word", 50, &mut |e| drop(e.correct(&f, "интересный", &me, &full)));
            t("typo", 50, &mut |e| drop(e.correct(&f, "интерсеный", &me, &full)));
            t("nonsense", 50, &mut |e| drop(e.correct(&f, "пукршенл", &me, &full)));
            t("mangled short word", 50, &mut |e| drop(e.correct(&f, "кошдо", &me, &full)));
            t("mangled long word", 50, &mut |e| drop(e.correct(&f, "безотвецтвеный", &me, &full)));
            t("completion", 50, &mut |e| drop(e.complete(&f, "инт", &me, &full)));
            t("next keys", 50, &mut |e| drop(e.next_keys(&f, "инт", &me)));
            let mut i = 0;
            let words = ["очень ", "много ", "красивых ", "и ", "смешных "];
            let mut text = ctx.to_string();
            t("one more word of context", 50, &mut |e| {
                text.push_str(words[i % 5]);
                i += 1;
                drop(e.correct(
                    &Field { before: &text, from_start: true, troll: std::env::var("TROLL").is_ok() },
                    "людей",
                    &me,
                    &full,
                ));
            });
        }
        "hands" => hands(&mut e, &std::fs::read_to_string(&a[2]).unwrap()),
        "cycles" => cycles(&mut e, &std::fs::read_to_string(&a[2]).unwrap()),
        "try" => {
            let mut done = String::new();
            // SKIP=n: the first n words go by unjudged, as when the field answered late.
            let skip: usize = std::env::var("SKIP").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            for (i, chunk) in a[2..].join(" ").split(' ').enumerate() {
                if i < skip {
                    done.push_str(chunk);
                    done.push(' ');
                    continue;
                }
                let f = Field { before: &done, from_start: true, troll: std::env::var("TROLL").is_ok() };
                let half: String = chunk.chars().take(chunk.chars().count().div_ceil(2)).collect();
                let c = e.complete(&f, &half, &me, &full);
                let x = e.correct(&f, chunk, &me, &full);
                println!(
                    "{chunk:20} {:40} {half}|{}",
                    x.as_ref().map_or("-".into(), |x| format!("{:?} {}", x.kind, x.text)),
                    c.map_or("".into(), |c| format!("{} {:.2}", c.rest, c.probability))
                );
                if let Some(x) = x {
                    let keep = done.chars().count() - x.back;
                    done = done.chars().take(keep).collect::<String>() + &x.text;
                } else {
                    done.push_str(chunk);
                }
                done.push(' ');
            }
            println!("=> {done}");
        }
        _ => panic!("items | speed | try"),
    }
}
