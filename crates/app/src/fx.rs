//! Pictures of the effects on a corrected word. Nothing about Windows here: a photograph of the
//! screen and the place of the word go in, a picture to lay over them comes out. The sample in
//! settings is drawn by the same code.
use crate::store::{Effect, Settings};
use crate::text::{Style, Text};
use std::cell::OnceCell;

/// Colours are blue, green, red, as the screen keeps them.
pub type Colour = [f32; 3];

/// A picture with premultiplied colour, BGRA. Colour without alpha is pure light.
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<[f32; 4]>,
}
impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        Canvas { w, h, px: vec![[0.0; 4]; (w * h) as usize] }
    }
    /// Empty it for the next frame, keeping its memory.
    pub fn clear(&mut self, w: i32, h: i32) {
        (self.w, self.h) = (w, h);
        self.px.clear();
        self.px.resize((w * h) as usize, [0.0; 4]);
    }
    pub fn over(&mut self, x: i32, y: i32, c: Colour, a: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || a <= 0.0 {
            return;
        }
        let p = &mut self.px[(y * self.w + x) as usize];
        for i in 0..3 {
            p[i] = c[i] * a + p[i] * (1.0 - a);
        }
        p[3] = a + p[3] * (1.0 - a);
    }
    /// Light added to what is below.
    fn add(&mut self, x: i32, y: i32, c: Colour, a: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || a <= 0.0 {
            return;
        }
        let p = &mut self.px[(y * self.w + x) as usize];
        for i in 0..3 {
            p[i] = (p[i] + c[i] * a).min(1.0);
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, t: &mut Text, s: &str, st: Style, x: f32, base: f32, c: Colour, a: f32) {
        let mut v = vec![];
        t.layout(s, st, |k, at| v.push((k, at)));
        for (k, at) in v {
            let Some(g) = t.draw(k) else { continue };
            for j in 0..g.h as i32 {
                for i in 0..g.w as i32 {
                    let cov = g.alpha[(j * g.w as i32 + i) as usize] as f32 / 255.0;
                    self.over(x as i32 + at + g.left + i, base as i32 - g.top + j, c, cov * a);
                }
            }
        }
    }
    pub fn bytes(&self) -> Vec<u32> {
        self.px.iter().map(word_of).collect()
    }
    /// The same straight into the memory of a bitmap of this size.
    pub fn write(&self, out: &mut [u32]) {
        for (o, p) in out.iter_mut().zip(&self.px) {
            *o = word_of(p);
        }
    }
}

fn word_of(p: &[f32; 4]) -> u32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    b(p[3]) << 24 | b(p[2]) << 16 | b(p[1]) << 8 | b(p[0])
}

/// What is under an effect.
pub struct Photo {
    pub w: i32,
    pub h: i32,
    pub sharp: Vec<Colour>,
    pub soft: Vec<Colour>,
}
impl Photo {
    pub fn new(w: i32, h: i32, sharp: Vec<Colour>) -> Photo {
        let mut soft = sharp.clone();
        for _ in 0..2 {
            blur(&mut soft, w, h, 3);
        }
        Photo { w, h, sharp, soft }
    }
    pub fn at(&self, soft: bool, x: f32, y: f32) -> Colour {
        let v = if soft { &self.soft } else { &self.sharp };
        let x = x.clamp(0.0, self.w as f32 - 1.001);
        let y = y.clamp(0.0, self.h as f32 - 1.001);
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        let w = self.w as usize;
        let g = |i: usize, j: usize| v[j.min(self.h as usize - 1) * w + i.min(w - 1)];
        let (a, b, c, d) = (g(i, j), g(i + 1, j), g(i, j + 1), g(i + 1, j + 1));
        std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
    /// How far each pixel in a box is from the colour of the paper: 0 paper, 1 letters.
    /// Also tells whether the paper is light.
    fn ink(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> (Vec<f32>, bool) {
        let (x0, x1) = (x0.clamp(0, self.w), x1.clamp(0, self.w));
        let (y0, y1) = (y0.clamp(0, self.h), y1.clamp(0, self.h));
        let bright = |p: &Colour| p[0] * 0.1 + p[1] * 0.6 + p[2] * 0.3;
        let mut v = Vec::with_capacity(((x1 - x0).max(0) * (y1 - y0).max(0)) as usize);
        for y in y0..y1 {
            let row = (y * self.w) as usize;
            v.extend(self.sharp[row + x0 as usize..row + x1.max(x0) as usize].iter().map(bright));
        }
        if v.is_empty() {
            return (v, false);
        }
        // Letters cover less than half of a line, so the middle value is paper.
        let mut s = v.clone();
        let n = s.len() / 2;
        let paper = *s.select_nth_unstable_by(n, f32::total_cmp).1;
        let far = v.iter().map(|b| (b - paper).abs()).fold(0.0, f32::max);
        // No contrast: an empty place or a picture.
        let k = if far > 0.08 { 1.0 / far } else { 0.0 };
        for b in &mut v {
            *b = (((*b - paper).abs() * k - 0.16) / 0.6).clamp(0.0, 1.0);
        }
        (v, paper > 0.5)
    }
}

fn blur<const N: usize>(v: &mut [[f32; N]], w: i32, h: i32, r: i32) {
    let k = 1.0 / (2 * r + 1) as f32;
    // A running sum: the cost does not depend on the radius.
    let mut line = |n: i32, at: &dyn Fn(i32) -> usize| {
        let src: Vec<[f32; N]> = (0..n).map(|i| v[at(i)]).collect();
        let get = |i: i32| src[i.clamp(0, n - 1) as usize];
        let mut sum = [0.0; N];
        for d in -r..=r {
            let p = get(d);
            (0..N).for_each(|c| sum[c] += p[c]);
        }
        for i in 0..n {
            v[at(i)] = sum.map(|s| s * k);
            let (a, b) = (get(i + r + 1), get(i - r));
            (0..N).for_each(|c| sum[c] += a[c] - b[c]);
        }
    };
    for y in 0..h {
        line(w, &|i| (y * w + i) as usize);
    }
    for x in 0..w {
        line(h, &|i| (i * w + x) as usize);
    }
}

/// Distance to a rounded box (negative inside) and the outward direction.
fn rounded(px: f32, py: f32, hw: f32, hh: f32, r: f32) -> (f32, f32, f32) {
    let (qx, qy) = (px.abs() - hw + r, py.abs() - hh + r);
    let (mx, my) = (qx.max(0.0), qy.max(0.0));
    let len = (mx * mx + my * my).sqrt();
    let d = len + qx.max(qy).min(0.0) - r;
    let (nx, ny) = if len > 1e-4 {
        (mx / len * px.signum(), my / len * py.signum())
    } else if qx > qy {
        (px.signum(), 0.0)
    } else {
        (0.0, py.signum())
    };
    (d, nx, ny)
}

pub struct Lens {
    pub cx: f32,
    pub cy: f32,
    pub hw: f32,
    pub hh: f32,
    pub r: f32,
    /// How strongly the rim bends the picture, in pixels.
    pub bend: f32,
    /// How far the colours part at the rim, as a share of the bend.
    pub split: f32,
    pub zoom: f32,
    pub soft: f32,
    pub tint: [f32; 3],
    pub tint_a: f32,
    pub rim: f32,
    pub alpha: f32,
}

/// Draw a piece of liquid glass over the photographed screen.
pub fn glass(c: &mut Canvas, photo: &Photo, l: &Lens) {
    let edge = (l.hh * 0.9).min(14.0);
    let (x0, x1) = ((l.cx - l.hw - 2.0) as i32, (l.cx + l.hw + 3.0) as i32);
    let (y0, y1) = ((l.cy - l.hh - 2.0) as i32, (l.cy + l.hh + 3.0) as i32);
    for y in y0.max(0)..y1.min(c.h) {
        for x in x0.max(0)..x1.min(c.w) {
            let (px, py) = (x as f32 + 0.5 - l.cx, y as f32 + 0.5 - l.cy);
            let (d, nx, ny) = rounded(px, py, l.hw, l.hh, l.r);
            let cover = (0.5 - d).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            // 1 at the rim, 0 in the flat middle; the curve of a real droplet.
            let t = (1.0 + d / edge).clamp(0.0, 1.0);
            let slope = t * t * t;
            let sx = l.cx + px / l.zoom - nx * slope * l.bend;
            let sy = l.cy + py / l.zoom - ny * slope * l.bend;
            let (mut a, b) = (photo.at(false, sx, sy), photo.at(true, sx, sy));
            let part = slope * l.bend * l.split;
            if part > 0.05 {
                a[0] = photo.at(false, sx - nx * part, sy - ny * part)[0];
                a[2] = photo.at(false, sx + nx * part, sy + ny * part)[2];
            }
            let mut col: [f32; 3] = std::array::from_fn(|k| a[k] * (1.0 - l.soft) + b[k] * l.soft);
            for k in 0..3 {
                col[k] = col[k] * (1.0 - l.tint_a) + l.tint[k] * l.tint_a;
            }
            // Light from the upper left, and its echo on the opposite side.
            let line = (1.0 - (d + 1.0).abs() / 1.1).clamp(0.0, 1.0);
            let facing = nx * -0.45 + ny * -0.89;
            let shine = line * (facing.max(0.0).powf(1.5) * 0.95 + (-facing).max(0.0).powf(3.0) * 0.5 + 0.14) * l.rim;
            let glow = slope * 0.10 * l.rim * (0.5 + 0.5 * facing);
            for v in &mut col {
                *v = (*v + (1.0 - *v) * (shine + glow).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            }
            c.over(x, y, col, cover * l.alpha);
        }
    }
}

/// Where the corrected word is inside the photograph.
pub struct Word {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    light: bool,
    /// The letters themselves, then their near and wide glow. Same size as the photograph.
    ink: Vec<f32>,
    glow: Vec<f32>,
    haze: Vec<f32>,
    /// What only some effects need, made at their first frame: pixels from the nearest letter of the
    /// word; all letters in the picture, the neighbours' too, for paint and lines to go behind them;
    /// the still unevenness of the paper.
    dist: OnceCell<Vec<f32>>,
    all: OnceCell<Vec<f32>>,
    grain: OnceCell<Vec<f32>>,
}

/// Find the word in a photographed line. `right` is the expected right end of the word and `width`
/// its rough width, `spaces` how many spaces it has inside. Returns the true left and right ends, or nothing when the picture is unclear.
pub fn find(photo: &Photo, y: f32, h: f32, until: f32, right: f32, width: f32, spaces: usize) -> Option<(f32, f32)> {
    let until = (until as i32).clamp(0, photo.w);
    let (ink, _) = photo.ink(0, y as i32, until, (y + h) as i32);
    let rows = ink.len() / (until.max(1) as usize);
    // Parts of the line with letters in them.
    let mut runs: Vec<(i32, i32)> = vec![];
    for x in 0..until {
        if (0..rows).any(|r| ink[r * until as usize + x as usize] > 0.35) {
            match runs.last_mut() {
                Some(l) if x - l.1 <= (h * 0.05) as i32 + 1 => l.1 = x,
                _ => runs.push((x, x)),
            }
        }
    }
    // Gaps between words are clearly wider than between letters.
    let space = |a: i32, b: i32| (((b - a) as f32 / h - 0.15) / 0.12).clamp(0.0, 1.0);
    let wide = |a: i32, b: i32| (b - a) as f32 > h * 0.20 + 0.3;
    let mut best = None;
    for (i, a) in runs.iter().enumerate() {
        let before = if i == 0 { 1.0 } else { space(runs[i - 1].1, a.0) };
        for (j, b) in runs.iter().enumerate().skip(i) {
            let after = runs.get(j + 1).map_or(1.0, |n| space(b.1, n.0));
            let w = (b.1 - a.0 + 1) as f32;
            if !(0.6..1.6).contains(&(w / width)) {
                continue;
            }
            let inner = runs[i..=j].windows(2).filter(|p| wide(p[0].1, p[1].0)).count();
            let odd = inner.abs_diff(spaces) as f32 * 0.6 + (1.0 - before) + (1.0 - after);
            let cost = odd * 0.6 + (w / width - 1.0).abs() + (b.1 as f32 - right).abs() / h * 0.35;
            if best.is_none_or(|(c, _, _)| cost < c) {
                best = Some((cost, a.0 as f32, b.1 as f32 + 1.0));
            }
        }
    }
    best.filter(|b| (b.2 - right).abs() < h * 1.6).map(|b| (b.1, b.2))
}

/// The last line of text on a photograph of a text field.
#[derive(Debug)]
pub struct Line {
    pub top: i32,
    pub bottom: i32,
    /// Where its last letter ends; the text cursor is not counted.
    pub right: i32,
    /// How many lines of text the field shows.
    pub lines: usize,
}

/// Find the text of a field when the program does not tell where it is. Lines of a frame and the
/// text cursor are left out. Nothing for an empty field.
pub fn last_line(photo: &Photo) -> Option<Line> {
    let (w, h) = (photo.w as usize, photo.h as usize);
    let (ink, _) = photo.ink(0, 0, photo.w, photo.h);
    let mut on: Vec<bool> = ink.iter().map(|v| *v > 0.35).collect();
    // A rule across almost the whole width or height is a frame, not a letter.
    let rules: Vec<usize> = (0..h).filter(|y| on[y * w..(y + 1) * w].iter().filter(|v| **v).count() * 10 > w * 8).collect();
    let posts: Vec<usize> = (0..w).filter(|x| (0..h).filter(|y| on[y * w + x]).count() * 10 > h * 9).collect();
    rules.iter().for_each(|y| on[y * w..(y + 1) * w].fill(false));
    posts.iter().for_each(|x| (0..h).for_each(|y| on[y * w + x] = false));
    // Rows with letters.
    let mut groups: Vec<(usize, usize)> = vec![];
    for y in (0..h).filter(|y| on[y * w..(y + 1) * w].contains(&true)) {
        match groups.last_mut() {
            Some(g) if y == g.1 => g.1 = y + 1,
            _ => groups.push((y, y + 1)),
        }
    }
    // The dots over `ё` and `й` stand a little apart from their letters: a low group joins the one
    // close below it.
    for i in (1..groups.len()).rev() {
        let ((top, end), (next, bottom)) = (groups[i - 1], groups[i]);
        if (end - top) * 3 < bottom - next && next - end <= (bottom - next) / 4 {
            groups[i - 1].1 = bottom;
            groups.remove(i);
        }
    }
    groups.retain(|g| g.1 - g.0 >= 6);
    let &(top, bottom) = groups.last()?;
    let tall = bottom - top;
    let column = |x: usize| (top..bottom).filter(|y| on[y * w + x]).count();
    let mut runs: Vec<(usize, usize)> = vec![];
    for x in (0..w).filter(|x| column(*x) > 0) {
        match runs.last_mut() {
            Some(r) if x == r.1 => r.1 = x + 1,
            _ => runs.push((x, x + 1)),
        }
    }
    // The cursor: thin, as tall as the line and apart from the last letter.
    if let [.., before, last] = runs[..]
        && last.1 - last.0 <= 3
        && last.0 - before.1 >= (tall / 6).max(3)
        && (last.0..last.1).any(|x| column(x) * 10 >= tall * 9)
    {
        runs.pop();
    }
    let right = runs.last()?.1;
    Some(Line { top: top as i32, bottom: bottom as i32, right: right as i32, lines: groups.len() })
}

impl Word {
    pub fn new(photo: &Photo, x: f32, y: f32, w: f32, h: f32) -> Word {
        let n = (photo.w * photo.h) as usize;
        let mut ink = vec![[0.0f32; 1]; n];
        let (x0, y0) = ((x as i32 - 1).max(0), (y as i32).max(0));
        let x1 = ((x + w) as i32 + 2).min(photo.w);
        let (v, light) = photo.ink(x0, y0, x1, (y + h) as i32);
        let wide = (x1 - x0).max(1) as usize;
        for (r, row) in v.chunks(wide).enumerate() {
            for (i, a) in row.iter().enumerate() {
                ink[(y0 as usize + r) * photo.w as usize + x0 as usize + i] = [*a];
            }
        }
        let spread = |r: f32| {
            let mut g = ink.clone();
            for _ in 0..3 {
                blur(&mut g, photo.w, photo.h, (h * r).round().max(1.0) as i32);
            }
            let top = g.iter().map(|v| v[0]).fold(0.0, f32::max).max(1e-3);
            g.iter().map(|v| v[0] / top).collect::<Vec<f32>>()
        };
        let (glow, haze) = (spread(0.05), spread(0.16));
        let ink: Vec<f32> = ink.iter().map(|v| v[0]).collect();
        let (dist, all, grain) = Default::default();
        Word { x, y, w, h, light, ink, glow, haze, dist, all, grain }
    }

    fn dist(&self, photo: &Photo) -> &[f32] {
        self.dist.get_or_init(|| {
            // Rounded, so lines at a distance run smoothly past the corners of letters.
            let mut v: Vec<[f32; 1]> = distances(&self.ink, photo.w, photo.h).into_iter().map(|d| [d]).collect();
            for _ in 0..2 {
                blur(&mut v, photo.w, photo.h, (self.h * 0.075).round().max(1.0) as i32);
            }
            v.iter().map(|d| d[0]).collect()
        })
    }
    fn all(&self, photo: &Photo) -> &[f32] {
        self.all.get_or_init(|| photo.ink(0, 0, photo.w, photo.h).0)
    }
    fn grain(&self, photo: &Photo) -> &[f32] {
        self.grain.get_or_init(|| {
            let k = 1.0 / self.h.max(1.0);
            (0..(photo.w * photo.h) as usize)
                .map(|i| {
                    let (u, v) = ((i % photo.w as usize) as f32 * k, (i / photo.w as usize) as f32 * k);
                    // Warped, so the edge of the paint runs in fingers and not in round bumps.
                    let warp = noise(u * 1.7 + 4.1, v * 1.7 + 9.7) - 0.5;
                    cloud(u * 1.5 + warp * 0.9, v * 1.5 - warp * 0.7)
                })
                .collect()
        })
    }
}

/// Exact distance to the letters (Felzenszwalb and Huttenlocher); soft edges of the letters count
/// as parts of a pixel.
fn distances(ink: &[f32], w: i32, h: i32) -> Vec<f32> {
    const FAR: f32 = 1e8;
    let (w, h) = (w as usize, h as usize);
    let mut d: Vec<f32> = ink.iter().map(|a| if *a > 0.25 { (1.0 - a) * (1.0 - a) } else { FAR }).collect();
    let n = w.max(h);
    let (mut f, mut v, mut z) = (vec![0.0f32; n], vec![0usize; n], vec![0.0f32; n + 1]);
    let mut pass = |d: &mut [f32], from: usize, step: usize, len: usize| {
        for (q, f) in f[..len].iter_mut().enumerate() {
            *f = d[from + q * step];
        }
        let mut k = 0;
        (v[0], z[0], z[1]) = (0, -f32::INFINITY, f32::INFINITY);
        for q in 1..len {
            let cross = |p: usize| (f[q] + (q * q) as f32 - f[p] - (p * p) as f32) / (2.0 * (q - p) as f32);
            let mut s = cross(v[k]);
            while s <= z[k] && k > 0 {
                k -= 1;
                s = cross(v[k]);
            }
            k += 1;
            (v[k], z[k], z[k + 1]) = (q, s, f32::INFINITY);
        }
        k = 0;
        for q in 0..len {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let p = v[k];
            d[from + q * step] = (q as f32 - p as f32).powi(2) + f[p];
        }
    };
    for x in 0..w {
        pass(&mut d, x, w, h);
    }
    for y in 0..h {
        pass(&mut d, y * w, 1, w);
    }
    d.iter().map(|v| v.sqrt().min(1e4)).collect()
}

/// Seconds an effect takes at speed 1.
pub fn length(e: Effect) -> f32 {
    match e {
        // At the usual speed every effect is over in about half a second: before a fast typist
        // has finished the next word.
        Effect::Flourish => 0.82,
        Effect::Watercolor => 0.86,
        Effect::Echo => 0.76,
        Effect::Aurora => 0.72,
        Effect::Off => 0.5,
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
fn hash(x: i32, y: i32) -> f32 {
    let n = (x as u32).wrapping_mul(0x27d4_eb2d) ^ (y as u32).wrapping_mul(0x1656_67b1);
    let n = (n ^ n >> 15).wrapping_mul(0x85eb_ca6b);
    ((n ^ n >> 13) & 0xffff) as f32 / 65535.0
}
fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = (smooth(x - i), smooth(y - j));
    let (i, j) = (i as i32, j as i32);
    let a = hash(i, j) * (1.0 - u) + hash(i + 1, j) * u;
    let b = hash(i, j + 1) * (1.0 - u) + hash(i + 1, j + 1) * u;
    a * (1.0 - v) + b * v
}
fn cloud(x: f32, y: f32) -> f32 {
    noise(x, y) * 0.55 + noise(x * 2.1 + 7.3, y * 2.1 + 1.9) * 0.29 + noise(x * 4.3 + 2.7, y * 4.3 + 8.1) * 0.16
}
fn mix(a: Colour, b: Colour, k: f32) -> Colour {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

/// How the person wants an effect to look.
#[derive(Clone, Debug)]
pub struct Look {
    pub bright: f32,
    pub size: f32,
    /// How long the trace stays, how much of it there is, how far the letters shine. 1 is usual.
    pub trail: f32,
    pub density: f32,
    pub glow: f32,
    /// From almost white to the far end of the colour change.
    ice: Colour,
    near: Colour,
    mid: Colour,
    far: Colour,
}
impl Look {
    pub fn new(s: &Settings) -> Look {
        let tone = |turn: f32, sat: f32| {
            let [r, g, b] =
                rgb(s.effect_hue + turn * s.effect_shift.clamp(-1.0, 1.0), sat * s.effect_sat.clamp(0.0, 1.0));
            [b, g, r]
        };
        Look {
            bright: s.effect_bright.clamp(0.1, 1.0),
            size: s.effect_size.clamp(0.5, 1.6),
            trail: s.effect_trail.clamp(0.3, 2.0),
            density: s.effect_density.clamp(0.3, 2.0),
            glow: s.effect_glow.clamp(0.0, 2.0),
            ice: tone(0.0, 0.2),
            near: tone(0.0, 0.75),
            mid: tone(23.0, 0.84),
            far: tone(63.0, 0.70),
        }
    }
}

/// Red, green, blue of a full-brightness colour; `hue` in degrees.
pub fn rgb(hue: f32, sat: f32) -> [f32; 3] {
    [0.0, 240.0, 120.0].map(|turn: f32| {
        let k = ((hue + turn).rem_euclid(360.0) / 60.0 - 3.0).abs() - 1.0;
        1.0 - sat * (1.0 - k.clamp(0.0, 1.0))
    })
}
/// The same colour for white paper: darker and fuller.
fn deep(c: Colour) -> Colour {
    c.map(|v| v * (0.28 + 0.62 * v))
}

/// Letters on white paper stay dark enough to read: a pale colour keeps its hue and loses light.
fn legible(c: Colour) -> Colour {
    let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    if lum > 0.3 { c.map(|v| v * 0.3 / lum) } else { c }
}

/// Light on dark paper, deep colour on white paper, where light would not be seen.
fn shine(c: &mut Canvas, light: bool, x: i32, y: i32, col: Colour, a: f32) {
    if light {
        c.over(x, y, deep(col), (a * 0.85).min(0.92));
    } else {
        c.add(x, y, col, a);
    }
}

/// Paint of one of the new effects: light on dark paper, pigment on white paper. Silver, the usual
/// colour, turns into graphite there, or it would not be seen.
fn paint(c: &mut Canvas, light: bool, x: i32, y: i32, col: Colour, a: f32) {
    if a <= 0.003 {
        return;
    }
    if light {
        c.over(x, y, pigment(col), a.min(0.95));
    } else {
        c.add(x, y, col, a);
    }
}
fn pigment(c: Colour) -> Colour {
    c.map(|v| v * (0.12 + 0.38 * v))
}
/// Across the word: the chosen colour and its neighbours.
fn along(l: &Look, u: f32) -> Colour {
    let u = u.clamp(0.0, 1.0);
    if u < 0.5 { mix(l.near, l.mid, smooth(u * 2.0)) } else { mix(l.mid, l.far, smooth(u * 2.0 - 1.0)) }
}
fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// One moment of an effect, `s` from 0 to 1.
pub fn draw(e: Effect, c: &mut Canvas, photo: &Photo, o: &Word, s: f32, l: &Look) {
    match e {
        Effect::Aurora => aurora(c, o, s, l),
        Effect::Flourish => flourish(c, photo, o, s, l),
        Effect::Watercolor => watercolor(c, photo, o, s, l),
        Effect::Echo => echo(c, photo, o, s, l),
        Effect::Off => {}
    }
}

/// Everything must be gone before the border of the picture.
fn border(c: &Canvas, x: i32, y: i32, h: f32) -> f32 {
    let d = x.min(y).min(c.w - 1 - x).min(c.h - 1 - y) as f32;
    smooth(d / (h * 0.35))
}

/// Northern lights run inside the letters, with a soft glow around them.
fn aurora(c: &mut Canvas, o: &Word, s: f32, l: &Look) {
    let bright = l.bright;
    let h = o.h;
    for y in 0..c.h {
        for x in 0..c.w {
            let i = (y * c.w + x) as usize;
            let (ink, glow, haze) = (o.ink[i], o.glow[i], o.haze[i]);
            if ink.max(glow).max(haze) < 0.01 {
                continue;
            }
            let hold = (0.25 + 0.25 * l.trail).min(0.72);
            let u = ((x as f32 - o.x) / o.w.max(1.0)).clamp(-0.3, 1.3);
            let t = s * 1.45 - u * 0.45;
            let on = smooth(t / 0.22) * (1.0 - smooth((t - hold) / (0.98 - hold)));
            if on <= 0.0 {
                continue;
            }
            let wave = cloud(x as f32 / h * 0.8 - s * 1.6, y as f32 / h * 1.1 + s) - 0.5;
            let k = (x as f32 / h * 0.42 * l.density - s * 2.1 + wave * 1.1).rem_euclid(3.0);
            let col = match k as i32 {
                0 => mix(l.near, l.mid, smooth(k)),
                1 => mix(l.mid, l.far, smooth(k - 1.0)),
                _ => mix(l.far, l.near, smooth(k - 2.0)),
            };
            let edge = border(c, x, y, h);
            shine(c, o.light, x, y, col, (glow * 0.55 + haze * 0.42) * l.glow * on * bright * edge);
            let tone = if o.light { legible(deep(col)) } else { mix(col, l.ice, 0.22) };
            c.over(x, y, tone, ink * on * (0.45 + 0.55 * bright));
        }
    }
}

/// A pen of light writes a flourish under the word, then draws the line back into itself.
fn flourish(c: &mut Canvas, photo: &Photo, o: &Word, s: f32, l: &Look) {
    let all = o.all(photo);
    let (h, bright) = (o.h, l.bright);
    let (from, to) = (o.x - h * 0.22, o.x + o.w + h * 0.42);
    let long = to - from;
    // The pen starts gently, runs and slows down before the upward flick.
    let way = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    };
    let head = way(s / 0.52);
    let hold = (0.50 + 0.08 * l.trail).min(0.68);
    let tail = way((s - hold) / (0.98 - hold));
    let fade = 1.0 - smooth((s - 0.80) / 0.19);
    let born = smooth(s / 0.08);
    // The line under the letters: a shallow belly and a flick at the end.
    let deep = h * l.size.min(1.25);
    let line = |p: f32| {
        let q = p.clamp(0.0, 1.0);
        o.y + h * 0.93 + deep * (0.085 * (q * std::f32::consts::PI).sin() - 0.30 * q.powi(7))
    };
    // How broad the pen presses.
    let broad = |p: f32| {
        h * 0.050 * l.density.sqrt() * l.size * (0.30 + 0.70 * (p * 2.9).min(std::f32::consts::PI).sin().max(0.0))
    };
    let tip_x = from + long * head;
    let writing = born * (1.0 - smooth((s - 0.46) / 0.12));
    let y0 = (o.y + h * 0.45).max(0.0) as i32;
    let y1 = ((o.y + h * 1.45) as i32).min(c.h);
    for x in 0..c.w {
        let px = x as f32 + 0.5;
        let p = (px - from) / long;
        let q = p.clamp(0.0, 1.0);
        let col = along(l, q);
        let at = line(q);
        let slope = (line(q + 0.01) - line(q - 0.01)) / (long * 0.02);
        let lean = 1.0 / (1.0 + slope * slope).sqrt();
        // Thin ends: at the written tip and where the line is being drawn back.
        let ends = smooth((head - p) / 0.16) * 0.8 + 0.2;
        let ends = ends * smooth((p - tail) / 0.22);
        let wide = broad(q) * ends;
        let inside = smooth((p - tail) / 0.05 + 0.3) * smooth((head - p) / 0.02 + 0.5);
        // Beyond the ends of the line the distance runs to the end point: round caps.
        let over = (from + long * tail.min(head) - px).max(px - tip_x).max(0.0);
        // A hair-thin second line a little below, a moment behind.
        let hair = line(q * 0.93) + h * 0.11 * (1.0 - q * 0.5);
        let shown = smooth((head - 0.10 - p) / 0.10)
            * smooth((p - tail - 0.10) / 0.20)
            * smooth(p / 0.3)
            * smooth((0.92 - p) / 0.3);
        let under = (-((px - tip_x) / (h * 0.55)).powi(2)).exp() * writing;
        for y in 0..c.h {
            let i = (y * c.w + x) as usize;
            let lit = (o.ink[i] * 0.80 + o.glow[i] * 0.22) * under * l.glow * bright;
            paint(c, o.light, x, y, mix(col, l.ice, 0.3), lit * if o.light { 0.6 } else { 1.0 });
            if y < y0 || y >= y1 {
                continue;
            }
            let py = y as f32 + 0.5;
            let off = (py - at) * lean;
            let d = (off * off + over * over).sqrt();
            let body = (wide + 0.5 - d).clamp(0.0, 1.0) * inside.max(if over > 0.0 { 1.0 } else { 0.0 });
            let body = body * smooth(wide / 0.45);
            let soft = (-(d / (h * 0.14)).powi(2)).exp() * inside * ends;
            let thin = (1.0 - ((py - hair) * lean).abs() / 1.1).max(0.0) * shown;
            if body + soft + thin < 0.004 {
                continue;
            }
            // Fresh ink near the tip is almost white.
            let fresh = (-((head - p) * long / (h * 0.8)).max(0.0)).exp() * writing;
            let edge = border(c, x, y, h);
            let a = fade * born * bright * edge * (1.0 - all[i]);
            // A slight living shimmer running along the line.
            let live = 0.90 + 0.10 * ((px / h) * 2.4 - s * 11.0).sin();
            paint(c, o.light, x, y, mix(col, l.ice, fresh * 0.75), body * a * live * 1.15);
            let glow = soft * a * if o.light { 0.16 } else { 0.30 };
            paint(c, o.light, x, y, col, glow);
            paint(c, o.light, x, y, col, thin * a * 0.45);
        }
    }
    // The shining tip of the pen: a soft point with a thin glint across.
    let q = head.min(1.0);
    let (tx, ty) = (tip_x, line(q));
    let r = h * 0.085 * l.size;
    let reach = (h * 0.5) as i32;
    for y in ty as i32 - reach..=ty as i32 + reach {
        for x in tx as i32 - reach..=tx as i32 + reach {
            if x < 0 || y < 0 || x >= c.w || y >= c.h {
                continue;
            }
            let (dx, dy) = (x as f32 + 0.5 - tx, y as f32 + 0.5 - ty);
            let core = (-(dx * dx + dy * dy) / (r * r)).exp();
            let ray = (-(dy * dy) / 1.2 - (dx / (h * 0.22)).powi(2)).exp() * 0.5
                + (-(dx * dx) / 1.2 - (dy / (h * 0.13)).powi(2)).exp() * 0.35;
            let a = (core + ray) * writing * bright * border(c, x, y, h);
            let i = (y * c.w + x) as usize;
            let tip = if o.light { along(l, q) } else { l.ice };
            paint(c, o.light, x, y, tip, a * (1.0 - all[i] * 0.7) * if o.light { 0.6 } else { 0.9 });
        }
    }
}

/// Watercolour blooms from behind the letters, gathers at its edge as real paint does, and dries away.
fn watercolor(c: &mut Canvas, photo: &Photo, o: &Word, s: f32, l: &Look) {
    let (dist, all, grains) = (o.dist(photo), o.all(photo), o.grain(photo));
    let (h, bright) = (o.h, l.bright);
    let hold = (0.40 + 0.14 * l.trail).min(0.66);
    let reach = h * 0.46 * l.size;
    // Paint thins out from the middle first: the dried edge is the last to go.
    let dry = smooth((s - hold) / (0.98 - hold));
    let end = 1.0 - smooth((s - 0.78) / 0.21);
    let strength = bright * l.density.powf(0.7);
    for y in 0..c.h {
        // Flattened: a line of text is wide, the stain must not climb far above and below.
        let tall = ((y as f32 - o.y - h * 0.52).abs() - h * 0.18).max(0.0) * 0.60;
        for x in 0..c.w {
            let i = (y * c.w + x) as usize;
            // The brush goes from left to right.
            let u = (x as f32 - o.x) / o.w.max(1.0);
            let t = s - 0.22 * u.clamp(0.0, 1.0);
            if t <= 0.0 {
                continue;
            }
            let grain = grains[i];
            let de = dist[i] + tall + (grain - 0.5) * h * 0.62;
            // Spreads fast, then creeps on while it is wet.
            let front = reach * (ease_out(t / 0.50) * 0.90 + 0.14 * t);
            let inner = front - de;
            // The edge softens as the paint runs further, and bleeds a little past itself.
            let soft = h * 0.085;
            if inner <= -soft * 2.5 {
                continue;
            }
            let cover = smooth(inner / (2.0 * soft) + 0.5);
            let bleed = (1.0 + inner / (soft * 2.5)).clamp(0.0, 1.0);
            let off = (inner - h * 0.085) / if inner > h * 0.085 { h * 0.13 } else { h * 0.085 };
            let rim = (-off * off).exp();
            // Paler in the middle, where the water stands.
            let pale = smooth(inner / (h * 0.45));
            let wash = 0.34 - 0.16 * pale + (grain - 0.5) * 0.30;
            let body =
                cover * (wash * (1.0 - dry) + rim * 0.34 * (1.0 - dry * 0.7)) + bleed * bleed * 0.07 * (1.0 - dry);
            let born = smooth(t / 0.18);
            let behind = 1.0 - all[i];
            let a = body * born * end * behind * strength * border(c, x, y, h);
            let col = along(l, u * 1.1 - 0.05 + (grain - 0.5) * 0.8);
            if o.light {
                c.over(x, y, deep_wash(col, rim), (a * 1.05).min(0.60));
            } else {
                c.add(x, y, col, a * (0.62 + 0.22 * rim));
            }
            // Wet letters take the colour for a moment.
            let wet = o.ink[i] * born * (1.0 - smooth((t - 0.22) / 0.45)) * l.glow.min(1.5) * bright;
            paint(c, o.light, x, y, col, wet * if o.light { 0.28 } else { 0.55 });
        }
    }
}
/// Watercolour on white paper is clearer than ink, and darker where it has gathered.
fn deep_wash(c: Colour, rim: f32) -> Colour {
    c.map(|v| v * (0.34 + 0.40 * v - 0.14 * rim))
}

/// Fine lines in the shape of the word spread from it, like the ring of a struck glass.
fn echo(c: &mut Canvas, photo: &Photo, o: &Word, s: f32, l: &Look) {
    let (dist, all) = (o.dist(photo), o.all(photo));
    let (h, bright) = (o.h, l.bright);
    let count = ((3.0 * l.density).round() as usize).clamp(1, 5);
    let reach = h * (0.62 * l.size * l.trail.powf(0.4)).min(0.80);
    let gap = 0.26 / count.max(2) as f32 * 1.6;
    // Radius, strength and width of every ring at this moment.
    let mut rings = [(0.0f32, 0.0f32, 1.0f32); 5];
    for (k, ring) in rings.iter_mut().enumerate().take(count) {
        let born = k as f32 * gap;
        let t = ((s - born) / (0.97 - born)).clamp(0.0, 1.0);
        let radius = h * 0.04 + reach * (1.0 - (1.0 - t).powf(2.4));
        let power = smooth(t / 0.14) * (1.0 - smooth((t - 0.20) / 0.80)) * (1.0 - 0.17 * k as f32);
        let width = (h * (0.020 + 0.012 * t)).max(0.75) * (1.0 - 0.10 * k as f32) * if o.light { 1.15 } else { 1.0 };
        *ring = (radius, power, width);
    }
    let far = h * 0.04 + reach + h * 0.12;
    let flash = smooth(s / 0.10) * (1.0 - smooth((s - 0.14) / 0.40));
    let calm = 1.0 - smooth((s - 0.80) / 0.19);
    for y in 0..c.h {
        for x in 0..c.w {
            let i = (y * c.w + x) as usize;
            let d = dist[i];
            if d > far {
                continue;
            }
            let u = (x as f32 - o.x) / o.w.max(1.0);
            if flash > 0.0 {
                let lit = (o.ink[i] * 0.85 + o.glow[i] * 0.20) * flash * l.glow * bright;
                paint(c, o.light, x, y, mix(along(l, u), l.ice, 0.35), lit * if o.light { 0.6 } else { 1.0 });
            }
            let (mut line, mut wake) = (0.0f32, 0.0f32);
            for &(radius, power, width) in &rings[..count] {
                if power <= 0.0 {
                    continue;
                }
                let off = (d - radius) / width;
                if off.abs() < 3.0 {
                    line += (-off * off).exp() * power;
                }
                // A faint veil trails inside each ring.
                if d < radius {
                    let back = 1.0 - ((radius - d) / (h * 0.16)).min(1.0);
                    wake += back * back * power;
                }
            }
            if line + wake < 0.004 {
                continue;
            }
            // Never over the letters, the new word stays clear.
            let clear = (1.0 - all[i]) * smooth((d - 0.6) / 1.4) * calm * border(c, x, y, h);
            // A highlight travels along the lines.
            let shimmer = 0.5 + 0.5 * ((x as f32 + y as f32 * 0.6) / h * 1.7 - s * 9.0).sin();
            let col = along(l, u * 0.8 + d / h * 0.3);
            let a = line.min(1.0) * (0.66 + 0.34 * shimmer) * if o.light { 0.90 } else { 0.95 };
            let veil = wake.min(1.0) * if o.light { 0.07 } else { 0.13 };
            let lit = mix(col, l.ice, shimmer * shimmer * 0.5 * a);
            paint(c, o.light, x, y, lit, (a + veil) * clear * bright);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::Face;
    const ALL: [Effect; 4] = [Effect::Aurora, Effect::Flourish, Effect::Watercolor, Effect::Echo];

    /// A line of text on paper, its photograph and the true ends of the part called `word`.
    fn page(line: &str, word: &str, px: f32, light: bool) -> (Photo, f32, f32, f32, f32, f32) {
        let mut t = Text::default();
        let st = Style { face: Face::Text, px, weight: 400.0 };
        let h = px * 1.33;
        let m = (h * 1.1) as i32;
        let at = line.rfind(word).unwrap();
        let (from, w) = (t.width(&line[..at], st), t.width(word, st));
        let full = t.width(line, st);
        let mut c = Canvas::new(full as i32 + m * 2, h as i32 + m * 2);
        let (paper, ink) = if light { (0.98, 0.1) } else { (0.11, 0.93) };
        for y in 0..c.h {
            for x in 0..c.w {
                c.over(x, y, [paper; 3], 1.0);
            }
        }
        c.text(&mut t, line, st, m as f32, m as f32 + h * 0.8, [ink; 3], 1.0);
        let photo = Photo::new(c.w, c.h, c.px.iter().map(|p| [p[0], p[1], p[2]]).collect());
        (photo, m as f32 + from, w, m as f32, h, m as f32 + full)
    }

    #[test]
    fn finds_the_word_itself() {
        for px in [12.0, 15.0, 21.0, 40.0] {
            for light in [false, true] {
                for (line, word, tail) in [
                    ("ну привет ", "привет", 1.0),
                    ("привет ", "привет", 1.0),
                    ("я вообще не понимаю ", "понимаю", 1.0),
                    ("это достопримечательность, ", "достопримечательность", 2.0),
                    ("ты где был ", "был", 1.0),
                    ("всё, как дела ", "как дела", 1.0),
                    ("скажи привет ка", "привет", 3.0),
                    ("so i will tell ", "tell", 1.0),
                ] {
                    let (photo, x, w, y, h, caret) = page(line, word, px, light);
                    // The guess is off by a sixth, as with a font of another width.
                    for k in [0.85, 1.0, 1.18] {
                        let tail = tail * h * 0.3;
                        let (a, b) = find(&photo, y, h, caret, caret - tail, w * k, word.matches(' ').count()).unwrap();
                        let near = h * 0.14 + 1.5;
                        assert!(
                            (a - x).abs() < near && (b - x - w).abs() < near,
                            "{line:?} at {px} x{k}: {a}..{b}, not {x}..{}",
                            x + w
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn colours_are_the_usual_ones() {
        let usual = Look::new(&Settings::default());
        for [r, g, b] in [usual.near, usual.mid, usual.far] {
            assert!(r > 0.5 && (r - g).abs() < 0.05 && (g - b).abs() < 0.05, "not silver: {r} {g} {b}");
        }
        let mut ice = Settings::default();
        (ice.effect_hue, ice.effect_sat, ice.effect_shift) = (196.0, 1.0, 1.0);
        let l = Look::new(&ice);
        for (c, want) in [(l.near, [1.0, 0.80, 0.25]), (l.mid, [1.0, 0.46, 0.16]), (l.far, [1.0, 0.30, 0.52])] {
            assert!(c.iter().zip(want).all(|(a, b): (&f32, f32)| (a - b).abs() < 0.03), "{c:?}");
        }
        assert_eq!(rgb(0.0, 1.0), [1.0, 0.0, 0.0]);
        assert_eq!(rgb(120.0, 1.0), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn the_new_word_stays_readable() {
        for light in [false, true] {
            let (photo, x, w, y, h, _) = page("ну привет красивая ", "красивая", 44.0, light);
            let o = Word::new(&photo, x, y, w, h);
            // Paint and lines go behind the letters: once an effect has settled, they are as they were.
            for e in [Effect::Watercolor, Effect::Echo, Effect::Flourish] {
                let mut c = Canvas::new(photo.w, photo.h);
                draw(e, &mut c, &photo, &o, 0.7, &Look::new(&Settings::default()));
                let (mut off, mut n) = (0.0, 0);
                for (i, p) in c.px.iter().enumerate().filter(|(i, _)| o.ink[*i] > 0.9) {
                    off += (p[1] - photo.sharp[i][1] * p[3]).abs();
                    n += 1;
                }
                assert!(off / (n as f32) < 0.08, "{e:?} light={light}: {}", off / n as f32);
            }
        }
    }

    #[test]
    fn distance_to_the_letters() {
        let mut ink = vec![0.0; 20 * 10];
        ink[4 * 20 + 5] = 1.0;
        let d = distances(&ink, 20, 10);
        assert!((d[4 * 20 + 15] - 10.0).abs() < 0.1 && (d[8 * 20 + 8] - 5.0).abs() < 0.2);
    }

    #[test]
    fn every_effect_is_seen_and_ends() {
        for light in [false, true] {
            let (photo, x, w, y, h, _) = page("ну привет ", "привет", 20.0, light);
            let o = Word::new(&photo, x, y, w, h);
            for e in ALL {
                let sum = |s: f32| {
                    let mut c = Canvas::new(photo.w, photo.h);
                    draw(e, &mut c, &photo, &o, s, &Look::new(&Settings::default()));
                    let rim = (0..c.w).flat_map(|x| [c.px[x as usize], c.px[((c.h - 1) * c.w + x) as usize]]);
                    assert!(rim.flatten().fold(0.0, f32::max) < 0.03, "{e:?} is cut off at {s}");
                    // How much the screen differs from what was there.
                    let seen = |(p, q): (&[f32; 4], &Colour)| (p[1] - q[1] * p[3]).abs();
                    c.px.iter().zip(&photo.sharp).map(seen).sum::<f32>()
                };
                let top = (1..10).map(|s| sum(s as f32 / 10.0)).fold(0.0, f32::max);
                assert!(top > 25.0, "{e:?} {top}");
                assert!(sum(0.0) < top * 0.06 && sum(0.999) < top * 0.06, "{e:?} jumps");
            }
        }
    }

    #[test]
    fn a_canvas_used_again_gives_the_same_picture() {
        let (photo, x, w, y, h, _) = page("ну привет ", "привет", 20.0, false);
        let o = Word::new(&photo, x, y, w, h);
        // Left over from a larger word before.
        let mut kept = Canvas::new(photo.w + 30, photo.h + 9);
        kept.px.fill([0.7; 4]);
        let mut bytes = vec![7u32; (photo.w * photo.h) as usize];
        for e in ALL {
            for k in 0..=10 {
                let mut fresh = Canvas::new(photo.w, photo.h);
                draw(e, &mut fresh, &photo, &o, k as f32 / 10.0, &look_usual());
                kept.clear(photo.w, photo.h);
                draw(e, &mut kept, &photo, &o, k as f32 / 10.0, &look_usual());
                kept.write(&mut bytes);
                assert!(fresh.px == kept.px && fresh.bytes() == bytes, "{e:?} {k}");
            }
        }
    }

    /// A message box as a chat shows it: the text, then the cursor, in a frame.
    fn field(lines: &[&str], light: bool, cursor: bool) -> Photo {
        let mut t = Text::default();
        let st = Style { face: Face::Text, px: 16.0, weight: 400.0 };
        let mut c = Canvas::new(520, 24 + 22 * lines.len() as i32);
        let (paper, ink) = if light { (0.98, 0.1) } else { (0.22, 0.86) };
        c.px.fill([paper, paper, paper, 1.0]);
        for x in 0..c.w {
            c.over(x, 0, [ink; 3], 1.0);
            c.over(x, c.h - 1, [ink; 3], 1.0);
        }
        for (i, line) in lines.iter().enumerate() {
            c.text(&mut t, line, st, 14.0, 28.0 + 22.0 * i as f32, [ink; 3], 1.0);
        }
        if cursor {
            let x = 15 + t.width(lines.last().unwrap(), st) as i32;
            let top = 13 + 22 * (lines.len() as i32 - 1);
            (top..top + 20).for_each(|y| c.over(x, y, [ink; 3], 1.0));
        }
        Photo::new(c.w, c.h, c.px.iter().map(|p| [p[0], p[1], p[2]]).collect())
    }

    #[test]
    fn the_last_line_of_a_field_is_found() {
        let mut t = Text::default();
        let st = Style { face: Face::Text, px: 16.0, weight: 400.0 };
        for light in [false, true] {
            for cursor in [false, true] {
                for (lines, word) in [
                    (vec!["ну привет как дела "], "дела"),
                    (vec!["первая строка сообщения", "вторая, и ёлки "], "ёлки"),
                    (vec!["я вообще не понимаю "], "понимаю"),
                ] {
                    let photo = field(&lines, light, cursor);
                    let line = last_line(&photo).unwrap();
                    assert_eq!(line.lines, lines.len(), "{lines:?} {line:?}");
                    let text = lines.last().unwrap().trim_end();
                    let end = 14.0 + t.width(text, st);
                    assert!((line.right as f32 - end).abs() <= 3.0, "{text:?} {light} {cursor}: {line:?}, not {end}");
                    // And the word itself, as the overlay then looks for it.
                    let h = (line.bottom - line.top) as f32 * 1.25;
                    let y = (line.top + line.bottom) as f32 / 2.0 - h / 2.0;
                    let wide = t.width(word, Style { px: h * 0.8, ..st });
                    let right = line.right as f32;
                    let (a, b) = find(&photo, y, h, right + 1.0, right, wide, 0).unwrap();
                    let at = 14.0 + t.width(&text[..text.rfind(word).unwrap()], st);
                    assert!((a - at).abs() < 4.0 && (b - end).abs() < 4.0, "{word}: {a}..{b}, not {at}..{end}");
                }
            }
        }
        // An empty field with its cursor and frame has no line.
        assert!(last_line(&field(&[""], false, false)).is_none());
    }

    /// A picture as a BMP file.
    fn bmp(path: &str, w: usize, h: usize, rgb: &[[u8; 3]]) {
        let row = (w * 3).div_ceil(4) * 4;
        let mut f = b"BM".to_vec();
        for v in [54 + row * h, 0, 54, 40, w, h, 1 | 24 << 16, 0, row * h, 2835, 2835, 0, 0] {
            f.extend((v as u32).to_le_bytes());
        }
        for y in (0..h).rev() {
            let from = f.len();
            for p in &rgb[y * w..(y + 1) * w] {
                f.extend([p[2], p[1], p[0]]);
            }
            f.resize(from + row, 0);
        }
        std::fs::write(path, f).unwrap();
    }

    /// FX_OUT=<dir> cargo test -p axelkeys -- --ignored --nocapture sheets: strips of moments to
    /// look at (dark on the left, light on the right), and the time a frame takes.
    #[test]
    #[ignore]
    fn sheets() {
        let out = std::env::var("FX_OUT").unwrap();
        const MOMENTS: [f32; 8] = [0.06, 0.15, 0.26, 0.38, 0.50, 0.63, 0.76, 0.90];
        for (name, hue, sat, shift) in [("silver", 210.0, 0.0, 0.0), ("colour", 196.0, 0.9, 0.7)] {
            let mut set = Settings::default();
            (set.effect_hue, set.effect_sat, set.effect_shift) = (hue, sat, shift);
            let look = Look::new(&set);
            for e in ALL {
                let pages = [false, true].map(|light| page("так красиво ", "красиво", 44.0, light));
                let (w, h) = (pages[0].0.w as usize, pages[0].0.h as usize);
                let mut all = vec![[0u8; 3]; w * 2 * h * MOMENTS.len()];
                for (side, (photo, x, ww, y, lh, _)) in pages.iter().enumerate() {
                    let o = Word::new(photo, *x, *y, *ww, *lh);
                    for (m, s) in MOMENTS.iter().enumerate() {
                        let mut c = Canvas::new(photo.w, photo.h);
                        draw(e, &mut c, photo, &o, *s, &look);
                        for (i, (p, q)) in c.px.iter().zip(&photo.sharp).enumerate() {
                            all[(m * h + i / w) * w * 2 + side * w + i % w] =
                                [2, 1, 0].map(|k| ((p[k] + q[k] * (1.0 - p[3])).clamp(0.0, 1.0) * 255.0) as u8);
                        }
                    }
                }
                bmp(&format!("{out}/{e:?}-{name}.bmp"), w * 2, h * MOMENTS.len(), &all);
            }
        }
        // Time of a frame on a word of an ordinary size, 220 x 60.
        for light in [false, true] {
            let (photo, x, w, y, h, _) = page("так красиво ", "красиво", 45.0, light);
            let o = Word::new(&photo, x, y, w, h);
            for e in ALL {
                // The first frame of a word also makes what the effect needs for all of them.
                let first = (0..5)
                    .map(|_| {
                        let o = Word::new(&photo, x, y, w, h);
                        let mut c = Canvas::new(photo.w, photo.h);
                        let start = std::time::Instant::now();
                        draw(e, &mut c, &photo, &o, 0.4, &look_usual());
                        std::hint::black_box(&c.px);
                        start.elapsed().as_secs_f32() * 1000.0
                    })
                    .fold(f32::MAX, f32::min);
                let (mut mean, mut worst) = (0.0f32, 0.0f32);
                for k in 0..40 {
                    // The best of five runs: other programs are busy too.
                    let ms = (0..5)
                        .map(|_| {
                            let mut c = Canvas::new(photo.w, photo.h);
                            let start = std::time::Instant::now();
                            draw(e, &mut c, &photo, &o, (k as f32 + 0.5) / 40.0, &look_usual());
                            std::hint::black_box(&c.px);
                            start.elapsed().as_secs_f32() * 1000.0
                        })
                        .fold(f32::MAX, f32::min);
                    mean += ms / 40.0;
                    worst = worst.max(ms);
                }
                println!(
                    "{e:?} light={light} word {w:.0}x{h:.0}: mean {mean:.2} ms, worst {worst:.2} ms, first {first:.2} ms"
                );
            }
        }
    }

    fn look_usual() -> Look {
        Look::new(&Settings::default())
    }
}
