//! Shaping and drawing of text with the fonts Windows already has.
use rustc_hash::FxHashMap;
use std::rc::Rc;
use std::sync::OnceLock;
use swash::scale::{Render, ScaleContext, Source};
use swash::shape::ShapeContext;
use swash::zeno::{Format, Vector};
use swash::{FontRef, GlyphId};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face {
    Text,
    Icons,
    /// Our own icons, those of the newer sections, from `assets/icons.ttf`.
    Own,
    /// Every letter as wide as the next: for the text of a typing test.
    Mono,
}

struct Files {
    text: &'static [u8],
    variable: bool,
    bold: &'static [u8],
    icons: &'static [u8],
    mono: &'static [u8],
    mono_variable: bool,
}
fn files() -> &'static Files {
    static F: OnceLock<Files> = OnceLock::new();
    F.get_or_init(|| {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()) + r"\Fonts\";
        let map = |n: &str| crate::model::map(format!("{dir}{n}").as_ref());
        let first = |names: &[&str]| names.iter().find_map(|n| map(n)).unwrap_or_default();
        let var = map("SegUIVar.ttf");
        Files {
            variable: var.is_some(),
            bold: if var.is_some() { &[] } else { first(&["seguisb.ttf", "segoeuib.ttf", "arialbd.ttf"]) },
            text: var.unwrap_or_else(|| first(&["segoeui.ttf", "arial.ttf"])),
            icons: first(&["SegoeIcons.ttf", "segmdl2.ttf"]),
            mono_variable: map("CascadiaMono.ttf").is_some(),
            mono: first(&["CascadiaMono.ttf", "consola.ttf", "cour.ttf"]),
        }
    })
}

/// Fluent System Icons, made to the measures of the system icon font: `train/icons.py`.
const OWN: &[u8] = include_bytes!("../assets/icons.ttf");

/// The font that has this icon: ours, or else the one of Windows.
pub fn icon_face(c: char) -> Face {
    let ours = FontRef::from_index(OWN, 0).is_some_and(|f| f.charmap().map(c) != 0);
    if ours { Face::Own } else { Face::Icons }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Style {
    pub face: Face,
    pub px: f32,
    /// 300..=700
    pub weight: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GlyphKey {
    face: Face,
    id: GlyphId,
    px10: u32,
    weight: u16,
    /// Quarter-pixel shift, so letters keep even spacing.
    sub: u8,
}

pub struct Glyph {
    pub left: i32,
    pub top: i32,
    pub w: u32,
    pub h: u32,
    pub alpha: Vec<u8>,
}

/// A shaped line: every glyph with its x position, and the width of it all.
pub type Line = (Vec<(GlyphKey, i32)>, f32);

/// Shaped lines in one generation; a page of the window has a couple of hundred. When it is full it
/// becomes the older one, and what is still on the screen moves back without being shaped again.
const KEPT: usize = 700;

type Lines = FxHashMap<(u32, u32, Face), FxHashMap<String, Rc<Line>>>;

#[derive(Default)]
pub struct Text {
    shape: ShapeContext,
    scale: ScaleContext,
    /// Lines shaped before, by style and then by text: a page is drawn again and again.
    lines: Lines,
    older: Lines,
    kept: usize,
}

impl Text {
    fn font(s: &Style) -> Option<(FontRef<'static>, bool)> {
        let f = files();
        let (d, var): (&'static [u8], bool) = match s.face {
            Face::Icons => (f.icons, false),
            Face::Own => (OWN, false),
            Face::Mono => (f.mono, f.mono_variable),
            Face::Text if f.variable => (f.text, true),
            Face::Text if s.weight >= 550.0 => (f.bold, false),
            Face::Text => (f.text, false),
        };
        Some((FontRef::from_index(d, 0)?, var))
    }
    fn axes(s: &Style, var: bool) -> Vec<(&'static str, f32)> {
        if var { vec![("wght", s.weight), ("opsz", (s.px * 0.75).clamp(5.0, 36.0))] } else { vec![] }
    }

    /// The shaped line, from the store or made now.
    pub fn line(&mut self, text: &str, s: Style) -> Rc<Line> {
        let style = (s.px.to_bits(), s.weight.to_bits(), s.face);
        if let Some(line) = self.lines.get(&style).and_then(|by_text| by_text.get(text)) {
            return line.clone();
        }
        let line = match self.older.get_mut(&style).and_then(|by_text| by_text.remove(text)) {
            Some(line) => line,
            None => {
                let mut glyphs = vec![];
                let width = self.layout(text, s, |k, at| glyphs.push((k, at)));
                Rc::new((glyphs, width))
            }
        };
        if self.kept >= KEPT {
            self.older = std::mem::take(&mut self.lines);
            self.kept = 0;
        }
        self.lines.entry(style).or_default().insert(text.to_string(), line.clone());
        self.kept += 1;
        line
    }

    /// Calls `out` with every glyph and its x position; returns the width.
    pub fn layout(&mut self, text: &str, s: Style, mut out: impl FnMut(GlyphKey, i32)) -> f32 {
        let Some((font, var)) = Self::font(&s) else { return 0.0 };
        let axes = Self::axes(&s, var);
        let coords: Vec<_> = font.variations().normalized_coords(axes.iter().copied()).collect();
        let plain = font.glyph_metrics(&coords).scale(s.px);
        let mut shaper = self.shape.builder(font).size(s.px).variations(axes.iter().copied()).build();
        shaper.add_str(text);
        let mut x = 0.0;
        // Large type looks better slightly tighter.
        let track = if s.face == Face::Text { -0.012 * (s.px - 14.0).clamp(0.0, 30.0) } else { 0.0 };
        shaper.shape_with(|c| {
            for g in c.glyphs {
                // Some pairs of the variable system font (`ro`, `re`) come back with a wild kerning value.
                let normal = plain.advance_width(g.id);
                let advance = if (g.advance - normal).abs() > 0.2 * s.px { normal } else { g.advance };
                let at = x + if g.x.abs() > 0.2 * s.px { 0.0 } else { g.x };
                let whole = at.floor();
                let sub = ((at - whole) * 4.0) as u8;
                out(
                    GlyphKey { face: s.face, id: g.id, px10: (s.px * 10.0) as u32, weight: s.weight as u16, sub },
                    whole as i32,
                );
                x += advance + track;
            }
        });
        x
    }

    pub fn width(&mut self, text: &str, s: Style) -> f32 {
        self.line(text, s).1
    }

    pub fn draw(&mut self, k: GlyphKey) -> Option<Glyph> {
        let s = Style { face: k.face, px: k.px10 as f32 / 10.0, weight: k.weight as f32 };
        let (font, var) = Self::font(&s)?;
        let axes = Self::axes(&s, var);
        let mut scaler = self.scale.builder(font).size(s.px).hint(false).variations(axes.iter().copied()).build();
        let img = Render::new(&[Source::Outline])
            .format(Format::Alpha)
            .offset(Vector::new(k.sub as f32 / 4.0, 0.0))
            .render(&mut scaler, k.id)?;
        Some(Glyph {
            left: img.placement.left,
            top: img.placement.top,
            w: img.placement.width,
            h: img.placement.height,
            alpha: img.data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn russian_text_has_shape() {
        let mut t = Text::default();
        let s = Style { face: Face::Text, px: 20.0, weight: 400.0 };
        let mut keys = vec![];
        let w = t.layout("Привет", s, |k, _| keys.push(k));
        assert!(w > 40.0 && w < 80.0, "{w}");
        assert_eq!(keys.len(), 6);
        assert!(keys.iter().all(|k| k.id != 0));
        let g = t.draw(keys[0]).unwrap();
        assert!(g.alpha.iter().any(|&a| a > 200));
        assert_eq!(t.width("Привет", s), w);
        // A line shaped once is the same line the next time.
        let line = t.line("Привет", s);
        assert!(Rc::ptr_eq(&line, &t.line("Привет", s)));
        assert_eq!(line.0.iter().map(|g| g.0).collect::<Vec<_>>(), keys);
    }

    #[test]
    fn no_holes_between_letters() {
        let mut t = Text::default();
        let letters: Vec<char> = ('a'..='z')
            .chain('A'..='Z')
            .chain('а'..='я')
            .chain('А'..='Я')
            .chain("ёЁ0123456789.,:()→–".chars())
            .collect();
        for (px, weight) in [(12.0, 400.0), (13.5, 400.0), (14.0, 600.0), (28.0, 700.0), (30.0, 650.0)] {
            let s = Style { face: Face::Text, px, weight };
            let one: Vec<f32> = letters.iter().map(|c| t.width(&c.to_string(), s)).collect();
            for (i, a) in letters.iter().enumerate() {
                for (j, b) in letters.iter().enumerate() {
                    let both = t.layout(&format!("{a}{b}"), s, |_, _| {});
                    assert!(
                        (both - one[i] - one[j]).abs() < 0.25 * px,
                        "{a}{b} at {px}: {both} against {} + {}",
                        one[i],
                        one[j]
                    );
                }
            }
        }
    }
}
