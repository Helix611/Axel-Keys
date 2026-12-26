//! A picture with the result of a typing test, put on the clipboard to be sent to friends.
use crate::fx::Canvas;
use crate::text::{Face, Style, Text};
use crate::tr;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;

/// Speed so far, raw speed, speed of the second and slips, one of each per second.
pub type Lines<'a> = (&'a [f32], &'a [f32], &'a [f32], &'a [u32]);

pub struct Card<'a> {
    pub wpm: f32,
    pub accuracy: f32,
    pub raw: Option<f32>,
    pub consistency: Option<f32>,
    /// Correct, wrong, extra and missed characters.
    pub chars: Option<[u32; 4]>,
    pub seconds: Option<f32>,
    /// `time 15` and `russian 1k`.
    pub mode: &'a str,
    pub more: &'a str,
    pub rating: f32,
    pub rank: &'a str,
    pub streak: u32,
    pub record: bool,
    pub title: &'a str,
    /// Second by second: speed so far, raw speed, speed of the second, slips.
    pub lines: Option<Lines<'a>>,
    /// Instead of seconds: the speed of the last tests.
    pub history: Option<&'a [f32]>,
}

pub const W: i32 = 1200;
pub const H: i32 = 630;

fn style(px: f32, weight: f32) -> Style {
    Style { face: Face::Text, px, weight }
}

/// How much of a pixel lies inside a rounded box.
fn inside(x: f32, y: f32, b: [f32; 4], r: f32) -> f32 {
    let (cx, cy) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    let (dx, dy) = ((x - cx).abs() - b[2] / 2.0 + r, (y - cy).abs() - b[3] / 2.0 + r);
    let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
    (0.5 - d).clamp(0.0, 1.0)
}

fn fill(c: &mut Canvas, b: [f32; 4], r: f32, v: f32, a: f32) {
    for y in b[1] as i32 - 1..=(b[1] + b[3]) as i32 + 1 {
        for x in b[0] as i32 - 1..=(b[0] + b[2]) as i32 + 1 {
            c.over(x, y, [v; 3], a * inside(x as f32 + 0.5, y as f32 + 0.5, b, r));
        }
    }
}

/// The silk, the sheet of glass on it, the sign of the program and the name of the picture.
fn frame(t: &mut Text, title: &str) -> Canvas {
    let mut c = Canvas::new(W, H);
    // The same silk as behind the window: light on slow folds.
    for y in 0..H {
        for x in 0..W {
            let (mut p, mut q) = (x as f32 / 420.0 + 1.3, y as f32 / 420.0);
            for i in 1..5 {
                let i = i as f32;
                p += 0.62 / i * (i * 1.5 * q + 2.2 + i * 1.7).sin();
                q += 0.50 / i * (i * 1.3 * p + 1.1 + i * 0.9).cos();
            }
            let f = 0.5 + 0.5 * (p * 1.6 + q * 1.1).sin();
            let line = (1.0 - (p * 1.3 - q).sin().abs()).powi(14);
            let v = 0.02 + f.powi(3) * 0.20 + line * 0.26;
            c.px[(y * W + x) as usize] = [v, v, v, 1.0];
        }
    }
    let b = [44.0, 44.0, W as f32 - 88.0, H as f32 - 88.0];
    fill(&mut c, b, 44.0, 0.02, 0.66);
    // A thin bright rim, brighter at the top.
    for y in b[1] as i32..(b[1] + b[3]) as i32 {
        for x in b[0] as i32..(b[0] + b[2]) as i32 {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let rim = inside(fx, fy, b, 44.0) - inside(fx, fy, [b[0] + 2.0, b[1] + 2.0, b[2] - 4.0, b[3] - 4.0], 42.0);
            c.over(x, y, [1.0; 3], rim.max(0.0) * (0.75 - 0.55 * (fy - b[1]) / b[3]));
        }
    }
    let white = [1.0; 3];
    fill(&mut c, [92.0, 90.0, 56.0, 56.0], 16.0, 1.0, 1.0);
    let a = style(33.0, 700.0);
    let w = t.width("A", a);
    c.text(t, "A", a, 120.0 - w / 2.0, 129.0, [0.0; 3], 1.0);
    c.text(t, "Axel Keys", style(31.0, 650.0), 166.0, 129.0, white, 1.0);
    let kind = style(24.0, 500.0);
    let w = t.width(title, kind);
    c.text(t, title, kind, W as f32 - 92.0 - w, 128.0, white, 0.72);
    c
}

/// What the program has done so far, for the picture of the counts.
pub struct Counts {
    pub fixed: u32,
    pub saved: u32,
    pub completed: u32,
    /// Days on which it did anything.
    pub days: u32,
}

/// The form of a word for a number.
fn form(n: u32, ru: [&'static str; 3], en: [&'static str; 2]) -> &'static str {
    let i = match (n % 10, n % 100) {
        (1, t) if t != 11 => 0,
        (2..=4, t) if !(12..=14).contains(&t) => 1,
        _ => 2,
    };
    tr(ru[i], en[usize::from(n != 1)])
}

pub fn draw_counts(t: &mut Text, k: &Counts) -> Canvas {
    let mut c = frame(t, tr("Сколько исправлено", "What was fixed"));
    let white = [1.0; 3];
    let number = |v: u32| {
        let s = v.to_string();
        let n = s.len();
        s.chars().enumerate().fold(String::new(), |mut out, (i, d)| {
            if i > 0 && (n - i) % 3 == 0 {
                out.push(' ');
            }
            out.push(d);
            out
        })
    };
    let big = number(k.fixed);
    let mut size = 190.0;
    while size > 60.0 && t.width(&big, style(size, 700.0)) > W as f32 - 200.0 {
        size -= 6.0;
    }
    let w = t.width(&big, style(size, 700.0));
    c.text(t, &big, style(size, 700.0), (W as f32 - w) / 2.0, 340.0, white, 1.0);
    let line = form(k.fixed, ["слово исправлено", "слова исправлено", "слов исправлено"], ["word fixed", "words fixed"]);
    let w = t.width(line, style(34.0, 500.0));
    c.text(t, line, style(34.0, 500.0), (W as f32 - w) / 2.0, 400.0, white, 0.7);
    let facts = [
        (form(k.saved, ["нажатие сэкономлено", "нажатия сэкономлено", "нажатий сэкономлено"], ["key press saved", "key presses saved"]), number(k.saved)),
        (form(k.completed, ["подсказка принята", "подсказки приняты", "подсказок принято"], ["suggestion taken", "suggestions taken"]), number(k.completed)),
        (form(k.days, ["день помогает", "дня помогает", "дней помогает"], ["day of help", "days of help"]), number(k.days)),
    ];
    let room = (W as f32 - 184.0) / facts.len() as f32;
    for (i, (name, v)) in facts.into_iter().enumerate() {
        let x = 92.0 + i as f32 * room;
        let w = t.width(&v, style(44.0, 650.0));
        c.text(t, &v, style(44.0, 650.0), x + (room - w) / 2.0, 520.0, white, 1.0);
        let w = t.width(name, style(20.0, 450.0));
        c.text(t, name, style(20.0, 450.0), x + (room - w) / 2.0, 552.0, white, 0.6);
    }
    c
}

pub fn draw(t: &mut Text, k: &Card) -> Canvas {
    let mut c = frame(t, k.title);
    let white = [1.0; 3];
    // The canvas keeps its colours as blue, green, red.
    let red = [0.38, 0.38, 0.95];
    let grey = |c: &mut Canvas, t: &mut Text, s: &str, x: f32, y: f32| c.text(t, s, style(22.0, 500.0), x, y, white, 0.55);
    // Left: speed and accuracy, large, as on the screen of results.
    grey(&mut c, t, tr("слов/мин", "wpm"), 92.0, 214.0);
    c.text(t, &format!("{:.0}", k.wpm), style(118.0, 650.0), 86.0, 322.0, white, 1.0);
    grey(&mut c, t, tr("точность", "acc"), 92.0, 372.0);
    c.text(t, &format!("{:.0}%", k.accuracy.floor()), style(80.0, 650.0), 88.0, 448.0, white, 1.0);
    if k.record {
        c.text(t, tr("новый рекорд", "a new record"), style(22.0, 650.0), 92.0, 486.0, white, 0.9);
    }
    // Right: the chart.
    let (x0, x1, y0, y1) = (430.0, W as f32 - 100.0, 176.0, 440.0);
    for i in 0..=4 {
        let y = y1 - (y1 - y0) * i as f32 / 4.0;
        fill(&mut c, [x0, y - 0.5, x1 - x0, 1.0], 0.0, 1.0, if i == 0 { 0.25 } else { 0.08 });
    }
    let series: Vec<(Vec<f32>, f32, f32, bool)> = match (k.lines, k.history) {
        (Some((wpm, raw, burst, _)), _) => vec![(smooth(burst), 3.0, 0.4, false), (raw.to_vec(), 2.5, 0.6, true), (wpm.to_vec(), 4.5, 1.0, false)],
        (None, Some(h)) => vec![(h.to_vec(), 4.0, 1.0, false)],
        _ => vec![],
    };
    let top = series.iter().flat_map(|s| s.0.iter().copied()).fold(10.0, f32::max);
    let top = (top / 10.0).ceil() * 10.0;
    for i in [0, 2, 4] {
        let v = format!("{:.0}", top * i as f32 / 4.0);
        let w = t.width(&v, style(17.0, 450.0));
        c.text(t, &v, style(17.0, 450.0), x0 - 14.0 - w, y1 - (y1 - y0) * i as f32 / 4.0 + 6.0, white, 0.5);
    }
    for (v, width, a, dashed) in &series {
        let n = v.len();
        let at = |i: usize| -> (f32, f32) {
            let x = if n < 2 { (x0 + x1) / 2.0 } else { x0 + (x1 - x0) * i as f32 / (n - 1) as f32 };
            (x, y1 - (y1 - y0) * (v[i] / top).clamp(0.0, 1.0))
        };
        if n == 1 {
            // One second only: a short level line, never a lone block.
            let (_, y) = at(0);
            segment(&mut c, x0, y, x1, y, *width, white, *a);
        }
        let mut run = 0.0;
        for i in 1..n {
            let ((ax, ay), (bx, by)) = (at(i - 1), at(i));
            let steps = 8;
            for s in 0..steps {
                let (p, q) = (s as f32 / steps as f32, (s + 1) as f32 / steps as f32);
                let (sx, sy, ex, ey) = (ax + (bx - ax) * p, ay + (by - ay) * p, ax + (bx - ax) * q, ay + (by - ay) * q);
                if !dashed || run % 22.0 < 13.0 {
                    segment(&mut c, sx, sy, ex, ey, *width, white, *a);
                }
                run += ((ex - sx).powi(2) + (ey - sy).powi(2)).sqrt();
            }
        }
    }
    if let Some((wpm, _, _, errors)) = k.lines {
        let most = errors.iter().copied().max().unwrap_or(0).max(1);
        let n = wpm.len();
        for (i, e) in errors.iter().enumerate().filter(|x| *x.1 > 0) {
            let x = if n < 2 { (x0 + x1) / 2.0 } else { x0 + (x1 - x0) * i as f32 / (n - 1) as f32 };
            let y = y1 - (y1 - y0) * *e as f32 / most as f32;
            let w = t.width("×", style(26.0, 700.0));
            c.text(t, "×", style(26.0, 700.0), x - w / 2.0, y + 9.0, red, 1.0);
        }
    } else if k.history.is_some() {
        c.text(t, tr("последние тесты", "the last tests"), style(18.0, 450.0), x0, y1 + 28.0, white, 0.55);
    }
    // Below: what the test was and the other numbers.
    let mut facts: Vec<(String, String)> = vec![(tr("тест", "test").into(), k.mode.to_string())];
    if let Some(v) = k.raw {
        facts.push((tr("сырая", "raw").into(), format!("{v:.0}")));
    }
    if let Some(ch) = k.chars {
        facts.push((tr("символы", "characters").into(), format!("{}/{}/{}/{}", ch[0], ch[1], ch[2], ch[3])));
    }
    if let Some(v) = k.consistency {
        facts.push((tr("ровность", "consistency").into(), format!("{v:.0}%")));
    }
    if let Some(v) = k.seconds {
        facts.push((tr("время", "time").into(), format!("{:.0} {}", v.round(), tr("с", "s"))));
    }
    if k.rating > 0.0 {
        facts.push((k.rank.to_string(), format!("{:.0}", k.rating)));
    }
    if k.streak > 1 {
        facts.push((tr("дней подряд", "days in a row").into(), k.streak.to_string()));
    }
    let mut x = 92.0;
    let room = (W as f32 - 184.0) / facts.len() as f32;
    for (name, v) in facts {
        let mut size = 34.0;
        while size > 18.0 && t.width(&v, style(size, 650.0)) > room - 16.0 {
            size -= 2.0;
        }
        c.text(t, &v, style(size, 650.0), x, 540.0, white, 1.0);
        c.text(t, &name, style(19.0, 450.0), x, 568.0, white, 0.6);
        x += room;
    }
    if !k.more.is_empty() {
        let w = t.width(k.more, style(19.0, 450.0));
        c.text(t, k.more, style(19.0, 450.0), W as f32 - 92.0 - w, 156.0, white, 0.55);
    }
    c
}

/// A line with round ends, smoothed.
#[allow(clippy::too_many_arguments)]
fn segment(c: &mut Canvas, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, col: [f32; 3], a: f32) {
    let r = width / 2.0;
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    for y in (y0.min(y1) - r - 1.0) as i32..=(y0.max(y1) + r + 1.0) as i32 {
        for x in (x0.min(x1) - r - 1.0) as i32..=(x0.max(x1) + r + 1.0) as i32 {
            let (px, py) = (x as f32 + 0.5 - x0, y as f32 + 0.5 - y0);
            let h = ((px * dx + py * dy) / len2).clamp(0.0, 1.0);
            let d = ((px - dx * h).powi(2) + (py - dy * h).powi(2)).sqrt();
            let cov = (r + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                c.over(x, y, col, a * cov);
            }
        }
    }
}

/// The line of single seconds, smoothed for the eye as on the screen.
fn smooth(v: &[f32]) -> Vec<f32> {
    let window = v.iter().copied().fold(0.0, f32::max) * 0.25;
    (0..v.len())
        .map(|i| {
            let near: Vec<f32> = v[i.saturating_sub(1)..(i + 2).min(v.len())].iter().copied().filter(|x| (x - v[i]).abs() <= window).collect();
            near.iter().sum::<f32>() / near.len().max(1) as f32
        })
        .collect()
}

/// Put the picture on the clipboard. False when Windows does not let us.
pub fn copy(c: &Canvas) -> bool {
    const DIB: u32 = 8;
    let head = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: c.w,
        biHeight: c.h,
        biPlanes: 1,
        biBitCount: 24,
        biSizeImage: (c.h * (c.w as u32 * 3).next_multiple_of(4) as i32) as u32,
        ..Default::default()
    };
    let mut data = unsafe { std::slice::from_raw_parts(&head as *const _ as *const u8, size_of_val(&head)) }.to_vec();
    let px = c.bytes();
    for row in px.chunks_exact(c.w as usize).rev() {
        let from = data.len();
        data.extend(row.iter().flat_map(|p| [*p as u8, (p >> 8) as u8, (p >> 16) as u8]));
        data.resize(from + (data.len() - from).next_multiple_of(4), 0);
    }
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { return false };
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() {
            let _ = GlobalFree(Some(g));
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        let _ = GlobalUnlock(g);
        // For our window: opened for nobody, Windows may refuse the data after emptying.
        let ours = windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow();
        let done = OpenClipboard(Some(ours)).is_ok() && {
            let ok = EmptyClipboard().is_ok() && SetClipboardData(DIB, Some(HANDLE(g.0))).is_ok();
            let _ = CloseClipboard();
            ok
        };
        if !done {
            let _ = GlobalFree(Some(g));
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// CARD=<file.ppm> writes it down to be looked at, the card of a result beside it.
    #[test]
    fn the_counts_are_drawn() {
        for fixed in [0, 7, 12_345, u32::MAX] {
            let c = draw_counts(&mut Text::default(), &Counts { fixed, saved: fixed, completed: 3, days: 40 });
            assert_eq!(c.px.len(), (W * H) as usize);
            assert!(c.px.iter().any(|p| p[0] > 0.99));
            if fixed == 12_345
                && let Ok(to) = std::env::var("CARD")
            {
                write(&c, format!("{to}.counts.ppm"));
            }
        }
    }

    #[test]
    fn the_card_is_drawn() {
        let pace: Vec<f32> = (0..30).map(|i| 60.0 + (i as f32 * 0.9).sin() * 20.0).collect();
        let errors: Vec<u32> = (0..30).map(|i| (i % 7 == 0) as u32).collect();
        for n in [30, 1, 0] {
            let k = Card {
                wpm: 72.0,
                accuracy: 97.0,
                raw: Some(75.0),
                consistency: Some(81.0),
                chars: Some([300, 4, 1, 2]),
                seconds: Some(30.0),
                mode: "время 30",
                more: "русский 1k",
                rating: 2764.0,
                rank: "Ловкач",
                streak: 5,
                record: true,
                title: "Тренировка печати",
                lines: Some((&pace[..n], &pace[..n], &pace[..n], &errors[..n])),
                history: None,
            };
            let c = draw(&mut Text::default(), &k);
            assert_eq!(c.px.len(), (W * H) as usize);
            // The crosses of the errors come out red on the clipboard, and nothing else has a colour.
            let tinted = |a: u32, b: u32| c.bytes().iter().filter(|p| (**p >> a & 255) > (**p >> b & 255) + 80).count();
            assert_eq!(tinted(0, 16), 0, "blue on the card");
            assert_eq!(tinted(16, 0) > 0, n > 0, "crosses of {n} seconds");
            if n == 30
                && let Ok(to) = std::env::var("CARD")
            {
                write(&c, format!("{to}.result.ppm"));
            }
        }
        let k = Card { wpm: 72.0, accuracy: 97.0, raw: None, consistency: None, chars: None, seconds: None, mode: "слова 10", more: "", rating: 0.0, rank: "", streak: 0, record: false, title: "Мой рекорд", lines: None, history: Some(&pace) };
        let c = draw(&mut Text::default(), &k);
        assert_eq!(c.px.len(), (W * H) as usize);
        assert!(c.px.iter().any(|p| p[0] > 0.99));
        if let Ok(to) = std::env::var("CARD") {
            write(&c, to);
        }
    }

    fn write(c: &Canvas, to: String) {
        let mut v = format!("P6 {W} {H} 255\n").into_bytes();
        v.extend(c.bytes().iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
        std::fs::write(to, v).unwrap();
    }
}
