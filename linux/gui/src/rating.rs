//! The rating of the typing trainer. Every rating has a speed expected of it: a test faster than
//! that adds points, a slower one takes some away. Slips shrink what is added. Nobody has to beat
//! their own record to go up.
use crate::store::{Drill, DrillMode, Run};

/// The highest rating.
pub const TOP: f32 = 10_000.0;
/// Every rank is this much higher than the one before.
pub const STEP: f32 = 550.0;
pub const RANKS: [(&str, &str); 18] = [
    ("Новичок", "Beginner"),
    ("Ученик", "Student"),
    ("Любитель", "Amateur"),
    ("Знаток", "Adept"),
    ("Скороход", "Runner"),
    ("Ловкач", "Deft"),
    ("Мастер", "Master"),
    ("Эксперт", "Expert"),
    ("Виртуоз", "Virtuoso"),
    ("Ас", "Ace"),
    ("Молния", "Lightning"),
    ("Ураган", "Hurricane"),
    ("Легенда", "Legend"),
    ("Титан", "Titan"),
    ("Феномен", "Phenomenon"),
    ("Чемпион", "Champion"),
    ("Гроссмейстер", "Grandmaster"),
    ("Абсолют", "Absolute"),
];

/// Words a minute expected where each rank begins, and at the very top.
const EXPECTED: [f32; 19] = [12.0, 20.0, 32.0, 45.0, 56.0, 67.0, 78.0, 89.0, 101.0, 113.0, 126.0, 139.0, 153.0, 167.0, 182.0, 198.0, 218.0, 240.0, 270.0];

/// How much of the points a test adds is left at this accuracy.
const CARE: [(f32, f32); 7] = [(75.0, 0.0), (85.0, 0.1), (90.0, 0.2), (94.0, 0.3), (96.0, 0.45), (98.0, 0.7), (100.0, 1.0)];

/// Tests needed for the first rating.
pub const FIRST: usize = 3;

pub fn index(rating: f32) -> usize {
    ((rating / STEP) as usize).min(RANKS.len() - 1)
}

/// The rating where the rank begins and ends; the last one goes to the top.
fn span(i: usize) -> (f32, f32) {
    (i as f32 * STEP, if i + 1 == RANKS.len() { TOP } else { (i + 1) as f32 * STEP })
}

/// The speed expected at this rating, rising evenly from rank to rank.
pub fn expected(rating: f32) -> f32 {
    let i = index(rating);
    let (from, to) = span(i);
    let part = ((rating - from) / (to - from)).clamp(0.0, 1.0);
    EXPECTED[i] + (EXPECTED[i + 1] - EXPECTED[i]) * part
}

/// The rating whose expected speed this is, from 1 (0 means there is no rating yet).
pub fn at(wpm: f32) -> f32 {
    let Some(i) = EXPECTED.windows(2).position(|w| wpm < w[1]) else { return TOP };
    let (from, to) = span(i);
    (from + (to - from) * ((wpm - EXPECTED[i]) / (EXPECTED[i + 1] - EXPECTED[i])).max(0.0)).round().max(1.0)
}

/// How much slower or faster than plain common words this text goes: the expected speed is
/// multiplied by it. `prose_signs`: a text from a book or a saying with its punctuation.
pub fn ease(mode: DrillMode, dict: u8, signs: bool, digits: bool, prose_signs: bool) -> f32 {
    match mode {
        DrillMode::Time | DrillMode::Words | DrillMode::Duel => {
            // 255: a result of a version before 1.6.0, without a dictionary.
            let words = [1.05, 1.0, 0.97, 0.93, 0.9].get(dict as usize).copied().unwrap_or(1.0);
            words * if signs { 0.9 } else { 1.0 } * if digits { 0.9 } else { 1.0 }
        }
        DrillMode::Sayings if prose_signs => 0.9,
        _ => 1.0,
    }
}

/// Why a test does not move the rating.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// With corrections of the program.
    Help,
    /// Zen, own text, no slips, weak letters.
    Mode,
    /// Too little was typed to tell anything.
    Short,
    Accuracy,
}

/// What stands in the way of this result counting for the rating, if anything.
pub fn why_not(r: &Run) -> Option<Why> {
    if r.help {
        return Some(Why::Help);
    }
    let long = match r.mode {
        DrillMode::Time => r.amount >= 15,
        DrillMode::Words => r.amount >= 25,
        DrillMode::Duel => true,
        // About a hundred letters.
        DrillMode::Sayings => r.wpm * 5.0 * r.seconds / 60.0 >= 100.0,
        _ => return Some(Why::Mode),
    };
    if !long {
        Some(Why::Short)
    } else if r.accuracy < 75.0 {
        Some(Why::Accuracy)
    } else {
        None
    }
}

fn care(accuracy: f32) -> f32 {
    let i = CARE.iter().position(|c| accuracy <= c.0).unwrap_or(CARE.len() - 1);
    let (a, b) = (CARE[i.saturating_sub(1)], CARE[i]);
    if a.0 == b.0 {
        return b.1;
    }
    a.1 + (b.1 - a.1) * ((accuracy - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
}

/// Points for a test at `wpm` where `bar` was expected. `weight` is below one for a short test.
///
/// Reaching the bar without a slip gives 6, a tenth above it 10; slips leave a part of that. Far
/// above the bar there is more, whatever the slips, so that a fast person gets where they belong.
/// A tenth below the bar takes 4, a quarter below it 12, never more than 30.
pub fn points(bar: f32, wpm: f32, accuracy: f32, weight: f32) -> i32 {
    let r = (wpm - bar) / bar.max(1.0);
    let v = if r >= 0.0 {
        ((6.0 + 40.0 * r.min(0.15)) * care(accuracy) + 200.0 * (r - 0.15).max(0.0)).min(60.0)
    } else {
        (40.0 * r - 40.0 * (-r - 0.2).max(0.0)).max(-30.0)
    };
    (v * weight).round() as i32
}

/// What a test did to the rating.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Note {
    Off(Why),
    /// So many tests more until there is a rating.
    Wait(usize),
    /// The first rating.
    First(f32),
    Moved { was: f32, now: f32, bar: f32 },
}

/// The middle speed of the last three tests that count.
fn place(d: &Drill) -> Result<f32, usize> {
    let counts = d.runs.iter().rev().filter(|r| why_not(r).is_none());
    let mut v: Vec<f32> = counts.take(FIRST).map(|r| r.wpm / ease(r.mode, r.dict, r.signs, r.digits, false)).collect();
    if v.len() < FIRST {
        return Err(FIRST - v.len());
    }
    v.sort_by(f32::total_cmp);
    Ok(at(v[FIRST / 2]))
}

/// Move the rating by the result that was just added to the history.
pub fn rate(d: &mut Drill, prose_signs: bool) -> Note {
    let Some(r) = d.runs.last() else { return Note::Wait(FIRST) };
    if let Some(why) = why_not(r) {
        return Note::Off(why);
    }
    let note = if d.rating <= 0.0 {
        match place(d) {
            Ok(rating) => {
                d.rating = rating;
                Note::First(rating)
            }
            Err(left) => Note::Wait(left),
        }
    } else {
        let bar = expected(d.rating) * ease(r.mode, r.dict, r.signs, r.digits, prose_signs);
        let weight = if r.mode == DrillMode::Time && r.amount < 30 { 0.5 } else { 1.0 };
        let was = d.rating;
        d.rating = (was + points(bar, r.wpm, r.accuracy, weight) as f32).clamp(1.0, TOP);
        Note::Moved { was, now: d.rating, bar }
    };
    d.top_rating = d.top_rating.max(d.rating);
    note
}

/// Speed and care as one number from 0 to 10 000: the scale of 1.6.0, where 300 words a minute
/// without a slip made 10 000. It decides a race against the author and carries old ratings over.
pub fn strength(wpm: f32, accuracy: f32) -> f32 {
    (TOP * wpm * (accuracy / 100.0).clamp(0.0, 1.0) / 300.0).clamp(0.0, TOP)
}

/// The rating of versions before 1.6.0 (400 + 20 · speed · accuracy², up to 4000) on the new scale,
/// taking the accuracy as 92 %, about what people have.
fn rescale(old: f32) -> f32 {
    if old <= 0.0 { 0.0 } else { strength(((old - 400.0) / 20.0).max(0.0) / 0.92, 100.0) }
}

/// Bring saved results up to date. A rating of 1.6.0 stays as it is; an older one moves to the
/// scale up to 10 000 the way 1.6.0 did it, by the three best of the last fifty tests.
pub fn settle(d: &mut Drill) {
    if d.scale == 0 {
        (d.rating, d.top_rating, d.scale) = (rescale(d.rating), rescale(d.top_rating), 1);
        let counts = d.runs.iter().rev().filter(|r| !r.help && r.accuracy >= 75.0);
        let old = counts.filter(|r| matches!(r.mode, DrillMode::Time | DrillMode::Words | DrillMode::Sayings | DrillMode::Duel | DrillMode::Custom));
        let mut v: Vec<f32> = old.take(50).map(|r| strength(r.wpm, r.accuracy)).collect();
        if v.len() >= FIRST {
            v.sort_by(|a, b| b.total_cmp(a));
            d.rating = v[..FIRST].iter().sum::<f32>() / FIRST as f32;
        }
    }
    if d.rating <= 0.0
        && let Ok(rating) = place(d)
    {
        d.rating = rating;
    }
    d.top_rating = d.top_rating.max(d.rating);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typing::Dice;

    fn run(mode: DrillMode, amount: u16, wpm: f32, accuracy: f32) -> Run {
        Run { day: 1, mode, amount, level: 0, ru: true, help: false, wpm, accuracy, words: 0, raw: wpm, consistency: 80.0, seconds: 30.0, dict: 1, signs: false, digits: false }
    }
    fn timed(wpm: f32, accuracy: f32) -> Run {
        run(DrillMode::Time, 30, wpm, accuracy)
    }

    #[test]
    fn the_expected_speed_rises_evenly() {
        assert!(EXPECTED.windows(2).all(|w| w[1] > w[0]));
        let mut last = 0.0;
        for rating in 0..=10_000 {
            let e = expected(rating as f32);
            assert!(e > last && e - last < 13.0 || rating == 0, "{rating}");
            last = e;
        }
        assert_eq!((expected(0.0), expected(TOP)), (12.0, 270.0));
        for wpm in [13.0, 40.0, 65.8, 200.0, 250.0] {
            assert!((expected(at(wpm)) - wpm).abs() < 0.1, "{wpm}");
        }
        assert_eq!((at(0.0), at(5.0), at(400.0)), (1.0, 1.0, TOP));
        // About 50 words a minute belong to the rank of the Adept.
        assert_eq!(RANKS[index(at(50.0))].0, "Знаток");
    }

    /// Example players: rating, speed, accuracy, points.
    #[test]
    fn example_players() {
        let table = [
            // A beginner, 40 words a minute.
            ("40: just at the bar, clean", 40.0, 40.0, 100.0, 6),
            ("40: a tenth above, clean", 40.0, 44.0, 100.0, 10),
            ("40: a tenth above, 96 %", 40.0, 44.0, 96.0, 5),
            ("40: a tenth above, 90 %", 40.0, 44.0, 90.0, 2),
            ("40: at the bar, 85 %", 40.0, 40.0, 85.0, 1),
            ("40: a tenth below", 40.0, 36.0, 100.0, -4),
            ("40: a quarter below", 40.0, 30.0, 95.0, -12),
            ("40: a bad run", 40.0, 10.0, 80.0, -30),
            // A fast person, 200 words a minute: the same shares give the same points.
            ("200: just at the bar, clean", 200.0, 200.0, 100.0, 6),
            ("200: a tenth above, clean", 200.0, 220.0, 100.0, 10),
            ("200: a tenth below", 200.0, 180.0, 97.0, -4),
            // The friend of the complaint: 154 where about 120 was expected.
            ("154 at 120, 95 %", 120.0, 154.0, 95.0, 31),
            ("far above, clean", 50.0, 100.0, 100.0, 60),
        ];
        for (name, bar, wpm, accuracy, want) in table {
            assert_eq!(points(bar, wpm, accuracy, 1.0), want, "{name}");
        }
        assert_eq!(points(40.0, 44.0, 100.0, 0.5), 5);
        // More speed and more care never give less.
        for acc in [75.0, 90.0, 97.0, 100.0] {
            let v: Vec<i32> = (10..200).map(|w| points(60.0, w as f32, acc, 1.0)).collect();
            assert!(v.windows(2).all(|w| w[1] >= w[0]));
        }
        assert!((75..100).all(|a| points(60.0, 66.0, a as f32, 1.0) <= points(60.0, 66.0, a as f32 + 1.0, 1.0)));
    }

    /// The rating settles where the expected speed is near the person's own, from any start.
    #[test]
    fn the_rating_finds_the_persons_level() {
        let mut dice = Dice(2024);
        for usual in [25.0f32, 40.0, 75.0, 160.0, 230.0] {
            for start in [at(usual), at(usual / 2.0), at(usual * 1.4)] {
                let mut d = Drill { scale: 1, rating: start, ..Default::default() };
                for _ in 0..1500 {
                    // Speeds up to a seventh either way, more often near the usual one.
                    let luck = (dice.below(1000) + dice.below(1000)) as f32 / 1000.0 - 1.0;
                    d.runs.push(timed(usual * (1.0 + 0.14 * luck), 93.0 + dice.below(6) as f32));
                    rate(&mut d, false);
                    d.runs.clear();
                }
                let bar = expected(d.rating);
                assert!((bar / usual - 1.0).abs() < 0.08, "{usual} from {start}: {bar}");
            }
        }
    }

    #[test]
    fn the_first_rating_comes_after_three_tests() {
        let mut d = Drill { scale: 1, ..Default::default() };
        let add = |d: &mut Drill, r: Run| {
            d.runs.push(r);
            rate(d, false)
        };
        assert_eq!(add(&mut d, timed(160.0, 95.0)), Note::Wait(2));
        assert_eq!(add(&mut d, run(DrillMode::Words, 10, 300.0, 100.0)), Note::Off(Why::Short));
        assert_eq!(add(&mut d, run(DrillMode::Custom, 0, 300.0, 100.0)), Note::Off(Why::Mode));
        assert_eq!(add(&mut d, Run { help: true, ..timed(300.0, 100.0) }), Note::Off(Why::Help));
        assert_eq!(add(&mut d, timed(100.0, 74.0)), Note::Off(Why::Accuracy));
        assert_eq!(add(&mut d, timed(100.0, 95.0)), Note::Wait(1));
        // The middle of 160, 100 and 150: one lucky or unlucky test does not decide.
        assert_eq!(add(&mut d, timed(150.0, 95.0)), Note::First(at(150.0)));
        // From now on every test counts: below the bar takes points, above it adds them.
        let was = d.rating;
        assert!(matches!(add(&mut d, timed(120.0, 100.0)), Note::Moved { now, .. } if now < was));
        let was = d.rating;
        assert!(matches!(add(&mut d, timed(160.0, 100.0)), Note::Moved { now, .. } if now > was));
        assert!(d.top_rating >= d.rating);
        // A sprint of 15 seconds weighs half.
        let was = d.rating;
        add(&mut d, run(DrillMode::Time, 15, 400.0, 100.0));
        assert_eq!(d.rating, (was + 30.0).min(TOP));
    }

    #[test]
    fn harder_texts_expect_less() {
        assert!(ease(DrillMode::Time, 4, true, true, false) < ease(DrillMode::Time, 1, false, false, false));
        assert!(ease(DrillMode::Words, 0, false, false, false) > 1.0);
        assert_eq!(ease(DrillMode::Words, 255, false, false, false), 1.0);
        assert_eq!(ease(DrillMode::Sayings, 0, false, false, true), 0.9);
    }

    /// Saved results of earlier versions keep their rating, their history and their records.
    #[test]
    fn saved_ratings_survive() {
        let old = r#"{"runs":[{"day":1,"mode":"Words","amount":10,"level":0,"ru":true,"help":false,"wpm":65.8,"accuracy":86.2}],"rating":2815.0,"top_rating":2815.0,"rated":12}"#;
        let mut d: Drill = serde_json::from_str(old).unwrap();
        settle(&mut d);
        assert!(d.scale == 1 && (4000.0..5000.0).contains(&d.rating) && d.runs.len() == 1, "{}", d.rating);
        // 1.6.0: not a point changes, and the history stays.
        let new = r#"{"runs":[{"day":2,"mode":"Time","amount":30,"level":0,"ru":true,"help":false,"wpm":150.0,"accuracy":96.0,"seconds":30.0,"dict":1}],"rating":4801.5,"top_rating":5100.0,"scale":1,"rain":37,"wins":2}"#;
        let mut d: Drill = serde_json::from_str(new).unwrap();
        settle(&mut d);
        assert_eq!((d.rating, d.top_rating, d.rain, d.wins, d.runs.len()), (4801.5, 5100.0, 37, 2, 1));
        // Results without a rating get one.
        let mut d = Drill { scale: 1, runs: vec![timed(60.0, 95.0), timed(50.0, 95.0), timed(55.0, 95.0)], ..Default::default() };
        settle(&mut d);
        assert_eq!(d.rating, at(55.0));
        let mut d = Drill::default();
        settle(&mut d);
        assert_eq!((d.rating, d.top_rating), (0.0, 0.0));
    }
}
