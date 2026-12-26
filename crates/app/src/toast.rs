//! The small glass bubble above the taskbar that says the help was switched off or on. Only the
//! picture here; `overlay.rs` finds the place and shows it.
use crate::fx::{Canvas, Lens, Photo, glass};
use crate::text::{Face, Style, Text};
use crate::tr;
use std::time::Instant;

/// Seconds: how long it is on screen, how long it comes and how long it goes.
pub const LIFE: f32 = 1.6;
const IN: f32 = 0.45;
const OUT: f32 = 0.25;

pub struct Toast {
    pub on: bool,
    /// Top left corner of its window on the screen.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    /// What is under it; none in economy mode, which draws a solid bubble that does not move.
    pub photo: Option<Photo>,
    pub since: Instant,
    pub still: bool,
    /// The picture at rest is on the screen.
    pub drawn: bool,
}

impl Toast {
    pub fn age(&self) -> f32 {
        self.since.elapsed().as_secs_f32()
    }
    /// It changes from one frame to the next.
    pub fn moving(&self) -> bool {
        let t = self.age();
        !self.still && (t < IN || t > LIFE - OUT)
    }
    /// Milliseconds it may sleep while it stands still.
    pub fn rest(&self) -> u32 {
        let until = if self.still { LIFE } else { LIFE - OUT };
        ((until - self.age()).max(0.0) * 1000.0) as u32 + 1
    }
    /// Skip the coming: it is on the screen already and only says something else.
    pub fn here(&mut self) {
        self.since = Instant::now().checked_sub(std::time::Duration::from_secs_f32(IN)).unwrap_or_else(Instant::now);
    }
}

fn words(on: bool) -> &'static str {
    if on { tr("Автоисправление включено", "Autocorrect on") } else { tr("Автоисправление выключено", "Autocorrect off") }
}

fn style(k: f32) -> Style {
    Style { face: Face::Text, px: 15.0 * k, weight: 560.0 }
}

/// The size of the window: room for either of the two texts and for the little way up.
pub fn size(t: &mut Text, k: f32) -> (i32, i32) {
    let text = t.width(words(true), style(k)).max(t.width(words(false), style(k)));
    ((text + 78.0 * k).round() as i32, (60.0 * k).round() as i32)
}

/// One picture at the age of `s` seconds.
pub fn draw(t: &mut Text, b: &Toast, s: f32, light: bool, accent: Option<[u8; 3]>) -> Canvas {
    let k = b.scale;
    let mut c = Canvas::new(b.w, b.h);
    let (rise, fade, grow) = if b.still {
        (0.0, 1.0, 1.0)
    } else {
        let spring = 1.0 - (-11.0 * s).exp() * (12.0 * s).cos();
        let spring = if s >= IN { 1.0 } else { spring };
        let gone = ((s - (LIFE - OUT)) / OUT).clamp(0.0, 1.0);
        let gone = gone * gone;
        ((1.0 - spring) * 12.0 * k + gone * 8.0 * k, (s * 9.0).min(1.0) * (1.0 - gone), 0.84 + 0.16 * spring)
    };
    let (hw, hh) = (b.w as f32 / 2.0 - 8.0 * k, 21.0 * k);
    let (cx, cy) = (b.w as f32 / 2.0, b.h as f32 / 2.0 + rise);
    let (ink, tint) = if light { ([0.05; 3], [1.0; 3]) } else { ([0.97; 3], [0.04; 3]) };
    if let Some(photo) = &b.photo {
        glass(
            &mut c,
            photo,
            &Lens {
                cx,
                cy,
                hw: hw * grow,
                hh: hh * (0.5 + 0.5 * grow),
                r: hh,
                bend: 10.0 * k,
                split: 0.0,
                zoom: 1.0,
                soft: 1.0,
                tint,
                tint_a: if light { 0.74 } else { 0.86 },
                rim: 1.0,
                alpha: fade,
            },
        );
    } else {
        let fill = if light { [0.93; 3] } else { [0.11; 3] };
        capsule(&mut c, cx, cy, hw, hh, fill, fade);
    }
    // A round mark: in the person's own colour while it works, pale when it does not.
    let left = cx - hw + 21.0 * k;
    let own = accent.map(|c| [c[2], c[1], c[0]].map(|v| v as f32 / 255.0));
    let (disc, mark) = match (b.on, own) {
        (true, Some(a)) => {
            let dark = a[0] * 0.1 + a[1] * 0.6 + a[2] * 0.3 < 0.55;
            (a, if dark { [0.98; 3] } else { [0.05; 3] })
        }
        (true, None) => (ink, tint),
        (false, _) => (std::array::from_fn(|i| ink[i] * 0.22 + tint[i] * 0.78), ink),
    };
    capsule(&mut c, left, cy, 13.0 * k, 13.0 * k, disc, fade);
    let icon = Style { face: Face::Icons, px: 13.0 * k, weight: 400.0 };
    let sign = if b.on { "\u{E73E}" } else { "\u{E769}" };
    let w = t.width(sign, icon);
    c.text(t, sign, icon, (left - w / 2.0).round(), (cy + icon.px * 0.5).round(), mark, fade);
    let st = style(k);
    let text = words(b.on);
    let room = hw * 2.0 - 42.0 * k;
    let x = left + 21.0 * k + (room - 16.0 * k - t.width(text, st)).max(0.0) / 2.0;
    c.text(t, text, st, x.round(), (cy + st.px * 0.35).round(), ink, fade * 0.96);
    c
}

fn capsule(c: &mut Canvas, cx: f32, cy: f32, hw: f32, hh: f32, col: [f32; 3], alpha: f32) {
    for y in (cy - hh - 1.0) as i32..(cy + hh + 2.0) as i32 {
        let dy = y as f32 + 0.5 - cy;
        let half = hw - hh + (hh * hh - dy * dy).max(0.0).sqrt();
        for x in (cx - hw - 1.0) as i32..(cx + hw + 2.0) as i32 {
            let across = (half - (x as f32 + 0.5 - cx).abs() + 0.5).clamp(0.0, 1.0);
            let a = across * (hh - dy.abs() + 0.5).clamp(0.0, 1.0);
            c.over(x, y, col, a * alpha);
        }
    }
}
