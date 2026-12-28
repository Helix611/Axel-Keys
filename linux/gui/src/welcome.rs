//! The first questions: a small window over the main page. Every one can be passed over, and all of
//! it is in the settings afterwards.
use super::words::{self, Drafts};
use super::*;

pub enum Step {
    Stay,
    Minimize,
    Done,
}

#[derive(Default)]
pub struct Welcome {
    step: usize,
    /// The settings as they were when the current question came up.
    before: Option<Settings>,
    /// 1 forward, -1 back: the side a new question comes from.
    way: f32,
}

const LAST: usize = 6;

/// Heading and explanation of every step.
fn heading(step: usize) -> (&'static str, &'static str) {
    match step {
        0 => (
            tr("Давайте настроим под вас", "Let's set it up for you"),
            tr(
                "Пять коротких вопросов, меньше минуты. Любой можно пропустить, а потом всё поменять в настройках.",
                "Five short questions, under a minute. Skip any of them; everything can be changed later.",
            ),
        ),
        1 => (
            tr("Как смело исправлять?", "How boldly to correct?"),
            tr("Чем смелее, тем больше слов программа исправит сама.", "The bolder, the more words are corrected."),
        ),
        2 => (
            tr("Как оформлять текст?", "How should the text look?"),
            tr("Включите то, что обычно делаете сами.", "Turn on what you usually do by hand."),
        ),
        3 => (
            tr("Проверять фразы целиком?", "Check whole phrases?"),
            tr("Программа смотрит на соседние слова и правит, когда уверена.", "The words around are taken into account."),
        ),
        4 => (
            tr("Есть свои словечки?", "Any words of your own?"),
            tr("Имена, ники, сленг. Программа не будет их трогать.", "Names, nicknames, slang. They will be left alone."),
        ),
        5 => (
            tr("Писать короче?", "Type less?"),
            tr("Наберите сокращение и пробел, слово допишется само.", "Type a shortcut and a space for the whole word."),
        ),
        _ => (
            tr("Готово", "All set"),
            tr(
                "Кнопка «Печатать» включит исправления в других программах. Не понравилась замена: дважды нажмите Shift, и слово вернётся.",
                "Start typing turns corrections on in other programs. If a change is wrong, press Shift twice to get your word back.",
            ),
        ),
    }
}

impl Welcome {
    fn go(&mut self, ui: &mut Ui, to: usize) {
        self.way = if to > self.step { 1.0 } else { -1.0 };
        self.step = to;
        self.before = None;
        ui.set_spring(id(("welcome step", to)), 0.0);
    }

    pub(super) fn show(&mut self, ui: &mut Ui, set: &mut Settings, d: &mut Drafts) -> Step {
        let before = self.before.get_or_insert_with(|| set.clone()).clone();
        ui.lifted = true;
        ui.clip = rect(-50.0, -50.0, ui.w + 100.0, ui.h + 100.0);
        let k = ui.spring_from(id("welcome"), 1.0, 150.0, 0.0);
        ui.alpha = k.clamp(0.0, 1.0);
        // The page behind steps back.
        let shade = ui.paper(0.45);
        ui.fill(L::Pane, rect(0.0, 0.0, ui.w, ui.h), 0.0, shade);
        let (w, h) = (620.0f32.min(ui.w - 40.0), 480.0);
        let r = rect((ui.w - w) / 2.0, (ui.h - h) / 2.0 + (1.0 - k) * 40.0, w, h);
        let t = ui.paper(0.72);
        ui.glass(L::Pane, r, 32.0, 40.0, 0.95, t, 1.0, 40.0);

        let mut out = Step::Stay;
        let close = ui.round(id("welcome close"), r.right() - 34.0, r.y + 34.0, '\u{E8BB}', 32.0);
        if close || ui.e.escape && !d.leave() {
            out = Step::Done;
        }
        // The minimize button of the window stays usable.
        if ui.press(id("welcome minimize"), rect(ui.w - 90.0, 6.0, 38.0, 32.0)).1 {
            out = Step::Minimize;
        }
        // Where we are: the current dot stretches.
        for i in 0..=LAST {
            let on = ui.spring(id(("welcome dot", i)), if i == self.step { 1.0 } else { 0.0 }, SOFT).clamp(0.0, 1.1);
            let from = r.x + 34.0 + i as f32 * 14.0 + if i > self.step { 16.0 } else { 0.0 };
            let x = ui.spring(id(("welcome dot x", i)), from, SOFT);
            let c = if i <= self.step { ui.accent(0.85) } else { ui.ink(0.25) };
            ui.fill(L::Ink, rect(x, r.y + 31.0, 6.0 + 16.0 * on, 6.0), 3.0, c);
        }

        let s = ui.spring_from(id(("welcome step", self.step)), 1.0, 190.0, 0.0);
        let whole = ui.alpha;
        ui.alpha = whole * s.clamp(0.0, 1.0);
        let x = r.x + 34.0 + (1.0 - s) * 46.0 * self.way;
        let (name, about) = heading(self.step);
        ui.text(L::Ink, name, x, r.y + 88.0, 27.0, 660.0, 1.0);
        let used = ui.paragraph(about, x, r.y + 116.0, r.w - 68.0, 14.0, 450.0, 0.76);
        let mut c = Col { x: x - 18.0, y: r.y + 112.0 + used, w: r.w - 32.0, k: 1.0, cards: 0 };
        let faded = ui.alpha;
        // Rows without a sheet of their own: they lie on the window.
        let mut k = Card::new(ui, &mut c);
        ui.alpha = faded;
        let room = rect(x, k.y, r.w - 68.0, r.bottom() - 84.0 - k.y);
        self.question(ui, set, d, &mut k, room);
        ui.alpha = whole;

        // Buttons.
        let y = r.bottom() - 44.0;
        let next = match self.step {
            0 => tr("Начать", "Start"),
            LAST => tr("Печатать", "Start typing"),
            _ => tr("Дальше", "Next"),
        };
        let w = ui.button_width(next);
        let forward = ui.button(id("welcome next"), r.right() - 34.0 - w, y, next, true);
        let middle = 1..LAST;
        let skip = middle.contains(&self.step) && {
            let skip = tr("Пропустить", "Skip");
            let sw = ui.button_width(skip);
            ui.button(id("welcome skip"), r.right() - 44.0 - w - sw, y, skip, false)
        };
        let back = if self.step == 0 { tr("Не сейчас", "Not now") } else { tr("Назад", "Back") };
        let back = ui.button(id("welcome back"), r.x + 34.0, y, back, false);
        if skip {
            // As if the question had never been asked.
            *set = before;
            *d = Default::default();
        }
        if forward || skip {
            d.leave();
            if self.step == LAST {
                // What the last screen promises: corrections everywhere.
                crate::ipc::action(crate::host::ENABLE);
                out = Step::Done;
            } else {
                self.go(ui, self.step + 1);
            }
        } else if back {
            d.leave();
            if self.step == 0 {
                out = Step::Done;
            } else {
                self.go(ui, self.step - 1);
            }
        }
        ui.lifted = false;
        ui.alpha = 1.0;
        out
    }

    /// What the current step asks. `r` is the room for it.
    fn question(&self, ui: &mut Ui, set: &mut Settings, d: &mut Drafts, k: &mut Card, r: Rect) {
        match self.step {
            0 => hello(ui, rect(r.x, r.y + 10.0, r.w, 160.0)),
            1 => {
                let b = &mut set.options.boldness;
                let now = if *b < 0.12 {
                    0
                } else if *b < 0.4 {
                    1
                } else {
                    2
                };
                let ways = [
                    (tr("Бережно", "Careful"), tr("Только явные опечатки", "Clear typos only"), 0.05),
                    (tr("Баланс", "Balanced"), tr("Подходит почти всем", "Right for most people"), 0.25),
                    (tr("Смело", "Bold"), tr("Чаще придётся отменять", "You will undo more often"), 0.6),
                ];
                let w = (r.w - 24.0) / 3.0;
                for (i, (name, about, v)) in ways.into_iter().enumerate() {
                    let at = rect(r.x + i as f32 * (w + 12.0), r.y + 18.0, w, 118.0);
                    if tile(ui, i, at, name, about, now == i) {
                        *b = v;
                    }
                }
            }
            2 => {
                let o = &mut set.options;
                k.toggle(
                    ui,
                    tr("Писать с большой буквы", "Start with a capital"),
                    tr("В начале предложения и после точки", "At the start of a sentence"),
                    &mut o.capitals,
                );
                k.toggle(
                    ui,
                    tr("Ставить ё", "Use ё"),
                    tr("еще → ещё, зеленый → зелёный", "In Russian text: еще → ещё"),
                    &mut o.yo,
                );
                k.choice(
                    ui,
                    tr("Два пробела подряд", "Two spaces in a row"),
                    "",
                    &[tr("Один пробел", "One space"), tr("Точка", "Full stop"), tr("Оставить", "Keep")],
                    &[Spaces::One, Spaces::Stop, Spaces::Keep],
                    &mut set.spaces,
                );
            }
            3 => {
                let o = &mut set.options;
                k.toggle(
                    ui,
                    tr("Ставить запятые", "Put commas"),
                    tr("Перед но, а, что, если, потому что", "In Russian text, where they are certain"),
                    &mut o.commas,
                );
                k.toggle(
                    ui,
                    tr("Править окончания", "Correct endings"),
                    tr("он приехала → он приехал", "In Russian text: он приехала → он приехал"),
                    &mut o.grammar,
                );
                k.toggle(
                    ui,
                    tr("Показывать подсказки", "Show suggestions"),
                    tr("Окончание слова возле курсора, принять клавишей Tab", "The rest of the word, Tab takes it"),
                    &mut set.suggest,
                );
            }
            4 => {
                k.y += 12.0;
                inside(ui, r, |ui| words::own(ui, k, set, d));
            }
            5 => {
                words::ready(ui, k, set);
                k.y += 10.0;
                inside(ui, r, |ui| words::short(ui, k, set, d));
            }
            _ => {
                let note = tr("Новости и новые версии", "News and new versions");
                ui.text(L::Ink, note, r.x, r.y + 34.0, 13.5, 500.0, 0.76);
                if telegram(ui, rect(r.x, r.y + 50.0, 206.0, 44.0)) {
                    setup::open_channel();
                }
            }
        }
    }
}

/// Long lists of words stay inside the window.
fn inside(ui: &mut Ui, r: Rect, f: impl FnOnce(&mut Ui)) {
    let clip = std::mem::replace(&mut ui.clip, rect(r.x - 30.0, r.y, r.w + 60.0, r.h));
    f(ui);
    ui.clip = clip;
}

fn tile(ui: &mut Ui, i: usize, r: Rect, name: &str, about: &str, on: bool) -> bool {
    let key = id(("welcome tile", i));
    let (held, click) = ui.press(key, r);
    let k = ui.spring(key, if on { 1.0 } else { 0.0 }, SOFT);
    let o = ui.spring(key ^ 2, if ui.hover(r) { 1.0 } else { 0.0 }, SOFT).clamp(0.0, 1.0);
    let p = ui.spring(key ^ 4, if held { 1.0 } else { 0.0 }, QUICK);
    let b = r.grow(1.5 * o + 1.5 * k - 3.0 * p);
    let m = k.clamp(0.0, 1.0);
    let c = ui.ink(0.07 + 0.04 * o);
    ui.fill(L::Ink, b, 22.0, c);
    // The chosen tile wears the highlight colour, like every other choice in the window.
    let c = ui.accent(m);
    ui.fill(L::Ink, b, 22.0, c);
    let (i, p) = (ui.ink(1.0), ui.on_accent(1.0));
    let col: [f32; 4] = std::array::from_fn(|n| i[n] * (1.0 - m) + p[n] * m);
    ui.text_c(L::Ink, name, r.x + 18.0, r.y + 38.0, 17.0, 640.0, col);
    let dim = [col[0], col[1], col[2], 0.76 + 0.18 * m];
    for (n, line) in ui.wrap(about, r.w - 34.0, 12.8, 450.0).iter().enumerate() {
        ui.text_c(L::Ink, line, r.x + 18.0, r.y + 64.0 + n as f32 * 18.0, 12.8, 450.0, dim);
    }
    if m > 0.1 {
        ui.icon(L::Ink, '\u{E73E}', r.right() - 24.0, r.y + 26.0, 13.0, [p[0], p[1], p[2], m]);
    }
    click && !on
}

/// A line that types itself with slips and gets mended, over and over.
fn hello(ui: &mut Ui, r: Rect) {
    let c = ui.ink(0.07);
    ui.fill(L::Ink, r, 22.0, c);
    let words: &[(&str, &str)] = if crate::is_ru() {
        &[("Превет,", "Привет,"), ("я", "я"), ("ужэ", "уже"), ("печтаю", "печатаю"), ("быстреее", "быстрее")]
    } else {
        &[("Helo,", "Hello,"), ("I", "I"), ("am", "am"), ("typng", "typing"), ("fastr", "faster")]
    };
    const KEY: f32 = 0.085;
    let total: f32 = words.iter().map(|w| w.0.chars().count() as f32 + 1.0).sum::<f32>() * KEY + 2.4;
    let mut left = if ui.eco { total } else { ui.time % total };
    ui.moving |= !ui.eco;
    let size = 25.0;
    let gap = 7.0;
    let all: f32 = words.iter().map(|w| ui.width(w.1, size, 520.0) + gap).sum();
    let mut x = r.x + (r.w - all) / 2.0;
    let base = r.y + r.h / 2.0 + 8.0;
    for (typed, right) in words {
        let time = (typed.chars().count() as f32 + 1.0) * KEY;
        if left < time {
            let part: String = typed.chars().take((left / KEY) as usize).collect();
            x += ui.text(L::Ink, &part, x, base, size, 520.0, 0.75);
            break;
        }
        // Just mended words glow for a moment.
        left -= time;
        let w = ui.width(right, size, 520.0);
        if typed != right {
            let c = ui.ink(0.35 * (1.0 - left / 0.7).clamp(0.0, 1.0));
            ui.glow(L::Ink, rect(x, base - 20.0, w, 24.0), 12.0, 16.0, c);
        }
        ui.text(L::Ink, right, x, base, size, 520.0, 1.0);
        x += w + gap;
    }
    let c = ui.ink(0.9);
    ui.fill(L::Ink, rect(x + 1.0, base - 20.0, 2.0, 26.0), 1.0, c);
}
