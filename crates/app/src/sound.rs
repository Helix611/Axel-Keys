//! The sound of a correction: a short glassy chime, computed instead of shipped as a file. It goes through
//! the same mixer as the keys, so that both are heard and follow one volume.
use crate::keysound::RATE;
use std::sync::OnceLock;

/// The key that caused the correction is loudest at first; the chime waits until that has passed.
const AFTER: f32 = 0.055;

pub fn chime() -> &'static [u8] {
    static W: OnceLock<Vec<u8>> = OnceLock::new();
    W.get_or_init(|| {
        let wave = |i: usize| {
            let t = i as f32 / RATE as f32 - AFTER;
            // Two notes, the second a fifth higher. Glass partials are not whole multiples; the high ones die first.
            let note = |t: f32, f: f32| -> f32 {
                if t < 0.0 {
                    return 0.0;
                }
                let part = |k: f32, a: f32, d: f32| (t * f * k * std::f32::consts::TAU).sin() * a * (-t * d).exp();
                (part(1.0, 1.0, 16.0) + part(2.7, 0.35, 34.0) + part(5.2, 0.12, 70.0)) * (t / 0.002).min(1.0)
            };
            note(t, 1480.0) * 0.7 + note(t - 0.06, 2217.0)
        };
        let n = RATE as usize * 42 / 100;
        let top = (0..n).map(|i| wave(i).abs()).fold(0.0, f32::max);
        (0..n)
            .flat_map(|i| {
                let end = ((n - i) as f32 / (RATE as f32 * 0.02)).min(1.0);
                ((wave(i) / top * end * 0.6 * 32767.0) as i16).to_le_bytes()
            })
            .collect()
    })
}

pub fn play() {
    crate::keysound::chime();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_chime_is_loud_after_the_key_and_ends() {
        let v: Vec<f32> = chime().chunks_exact(2).map(|b| (i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).abs()).collect();
        let top = |a: usize, b: usize| v[RATE as usize * a / 1000..(RATE as usize * b / 1000).min(v.len())].iter().copied().fold(0.0, f32::max);
        assert!(top(0, 50) == 0.0 && top(55, 200) > 0.5 && top(0, 420) < 0.65, "{} {}", top(0, 50), top(55, 200));
        assert!(v[v.len() - 1] < 0.01);
    }
}
