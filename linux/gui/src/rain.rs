//! The game of falling words: type a word before it lands. No drawing here.
use crate::typing::{Clock, Dice, Pool};

pub struct Drop {
    pub word: String,
    pub x: f32,
    pub y: f32,
    pub speed: f32,
    pub gift: Gift,
}

/// What a caught word may bring.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gift {
    Nothing,
    /// Everything stands still for a while.
    Freeze,
    /// All other words are caught too.
    Blast,
    Life,
}

impl Gift {
    pub fn icon(self) -> char {
        match self {
            Gift::Freeze => '\u{E9CA}',
            Gift::Blast => '\u{E945}',
            _ => '\u{EB52}',
        }
    }
}

/// Points a wrong key costs.
pub const MISS: u32 = 3;

pub struct Rain {
    pub drops: Vec<Drop>,
    /// The word being typed.
    pub aim: Option<usize>,
    /// Letters typed toward it.
    pub typed: String,
    pub lives: u32,
    pub score: u32,
    pub combo: u32,
    pub caught: u32,
    next: f32,
    /// Words that were just caught: they fade away.
    pub gone: Vec<(String, f32, f32, f32)>,
    pub hurt: f32,
    /// A wrong key: a short shake of the typed letters.
    pub slip: f32,
    /// The letter that fitted no word, shown in red for a moment.
    pub wrong: Option<char>,
    pub seconds: f32,
    pub frozen: f32,
    /// The choice of the person: how fast words fall and how many may land.
    pub haste: f32,
    pub most: u32,
    pub misses: u32,
    /// The person had enough: the next step ends the game and the points count.
    pub stopped: bool,
    /// A slowed program would make the rain slow too: such points are not kept.
    pub clock: Clock,
}

fn same(a: char, b: char) -> bool {
    a == b || matches!((a, b), ('е', 'ё') | ('ё', 'е'))
}
fn begins(word: &str, typed: &str) -> bool {
    let mut w = word.chars();
    typed.chars().all(|t| w.next().is_some_and(|c| same(t, c)))
}

impl Rain {
    pub fn new(speed: u8, lives: u8) -> Rain {
        let most = lives.clamp(1, 5) as u32;
        Rain {
            drops: vec![],
            aim: None,
            typed: String::new(),
            lives: most,
            score: 0,
            combo: 0,
            caught: 0,
            next: 0.0,
            gone: vec![],
            hurt: 0.0,
            slip: 0.0,
            wrong: None,
            seconds: 0.0,
            frozen: 0.0,
            haste: [0.65, 1.0, 1.5][speed.min(2) as usize],
            most,
            misses: 0,
            stopped: false,
            clock: Clock::default(),
        }
    }
    pub fn over(&self) -> bool {
        self.lives == 0
    }
    /// Grows with caught words, slower and slower.
    pub fn level(&self) -> u32 {
        1 + ((self.caught as f32 / 6.0).sqrt() * 2.0) as u32
    }
    /// Words on screen at most.
    pub fn crowd(&self) -> usize {
        (2 + self.level() as usize / 2).min(6)
    }

    /// Places go from 0 to 1, the bottom is 1.
    pub fn step(&mut self, dt: f32, pool: &Pool, dice: &mut Dice) {
        if self.stopped {
            (self.lives, self.aim) = (0, None);
            self.drops.clear();
            self.typed.clear();
        }
        self.gone.iter_mut().for_each(|g| g.3 -= dt * 2.5);
        self.gone.retain(|g| g.3 > 0.0);
        self.hurt = (self.hurt - dt * 2.0).max(0.0);
        self.slip = (self.slip - dt * 4.0).max(0.0);
        if self.over() || pool.is_empty() {
            return;
        }
        self.seconds += dt;
        if self.frozen > 0.0 {
            self.frozen -= dt;
            return;
        }
        let level = self.level().min(14) as f32;
        self.next -= dt;
        if (self.next <= 0.0 && self.drops.len() < self.crowd()) || self.drops.is_empty() {
            self.next = (2.4 - level * 0.1).max(1.0) / self.haste;
            // Words on screen begin with different letters, so the first one tells which is meant.
            let word = (0..40).map(|_| pool.get(dice.below(pool.len()))).find(|w| {
                let first = w.chars().next();
                (3..=11).contains(&w.chars().count()) && self.drops.iter().all(|d| d.word.chars().next() != first)
            });
            if let Some(w) = word {
                let speed = (0.05 + 0.005 * level) * (0.85 + dice.below(30) as f32 / 100.0) * self.haste;
                let gift = match dice.below(100) {
                    0..5 => Gift::Freeze,
                    5..9 => Gift::Blast,
                    9..12 if self.lives < self.most => Gift::Life,
                    _ => Gift::Nothing,
                };
                self.drops.push(Drop { word: w.to_string(), x: dice.below(1000) as f32 / 1000.0, y: 0.0, speed, gift });
            }
        }
        self.drops.iter_mut().for_each(|d| d.y += d.speed * dt);
        while let Some(i) = self.drops.iter().position(|d| d.y >= 1.0) {
            self.remove(i);
            self.lives = self.lives.saturating_sub(1);
            (self.combo, self.hurt) = (0, 1.0);
        }
    }

    fn remove(&mut self, i: usize) -> Drop {
        match self.aim {
            Some(a) if a == i => {
                self.aim = None;
                self.typed.clear();
            }
            Some(a) if a > i => self.aim = Some(a - 1),
            _ => {}
        }
        self.drops.remove(i)
    }

    /// The lowest word that begins with these letters.
    fn find(&self, typed: &str) -> Option<usize> {
        (0..self.drops.len()).filter(|&i| begins(&self.drops[i].word, typed)).max_by(|&a, &b| self.drops[a].y.total_cmp(&self.drops[b].y))
    }

    /// True when a word was caught.
    pub fn key(&mut self, c: char) -> bool {
        if self.over() {
            return false;
        }
        let c = c.to_lowercase().next().unwrap_or(c);
        if c == '\u{8}' || c == '\u{7f}' {
            if c == '\u{7f}' {
                self.typed.clear();
            } else {
                self.typed.pop();
            }
            self.aim = if self.typed.is_empty() { None } else { self.find(&self.typed) };
            return false;
        }
        if !c.is_alphanumeric() {
            return false;
        }
        let longer = format!("{}{c}", self.typed);
        // Keep the word in hand, or move to another that fits what is typed, or begin a new one.
        let hit = self.aim.filter(|&i| begins(&self.drops[i].word, &longer)).map(|i| (i, longer.clone()))
            .or_else(|| self.find(&longer).map(|i| (i, longer.clone())))
            .or_else(|| self.find(&c.to_string()).map(|i| (i, c.to_string())));
        let Some((i, typed)) = hit else {
            self.miss();
            self.wrong = Some(c);
            return false;
        };
        self.wrong = None;
        if typed.chars().count() == 1 && !self.typed.is_empty() {
            // A fresh start throws the letters before away: that was a slip too.
            self.miss();
        }
        (self.aim, self.typed) = (Some(i), typed);
        if self.typed.chars().count() < self.drops[i].word.chars().count() {
            return false;
        }
        let n = self.typed.chars().count();
        let d = self.remove(i);
        self.combo += 1;
        self.caught += 1;
        self.score += self.worth(n, self.times());
        self.gone.push((d.word, d.x, d.y, 1.0));
        match d.gift {
            Gift::Freeze => self.frozen = 4.0,
            Gift::Life => self.lives = (self.lives + 1).min(self.most),
            Gift::Blast => {
                // Points for all, but the level grows by the words typed, not by the blast.
                for d in std::mem::take(&mut self.drops) {
                    self.score += self.worth(d.word.chars().count(), 1);
                    self.gone.push((d.word, d.x, d.y, 1.0));
                }
                self.aim = None;
                self.typed.clear();
            }
            Gift::Nothing => {}
        }
        true
    }

    fn miss(&mut self) {
        self.combo = 0;
        self.misses += 1;
        self.score = self.score.saturating_sub(MISS);
        self.slip = 1.0;
    }

    /// Faster rain is worth more.
    fn worth(&self, letters: usize, times: u32) -> u32 {
        (letters as f32 * times as f32 * self.haste).round() as u32
    }

    /// Words caught in a row multiply the points.
    pub fn times(&self) -> u32 {
        1 + (self.combo / 5).min(4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Pool {
        s.split(' ').collect()
    }
    fn drop(word: &str, gift: Gift, y: f32) -> Drop {
        Drop { word: word.into(), x: 0.5, y, speed: 0.1, gift }
    }

    #[test]
    fn gifts() {
        let mut r = Rain::new(2, 5);
        assert_eq!((r.lives, r.haste), (5, 1.5));
        r.lives = 2;
        r.drops = vec![drop("дом", Gift::Life, 0.5), drop("река", Gift::Nothing, 0.5), drop("лес", Gift::Blast, 0.5), drop("мир", Gift::Freeze, 0.5)];
        "дом".chars().for_each(|c| _ = r.key(c));
        assert_eq!(r.lives, 3);
        "мир".chars().for_each(|c| _ = r.key(c));
        let y = r.drops[0].y;
        r.step(0.1, &words("слово"), &mut Dice(5));
        assert!(r.frozen > 3.0 && r.drops[0].y == y);
        "лес".chars().for_each(|c| _ = r.key(c));
        // The blast catches «река» too, but the level counts only typed words.
        assert!(r.drops.is_empty() && r.caught == 3 && r.aim.is_none());
    }

    #[test]
    fn a_wrong_key_costs() {
        let mut r = Rain::new(1, 3);
        r.drops = vec![drop("кот", Gift::Nothing, 0.5)];
        r.score = 10;
        r.combo = 7;
        assert!(!r.key('ж'));
        assert_eq!((r.score, r.combo, r.misses), (10 - MISS, 0, 1));
    }

    #[test]
    fn another_word_after_a_slip() {
        let mut r = Rain::new(1, 3);
        r.drops = vec![drop("кот", Gift::Nothing, 0.3), drop("сом", Gift::Nothing, 0.5)];
        r.key('к');
        assert_eq!((r.aim, r.typed.as_str()), (Some(0), "к"));
        // «с» does not go on «к», but begins «сом»: no Backspace needed.
        r.key('с');
        assert_eq!((r.aim, r.typed.as_str()), (Some(1), "с"));
        assert!(r.key('о') == false && r.key('м'));
        assert_eq!(r.drops.len(), 1);
    }

    #[test]
    fn the_crowd_grows_slowly() {
        let mut r = Rain::new(1, 3);
        assert_eq!((r.level(), r.crowd()), (1, 2));
        r.caught = 24;
        assert!(r.level() <= 5);
        r.caught = 10_000;
        assert_eq!(r.crowd(), 6);
    }

    #[test]
    fn falls_and_is_caught() {
        let pool = words("мама дом река лес солнце");
        let (mut r, mut dice) = (Rain::new(1, 3), Dice(99));
        r.step(0.01, &pool, &mut dice);
        assert_eq!(r.drops.len(), 1);
        let word = r.drops[0].word.clone();
        let caught = word.chars().map(|c| r.key(c)).filter(|x| *x).count();
        assert_eq!(caught, 1);
        assert!(r.drops.is_empty() && r.score == word.chars().count() as u32);
        for _ in 0..4000 {
            r.step(0.05, &pool, &mut dice);
        }
        assert!(r.over());
        let mut r = Rain::new(1, 3);
        for _ in 0..200 {
            r.step(0.1, &pool, &mut dice);
            let first: std::collections::HashSet<_> = r.drops.iter().map(|d| d.word.chars().next()).collect();
            assert_eq!(first.len(), r.drops.len());
            assert!(r.drops.len() <= r.crowd());
        }
    }

    #[test]
    fn can_be_stopped() {
        let pool = words("мама дом река лес солнце");
        let mut r = Rain::new(1, 3);
        r.step(0.01, &pool, &mut Dice(99));
        r.stopped = true;
        r.step(0.01, &pool, &mut Dice(99));
        assert!(r.over() && r.drops.is_empty());
    }
}
