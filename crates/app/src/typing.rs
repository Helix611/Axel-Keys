//! One typing test, counted the way monkeytype counts it, so that the numbers can be compared with
//! theirs. Every key goes into a log with its time; all results are worked out from that log.
use engine::token::is_ru;

/// Letters a word may grow past its end.
pub const EXTRA: usize = 20;

/// What a wrong letter does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum StopOn {
    #[default]
    Off,
    /// A wrong letter does not go in.
    Letter,
    /// Space does not move on until the word is right.
    Word,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Rules {
    /// Seconds; none for a test on words.
    pub limit: Option<f32>,
    /// More words come as they are typed: no last word.
    pub endless: bool,
    /// Whatever is typed is right: the words are made by typing.
    pub zen: bool,
    /// The first slip ends the test.
    pub strict: bool,
    /// Corrections of the program run: a word is right when its letters are.
    pub helped: bool,
    pub stop: StopOn,
    /// Backspace does nothing.
    pub no_backspace: bool,
    /// `е` is as good as `ё`.
    pub yo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ev {
    /// A character went into a word, or was held back by "stop on a slip".
    Insert { word: usize, right: bool, kept: bool, ch: char },
    Delete { word: usize },
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Chars {
    /// Letters and spaces of words typed right.
    pub word: u32,
    pub all_right: u32,
    pub wrong: u32,
    pub extra: u32,
    pub missed: u32,
}

/// Words to choose from, packed: the whole dictionary is some hundreds of thousands of them and
/// stays for as long as the program runs.
#[derive(Default)]
pub struct Pool {
    text: String,
    ends: Vec<u32>,
}

impl Pool {
    pub fn push(&mut self, w: &str) {
        self.text.push_str(w);
        self.ends.push(self.text.len() as u32);
    }
    pub fn len(&self) -> usize {
        self.ends.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }
    pub fn get(&self, i: usize) -> &str {
        let from = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.text[from..self.ends[i] as usize]
    }
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        (0..self.len()).map(|i| self.get(i))
    }
    pub fn shrink(&mut self) {
        self.text.shrink_to_fit();
        self.ends.shrink_to_fit();
    }
    /// Bytes held.
    #[cfg(test)]
    pub fn size(&self) -> usize {
        self.text.capacity() + self.ends.capacity() * 4
    }
}

impl<S: AsRef<str>> FromIterator<S> for Pool {
    fn from_iter<T: IntoIterator<Item = S>>(words: T) -> Pool {
        let mut p = Pool::default();
        words.into_iter().for_each(|w| p.push(w.as_ref()));
        p
    }
}

/// The program's own clock beside the one of Windows. A tool that slows the program down slows its
/// clock too, and a test typed at leisure comes out as a record; the time of day is left alone.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// Seconds by the program and by Windows, read at one moment.
    pub read: fn() -> (f64, f64),
    last: Option<(f64, f64)>,
    /// Seconds watched by the program's clock, and how many more Windows counted.
    watched: f64,
    ahead: f64,
    /// The biggest single step of `ahead`.
    jump: f64,
}

impl Default for Clock {
    fn default() -> Clock {
        Clock { read: clocks, last: None, watched: 0.0, ahead: 0.0, jump: 0.0 }
    }
}

impl Clock {
    pub fn look(&mut self) {
        let (own, windows) = (self.read)();
        if let Some((a, w)) = self.last {
            let step = windows - w - (own - a);
            self.watched += (own - a).max(0.0);
            self.ahead += step;
            self.jump = self.jump.max(step);
        }
        self.last = Some((own, windows));
    }
    /// The program's clock is behind by more than chance. One jump is forgiven: the time of day is
    /// set by a person or over the network, or the computer slept. A slowed clock falls behind at
    /// every step.
    pub fn slowed(&self) -> bool {
        let wanted = crate::shared::SHARED.get().is_none_or(|s| crate::shared::read(&s.settings).clock_check);
        wanted && self.ahead - self.jump > 0.5 + 0.07 * self.watched
    }
}

fn clocks() -> (f64, f64) {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let t = unsafe { windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime() };
    let windows = ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
    (START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64(), windows)
}

/// Why a result does not count.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Invalid {
    TooShort,
    Idle,
    Speed,
    Accuracy,
    /// The clock of the program fell behind the clock of Windows.
    Clock,
}

#[derive(Clone, Default, Debug)]
pub struct Score {
    pub wpm: f32,
    pub raw: f32,
    pub accuracy: f32,
    pub consistency: f32,
    pub chars: Chars,
    /// Right and wrong key presses.
    pub hits: u32,
    pub misses: u32,
    pub seconds: f32,
    /// Second by second: speed so far, raw speed so far, speed in this second, slips in this second.
    pub wpm_line: Vec<f32>,
    pub raw_line: Vec<f32>,
    pub burst: Vec<f32>,
    pub errors: Vec<u32>,
    /// Where each point stands on the clock, in seconds.
    pub at: Vec<f32>,
    pub invalid: Option<Invalid>,
}

pub struct Test {
    pub words: Vec<String>,
    /// What was typed for each word, with the space that closed it.
    pub input: Vec<String>,
    pub rules: Rules,
    log: Vec<(f64, Ev)>,
    begun: Option<std::time::Instant>,
    pub done: Option<f32>,
    /// Letters of the other alphabet in a row.
    pub alien: u32,
    /// Letters for the statistics of single keys: the letter, whether it was right, milliseconds.
    pub keys: Vec<(char, bool, u32)>,
    last: Option<std::time::Instant>,
    /// Words with a slip, for practice.
    pub missed: Vec<String>,
    pub clock: Clock,
}

pub fn wpm(chars: u32, seconds: f32) -> f32 {
    if seconds <= 0.0 { 0.0 } else { chars as f32 / 5.0 / (seconds / 60.0) }
}

/// monkeytype's "kogasa": 100 for a perfectly even pace.
pub fn consistency(v: &[f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mean = v.iter().sum::<f32>() / v.len() as f32;
    if mean <= 0.0 {
        return 0.0;
    }
    let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt();
    let cv = sd / mean;
    let k = 100.0 * (1.0 - (cv + cv.powi(3) / 3.0 + cv.powi(5) / 5.0).tanh());
    if k.is_nan() { 0.0 } else { round2(k) }
}

pub fn round2(x: f32) -> f32 {
    ((x as f64 + f64::EPSILON) * 100.0).round() as f32 / 100.0
}

/// One word against its target, as monkeytype's `countChars` does.
fn count(input: &[char], target: &[char], partial: bool, out: &mut Chars) {
    let committed = input.last() == Some(&' ');
    let same = input == target;
    let starts = target.starts_with(input);
    let has_space = input.contains(&' ');
    for i in 0..input.len().max(target.len()) {
        match (input.get(i), target.get(i)) {
            (Some(a), Some(b)) if a == b => {
                if *b == ' ' && !same {
                    if committed && i + 1 == input.len() { out.wrong += 1 } else { out.extra += 1 }
                } else {
                    out.all_right += 1;
                }
                if same || partial && starts {
                    out.word += 1;
                }
            }
            (None, _) => {
                if !partial {
                    out.missed += 1
                }
            }
            (Some(a), b) if b.is_none() || b == Some(&' ') && *a != ' ' && !has_space => out.extra += 1,
            _ => out.wrong += 1,
        }
    }
}

impl Test {
    pub fn new(words: Vec<String>, rules: Rules) -> Test {
        Test {
            words,
            input: vec![String::new()],
            rules,
            log: vec![],
            begun: None,
            done: None,
            alien: 0,
            keys: vec![],
            last: None,
            missed: vec![],
            clock: Clock::default(),
        }
    }

    pub fn at(&self) -> usize {
        self.input.len() - 1
    }
    pub fn running(&self) -> bool {
        self.begun.is_some() && self.done.is_none()
    }
    pub fn begun(&self) -> bool {
        self.begun.is_some()
    }
    pub fn seconds(&self, now: std::time::Instant) -> f32 {
        self.done.unwrap_or_else(|| self.begun.map_or(0.0, |b| now.saturating_duration_since(b).as_secs_f32()))
    }
    /// Words finished so far.
    pub fn finished(&self) -> usize {
        self.at() + self.done.is_some_and(|_| !self.input[self.at()].is_empty()) as usize
    }
    /// A word to practise again: it had a slip.
    fn slipped(&mut self, i: usize) {
        if let Some(w) = self.words.get(i)
            && !self.rules.zen
            && !self.missed.contains(w)
        {
            self.missed.push(w.clone());
        }
    }
    /// "Stop on a word" holds the test open until the last word is right too.
    fn held(&self, i: usize) -> bool {
        self.rules.stop == StopOn::Word && !self.good(i)
    }
    fn last_word(&self, i: usize) -> bool {
        !self.rules.endless && !self.rules.zen && i + 1 >= self.words.len()
    }
    /// The word with the space that should close it.
    fn target(&self, i: usize) -> Vec<char> {
        let mut t: Vec<char> = self.words.get(i).map_or(vec![], |w| w.chars().collect());
        if !self.last_word(i) {
            t.push(' ');
        }
        t
    }
    fn fold(&self, c: char) -> char {
        if self.rules.yo {
            match c {
                'ё' => 'е',
                'Ё' => 'Е',
                c => c,
            }
        } else {
            c
        }
    }
    fn same(&self, a: char, b: char) -> bool {
        a == b || self.fold(a) == self.fold(b)
    }
    /// The word is right as typed so far, or as a whole.
    pub fn good(&self, i: usize) -> bool {
        let (t, w) = (self.input.get(i).map_or("", |s| s.trim_end_matches(' ')), self.words.get(i).map_or("", |s| s.as_str()));
        if self.rules.zen {
            return true;
        }
        if self.rules.helped {
            return alike(t, w);
        }
        t.chars().count() == w.chars().count() && t.chars().zip(w.chars()).all(|(a, b)| self.same(a, b))
    }

    fn put(&mut self, at: std::time::Instant, ev: Ev) {
        let ms = self.begun.map_or(0.0, |b| at.saturating_duration_since(b).as_secs_f64() * 1000.0);
        self.log.push((ms, ev));
    }

    /// The clock: a test on time ends by itself.
    pub fn tick(&mut self, now: std::time::Instant) {
        if self.running() {
            self.clock.look();
        }
        if let (true, Some(l)) = (self.running(), self.rules.limit)
            && self.seconds(now) >= l
        {
            self.done = Some(l);
        }
    }

    pub fn key(&mut self, c: char, now: std::time::Instant) {
        self.tick(now);
        if self.done.is_some() {
            return;
        }
        let at = self.at();
        match c {
            '\u{8}' | '\u{7f}' => {
                if self.rules.no_backspace {
                    return;
                }
                let whole = c == '\u{7f}';
                if self.input[at].is_empty() {
                    // Back into the word before, only if it was wrong; with corrections always.
                    if at == 0 || !(self.rules.helped || self.rules.zen || !self.good(at - 1)) {
                        return;
                    }
                    self.input.pop();
                    let w = at - 1;
                    self.input[w].pop();
                    self.put(now, Ev::Delete { word: w });
                    if whole {
                        while self.input[w].pop().is_some() {
                            self.put(now, Ev::Delete { word: w });
                        }
                    }
                } else {
                    let w = at;
                    loop {
                        if self.input[w].pop().is_none() {
                            break;
                        }
                        self.put(now, Ev::Delete { word: w });
                        if !whole {
                            break;
                        }
                    }
                }
                // In zen the words are what was typed: erased letters leave them too.
                if self.rules.zen {
                    let at = self.at();
                    self.words.truncate(at + 1);
                    if let Some(w) = self.words.get_mut(at) {
                        w.clone_from(&self.input[at]);
                    }
                }
            }
            '\r' | '\n' => {
                // Enter closes the last word, or a test without an end.
                if self.begun.is_some() && (self.rules.zen || self.last_word(at) && !self.input[at].is_empty() && !self.held(at)) {
                    self.finish(now);
                }
            }
            ' ' => {
                if self.input[at].is_empty() {
                    return;
                }
                if self.rules.zen {
                    let w = self.input[at].clone();
                    self.words.truncate(at);
                    self.words.push(w);
                }
                let good = self.good(at);
                self.press(' ', ' ', good, now);
                if self.rules.stop == StopOn::Word && !good {
                    // The key is right when a space belongs at this place, as monkeytype counts it.
                    let right = self.target(at).get(self.input[at].chars().count()) == Some(&' ');
                    self.put(now, Ev::Insert { word: at, right, kept: false, ch: ' ' });
                    return;
                }
                if !good {
                    self.slipped(at);
                }
                if self.rules.strict && !good {
                    self.put(now, Ev::Insert { word: at, right: false, kept: false, ch: ' ' });
                    return self.finish(now);
                }
                if self.last_word(at) {
                    // The last word has no space of its own: the press counts, the letter does not.
                    self.put(now, Ev::Insert { word: at, right: false, kept: false, ch: ' ' });
                    return self.finish(now);
                }
                let right = self.target(at).get(self.input[at].chars().count()) == Some(&' ');
                self.input[at].push(' ');
                self.put(now, Ev::Insert { word: at, right, kept: true, ch: ' ' });
                self.input.push(String::new());
                if self.rules.zen {
                    self.words.push(String::new());
                }
            }
            c if !c.is_control() => {
                if self.begun.is_none() {
                    self.begun = Some(now);
                    self.clock.look();
                }
                if self.rules.zen {
                    while self.words.len() <= at {
                        self.words.push(String::new());
                    }
                    self.words[at].push(c);
                }
                let n = self.input[at].chars().count();
                let target = self.target(at);
                let wanted = target.get(n).copied();
                self.alien = match wanted {
                    Some(w) if c.is_alphabetic() && w.is_alphabetic() && is_ru(c) != is_ru(w) => self.alien + 1,
                    _ => 0,
                };
                let right = wanted.is_some_and(|w| w != ' ' && self.same(c, w));
                self.press(wanted.unwrap_or(c), c, right, now);
                if !right {
                    self.slipped(at);
                }
                if n >= self.words[at].chars().count() + EXTRA {
                    return;
                }
                if !right && self.rules.stop == StopOn::Letter {
                    self.put(now, Ev::Insert { word: at, right: false, kept: false, ch: ' ' });
                    return;
                }
                self.input[at].push(c);
                self.put(now, Ev::Insert { word: at, right, kept: true, ch: c });
                // The other layout is no slip of the fingers.
                if self.rules.strict && !right && self.alien == 0 {
                    return self.finish(now);
                }
                if self.last_word(at) {
                    let len = self.input[at].chars().count();
                    let need = self.words[at].chars().count();
                    // As many letters as the word has: the test is over, right or wrong.
                    if len >= need && (!self.rules.helped || self.good(at)) && !self.held(at) {
                        if !self.good(at) {
                            self.slipped(at);
                        }
                        self.finish(now);
                    }
                }
            }
            _ => {}
        }
    }

    fn press(&mut self, wanted: char, _typed: char, right: bool, now: std::time::Instant) {
        let took = self.last.replace(now).map_or(0, |l| now.saturating_duration_since(l).as_millis().min(1500) as u32);
        if wanted.is_alphabetic() {
            // Where «е» counts for «ё», they are one key to learn.
            let wanted = self.fold(wanted.to_lowercase().next().unwrap_or(wanted));
            self.keys.push((wanted, right, took));
        }
    }

    pub fn finish(&mut self, now: std::time::Instant) {
        if self.done.is_none() {
            let mut s = self.seconds(now);
            // As in monkeytype: in zen the pause before the end does not count, if under 7 seconds.
            if self.rules.zen
                && let Some(&(ms, _)) = self.log.last()
                && s - ((ms / 1000.0) as f32) < 7.0
            {
                s = (ms / 1000.0) as f32;
            }
            self.done = Some(if self.rules.limit.is_some() { s } else { round2(s.max(0.01)) });
        }
    }

    /// The words as they stood `ms` after the start.
    fn replay(&self, ms: f64) -> Vec<Vec<char>> {
        let mut words: Vec<Vec<char>> = vec![vec![]];
        for &(t, ev) in &self.log {
            if t > ms {
                break;
            }
            match ev {
                Ev::Insert { word, kept: true, ch, .. } => {
                    while words.len() <= word {
                        words.push(vec![]);
                    }
                    words[word].push(ch);
                }
                Ev::Delete { word } => {
                    words.truncate(word + 1);
                    if let Some(w) = words.get_mut(word) {
                        w.pop();
                    }
                }
                _ => {}
            }
        }
        words
    }

    /// Letters counted over the words typed by then. `partial`: the word in progress counts as far
    /// as it is right.
    fn chars_of(&self, words: &[Vec<char>], partial: bool) -> Chars {
        let mut c = Chars::default();
        let last = words.iter().rposition(|w| !w.is_empty());
        let Some(last) = last else { return c };
        for (i, w) in words.iter().enumerate().take(last + 1) {
            let mut target = self.target(i);
            let mut input = w.clone();
            if self.rules.zen {
                target = input.clone();
            }
            if self.rules.yo {
                target = target.into_iter().map(|c| self.fold(c)).collect();
                input = input.into_iter().map(|c| self.fold(c)).collect();
            }
            if self.rules.helped {
                let t: String = input.iter().collect();
                let wanted: String = target.iter().collect();
                if alike(t.trim_end(), wanted.trim_end()) {
                    input = if t.ends_with(' ') { target.clone() } else { target[..target.len().min(input.len())].to_vec() };
                }
            }
            // A word closed with a space is finished: what it lacks is missed.
            count(&input, &target, partial && i == last && w.last() != Some(&' '), &mut c);
        }
        c
    }

    fn presses(&self) -> (u32, u32) {
        self.log.iter().fold((0, 0), |(h, m), (_, e)| match e {
            Ev::Insert { right: true, .. } => (h + 1, m),
            Ev::Insert { right: false, .. } => (h, m + 1),
            _ => (h, m),
        })
    }

    pub fn score(&self, now: std::time::Instant) -> Score {
        let seconds = self.seconds(now);
        let partial = self.rules.limit.is_some() || self.rules.endless;
        let words: Vec<Vec<char>> = self.input.iter().map(|w| w.chars().collect()).collect();
        let chars = self.chars_of(&words, partial);
        let (hits, misses) = self.presses();
        let mut s = Score {
            wpm: round2(wpm(chars.word, seconds)),
            raw: round2(wpm(chars.all_right + chars.wrong + chars.extra, seconds)),
            accuracy: round2(100.0 * hits as f32 / (hits + misses).max(1) as f32),
            chars,
            hits,
            misses,
            seconds,
            ..Default::default()
        };
        if self.rules.helped {
            let c = &s.chars;
            s.accuracy = round2(100.0 * c.all_right as f32 / (c.all_right + c.wrong + c.extra + c.missed).max(1) as f32);
        }
        // Seconds: every whole one, and the rest of a test without a clock if it is half a second.
        let whole = seconds.floor() as usize;
        let mut edges: Vec<f32> = (1..=whole).map(|k| k as f32).collect();
        if self.rules.limit.is_none() && seconds - whole as f32 >= 0.5 {
            edges.push(seconds);
        }
        let mut before = 0.0;
        for &t in &edges {
            let w = self.replay(t as f64 * 1000.0);
            let c = self.chars_of(&w, true);
            s.wpm_line.push(wpm(c.word, t).round());
            s.raw_line.push(wpm(c.all_right + c.wrong + c.extra, t).round());
            let (mut n, mut slips) = (0, 0);
            for &(ms, ev) in &self.log {
                if (ms > before as f64 * 1000.0 && ms <= t as f64 * 1000.0 || before == 0.0 && ms == 0.0)
                    && let Ev::Insert { right, .. } = ev
                {
                    n += 1;
                    slips += !right as u32;
                }
            }
            s.burst.push(wpm(n, t - before).round());
            s.errors.push(slips);
            s.at.push(t);
            before = t;
        }
        s.consistency = consistency(&s.burst);
        s.invalid = self.invalid(&s);
        s
    }

    fn invalid(&self, s: &Score) -> Option<Invalid> {
        if self.clock.slowed() {
            return Some(Invalid::Clock);
        }
        let typed = self.input.iter().filter(|w| !w.is_empty()).count();
        let short = s.seconds < 1.0
            || self.rules.limit.is_some_and(|l| l < 15.0)
            || (self.rules.zen || self.rules.endless && self.rules.limit.is_none()) && s.seconds < 15.0
            || self.rules.limit.is_none() && !self.rules.endless && !self.rules.zen && self.words.len() < 10 && typed < 10;
        let tail = s.burst.len().min(5);
        let idle = tail > 0 && s.burst[s.burst.len() - tail..].iter().all(|v| *v == 0.0);
        let words10 = self.rules.limit.is_none() && self.words.len() <= 10;
        let fast = if words10 { 420.0 } else { 350.0 };
        if short {
            Some(Invalid::TooShort)
        } else if idle {
            Some(Invalid::Idle)
        } else if s.wpm > fast || s.raw > fast {
            Some(Invalid::Speed)
        } else if s.accuracy < 75.0 {
            Some(Invalid::Accuracy)
        } else {
            None
        }
    }

    /// The next letter to type, for the keyboard on screen.
    pub fn next_letter(&self) -> char {
        let at = self.at();
        let n = self.input[at].chars().count();
        self.target(at).get(n).map_or(' ', |c| c.to_lowercase().next().unwrap_or(*c))
    }
}

thread_local! {
    /// When each typed character came, by the clock of the message, not of the frame that read it.
    static STAMPS: std::cell::RefCell<std::collections::VecDeque<(char, std::time::Instant)>> = Default::default();
}

/// Called for every `WM_CHAR`: the time Windows says the key came.
pub fn stamp(c: char) {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::WindowsAndMessaging::GetMessageTime;
    let age = unsafe { GetTickCount().wrapping_sub(GetMessageTime() as u32) };
    let now = std::time::Instant::now();
    // Older than a second or from the future: a clock we cannot trust, take the time it arrived.
    let at = if age < 1000 { now - std::time::Duration::from_millis(age as u64) } else { now };
    STAMPS.with(|s| {
        let mut s = s.borrow_mut();
        let at = s.back().map_or(at, |b| at.max(b.1));
        if s.len() > 256 {
            s.pop_front();
        }
        s.push_back((c, at));
    });
}

/// The time of this character, if it was stamped; earlier stamps of other characters are dropped.
/// So are stamps of letters typed long before `now`: those went to another page or field, and the
/// clock of a test must not start by them.
pub fn when(c: char, now: std::time::Instant) -> Option<std::time::Instant> {
    STAMPS.with(|s| {
        let mut s = s.borrow_mut();
        while let Some((k, t)) = s.pop_front() {
            if k == c && now.saturating_duration_since(t) < std::time::Duration::from_secs(2) {
                return Some(t);
            }
        }
        None
    })
}

/// Cheap random numbers for picking words.
pub struct Dice(pub u64);
impl Dice {
    pub fn new() -> Dice {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        Dice(t | 1)
    }
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

/// With corrections on, the program decides about capitals and signs, so only letters count.
pub fn alike(typed: &str, wanted: &str) -> bool {
    let bare = |w: &str| engine::token::fold(w.trim_matches(|c: char| !c.is_alphanumeric()));
    typed == wanted || bare(typed) == bare(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn words(s: &str) -> Vec<String> {
        s.split(' ').map(str::to_string).collect()
    }
    fn typed(t: &mut Test, s: &str, start: Instant, ms: u64) -> Instant {
        let mut now = start;
        for c in s.chars() {
            t.key(c, now);
            now += Duration::from_millis(ms);
        }
        now
    }
    fn chars(input: &str, target: &str, partial: bool) -> (u32, u32, u32, u32, u32) {
        let mut c = Chars::default();
        count(&input.chars().collect::<Vec<_>>(), &target.chars().collect::<Vec<_>>(), partial, &mut c);
        (c.all_right, c.word, c.wrong, c.extra, c.missed)
    }

    #[test]
    fn counted_like_monkeytype() {
        // allCorrect / correctWord / incorrect / extra / missed, checked against their countChars.
        assert_eq!(chars("hello ", "hello ", false), (6, 6, 0, 0, 0));
        assert_eq!(chars("he ", "hello ", false), (2, 0, 1, 0, 3));
        assert_eq!(chars("hallo ", "hello ", false), (4, 0, 2, 0, 0));
        assert_eq!(chars("hellox ", "hello ", false), (5, 0, 1, 1, 0));
        assert_eq!(chars("hellox", "hello ", true), (5, 0, 0, 1, 0));
        assert_eq!(chars("hel", "hello ", true), (3, 3, 0, 0, 0));
        assert_eq!(chars("hex", "hello ", true), (2, 0, 1, 0, 0));
    }

    #[test]
    fn kogasa() {
        assert_eq!(consistency(&[60.0, 60.0, 60.0]), 100.0);
        let c = consistency(&[40.0, 80.0]);
        // cv = 1/3
        let cv: f32 = 1.0 / 3.0;
        assert!((c - 100.0 * (1.0 - (cv + cv.powi(3) / 3.0 + cv.powi(5) / 5.0).tanh())).abs() < 0.01);
        assert_eq!(consistency(&[]), 0.0);
    }

    #[test]
    fn a_clean_test_on_words() {
        let mut t = Test::new(words("ещё один тест"), Rules::default());
        let start = Instant::now();
        // The last word ends the test with its last letter, without a space.
        typed(&mut t, "ещё один тест", start, 100);
        let done = t.done.unwrap();
        assert!((done - 1.2).abs() < 0.011, "{done}");
        let s = t.score(start);
        assert_eq!((s.chars.word, s.chars.wrong, s.chars.extra, s.chars.missed, s.accuracy), (13, 0, 0, 0, 100.0));
        assert!((s.wpm - wpm(13, 1.2)).abs() < 0.5, "{}", s.wpm);
        assert_eq!(s.wpm, s.raw);
        assert_eq!(t.finished(), 3);
    }

    #[test]
    fn the_last_word_ends_even_with_a_slip() {
        let mut t = Test::new(words("мама мыла раму"), Rules::default());
        let now = typed(&mut t, "мама мыла раиу", Instant::now(), 50);
        assert!(t.done.is_some());
        assert!(t.score(now).accuracy < 100.0);
        assert_eq!(t.missed, ["раму"]);
        // Enter ends it too.
        let mut t = Test::new(words("мама мыла раму"), Rules::default());
        let now = typed(&mut t, "мама мыла ра", Instant::now(), 50);
        assert!(t.done.is_none());
        typed(&mut t, "\r", now, 50);
        assert!(t.done.is_some());
    }

    #[test]
    fn going_back_only_into_wrong_words() {
        let mut t = Test::new(words("мама мыла раму"), Rules::default());
        let start = Instant::now();
        let now = typed(&mut t, "мамма мы ", start, 50);
        assert_eq!(t.input, ["мамма ", "мы ", ""]);
        let now = typed(&mut t, "\u{8}ла ", now, 50);
        assert_eq!(t.input, ["мамма ", "мыла ", ""]);
        typed(&mut t, "\u{8}\u{8}", now, 50);
        assert_eq!(t.input.len(), 3);
        let s = t.score(now);
        // мамма: 4 right, м extra-ish wrong, space; мыла right.
        assert_eq!(s.chars.word, 5);
    }

    #[test]
    fn time_runs_out() {
        let mut t = Test::new(words("а б в г д е ж з и к"), Rules { limit: Some(2.0), endless: true, ..Default::default() });
        let start = Instant::now();
        typed(&mut t, "а б ", start, 100);
        t.tick(start + Duration::from_millis(1500));
        assert!(t.running());
        t.key('в', start + Duration::from_millis(2500));
        assert_eq!(t.done, Some(2.0));
        let s = t.score(start);
        assert_eq!(s.burst.len(), 2);
        assert_eq!(s.invalid, Some(Invalid::TooShort));
    }

    #[test]
    fn per_second_lines() {
        let mut t = Test::new(words("раз два три четыре пять шесть семь восемь девять десять"), Rules { limit: Some(15.0), endless: true, ..Default::default() });
        let start = Instant::now();
        // 10 characters a second, so 120 wpm in every second.
        let now = typed(&mut t, "раз два три четыре пять шесть семь восемь девять десять", start, 100);
        t.tick(start + Duration::from_secs(16));
        let s = t.score(now);
        assert_eq!(s.at.len(), 15);
        assert!(s.burst[..5].iter().all(|v| (*v - 120.0).abs() <= 12.0), "{:?}", s.burst);
        assert_eq!(s.invalid, Some(Invalid::Idle));
        assert!(s.wpm_line[3] > 100.0 && s.raw_line[3] > 100.0);
    }

    #[test]
    fn stop_on_a_letter_keeps_it_out() {
        let mut t = Test::new(words("дом кот"), Rules { stop: StopOn::Letter, ..Default::default() });
        let now = typed(&mut t, "дмо", Instant::now(), 50);
        assert_eq!(t.input[0], "до");
        let s = t.score(now);
        assert_eq!((s.hits, s.misses), (2, 1));
    }

    #[test]
    fn stop_on_a_word_holds_the_space() {
        let mut t = Test::new(words("дом кот"), Rules { stop: StopOn::Word, ..Default::default() });
        typed(&mut t, "дос ", Instant::now(), 50);
        assert_eq!(t.input, ["дос"]);
    }

    #[test]
    fn no_backspace() {
        let mut t = Test::new(words("дом кот"), Rules { no_backspace: true, ..Default::default() });
        typed(&mut t, "дос\u{8}", Instant::now(), 50);
        assert_eq!(t.input[0], "дос");
    }

    #[test]
    fn yo_is_e() {
        let mut t = Test::new(words("ёж и всё"), Rules { yo: true, ..Default::default() });
        let now = typed(&mut t, "еж и все", Instant::now(), 50);
        assert_eq!(t.score(now).accuracy, 100.0);
        let mut t = Test::new(words("ёж и всё"), Rules::default());
        let now = typed(&mut t, "еж и все", Instant::now(), 50);
        assert!(t.score(now).accuracy < 100.0);
    }

    #[test]
    fn the_first_slip_ends_a_clean_run() {
        let mut t = Test::new(words("мама мыла раму"), Rules { strict: true, ..Default::default() });
        let now = typed(&mut t, "мама м", Instant::now(), 50);
        assert!(t.running());
        typed(&mut t, "а", now, 50);
        assert!(t.done.is_some());
        assert_eq!(t.at(), 1);
        let mut t = Test::new(words("мама мыла"), Rules { strict: true, ..Default::default() });
        typed(&mut t, "мам ", now, 50);
        assert!(t.done.is_some());
    }

    #[test]
    fn a_closed_word_counts_what_it_lacks() {
        let rules = Rules { limit: Some(15.0), endless: true, ..Default::default() };
        let mut t = Test::new(words("привет мир"), rules);
        let start = Instant::now();
        typed(&mut t, "пр ", start, 100);
        t.tick(start + Duration::from_secs(16));
        assert_eq!(t.score(start).chars.missed, 4);
        // The word still being typed misses nothing.
        let mut t = Test::new(words("привет мир"), rules);
        typed(&mut t, "пр", start, 100);
        t.tick(start + Duration::from_secs(16));
        assert_eq!(t.score(start).chars.missed, 0);
    }

    #[test]
    fn the_pause_before_the_end_of_zen_does_not_count() {
        let start = Instant::now();
        for (pause, seconds) in [(3, 1.0), (9, 10.0)] {
            let mut t = Test::new(vec![], Rules { zen: true, ..Default::default() });
            typed(&mut t, "что-то", start, 200);
            t.key('\r', start + Duration::from_secs(1 + pause));
            assert_eq!(t.done, Some(seconds), "pause {pause}");
        }
    }

    #[test]
    fn zen_counts_everything() {
        let mut t = Test::new(vec![], Rules { zen: true, ..Default::default() });
        let now = typed(&mut t, "что угодно здесь\r", Instant::now(), 100);
        assert!(t.done.is_some());
        let s = t.score(now);
        assert_eq!(s.accuracy, 100.0);
        assert!(s.wpm > 0.0 && s.chars.wrong == 0);
    }

    #[test]
    fn zen_forgets_what_was_erased() {
        let mut t = Test::new(vec![], Rules { zen: true, ..Default::default() });
        let now = typed(&mut t, "кот\u{8}м", Instant::now(), 50);
        assert_eq!(t.words, ["ком"]);
        // Back into the word before.
        typed(&mut t, " а\u{8}\u{8}\u{8}", now, 50);
        assert_eq!((t.input.clone(), t.words.clone()), (vec!["ко".to_string()], vec!["ко".to_string()]));
    }

    #[test]
    fn corrected_words_count_with_help() {
        let mut t = Test::new(words("привет мир"), Rules { helped: true, ..Default::default() });
        let now = Instant::now();
        typed(&mut t, "превет\u{8}\u{8}\u{8}\u{8}ивет Мир", now, 20);
        let s = t.score(now + Duration::from_secs(1));
        assert!(t.done.is_some() && s.accuracy == 100.0, "{s:?}");
    }

    #[test]
    fn stop_on_a_word_holds_the_last_word_too() {
        let mut t = Test::new(words("дом кот"), Rules { stop: StopOn::Word, ..Default::default() });
        let now = typed(&mut t, "дом кит \r", Instant::now(), 50);
        assert!(t.done.is_none());
        typed(&mut t, "\u{8}\u{8}от", now, 50);
        assert!(t.done.is_some());
        assert_eq!(t.missed, ["кот"]);
    }

    #[test]
    fn words_with_a_slip_are_kept_for_practice() {
        // Held back or mended, the word had a slip.
        for stop in [StopOn::Off, StopOn::Letter] {
            let mut t = Test::new(words("дом кот"), Rules { stop, ..Default::default() });
            typed(&mut t, "дп\u{8}ом кот", Instant::now(), 50);
            assert_eq!(t.missed, ["дом"], "{stop:?}");
        }
    }

    #[test]
    fn an_old_stamp_does_not_start_the_clock() {
        let now = Instant::now();
        STAMPS.with(|s| s.borrow_mut().extend([('а', now - Duration::from_secs(90)), ('а', now - Duration::from_millis(20))]));
        assert_eq!(when('а', now), Some(now - Duration::from_millis(20)));
        STAMPS.with(|s| s.borrow_mut().push_back(('б', now - Duration::from_secs(90))));
        assert_eq!(when('б', now), None);
    }

    /// Clocks that the test sets itself: seconds by the program and by Windows.
    fn clock_over(steps: impl Iterator<Item = (f64, f64)>) -> bool {
        let mut c = Clock::default();
        let (mut own, mut windows) = (0.0, 1000.0);
        for (a, w) in std::iter::once((0.0, 0.0)).chain(steps) {
            (own, windows) = (own + a, windows + w);
            thread_local!(static NOW: std::cell::Cell<(f64, f64)> = const { std::cell::Cell::new((0.0, 0.0)) });
            NOW.set((own, windows));
            c.read = || NOW.get();
            c.look();
        }
        c.slowed()
    }

    #[test]
    fn a_slowed_clock_is_noticed() {
        let steps = |own: f64, windows: f64, n: usize| std::iter::repeat_n((own, windows), n);
        // A frame every 16 ms for 30 s, the program at half speed, at 0.85 and at full speed.
        assert!(clock_over(steps(0.008, 0.016, 1875)));
        assert!(clock_over(steps(0.0136, 0.016, 1875)));
        assert!(!clock_over(steps(0.016, 0.016, 1875)));
        // The two clocks of one computer are never quite equal.
        assert!(!clock_over(steps(0.016, 0.01604, 7500)));
        // Frames that come late move both clocks.
        assert!(!clock_over(steps(0.016, 0.016, 100).chain(steps(5.0, 5.0, 1)).chain(steps(0.016, 0.016, 100))));
        // The time of day is set an hour ahead or back, or the computer slept: one jump.
        for jump in [3600.0, -3600.0, 2.0] {
            assert!(!clock_over(steps(0.016, 0.016, 100).chain(steps(0.016, jump, 1)).chain(steps(0.016, 0.016, 1000))), "{jump}");
        }
        // Slowed for a part of the test only.
        assert!(clock_over(steps(0.016, 0.016, 900).chain(steps(0.008, 0.016, 600))));
    }

    #[test]
    fn a_test_with_a_slowed_clock_does_not_count() {
        thread_local!(static WINDOWS: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) });
        for (speed, invalid) in [(1.0, None), (0.5, Some(Invalid::Clock))] {
            let mut t = Test::new(words("раз два три четыре пять шесть семь восемь девять десять"), Rules::default());
            // Every look finds 100 ms gone by the program's clock and more by the one of Windows.
            thread_local!(static STEP: std::cell::Cell<(f64, f64)> = const { std::cell::Cell::new((0.0, 1.0)) });
            STEP.set((0.0, speed));
            WINDOWS.set(0.0);
            t.clock.read = || {
                let (own, speed) = STEP.get();
                STEP.set((own + 0.1, speed));
                WINDOWS.set(WINDOWS.get() + 0.1 / speed);
                (own, WINDOWS.get())
            };
            let now = typed(&mut t, "раз два три четыре пять шесть семь восемь девять десять", Instant::now(), 100);
            assert!(t.done.is_some());
            assert_eq!(t.score(now).invalid, invalid, "{speed}");
        }
    }

    #[test]
    fn packed_words() {
        let p: Pool = ["кот", "a", "ёж"].into_iter().collect();
        assert_eq!((p.len(), p.get(0), p.get(1), p.get(2)), (3, "кот", "a", "ёж"));
        assert_eq!(p.iter().collect::<Vec<_>>(), ["кот", "a", "ёж"]);
        assert!(Pool::default().is_empty());
    }

    #[test]
    fn the_other_layout_is_noticed() {
        let mut t = Test::new(words("привет мир"), Rules::default());
        typed(&mut t, "ghb", Instant::now(), 10);
        assert_eq!(t.alien, 3);
    }
}
