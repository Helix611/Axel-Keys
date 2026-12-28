//! Glass controls. Everything is described anew each frame; only springs remember their state.
//! Sizes here are in points: the window scale is applied when shapes are stored.
use crate::gfx::{Frame, Gfx, Quad};
use crate::skin::{PANE_BEND, Skin};
use crate::text::{Face, Style, Text};
use rustc_hash::FxHashMap;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn has(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[1] >= self.y && p[0] < self.x + self.w && p[1] < self.y + self.h
    }
    pub fn grow(&self, d: f32) -> Rect {
        rect(self.x - d, self.y - d, self.w + d * 2.0, self.h + d * 2.0)
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// Drawing order. Panes bend the background, lenses bend the panes and the text on them.
#[derive(Clone, Copy)]
pub enum L {
    Pane = 0,
    Ink = 1,
    Lens = 2,
    Top = 3,
    Pop = 8,
    PopInk = 9,
}
/// How far a sheet over the page is above it.
const LIFT: usize = 4;

#[derive(Clone, Copy)]
struct Spring {
    x: f32,
    v: f32,
    frame: u64,
}

#[derive(Default, Clone)]
pub struct Events {
    pub mouse: [f32; 2],
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub wheel: f32,
    pub chars: Vec<char>,
    pub escape: bool,
    /// Presses of the up and down arrows: down counts up.
    pub arrows: i32,
    /// Ctrl+F.
    pub find: bool,
    /// A combination pressed while one is being chosen: modifiers and key.
    pub chord: Option<(u8, u16)>,
}

pub struct Ui {
    /// The part of the icon strip one icon takes, the icons it was built of and the picture it is.
    strip: [f32; 2],
    strip_of: (Vec<usize>, u64),
    wrapped: rustc_hash::FxHashMap<(u32, u32, u32, u32), rustc_hash::FxHashMap<String, Vec<String>>>,
    pub g: Gfx,
    pub t: Text,
    pub scale: f32,
    pub w: f32,
    pub h: f32,
    pub e: Events,
    pub dt: f32,
    pub time: f32,
    /// The clock of the background: true time, so that it flows evenly at any rate of frames.
    pub(crate) silk: f64,
    /// 0 dark, 1 light
    pub light: f32,
    /// The person's own colours for text and for highlights; none means black and white.
    pub tint: Option<[f32; 3]>,
    pub accent_color: Option<[f32; 3]>,
    pub eco: bool,
    /// Glass, shapes and movement as the person set them.
    pub skin: Skin,
    /// How strong a shade titles need on this background, 0 for none.
    pub halo: f32,
    /// Something is still moving, so the next frame must follow at once.
    pub moving: bool,
    pub hand: bool,
    /// Extra transparency and shift of everything drawn, for page changes.
    pub alpha: f32,
    pub clip: Rect,
    springs: FxHashMap<u64, Spring>,
    frame: u64,
    active: u64,
    /// Where the slider being dragged stands on the screen.
    pub held_at: Option<f32>,
    /// Characters for the next frame.
    later: Vec<char>,
    /// What is drawn now goes above the page, with panes, letters and lenses of its own.
    pub lifted: bool,
    layers: [Vec<Quad>; 10],
    tip: Option<(String, f32, f32)>,
    /// The last picture. While only the background flows it is shown again as it is.
    pub(crate) last: Frame,
}

/// The most time one frame may stand for. Longer is a stall, not a slow computer.
const LONGEST: f32 = 0.25;

/// How far the animations go in a frame that came after `dt` seconds. While something is already
/// moving that is the true time, so a movement lasts as long on a slow computer as on a fast one.
/// The first frame after a rest starts it gently: the rest was no part of the movement.
fn step(dt: f32, was_moving: bool) -> f32 {
    dt.clamp(0.001, if was_moving { LONGEST } else { 0.05 })
}

/// A weight on a spring after `dt` seconds: where it is and how fast. `bounce`: from 0, where it
/// stops dead, to 1, where it swings; one half is the usual.
fn swing(mut x: f32, mut v: f32, to: f32, stiff: f32, dt: f32, bounce: f32) -> (f32, f32) {
    let damp = 2.0 * stiff.sqrt() * (1.0 - 0.56 * bounce);
    // Small steps keep it calm when a frame is late.
    let n = (dt / 0.004).ceil();
    let h = dt / n;
    for _ in 0..n as u32 {
        v += ((to - x) * stiff - v * damp) * h;
        x += v * h;
    }
    (x, v)
}

pub fn id(x: impl Hash) -> u64 {
    let mut h = rustc_hash::FxHasher::default();
    x.hash(&mut h);
    h.finish() | 1
}

/// Side of a program's icon in pixels, and how many of them the one picture of a frame holds.
pub const ICON_SIDE: usize = 64;
const STRIP_COLS: usize = 8;
pub const STRIP_MOST: usize = STRIP_COLS * (2048 / ICON_SIDE);
pub const SOFT: f32 = 340.0;
pub const QUICK: f32 = 760.0;

impl Ui {
    pub fn new(g: Gfx, scale: f32, light: f32, eco: bool) -> Ui {
        Ui {
            strip: [0.0; 2],
            strip_of: (vec![], u64::MAX),
            wrapped: Default::default(),
            g,
            t: Text::default(),
            scale,
            w: 0.0,
            h: 0.0,
            e: Events::default(),
            dt: 0.016,
            time: 0.0,
            silk: 0.0,
            light,
            tint: None,
            accent_color: None,
            eco,
            skin: Skin::default(),
            halo: 0.0,
            moving: false,
            hand: false,
            alpha: 1.0,
            clip: Rect::default(),
            springs: FxHashMap::default(),
            frame: 0,
            active: 0,
            held_at: None,
            later: vec![],
            lifted: false,
            layers: Default::default(),
            tip: None,
            last: Frame::default(),
        }
    }

    pub fn set_eco(&mut self, eco: bool) {
        if self.eco != eco {
            self.eco = eco;
            self.springs.clear();
            self.g.set_eco(eco);
        }
    }

    pub fn begin(&mut self, w: f32, h: f32, e: Events, dt: f32) {
        (self.w, self.h, self.e) = (w, h, e);
        if !self.later.is_empty() {
            let new = std::mem::replace(&mut self.e.chars, std::mem::take(&mut self.later));
            self.e.chars.extend(new);
            self.moving = true;
        }
        self.dt = step(dt, self.moving);
        // After a pause it goes on from where it stood.
        self.silk += if dt < 0.5 { f64::from(dt * self.skin.back_speed) } else { 0.0 };
        self.time += dt.clamp(0.001, LONGEST);
        self.moving = false;
        self.hand = false;
        self.held_at = None;
        self.alpha = 1.0;
        self.lifted = false;
        self.clip = rect(-50.0, -50.0, w + 100.0, h + 100.0);
        self.frame += 1;
        for l in &mut self.layers {
            l.clear();
        }
        let f = self.frame;
        self.springs.retain(|_, s| s.frame + 240 > f);
    }

    /// Returns false when the window is covered.
    pub fn end(&mut self) -> bool {
        if let Some((s, x, y)) = self.tip.take() {
            self.draw_tip(&s, x, y);
        }
        if !self.e.down {
            self.active = 0;
        }
        let mut f = std::mem::take(&mut self.last);
        f.quads.clear();
        f.snaps.clear();
        for (i, l) in self.layers.iter().enumerate() {
            if !self.flat() && i % 2 == 0 && !l.is_empty() {
                f.snaps.push(f.quads.len() as u32);
            }
            f.quads.extend_from_slice(l);
        }
        let m = [self.e.mouse[0] * self.scale, self.e.mouse[1] * self.scale];
        self.last = f;
        self.g.animating = self.moving;
        self.g.draw(&self.last, self.silk, self.light, m, self.scale, true)
    }

    /// The same picture over a background that has moved on. Returns false when the window is covered.
    pub fn again(&mut self, dt: f32) -> bool {
        self.silk += if dt < 0.5 { f64::from(dt * self.skin.back_speed) } else { 0.0 };
        let m = [self.e.mouse[0] * self.scale, self.e.mouse[1] * self.scale];
        self.g.draw(&self.last, self.silk, self.light, m, self.scale, false)
    }

    /// Panes are plain: economy mode, or the glass is switched off.
    pub fn flat(&self) -> bool {
        self.eco || !self.skin.glass
    }

    // ----- movement -----

    /// Follow `to` like a weight on a spring; overshoots a little.
    pub fn spring(&mut self, id: u64, to: f32, stiff: f32) -> f32 {
        self.spring_from(id, to, stiff, to)
    }
    pub fn spring_from(&mut self, id: u64, to: f32, stiff: f32, from: f32) -> f32 {
        if self.eco || !self.skin.motion {
            return to;
        }
        let s = self.springs.entry(id).or_insert(Spring { x: from, v: 0.0, frame: 0 });
        s.frame = self.frame;
        (s.x, s.v) = swing(s.x, s.v, to, stiff, self.dt * self.skin.speed, self.skin.bounce);
        let near = 0.0015 * (1.0 + to.abs());
        if (s.x - to).abs() < near && s.v.abs() < near * 10.0 {
            (s.x, s.v) = (to, 0.0);
        } else {
            self.moving = true;
        }
        s.x
    }
    pub fn set_spring(&mut self, id: u64, x: f32) {
        if !self.eco {
            self.springs.insert(id, Spring { x, v: 0.0, frame: self.frame });
        }
    }

    // ----- colours -----

    /// Text colour: white on dark, black on light, or the person's own one.
    pub fn ink(&self, a: f32) -> [f32; 4] {
        let v = 1.0 - self.light;
        let v = v * 0.98 + 0.02 * (1.0 - v);
        match self.tint {
            Some(t) => {
                // Bright colours stay bright: only as much toward white or black as reading needs.
                let c = readable(t, [v; 3], self.light, 0.3);
                [c[0], c[1], c[2], a]
            }
            None => [v, v, v, a],
        }
    }
    /// The colour of what matters most: the caret, the speed, the line of a chart.
    pub fn accent(&self, a: f32) -> [f32; 4] {
        match self.accent_color {
            Some(t) => {
                let c = readable(t, self.ink(1.0)[..3].try_into().unwrap_or([1.0; 3]), self.light, 0.22);
                [c[0], c[1], c[2], a]
            }
            None => self.ink(a),
        }
    }
    /// The highlight colour for letters and thin marks: on white they need it darker than a fill.
    pub fn accent_text(&self, a: f32) -> [f32; 4] {
        match self.accent_color {
            Some(t) => {
                let ink = self.ink(1.0);
                let c = readable(t, [ink[0], ink[1], ink[2]], self.light, 0.22 + 0.23 * self.light);
                [c[0], c[1], c[2], a]
            }
            None => self.ink(a),
        }
    }
    /// A highlight colour of the person's own is chosen.
    pub fn tinted(&self) -> bool {
        self.accent_color.is_some()
    }
    /// Text or a mark on a fill of the highlight colour: dark on a bright colour, white on a deep
    /// one; on the usual colours, the colour of the paper.
    pub fn on_accent(&self, a: f32) -> [f32; 4] {
        if !self.tinted() {
            return self.paper(a);
        }
        let c = self.accent(1.0);
        let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        if lum > 0.62 { [0.06, 0.06, 0.07, a] } else { [1.0, 1.0, 1.0, a] }
    }
    pub fn paper(&self, a: f32) -> [f32; 4] {
        [self.light, self.light, self.light, a]
    }

    // ----- shapes -----

    fn layer(&self, l: L) -> usize {
        l as usize + if self.lifted && (l as usize) < LIFT { LIFT } else { 0 }
    }
    fn put(&mut self, l: L, q: Quad) {
        let l = self.layer(l);
        self.layers[l].push(q);
    }
    fn px(&self, r: Rect) -> [f32; 4] {
        let s = self.scale;
        [r.x * s, r.y * s, r.w * s, r.h * s]
    }
    fn clip_px(&self) -> [f32; 4] {
        let (c, s) = (self.clip, self.scale);
        [c.x * s, c.y * s, c.right() * s, c.bottom() * s]
    }
    /// The rounding of a shape, as much of it as the person likes. Small round marks stay round.
    fn rounded(&self, r: Rect, radius: f32) -> f32 {
        let most = r.w.min(r.h) / 2.0;
        let mark = r.w.max(r.h) < 13.0 || r.w == r.h && radius >= most && r.w < 30.0;
        if self.skin.round == 1.0 || mark { radius } else { (radius.min(most) * self.skin.round).min(most) }
    }
    fn faded(&self, mut c: [f32; 4]) -> [f32; 4] {
        c[3] *= self.alpha;
        c
    }

    pub fn fill(&mut self, l: L, r: Rect, radius: f32, c: [f32; 4]) {
        self.shade(l, r, radius, c, c);
    }
    pub fn shade(&mut self, l: L, r: Rect, radius: f32, top: [f32; 4], bottom: [f32; 4]) {
        let q = Quad {
            rect: self.px(r),
            clip: self.clip_px(),
            color: self.faded(top),
            color2: self.faded(bottom),
            a: [self.rounded(r, radius) * self.scale, 0.0, 0.0, 0.0],
            b: [0.0; 4],
        };
        self.put(l, q);
    }
    pub fn line(&mut self, l: L, r: Rect, radius: f32, width: f32, c: [f32; 4]) {
        let c = self.faded(c);
        let q = Quad {
            rect: self.px(r),
            clip: self.clip_px(),
            color: c,
            color2: c,
            a: [self.rounded(r, radius) * self.scale, width * self.scale, 0.0, 0.0],
            b: [0.0; 4],
        };
        self.put(l, q);
    }
    /// A straight line with round ends.
    #[allow(clippy::too_many_arguments)]
    pub fn segment(&mut self, l: L, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: [f32; 4]) {
        let k = self.scale;
        let w = width / 2.0 + 1.0;
        let r = rect(x0.min(x1) - w, y0.min(y1) - w, (x1 - x0).abs() + 2.0 * w, (y1 - y0).abs() + 2.0 * w);
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let c = self.faded(c);
        let q = Quad {
            rect: self.px(r),
            clip: self.clip_px(),
            color: c,
            color2: c,
            a: [0.0, width / 2.0 * k, 0.0, 4.0],
            b: [(x0 - cx) * k, (y0 - cy) * k, (x1 - cx) * k, (y1 - cy) * k],
        };
        self.put(l, q);
    }
    pub fn glow(&mut self, l: L, r: Rect, radius: f32, soft: f32, c: [f32; 4]) {
        if self.eco {
            return;
        }
        let c = self.faded(c);
        let q = Quad {
            rect: self.px(r),
            clip: self.clip_px(),
            color: c,
            color2: c,
            a: [self.rounded(r, radius) * self.scale, 0.0, soft * self.scale, 0.0],
            b: [0.0; 4],
        };
        self.put(l, q);
    }
    /// A column that grows from `base`: rounded on top, square at the bottom.
    pub fn column(&mut self, x: f32, w: f32, top: f32, base: f32, c: [f32; 4]) {
        let keep = self.clip;
        let bottom = keep.bottom().min(base);
        let mut clip = self.clip_px();
        clip[3] = bottom * self.scale;
        let c = self.faded(c);
        let q = Quad {
            rect: self.px(rect(x, top, w, base - top + 8.0)),
            clip,
            color: c,
            color2: c,
            a: [4.0f32.min(w / 2.0) * self.scale, 0.0, 0.0, 0.0],
            b: [1.0, 0.0, 0.0, 0.0],
        };
        self.put(L::Ink, q);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn glass(&mut self, l: L, r: Rect, radius: f32, bend: f32, blur: f32, tint: [f32; 4], rim: f32, shadow: f32) {
        self.glass_of(l, r, radius, bend, blur, tint, rim, shadow, 0.0, [0.0; 4]);
    }
    /// `touch`: how much it glows under a finger, plus 2 when no letters are read through it;
    /// `drops`: the sizes of two drops that flow into one, in the corners of `r`.
    #[allow(clippy::too_many_arguments)]
    pub fn glass_of(&mut self, l: L, r: Rect, radius: f32, bend: f32, blur: f32, mut tint: [f32; 4], rim: f32, shadow: f32, touch: f32, drops: [f32; 4]) {
        let sheet = matches!(l, L::Pane | L::Pop);
        if self.flat() {
            // Opaque panes carry the text; lighter overlays show selection and hover.
            let c = if sheet {
                let v = 0.10 + 0.90 * self.light;
                let c = self.glass_colour().map_or([v; 3], |c| c.map(|c| v + (c - v) * 0.22));
                [c[0], c[1], c[2], 1.0]
            } else {
                self.ink(0.15)
            };
            self.fill(l, r, radius, c);
            // A sheet over the page has the same colour as the page's: an edge tells them apart.
            if (self.lifted || !self.eco) && matches!(l, L::Pane) {
                let c = self.ink(if self.lifted { 0.16 } else { 0.07 });
                self.line(l, r, radius, 1.0, c);
            }
            return;
        }
        if let Some(c) = self.glass_colour() {
            // The dark theme keeps its glass dark and the light one pale: letters are read on it.
            let share = if sheet { 0.30 + 0.12 * self.light } else { 0.55 };
            (0..3).for_each(|i| tint[i] += (c[i] - tint[i]) * share);
        }
        let k = self.skin.density;
        tint[3] = if k <= 0.5 { tint[3] * k * 2.0 } else { tint[3] + (1.0 - tint[3]) * (k * 2.0 - 1.0) * if sheet { 0.96 } else { 0.5 } };
        let a = self.alpha;
        let q = Quad {
            rect: self.px(r),
            clip: self.clip_px(),
            color: [tint[0], tint[1], tint[2], a],
            color2: drops.map(|v| v * self.scale),
            a: [self.rounded(r, radius) * self.scale, touch, shadow * self.scale, 2.0],
            // A sheet over the page: frosted up to its rim.
            b: [bend, if sheet && !self.skin.classic && (self.lifted || matches!(l, L::Pop)) { 2.0 } else { blur }, tint[3], rim],
        };
        self.put(l, q);
    }
    fn glass_colour(&self) -> Option<[f32; 3]> {
        self.skin.colour.map(|c| c.map(|v| f32::from(v) / 255.0))
    }
    /// A ready picture, in screen pixels. There is room for one in a frame.
    pub fn picture(&mut self, l: L, r: Rect, radius: f32, w: i32, h: i32, px: &[u32]) {
        let uv = self.g.upload(w as u32, h as u32, px);
        let q = Quad {
            rect: self.px(r),
            clip: self.clip_px(),
            color: [1.0, 1.0, 1.0, self.alpha],
            color2: [0.0; 4],
            a: [radius * self.scale, 0.0, 0.0, 3.0],
            b: [uv[0], uv[1], 0.0, 0.0],
        };
        self.put(l, q);
    }
    /// The icons of a list, one picture for all of them: it takes the room of the one picture a
    /// frame has. `icon_cell` then draws one by its place in the list.
    pub fn icon_strip(&mut self, icons: &[Option<std::rc::Rc<Vec<u32>>>]) {
        let (size, cols) = (ICON_SIDE, STRIP_COLS);
        let shown: Vec<usize> = icons.iter().take(STRIP_MOST).map(|i| i.as_ref().map_or(0, |i| i.as_ptr() as usize)).collect();
        // Still the one picture the graphics hold: nothing to build or send.
        if shown == self.strip_of.0 && self.g.pictures == self.strip_of.1 {
            return;
        }
        let rows = icons.len().min(STRIP_MOST).div_ceil(cols);
        let mut px = vec![0u32; size * cols * size * rows];
        for (i, icon) in icons.iter().take(STRIP_MOST).enumerate() {
            let Some(icon) = icon else { continue };
            for y in 0..size {
                let at = ((i / cols) * size + y) * size * cols + (i % cols) * size;
                px[at..at + size].copy_from_slice(&icon[y * size..(y + 1) * size]);
            }
        }
        let uv = self.g.upload((size * cols) as u32, (size * rows) as u32, &px);
        self.strip = [uv[0] / cols as f32, uv[1] / rows.max(1) as f32];
        self.strip_of = (shown, self.g.pictures);
    }
    pub fn icon_cell(&mut self, l: L, r: Rect, cell: usize) {
        let [w, h] = self.strip;
        let q = Quad {
            rect: self.px(r),
            clip: self.clip_px(),
            color: [1.0, 1.0, 1.0, self.alpha],
            // The picture has its own shape: clear where it is clear.
            color2: [1.0, 0.0, 0.0, 0.0],
            a: [0.0, 0.0, 0.0, 3.0],
            b: [w, h, (cell % STRIP_COLS) as f32 * w, (cell / STRIP_COLS) as f32 * h],
        };
        self.put(l, q);
    }
    /// A large frosted sheet that carries text.
    pub fn pane(&mut self, r: Rect, radius: f32) {
        let t = 0.46 + 0.10 * self.light;
        // The old glass let a trace of the sharp picture through.
        let frost = if self.skin.classic { 0.92 } else { 1.0 };
        self.glass(L::Pane, r, radius, PANE_BEND, frost, self.paper(t), 1.0, 22.0);
    }
    /// A clear droplet that moves over a sheet.
    pub fn drop(&mut self, l: L, r: Rect, strength: f32) {
        self.drop_of(l, r, strength, 0.0, [0.0; 4]);
    }
    /// The same under a finger: `held` from 0 to 1 lights it from within.
    pub fn drop_held(&mut self, l: L, r: Rect, strength: f32, held: f32) {
        self.drop_of(l, r, strength, held.clamp(0.0, 1.0), [0.0; 4]);
    }
    /// The knob of a switch or a slider: nothing is written under it.
    fn knob(&mut self, r: Rect, strength: f32, held: f32) {
        self.drop_of(L::Lens, r, strength, 2.0 + held.clamp(0.0, 1.0), [0.0; 4]);
    }
    /// A drop on its way from `tail` to `head`, one above the other or side by side: while the two
    /// are apart they hang together like water.
    pub fn flow(&mut self, l: L, head: Rect, tail: Rect, strength: f32, held: f32) {
        let upright = (head.y - tail.y).abs() > (head.x - tail.x).abs();
        let (mut a, mut b) = if upright {
            (rect(head.x, tail.y, head.w, head.h), head)
        } else {
            (rect(tail.x, head.y, tail.w, head.h), head)
        };
        if a.x + a.y > b.x + b.y {
            (a, b) = (b, a);
        }
        let all = rect(a.x.min(b.x), a.y.min(b.y), a.right().max(b.right()) - a.x.min(b.x), a.bottom().max(b.bottom()) - a.y.min(b.y));
        // One inside the other is a single drop.
        let one = a.right() >= b.right() - 0.3 && a.bottom() >= b.bottom() - 0.3 || (all.w - head.w).max(all.h - head.h) < 0.6;
        if one || self.flat() || self.skin.classic {
            return self.drop_of(l, head, strength, held.clamp(0.0, 1.0), [0.0; 4]);
        }
        self.drop_of(l, all, strength, held.clamp(0.0, 1.0), [a.w, a.h, b.w, b.h]);
    }
    fn drop_of(&mut self, l: L, r: Rect, strength: f32, touch: f32, drops: [f32; 4]) {
        let v = 1.0 - self.light * 0.15;
        let tint = [v, v, v, 0.10 + 0.32 * self.light];
        let round = if drops[1] > 0.0 { drops[1].min(drops[3]) } else { r.h } / 2.0;
        self.glass_of(l, r, round, 16.0 * strength, 0.35, tint, 1.15, 9.0, touch, drops);
    }

    // ----- text -----

    pub fn style(&self, size: f32, weight: f32) -> Style {
        Style { face: Face::Text, px: size * self.skin.text * self.scale, weight }
    }
    /// Larger letters keep their middle where it was, not their foot.
    fn foot(&self, y: f32, size: f32) -> f32 {
        y + size * (self.skin.text - 1.0) * 0.35
    }
    /// `y` is the baseline. Returns the width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, l: L, s: &str, x: f32, y: f32, size: f32, weight: f32, a: f32) -> f32 {
        let c = self.ink(a);
        self.text_c(l, s, x, y, size, weight, c)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn text_c(&mut self, l: L, s: &str, x: f32, y: f32, size: f32, weight: f32, c: [f32; 4]) -> f32 {
        let st = self.style(size, weight);
        let (c, clip, k) = (self.faded(c), self.clip_px(), self.scale);
        let (l, y) = (self.layer(l), self.foot(y, size));
        self.g.text(&mut self.layers[l], &mut self.t, s, st, x * k, y * k, c, clip) / k
    }
    /// Text in the even-width face.
    #[allow(clippy::too_many_arguments)]
    pub fn mono(&mut self, l: L, s: &str, x: f32, y: f32, size: f32, weight: f32, c: [f32; 4]) -> f32 {
        let st = Style { face: Face::Mono, px: size * self.skin.text * self.scale, weight };
        let (c, clip, k) = (self.faded(c), self.clip_px(), self.scale);
        let (l, y) = (self.layer(l), self.foot(y, size));
        self.g.text(&mut self.layers[l], &mut self.t, s, st, x * k, y * k, c, clip) / k
    }
    pub fn mono_width(&mut self, s: &str, size: f32, weight: f32) -> f32 {
        let st = Style { face: Face::Mono, px: size * self.skin.text * self.scale, weight };
        self.t.width(s, st) / self.scale
    }
    pub fn width(&mut self, s: &str, size: f32, weight: f32) -> f32 {
        let st = self.style(size, weight);
        self.t.width(s, st) / self.scale
    }
    #[allow(clippy::too_many_arguments)]
    pub fn center(&mut self, l: L, s: &str, cx: f32, y: f32, size: f32, weight: f32, c: [f32; 4]) {
        let w = self.width(s, size, weight);
        self.text_c(l, s, cx - w / 2.0, y, size, weight, c);
    }
    pub fn icon(&mut self, l: L, c: char, cx: f32, cy: f32, size: f32, color: [f32; 4]) {
        let st = Style { face: crate::text::icon_face(c), px: size * self.scale, weight: 400.0 };
        let (color, clip, k) = (self.faded(color), self.clip_px(), self.scale);
        let x = cx - size / 2.0;
        let l = self.layer(l);
        self.g.text(
            &mut self.layers[l],
            &mut self.t,
            c.encode_utf8(&mut [0; 4]),
            st,
            x * k,
            (cy + size / 2.0) * k,
            color,
            clip,
        );
    }
    pub fn wrap(&mut self, s: &str, width: f32, size: f32, weight: f32) -> Vec<String> {
        let st = self.style(size, weight);
        let key = (width.to_bits(), st.px.to_bits(), st.weight.to_bits(), self.scale.to_bits());
        if let Some(lines) = self.wrapped.get(&key).and_then(|by_text| by_text.get(s)) {
            return lines.clone();
        }
        let mut lines = vec![String::new()];
        for word in s.split(' ') {
            let last = lines.last_mut().expect("never empty");
            let joined = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
            if !last.is_empty() && self.t.layout(&joined, st, |_, _| {}) / self.scale > width {
                lines.push(word.to_string());
            } else {
                *last = joined;
            }
        }
        if self.wrapped.values().map(|by_text| by_text.len()).sum::<usize>() >= 600 {
            self.wrapped.clear();
        }
        self.wrapped.entry(key).or_default().insert(s.to_string(), lines.clone());
        lines
    }
    /// Several lines of text; `y` is the first baseline. Returns the height used.
    #[allow(clippy::too_many_arguments)]
    pub fn paragraph(&mut self, s: &str, x: f32, y: f32, width: f32, size: f32, weight: f32, a: f32) -> f32 {
        let lines = self.wrap(s, width, size, weight);
        let step = (size * self.skin.text * 1.42).round();
        for (i, line) in lines.iter().enumerate() {
            self.text(L::Ink, line, x, y + i as f32 * step, size, weight, a);
        }
        lines.len() as f32 * step
    }

    // ----- input -----

    pub fn hover(&self, r: Rect) -> bool {
        r.has(self.e.mouse) && self.clip.has(self.e.mouse)
    }
    /// Press behaviour of a control: (held, clicked).
    pub fn press(&mut self, id: u64, r: Rect) -> (bool, bool) {
        // What has faded out of sight, as around a test being typed, takes no clicks.
        let over = self.alpha > 0.05 && self.hover(r);
        if over && (self.active == 0 || self.active == id) {
            self.hand = true;
        }
        if over && self.e.pressed && self.active == 0 {
            self.active = id;
        }
        let mine = self.active == id;
        (mine && self.e.down, mine && over && self.e.released)
    }
    pub fn tip(&mut self, s: String, x: f32, y: f32) {
        self.tip = Some((s, x, y));
    }
    fn draw_tip(&mut self, s: &str, x: f32, y: f32) {
        self.lifted = false;
        self.alpha = 1.0;
        self.clip = rect(0.0, 0.0, self.w, self.h);
        let lines: Vec<&str> = s.split('\n').collect();
        let w = lines.iter().map(|l| self.width(l, 12.5, 500.0)).fold(0.0, f32::max) + 24.0;
        let h = 12.0 + lines.len() as f32 * 18.0;
        let x = (x - w / 2.0).clamp(8.0, self.w - w - 8.0);
        let y = (y - h - 8.0).max(8.0);
        let t = self.paper(0.62);
        self.glass(L::Pop, rect(x, y, w, h), 12.0, 14.0, 0.95, t, 1.0, 10.0);
        for (i, l) in lines.iter().enumerate() {
            let (a, wt) = if i == 0 { (1.0, 600.0) } else { (0.72, 450.0) };
            self.text(L::PopInk, l, x + 12.0, y + 19.0 + i as f32 * 18.0, 12.5, wt, a);
        }
    }

    // ----- controls -----

    pub fn toggle(&mut self, key: u64, x: f32, cy: f32, on: &mut bool) -> bool {
        let (w, h) = (46.0, 26.0);
        let r = rect(x, cy - h / 2.0, w, h);
        let (held, click) = self.press(key, r.grow(8.0));
        if click {
            *on = !*on;
        }
        let k = self.spring(key, if *on { 1.0 } else { 0.0 }, QUICK);
        let p = self.spring(key ^ 2, if held { 1.0 } else { 0.0 }, QUICK).clamp(0.0, 1.2);
        let m = k.clamp(0.0, 1.0);
        let off = self.ink(0.16 * (1.0 - m));
        self.fill(L::Ink, r, h / 2.0, off);
        let full = self.accent(m);
        self.fill(L::Ink, r, h / 2.0, full);
        let (kw, kh) = (20.0 + p * 14.0, 20.0 + p * 12.0);
        let cx = x + 13.0 + k * (w - 26.0);
        let knob = rect(cx - kw / 2.0, cy - kh / 2.0, kw, kh);
        // At rest the knob is solid, under the finger it turns into a glass drop.
        let solid = (1.0 - p).clamp(0.0, 1.0);
        let (a, b) = (self.ink(0.0), self.on_accent(0.0));
        let c = [a[0] * (1.0 - m) + b[0] * m, a[1] * (1.0 - m) + b[1] * m, a[2] * (1.0 - m) + b[2] * m, solid];
        self.fill(L::Ink, knob, kh / 2.0, c);
        if p > 0.02 {
            let keep = self.alpha;
            self.alpha *= p.min(1.0);
            self.knob(knob, 1.0, p);
            self.alpha = keep;
        }
        click
    }

    /// True while the value changes.
    pub fn slider(&mut self, key: u64, r: Rect, v: &mut f32, lo: f32, hi: f32) -> bool {
        self.slide(key, r, v, lo, hi, None)
    }
    /// `paint` gives the colour of the track at a place from 0 to 1.
    pub fn slide(
        &mut self,
        key: u64,
        r: Rect,
        v: &mut f32,
        lo: f32,
        hi: f32,
        paint: Option<&dyn Fn(f32) -> [f32; 3]>,
    ) -> bool {
        let cy = r.y + r.h / 2.0;
        let (held, _) = self.press(key, rect(r.x - 10.0, cy - 16.0, r.w + 20.0, 32.0));
        let mut changed = false;
        if held {
            self.held_at = Some(cy);
            let n = lo + ((self.e.mouse[0] - r.x) / r.w).clamp(0.0, 1.0) * (hi - lo);
            changed = (n - *v).abs() > 1e-4;
            *v = n;
        }
        let k = self.spring(key, ((*v - lo) / (hi - lo)).clamp(0.0, 1.0), if held { 1400.0 } else { QUICK });
        let p = self.spring(key ^ 2, if held { 1.0 } else { 0.0 }, QUICK).clamp(0.0, 1.2);
        let x = r.x + k * r.w;
        if let Some(paint) = paint {
            let n = 48;
            let step = r.w / n as f32;
            for i in 0..n {
                let [a, b, c] = paint((i as f32 + 0.5) / n as f32);
                let end = i == 0 || i == n - 1;
                let h = if end { 6.0 } else { 8.0 };
                let part = rect(r.x + i as f32 * step, cy - h / 2.0, step + 0.5, h);
                self.fill(L::Ink, part, if end { 2.0 } else { 0.0 }, [a, b, c, 1.0]);
            }
        } else {
            let c = self.ink(0.16);
            self.fill(L::Ink, rect(r.x, cy - 3.0, r.w, 6.0), 3.0, c);
            let c = self.accent(1.0);
            self.fill(L::Ink, rect(r.x, cy - 3.0, (x - r.x).max(6.0), 6.0), 3.0, c);
        }
        let (kw, kh) = (30.0 + p * 10.0, 20.0 + p * 10.0);
        let knob = rect(x - kw / 2.0, cy - kh / 2.0, kw, kh);
        let c = self.ink((1.0 - p).clamp(0.0, 1.0));
        self.glow(L::Ink, knob, kh / 2.0, 5.0, [0.0, 0.0, 0.0, 0.22]);
        self.fill(L::Ink, knob, kh / 2.0, c);
        if p > 0.02 {
            let keep = self.alpha;
            self.alpha *= p.min(1.0);
            self.knob(knob, 1.1, p);
            self.alpha = keep;
        }
        changed
    }

    /// A row of choices with a drop of glass over the chosen one. Returns true when changed.
    pub fn choice(&mut self, key: u64, x: f32, cy: f32, names: &[&str], now: &mut usize) -> bool {
        let widths: Vec<f32> = names.iter().map(|n| self.width(n, 13.0, 550.0) + 28.0).collect();
        let total: f32 = widths.iter().sum::<f32>() + 6.0;
        let h = 34.0;
        let c = self.ink(0.10);
        self.fill(L::Ink, rect(x, cy - h / 2.0, total, h), h / 2.0, c);
        let mut at = x + 3.0;
        let mut hit = false;
        let mut target = (at, widths[0]);
        let spots: Vec<(f32, f32)> = widths
            .iter()
            .map(|w| {
                let s = (at, *w);
                at += w;
                s
            })
            .collect();
        let mut held_any = false;
        for (i, s) in spots.iter().enumerate() {
            let (held, click) = self.press(key + 10 + i as u64 * 2, rect(s.0, cy - h / 2.0, s.1, h));
            held_any |= held;
            if click && *now != i {
                *now = i;
                hit = true;
            }
            if i == *now {
                target = *s;
            }
        }
        let px = self.spring(key, target.0, 620.0);
        let pw = self.spring(key ^ 2, target.1, 620.0);
        // What stays behind for a moment, and the water between.
        let (tx, tw) = (self.spring(key ^ 6, target.0, 330.0), self.spring(key ^ 7, target.1, 330.0));
        let p = self.spring(key ^ 4, if held_any { 1.0 } else { 0.0 }, QUICK);
        // The drop stretches along its way.
        let far = ((px - target.0).abs() / 60.0).min(1.0) * 10.0;
        if *now >= names.len() {
            // None of them: the names stand alone.
        } else if self.tinted() {
            // The highlight colour under the glass.
            let c = self.accent(1.0);
            self.fill(L::Top, rect(px - far / 2.0, cy - 14.0, pw + far, 28.0), 14.0, c);
        }
        let head = rect(px - p * 3.0 - far / 2.0, cy - 14.0 - p * 3.0, pw + p * 6.0 + far, 28.0 + p * 6.0);
        if *now < names.len() {
            self.flow(L::Lens, head, rect(tx - p * 3.0, head.y, tw + p * 6.0, head.h), 1.0, p);
        }
        for (i, s) in spots.iter().enumerate() {
            let a = self.spring(key + 11 + i as u64 * 2, if i == *now { 1.0 } else { 0.70 }, QUICK);
            let c = if self.tinted() && *now < names.len() {
                // Under the colour the chosen name turns readable on it; the way is short.
                // As much as the colour covers the name: a wide neighbour of a narrow one stays as it is.
                let m = (((s.0 + s.1).min(px + pw) - s.0.max(px)) / s.1.max(1.0)).clamp(0.0, 1.0);
                let (i, o) = (self.ink(a), self.on_accent(1.0));
                std::array::from_fn(|q| i[q] * (1.0 - m) + o[q] * m)
            } else {
                self.ink(a)
            };
            self.center(L::Top, names[i], s.0 + s.1 / 2.0, cy + 4.6, 13.0, 550.0, c);
        }
        hit
    }
    /// The same in letters as much smaller as it takes to fit into `room`.
    pub fn choice_within(&mut self, key: u64, x: f32, cy: f32, names: &[&str], now: &mut usize, room: f32) -> bool {
        let usual = self.skin.text;
        while self.choice_width(names) > room && self.skin.text > 0.75 {
            self.skin.text -= 0.02;
        }
        let hit = self.choice(key, x, cy, names, now);
        self.skin.text = usual;
        hit
    }
    pub fn choice_width(&mut self, names: &[&str]) -> f32 {
        names.iter().map(|n| self.width(n, 13.0, 550.0) + 28.0).sum::<f32>() + 6.0
    }

    /// `solid` is the one main button of a screen.
    pub fn button(&mut self, key: u64, x: f32, cy: f32, label: &str, solid: bool) -> bool {
        let w = self.button_width(label);
        let h = 36.0;
        let r = rect(x, cy - h / 2.0, w, h);
        let (held, click) = self.press(key, r);
        let p = self.spring(key, if held { 1.0 } else { 0.0 }, QUICK);
        let o = self.spring(key ^ 2, if self.hover(r) { 1.0 } else { 0.0 }, SOFT);
        // Under a finger it gives like jelly: wider and flatter, and it swings back.
        let (gx, gy) = (1.5 * o + 2.5 * p, 1.5 * o - 2.0 * p);
        let r = rect(r.x - gx, r.y - gy, r.w + gx * 2.0, r.h + gy * 2.0);
        let c = if solid {
            let c = self.accent(1.0);
            let k = self.accent(0.16 + 0.12 * o);
            self.glow(L::Ink, r, r.h / 2.0, 10.0 + 4.0 * o, k);
            self.fill(L::Ink, r, r.h / 2.0, c);
            self.on_accent(1.0)
        } else {
            self.drop_held(L::Lens, r, 1.0, p);
            self.ink(1.0)
        };
        self.center(if solid { L::Ink } else { L::Top }, label, x + w / 2.0, cy + 4.8, 13.5, 600.0, c);
        click
    }
    /// A solid button on a chosen, already filled card: its colours are the other way round.
    pub fn button_on_fill(&mut self, key: u64, x: f32, cy: f32, label: &str) -> bool {
        let r = rect(x, cy - 18.0, self.button_width(label), 36.0);
        let (held, click) = self.press(key, r);
        let p = self.spring(key, if held { 1.0 } else { 0.0 }, QUICK);
        let o = self.spring(key ^ 2, if self.hover(r) { 1.0 } else { 0.0 }, SOFT);
        let b = r.grow(1.5 * o - 2.5 * p);
        let c = self.paper(1.0);
        self.fill(L::Ink, b, b.h / 2.0, c);
        let c = self.ink(1.0);
        self.center(L::Ink, label, r.x + r.w / 2.0, cy + 4.8, 13.5, 600.0, c);
        click
    }
    /// A small button with only an icon.
    pub fn round(&mut self, key: u64, cx: f32, cy: f32, icon: char, size: f32) -> bool {
        let r = rect(cx - size / 2.0, cy - size / 2.0, size, size);
        let (held, click) = self.press(key, r);
        let o = self.spring(key, if self.hover(r) { 1.0 } else { 0.0 }, QUICK).clamp(0.0, 1.0);
        let p = self.spring(key ^ 2, if held { 1.0 } else { 0.0 }, QUICK);
        let c = self.ink(0.09 + 0.10 * o);
        self.fill(L::Ink, r.grow(o - 2.0 * p), size / 2.0 + 1.0, c);
        let c = self.ink(0.82 + 0.18 * o);
        self.icon(L::Ink, icon, cx, cy, size * 0.38, c);
        click
    }

    /// One line to type into. Returns true on Enter. `on`: it has the cursor.
    pub fn field(&mut self, key: u64, r: Rect, text: &mut String, hint: &str, on: &mut bool) -> bool {
        const MOST: usize = 200;
        let (_, click) = self.press(key, r);
        if click {
            *on = true;
        } else if self.e.pressed && !self.hover(r) {
            *on = false;
        }
        let mut enter = false;
        if *on {
            let mut typed = std::mem::take(&mut self.e.chars).into_iter();
            while !enter && let Some(c) = typed.next() {
                match c {
                    '\u{8}' => {
                        text.pop();
                    }
                    // Ctrl+Backspace, Ctrl+V
                    '\u{7f}' => text.clear(),
                    '\u{16}' => {
                        let room = MOST.saturating_sub(text.chars().count());
                        text.extend(crate::window::pasted().chars().filter(|c| !c.is_control()).take(room));
                    }
                    '\r' | '\n' | '\t' => enter = true,
                    c if !c.is_control() && text.chars().count() < MOST => text.push(c),
                    _ => {}
                }
            }
            // What was typed after Enter belongs to the next line.
            self.later.extend(typed);
        }
        let k = self.spring(key, if *on { 1.0 } else { 0.0 }, QUICK).clamp(0.0, 1.0);
        let o = self.spring(key ^ 2, if self.hover(r) { 1.0 } else { 0.0 }, QUICK).clamp(0.0, 1.0);
        let c = self.ink(0.07 + 0.03 * o + 0.03 * k);
        self.fill(L::Ink, r, r.h / 2.0, c);
        let c = self.ink(0.10 + 0.45 * k);
        self.line(L::Ink, r, r.h / 2.0, 1.0 + 0.5 * k, c);
        let (x, base, size) = (r.x + 16.0, r.y + r.h / 2.0 + 5.0, 14.0);
        if text.is_empty() {
            self.text(L::Ink, hint, x, base, size, 450.0, 0.45);
        }
        // Keep the end of a long line in view.
        let mut shown = text.as_str();
        while self.width(shown, size, 480.0) > r.w - 36.0 {
            shown = &shown[shown.chars().next().map_or(0, char::len_utf8)..];
        }
        let w = self.text(L::Ink, shown, x, base, size, 480.0, 1.0);
        if *on {
            let blink = if self.eco { 1.0 } else { ((self.time * 4.2).sin() * 2.0 + 0.8).clamp(0.0, 1.0) };
            let c = self.ink(blink);
            let cx = self.spring(key ^ 4, x + w + 1.0, 1600.0);
            self.fill(L::Ink, rect(cx, r.y + r.h / 2.0 - 9.0, 1.8, 18.0), 0.9, c);
        }
        enter
    }

    pub fn button_width(&mut self, label: &str) -> f32 {
        (self.width(label, 13.5, 600.0) + 40.0).max(96.0)
    }
}

/// A colour moved toward `base` until it stands out from the background by `gap` in lightness, so
/// text stays readable whatever the person picked.
pub fn readable(c: [f32; 3], base: [f32; 3], light: f32, gap: f32) -> [f32; 3] {
    let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let bg = light;
    for k in 0..=10 {
        let t = k as f32 / 10.0;
        let m = [c[0] + (base[0] - c[0]) * t, c[1] + (base[1] - c[1]) * t, c[2] + (base[2] - c[2]) * t];
        if (lum(m) - bg).abs() >= gap {
            return m;
        }
    }
    base
}

#[test]
fn own_colours_stay_readable() {
    // Yellow on white is moved toward black; on black it stays.
    let y = [1.0, 0.85, 0.1];
    assert_eq!(readable(y, [1.0; 3], 0.0, 0.55), y);
    let on_white = readable(y, [0.0; 3], 1.0, 0.55);
    assert!(on_white[0] < 0.7, "{on_white:?}");
}

#[test]
fn movements_last_the_same_on_any_computer() {
    // Half a second of a spring at 120, 30, 8 and 4 pictures a second.
    for stiff in [60.0, SOFT, QUICK, 1400.0, 1600.0] {
        let at = |frames: u32| {
            let dt = step(0.5 / frames as f32, true);
            (0..frames).fold((0.0, 0.0), |(x, v), _| swing(x, v, 1.0, stiff, dt, 0.5)).0
        };
        let fast = at(60);
        for frames in [15, 4, 2] {
            assert!((at(frames) - fast).abs() < 0.03, "{stiff}: {} against {fast} in {frames} frames", at(frames));
        }
    }
    assert_eq!(step(0.116, true), 0.116);
    assert_eq!(step(0.7, false), 0.05);
}
