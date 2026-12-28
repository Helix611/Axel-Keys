//! How the window looks: its glass, shapes, background and movement. Plain numbers, each with its
//! limits, so that a damaged or foreign file cannot bring in anything else. The profile of the
//! glass edge is worked out here once and goes to the graphics card as a small table.

/// How finely glass is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quality {
    /// By the graphics mode and by what the computer can do.
    #[default]
    Auto,
    /// Several looks at the background, and colours part at the rim.
    Full,
    /// One look, no parting colours.
    Medium,
    /// Nothing bends.
    Simple,
}

/// What a look consists of. Lengths are in points of the window, shares from 0 to 1, and a 1 where
/// it says "times" is the usual amount.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Skin {
    /// Off: plain solid panes, and nothing is prepared for glass.
    pub glass: bool,
    pub quality: Quality,
    /// The profile and the light of the glass before 1.9.2.
    pub classic: bool,
    /// Colour of the glass; none follows the theme.
    pub colour: Option<[u8; 3]>,
    /// The interface moves; off, everything changes at once.
    pub motion: bool,
    /// Colour of the light that follows the pointer; none is white.
    pub near_colour: Option<[u8; 3]>,

    /// Times: how far the picture is bent.
    pub bend: f32,
    /// Width of the rounded edge.
    pub edge: f32,
    /// Its shape: 2 is a quarter of a circle, more is flatter with a steeper rim.
    pub curve: f32,
    pub frost: f32,
    /// How much of the tint lies on the background; 0.5 is what each pane asks for.
    pub density: f32,
    /// Times: brightness of the highlights.
    pub shine: f32,
    /// Where the light comes from: degrees clockwise from above.
    pub sun: f32,
    /// Times: how far the colours part at the rim.
    pub rainbow: f32,
    /// Times.
    pub shadow: f32,
    /// A thin bright line along the rim.
    pub outline: f32,

    /// Times: rounding of the corners.
    pub round: f32,
    /// Between the cards.
    pub gap: f32,
    /// Times: height of the rows.
    pub rows: f32,
    /// Times: size of the text, and of everything.
    pub text: f32,
    pub size: f32,

    /// Times.
    pub back_bright: f32,
    pub back_blur: f32,
    pub back_speed: f32,

    /// Times.
    pub speed: f32,
    /// How springy movement is.
    pub bounce: f32,

    /// Times: how bright the rims near the pointer are, and how far from it.
    pub near: f32,
    pub near_far: f32,
}

impl Default for Skin {
    fn default() -> Skin {
        Skin {
            glass: true,
            quality: Quality::Auto,
            classic: false,
            colour: None,
            motion: true,
            near_colour: None,
            bend: 1.0,
            edge: 34.0,
            curve: 4.0,
            frost: 0.7,
            density: 0.5,
            shine: 1.0,
            sun: 330.0,
            rainbow: 1.0,
            shadow: 1.0,
            outline: 0.0,
            round: 1.0,
            gap: 14.0,
            rows: 1.0,
            text: 1.0,
            size: 1.0,
            back_bright: 1.0,
            back_blur: 0.0,
            back_speed: 1.0,
            speed: 1.0,
            bounce: 0.5,
            near: 1.0,
            near_far: 1.0,
        }
    }
}

/// Entries of the table along the edge, one more than its steps.
pub const TABLE: usize = 33;
/// Rows of four numbers in `Skin::uniform`.
pub const UNIFORM: usize = 4 + TABLE;
/// Refraction of glass, and how much further than it red and blue go to either side.
const GLASS: f32 = 1.51;
pub const PART: f32 = 0.10;
/// What `Ui::pane` asks for; the edge is worked out for it.
pub const PANE_BEND: f32 = 46.0;

/// A number with its name in files and its limits.
pub struct Number<'a> {
    pub name: &'static str,
    pub value: &'a mut f32,
    pub low: f32,
    pub high: f32,
}

impl Skin {
    /// Every number of a look. The order is that of the packet of the Linux window: new ones go last.
    pub fn numbers(&mut self) -> [Number<'_>; 22] {
        let n = |name, value, low, high| Number { name, value, low, high };
        [
            n("bend", &mut self.bend, 0.0, 2.0),
            n("edge", &mut self.edge, 8.0, 60.0),
            n("curve", &mut self.curve, 2.0, 7.0),
            n("frost", &mut self.frost, 0.0, 1.0),
            n("density", &mut self.density, 0.0, 1.0),
            n("shine", &mut self.shine, 0.0, 2.0),
            n("sun", &mut self.sun, 0.0, 360.0),
            n("rainbow", &mut self.rainbow, 0.0, 2.0),
            n("shadow", &mut self.shadow, 0.0, 2.0),
            n("outline", &mut self.outline, 0.0, 1.0),
            n("round", &mut self.round, 0.0, 2.0),
            n("gap", &mut self.gap, 6.0, 24.0),
            n("rows", &mut self.rows, 0.85, 1.4),
            n("text", &mut self.text, 0.9, 1.2),
            n("size", &mut self.size, 0.8, 1.5),
            n("back_bright", &mut self.back_bright, 0.3, 1.7),
            n("back_blur", &mut self.back_blur, 0.0, 1.0),
            n("back_speed", &mut self.back_speed, 0.0, 3.0),
            n("speed", &mut self.speed, 0.4, 3.0),
            n("bounce", &mut self.bounce, 0.0, 1.0),
            n("near", &mut self.near, 0.0, 3.0),
            n("near_far", &mut self.near_far, 0.3, 2.5),
        ]
    }

    /// Everything back within its limits; what is no number at all becomes the usual one.
    pub fn tidy(mut self) -> Skin {
        let mut usual = Skin::default();
        for (n, u) in self.numbers().into_iter().zip(usual.numbers()) {
            *n.value = if n.value.is_finite() { n.value.clamp(n.low, n.high) } else { *u.value };
        }
        self
    }

    // ----- ready looks: only the glass differs -----

    /// As it was up to 1.9.1.
    pub fn old() -> Skin {
        Skin { classic: true, edge: 26.0, outline: 1.0, frost: 0.8, ..Skin::default() }
    }
    pub fn soft() -> Skin {
        Skin { bend: 0.45, edge: 30.0, curve: 2.6, frost: 0.95, density: 0.6, shine: 0.6, rainbow: 0.0, shadow: 0.8, ..Skin::default() }
    }
    pub fn liquid() -> Skin {
        Skin::default()
    }

    /// Take the glass of another look and leave the rest.
    pub fn take_glass(&mut self, from: &Skin) {
        *self = Skin {
            glass: self.glass,
            quality: self.quality,
            classic: from.classic,
            colour: from.colour,
            bend: from.bend,
            edge: from.edge,
            curve: from.curve,
            frost: from.frost,
            density: from.density,
            shine: from.shine,
            sun: from.sun,
            rainbow: from.rainbow,
            shadow: from.shadow,
            outline: from.outline,
            ..*self
        };
    }
    pub fn same_glass(&self, other: &Skin) -> bool {
        let mut s = *self;
        s.take_glass(other);
        s == *self
    }
    pub fn take_shape(&mut self, from: &Skin) {
        (self.round, self.gap, self.rows, self.text, self.size) = (from.round, from.gap, from.rows, from.text, from.size);
    }
    pub fn take_back(&mut self, from: &Skin) {
        (self.back_bright, self.back_blur, self.back_speed) = (from.back_bright, from.back_blur, from.back_speed);
    }
    pub fn take_near(&mut self, from: &Skin) {
        (self.near, self.near_far, self.near_colour) = (from.near, from.near_far, from.near_colour);
    }
    pub fn take_motion(&mut self, from: &Skin) {
        (self.motion, self.speed, self.bounce) = (from.motion, from.speed, from.bounce);
    }

    // ----- what the drawing asks for -----

    /// The direction the light comes from, as seen on the screen.
    pub fn sun(&self) -> [f32; 2] {
        let a = self.sun.to_radians();
        [a.sin(), -a.cos()]
    }

    /// How many times the picture under the glass is halved for its blur, at this scale. Not whole:
    /// the last halving comes in gradually.
    pub fn halvings(&self, scale: f32) -> f32 {
        if self.frost <= 0.0 { 0.0 } else { (self.frost * 5.0 + scale.max(0.5).log2()).clamp(0.05, 6.0) }
    }

    /// The edge from its rim (0) to where it ends (1), at `t = (i / 32)^2` so that the steep rim gets
    /// most of the entries: how far the picture is moved inwards, in widths of the edge; how fast
    /// that changes; how much the surface leans (the sine); how much of the frost is there.
    pub fn table(&self) -> [[f32; 4]; TABLE] {
        let at = |i: usize| (i as f32 / (TABLE - 1) as f32).powi(2);
        let moved = |t: f32| if self.classic { self.bend * PANE_BEND / 26.0 * (1.0 - t).powf(self.curve) } else { self.bend * bent(t, self.curve) };
        std::array::from_fn(|i| {
            let t = at(i);
            let (a, b) = ((t - 0.004).max(0.0), (t + 0.004).min(1.0));
            let speed = (moved(b) - moved(a)) / (b - a);
            // Clear at the rim, where the picture is pressed together. Where it is stretched, and
            // sharp things would become long blots, half way; frosted from where the glass is flat.
            let frost = if self.classic { 1.0 } else { 0.5 * smooth(0.06, 0.26, t) + 0.5 * smooth(0.42, 0.86, t) };
            [moved(t), speed.clamp(-12.0, 12.0), lean(t, self.curve), frost]
        })
    }

    /// Everything the shader asks about the look, after the colours of the background: see `Globals`
    /// in `glass.wgsl`. `level`: how finely; `share`: of the blurred picture; `edge`: `table()`.
    pub fn uniform(&self, level: u8, share: f32, edge: &[[f32; 4]; TABLE]) -> [[f32; 4]; UNIFORM] {
        let hand = self.near_colour.map_or([1.0; 3], |c| c.map(|v| f32::from(v) / 255.0));
        let mut out = [[0.0; 4]; UNIFORM];
        out[0] = [self.edge, f32::from(level), self.rainbow, if self.classic { 1.0 } else { 0.0 }];
        out[1] = [self.sun()[0], self.sun()[1], self.shine, self.outline];
        out[2] = [share, self.shadow, self.near, 0.0];
        out[3] = [hand[0], hand[1], hand[2], self.near_far];
        out[4..].copy_from_slice(edge);
        out
    }

    /// The furthest a pane moves the picture, in widths of its edge, all colours included.
    pub fn furthest(&self) -> f32 {
        self.table().iter().fold(0.0f32, |m, r| m.max(r[0].abs())) * (1.0 + PART * self.rainbow)
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Height of the edge at `t`, `(1 - (1 - t)^n)^(1/n)`, and how steep it is there.
fn surface(t: f32, n: f32) -> (f32, f32) {
    let m = 1.0 - t;
    let q = (1.0 - m.powf(n)).max(1e-4);
    (q.powf(1.0 / n), (0.95 * m.powf(n - 1.0) * q.powf(1.0 / n - 1.0)).min(5.0))
}

/// Sine of the angle between the surface and the screen.
fn lean(t: f32, n: f32) -> f32 {
    let slope = surface(t, n).1;
    slope / (1.0 + slope * slope).sqrt()
}

/// A ray straight from the eye goes into the rounded surface, through the glass and out of its flat
/// bottom, both times by Snell's law, and meets the picture a little below the glass. How far aside.
fn bent(t: f32, n: f32) -> f32 {
    let (height, _) = surface(t, n);
    let sin = lean(t, n);
    let inside = sin.asin() - (sin / GLASS).asin();
    let through = inside.tan() * (0.40 + 0.70 * height);
    // A ray too flat to leave the glass runs along its bottom; near that it is held back.
    let out = (GLASS * inside.sin()).min(0.82).asin();
    through + out.tan() * 0.60
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anything_becomes_a_usable_look() {
        for v in [f32::NAN, f32::INFINITY, -1e30, 1e30, 0.0] {
            let mut s = Skin::default();
            s.numbers().into_iter().for_each(|n| *n.value = v);
            let mut s = s.tidy();
            assert!(s.numbers().iter().all(|n| (n.low..=n.high).contains(n.value)));
            assert!(s.table().iter().flatten().all(|v| v.is_finite()));
            assert!(s.furthest() < 6.0, "{}", s.furthest());
        }
        for s in [Skin::old(), Skin::soft(), Skin::liquid()] {
            assert_eq!(s.tidy(), s);
        }
    }

    #[test]
    fn the_edge_ends_gently_at_every_shape() {
        for curve in [2.0, 2.6, 4.0, 7.0] {
            let t = Skin { curve, ..Skin::default() }.table();
            assert!(t[0][0] > 0.4 && t[TABLE - 1][0].abs() < 0.01, "{curve}: {t:?}");
            // It falls all the way but for a breath at the very rim, where the lean is held.
            assert!(t[8..].windows(2).all(|w| w[1][0] <= w[0][0]), "{curve}: {t:?}");
            assert!(t.windows(2).all(|w| w[1][3] >= w[0][3]), "{curve}: {t:?}");
            assert!(t[TABLE - 1][3] > 0.99);
        }
        assert_eq!(Skin { bend: 0.0, ..Skin::default() }.furthest(), 0.0);
        // The old glass moved the picture by as many points as the pane asked for.
        assert!((Skin::old().table()[0][0] * 26.0 - 46.0).abs() < 0.01);
    }
}
