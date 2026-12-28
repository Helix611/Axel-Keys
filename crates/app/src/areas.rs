//! Which parts of a picture have to be drawn again, and how much of what lies below they look at.
//! Plain sums, the same for the graphics card and for the processor.
use crate::gfx::Quad;
use crate::skin::PANE_BEND;
use rustc_hash::FxHashMap;

/// Part of the picture in pixels: left, top, right, bottom.
pub type Area = [u32; 4];

/// The most halvings of the picture for the blur under the glass.
pub const HALVES: usize = 6;
/// A blurred copy of `n` halvings needs this much picture around the part that is read, in pixels
/// of the window: at step `i` on the way back up (the last one is 0), on the way down, and of the
/// sharp copy at the start.
pub fn around_up(i: usize) -> u32 {
    (8 << i) - 4
}
pub fn around_down(i: usize, n: usize) -> u32 {
    around_up(n - 1) + (i + 1..n).map(|i| 2 << i).sum::<u32>()
}
pub fn around_sharp(n: usize) -> u32 {
    around_down(0, n) + 4
}

/// The first and one past the last quad that differs from what the card has.
pub fn changed(old: &[Quad], new: &[Quad]) -> Option<(usize, usize)> {
    let same = |a: &Quad, b: &Quad| bytemuck::bytes_of(a) == bytemuck::bytes_of(b);
    let from = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let to = if old.len() == new.len() {
        new.len() - old.iter().zip(new).rev().take_while(|(a, b)| same(a, b)).count()
    } else {
        new.len()
    };
    (from < to).then_some((from, to))
}

/// The frame is not the one that is shown. A ready picture may change under the same quad.
pub fn differs(shown: &[Quad], new: &[Quad]) -> bool {
    shown.len() != new.len() || changed(shown, new).is_some() || new.iter().any(|q| q.a[3] == 3.0)
}

/// The pixels a quad may paint.
pub fn bounds(q: &Quad, size: (u32, u32)) -> Option<Area> {
    // As far as the vertex shader spreads it.
    let grow = if q.a[3] == 1.0 { 0.0 } else { q.a[2] + 1.5 };
    let x0 = (q.rect[0] - grow).max(q.clip[0]).floor().max(0.0) as u32;
    let y0 = (q.rect[1] - grow).max(q.clip[1]).floor().max(0.0) as u32;
    let x1 = ((q.rect[0] + q.rect[2] + grow).min(q.clip[2]).ceil().max(0.0) as u32).min(size.0);
    let y1 = ((q.rect[1] + q.rect[3] + grow).min(q.clip[3]).ceil().max(0.0) as u32).min(size.1);
    (x0 < x1 && y0 < y1).then_some([x0, y0, x1, y1])
}

pub fn grow(a: Area, by: u32, size: (u32, u32)) -> Area {
    [a[0].saturating_sub(by), a[1].saturating_sub(by), (a[2] + by).min(size.0), (a[3] + by).min(size.1)]
}

/// The same part of a picture of another size, rounded outwards.
pub fn scaled(a: Area, from: (u32, u32), to: (u32, u32)) -> Area {
    let down = |v: u32, from: u32, to: u32| (u64::from(v) * u64::from(to) / u64::from(from)) as u32;
    let up = |v: u32, from: u32, to: u32| (u64::from(v) * u64::from(to)).div_ceil(u64::from(from)) as u32;
    [down(a[0], from.0, to.0), down(a[1], from.1, to.1), up(a[2], from.0, to.0).min(to.0), up(a[3], from.1, to.1).min(to.1)]
}

pub fn surface_of(a: Area) -> u64 {
    u64::from(a[2] - a[0]) * u64::from(a[3] - a[1])
}

/// Join overlapping parts until none touches another's pixels, and no more than `most` are left.
pub fn apart(areas: &mut Vec<Area>, most: usize) {
    let join = |a: Area, b: Area| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
    let overlap = |a: Area, b: Area| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
    areas.sort_unstable_by_key(|&a| std::cmp::Reverse(surface_of(a)));
    let mut out: Vec<Area> = vec![];
    for &a in areas.iter() {
        let mut a = a;
        while let Some(i) = out.iter().position(|&b| overlap(a, b)) {
            a = join(a, out.swap_remove(i));
        }
        out.push(a);
    }
    while out.len() > most {
        // The two that lose the least by being one.
        let mut best = (u64::MAX, 0, 1);
        for i in 0..out.len() {
            for j in i + 1..out.len() {
                let lost = surface_of(join(out[i], out[j])).saturating_sub(surface_of(out[i]) + surface_of(out[j]));
                if lost < best.0 {
                    best = (lost, i, j);
                }
            }
        }
        let b = out.swap_remove(best.2);
        let mut a = join(out.swap_remove(best.1), b);
        while let Some(i) = out.iter().position(|&b| overlap(a, b)) {
            a = join(a, out.swap_remove(i));
        }
        out.push(a);
    }
    *areas = out;
}

/// Where the scene of the last frame is no longer right. `base`: from this quad on there is glass
/// that reads shapes beneath it, so all of those are drawn again. `mouse`: the pointer has moved,
/// at this scale; it lights the rims of glass near it.
pub fn damage(old: &[Quad], new: &[Quad], old_base: usize, base: usize, mouse: Option<f32>, size: (u32, u32)) -> Vec<Area> {
    let (old_base, base) = (old_base.min(old.len()), base.min(new.len()));
    let mut areas = vec![];
    let key = |q: &Quad| -> [u32; 24] { bytemuck::cast(*q) };
    // Shapes of the base that are in one frame and not in the other.
    let mut count: FxHashMap<[u32; 24], i32> = FxHashMap::default();
    let same = old[..old_base].iter().zip(&new[..base]).take_while(|(a, b)| key(a) == key(b)).count();
    for q in &old[same..old_base] {
        *count.entry(key(q)).or_default() += 1;
    }
    for q in &new[same..base] {
        *count.entry(key(q)).or_default() -= 1;
    }
    for (q, n) in count {
        if n != 0 {
            areas.extend(bounds(&bytemuck::cast(q), size));
        }
    }
    // A ready picture changes under the same quad.
    areas.extend(new[..base].iter().filter(|q| q.a[3] == 3.0).filter_map(|q| bounds(q, size)));
    areas.extend(old[old_base..].iter().chain(&new[base..]).filter_map(|q| bounds(q, size)));
    if let Some(scale) = mouse {
        for q in new[..base].iter().filter(|q| q.a[3] == 2.0 && q.b[3] > 0.0) {
            let Some(a) = bounds(&Quad { a: [q.a[0], q.a[1], 0.0, q.a[3]], ..*q }, size) else { continue };
            // Pressed glass is lit from within around the pointer.
            if q.a[1] % 2.0 > 0.0 {
                areas.push(a);
                continue;
            }
            // Four strips along the edge, round corners included.
            let w = (q.a[0].max(3.0 * scale) + 3.0) as u32;
            if a[2] - a[0] <= 2 * w || a[3] - a[1] <= 2 * w {
                areas.push(a);
                continue;
            }
            areas.push([a[0], a[1], a[2], a[1] + w]);
            areas.push([a[0], a[3] - w, a[2], a[3]]);
            areas.push([a[0], a[1] + w, a[0] + w, a[3] - w]);
            areas.push([a[2] - w, a[1] + w, a[2], a[3] - w]);
        }
    }
    apart(&mut areas, 24);
    areas
}

/// How far glass looks aside: the width of its edge in pixels, the furthest shift of a pane in
/// such widths, and whether small panes shift as far as large ones do.
pub struct Reach {
    pub edge: f32,
    pub furthest: f32,
    pub classic: bool,
}

impl Reach {
    fn of(&self, q: &Quad) -> u32 {
        let wide = if self.classic { self.edge } else { self.edge.min(q.rect[2].min(q.rect[3]) * 0.46) };
        let much = q.b[0].abs() / PANE_BEND;
        // The looks around the bent place are at most three pixels apart.
        (self.furthest * wide * much).ceil() as u32 + 4
    }
}

/// The parts of the pictures below that glass in `quads` reads while it is drawn into `areas`.
pub fn under_glass(quads: &[Quad], areas: &[Area], reach: &Reach, size: (u32, u32)) -> Vec<Area> {
    let mut read = vec![];
    for q in quads.iter().filter(|q| q.a[3] == 2.0) {
        let Some(glass) = bounds(&Quad { a: [q.a[0], q.a[1], 0.0, q.a[3]], ..*q }, size) else { continue };
        let far = reach.of(q);
        // The picture is only ever moved inwards.
        let most = grow(glass, 4, size);
        for a in areas {
            let both = [glass[0].max(a[0]), glass[1].max(a[1]), glass[2].min(a[2]), glass[3].min(a[3])];
            if both[0] < both[2] && both[1] < both[3] {
                let b = grow(both, far, size);
                read.push([b[0].max(most[0]), b[1].max(most[1]), b[2].min(most[2]), b[3].min(most[3])]);
            }
        }
    }
    apart(&mut read, 8);
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(x: f32, y: f32, w: f32, h: f32, kind: f32) -> Quad {
        Quad { rect: [x, y, w, h], clip: [0.0, 0.0, 1000.0, 1000.0], a: [8.0, 0.0, 0.0, kind], b: [20.0, 0.5, 0.5, 1.0], ..Default::default() }
    }
    const SIZE: (u32, u32) = (1000, 800);

    fn covers(areas: &[Area], x: u32, y: u32) -> bool {
        areas.iter().any(|a| x >= a[0] && x < a[2] && y >= a[1] && y < a[3])
    }

    #[test]
    fn parts_never_overlap() {
        let mut areas: Vec<Area> = (0..60).map(|i| {
            let (x, y) = ((i * 137) % 900, (i * 71) % 700);
            [x, y, x + 20 + i % 90, y + 10 + i % 60]
        }).collect();
        let all = areas.clone();
        apart(&mut areas, 6);
        assert!(areas.len() <= 6);
        for (i, a) in areas.iter().enumerate() {
            for b in &areas[i + 1..] {
                assert!(a[0] >= b[2] || b[0] >= a[2] || a[1] >= b[3] || b[1] >= a[3], "{a:?} {b:?}");
            }
        }
        for a in all {
            assert!(covers(&areas, a[0], a[1]) && covers(&areas, a[2] - 1, a[3] - 1), "{a:?}");
        }
    }

    #[test]
    fn only_what_changed_is_drawn_again() {
        let pane = quad(10.0, 10.0, 600.0, 500.0, 2.0);
        let old = vec![pane, quad(100.0, 100.0, 50.0, 20.0, 0.0), quad(300.0, 300.0, 50.0, 20.0, 0.0)];
        assert!(damage(&old, &old, 3, 3, None, SIZE).is_empty());
        let mut new = old.clone();
        new[1].rect[0] = 130.0;
        let d = damage(&old, &new, 3, 3, None, SIZE);
        assert!(covers(&d, 101, 110) && covers(&d, 179, 110) && !covers(&d, 320, 310) && !covers(&d, 30, 30), "{d:?}");
        // The pointer lights the rim of the pane, not its middle.
        let d = damage(&old, &old, 3, 3, Some(1.0), SIZE);
        assert!(covers(&d, 11, 250) && covers(&d, 300, 509) && !covers(&d, 250, 200), "{d:?}");
        // What was closed is cleared, also when nothing else has changed.
        let d = damage(&old, &old[..2], 3, 3, None, SIZE);
        assert!(covers(&d, 301, 301), "{d:?}");
        // What lies on glass that reads it is drawn every time, moved or not.
        let d = damage(&old, &old, 1, 1, None, SIZE);
        assert!(covers(&d, 101, 101) && covers(&d, 301, 301) && !covers(&d, 30, 30), "{d:?}");
        assert_eq!(changed(&old, &old), None);
        assert_eq!(changed(&old, &new), Some((1, 2)));
        assert_eq!(changed(&old, &new[..2]), Some((1, 2)));
        assert_eq!(changed(&[], &old), Some((0, 3)));
    }

    #[test]
    fn blur_is_made_only_under_glass() {
        let lens = quad(500.0, 500.0, 100.0, 30.0, 2.0);
        let reach = Reach { edge: 34.0, furthest: 1.5, classic: false };
        let read = under_glass(&[lens, quad(0.0, 0.0, 900.0, 700.0, 0.0)], &[[0, 0, 1000, 800]], &reach, SIZE);
        // Bent inwards only: a pane needs nothing beyond its own box but the pixels at its rim.
        assert_eq!(read, [[494, 494, 606, 536]]);
        assert!(under_glass(&[lens], &[[0, 0, 100, 100]], &reach, SIZE).is_empty());
        // A part of a large pane looks as far as the edge can bend.
        let pane = Quad { b: [PANE_BEND, 1.0, 0.5, 1.0], ..quad(100.0, 100.0, 500.0, 500.0, 2.0) };
        assert_eq!(under_glass(&[pane], &[[300, 300, 310, 310]], &reach, SIZE), [[245, 245, 365, 365]]);
        assert_eq!((around_up(0), around_up(1), around_up(2)), (4, 12, 28));
        assert_eq!([0, 1, 2, 3].map(|i| around_down(i, 4)), [88, 84, 76, 60]);
        assert_eq!(around_sharp(4), 92);
        assert_eq!(scaled([3, 5, 101, 77], SIZE, (500, 400)), [1, 2, 51, 39]);
    }
}
