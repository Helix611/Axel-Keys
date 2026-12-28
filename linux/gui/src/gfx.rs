use crate::text::{GlyphKey, Style, Text};
use bytemuck::{Pod, Zeroable};
use rustc_hash::FxHashMap;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default, Debug)]
pub struct Quad {
    pub rect: [f32; 4],
    /// left, top, right, bottom
    pub clip: [f32; 4],
    pub color: [f32; 4],
    /// Glass: the sizes of the two drops that flow into one, zeros for one plain pane.
    pub color2: [f32; 4],
    /// radius, border, softness, kind (0 shape, 1 letter, 2 glass, 3 picture)
    pub a: [f32; 4],
    pub b: [f32; 4],
}
/// What one frame looks like.
#[derive(Default)]
pub struct Frame {
    pub quads: Vec<Quad>,
    /// Positions in `quads` before which the picture below must be photographed again.
    pub snaps: Vec<u32>,
}
const ATLAS: u32 = 1024;
const _: () = assert!(size_of::<Quad>() == 96);
pub struct Gfx {
    pub atlas: Vec<u8>,
    pub dirty: bool,
    pub animating: bool,
    /// How finely `paint.rs` draws glass just now.
    pub level: u8,
    glyphs: FxHashMap<GlyphKey, Option<Slot>>,
    pen: (u32,u32,u32),
}
#[derive(Clone, Copy)]
struct Slot {
    uv: [f32; 4],
    left: f32,
    top: f32,
    w: f32,
    h: f32,
}

impl Gfx {
    pub fn new() -> Self {
        Self { atlas:vec![0;(ATLAS*ATLAS) as usize], dirty:true, animating:false, level:2, glyphs:FxHashMap::default(),pen:(1,1,0) }
    }
    pub fn set_eco(&mut self, _:bool) {}
    /// Another scale: every letter is drawn anew at its new size.
    pub fn reset(&mut self) { self.glyphs.clear(); self.atlas.fill(0); self.pen=(1,1,0); self.dirty=true; }
    pub fn level(&self) -> u8 { self.level }
    pub fn draw(&self, _: &Frame, _:f64, _:f32, _:[f32;2], _:f32, _:bool) -> bool { true }
    pub fn text(
        &mut self,
        out: &mut Vec<Quad>,
        t: &mut Text,
        s: &str,
        st: Style,
        x: f32,
        y: f32,
        color: [f32; 4],
        clip: [f32; 4],
    ) -> f32 {
        let (fx, whole) = (x.fract(), x.floor());
        let line = t.line(s, st);
        for &(k, at) in &line.0 {
            let at = at as f32;
            let slot = match self.glyphs.get(&k) {
                Some(s) => *s,
                None => {
                    let s = self.place(t, k);
                    self.glyphs.insert(k, s);
                    s
                }
            };
            if let Some(g) = slot {
                out.push(Quad {
                    rect: [whole + at + g.left + fx.round(), y.round() - g.top, g.w, g.h],
                    clip,
                    color,
                    color2: color,
                    a: [0.0, 0.0, 0.0, 1.0],
                    b: g.uv,
                });
            }
        }
        line.1
    }

    fn place(&mut self, t: &mut Text, k: GlyphKey) -> Option<Slot> {
        let g = t.draw(k)?;
        if g.w == 0 || g.h == 0 {
            return None;
        }
        let (mut x, mut y, mut row) = self.pen;
        if x + g.w + 1 > ATLAS {
            (x, y, row) = (1, y + row + 1, 0);
        }
        if y + g.h + 1 > ATLAS {
            // Full: start over. Letters used later in this frame are drawn again on demand.
            self.glyphs.clear();
            self.atlas.fill(0);
            (x, y, row) = (1, 1, 0);
        }
        for (i, line) in g.alpha.chunks_exact(g.w as usize).enumerate() {
            let pos = (y as usize+i)*ATLAS as usize+x as usize;
            self.atlas[pos..pos+line.len()].copy_from_slice(line);
        }
        self.dirty=true;
        self.pen = (x + g.w + 1, y, row.max(g.h));
        let s = ATLAS as f32;
        Some(Slot {
            uv: [x as f32 / s, y as f32 / s, (x + g.w) as f32 / s, (y + g.h) as f32 / s],
            left: g.left as f32,
            top: g.top as f32,
            w: g.w as f32,
            h: g.h as f32,
        })
    }
}
