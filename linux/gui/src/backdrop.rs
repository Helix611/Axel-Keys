/// Highlight colours, the ones after "like the text": bright system colours, as on a phone.
pub const ACCENTS: [(u32, &str, &str); 8] = [
    (0x0a84ff, "Синий", "Blue"),
    (0x64d2ff, "Голубой", "Cyan"),
    (0x63e6e2, "Мятный", "Mint"),
    (0x30d158, "Зелёный", "Green"),
    (0xff9f0a, "Оранжевый", "Orange"),
    (0xff453a, "Красный", "Red"),
    (0xff375f, "Розовый", "Pink"),
    (0xbf5af2, "Фиолетовый", "Purple"),
];
/// Text colours, the ones after the usual one: the same bright family.
pub const TINTS: [(u32, &str, &str); 6] = [
    (0x64d2ff, "Голубой", "Cyan"),
    (0x63e6e2, "Мятный", "Mint"),
    (0x30d158, "Зелёный", "Green"),
    (0xff9f0a, "Оранжевый", "Orange"),
    (0xff375f, "Розовый", "Pink"),
    (0xbf5af2, "Фиолетовый", "Purple"),
];

/// Ready colours of the base behind the silk, after the usual one.
pub const BASES: [(u32, &str, &str); 6] = [
    (0x071633, "Синий", "Blue"),
    (0x04201a, "Зелёный", "Green"),
    (0x1c0a2e, "Фиолетовый", "Purple"),
    (0x2a0815, "Вишнёвый", "Cherry"),
    (0x24140a, "Коричневый", "Brown"),
    (0x161b22, "Графит", "Graphite"),
];
/// Ready pairs: base and silk.
pub const PAIRS: [(u32, u32, &str, &str); 6] = [
    (0x000000, 0xff5fa8, "Чёрный и розовый", "Black and pink"),
    (0x050d1f, 0x3aa0ff, "Ночное море", "Night sea"),
    (0x02120c, 0x34e08a, "Изумруд", "Emerald"),
    (0x10061f, 0xb367ff, "Фиалка", "Violet"),
    (0x170803, 0xff8a2a, "Огонь", "Fire"),
    (0x140205, 0xff3b4e, "Вишня", "Cherry"),
];

/// Hue in degrees, fullness and brightness of a colour.
pub fn to_hsv(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let turn = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [turn * 60.0, if max == 0.0 { 0.0 } else { d / max }, max]
}

pub fn from_hsv([h, s, v]: [f32; 3]) -> [u8; 3] {
    [5.0f32, 3.0, 1.0].map(|n| {
        let k = (n + h / 60.0).rem_euclid(6.0);
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    })
}

/// How bright a colour is to the eye, 0 to 1.
fn luminance(c: [f32; 3]) -> f32 {
    let line = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * line(c[0]) + 0.7152 * line(c[1]) + 0.0722 * line(c[2])
}

/// The nearest shade on the way from `from` to `to` that passes.
fn toward(from: [f32; 3], to: f32, passes: impl Fn(f32) -> bool) -> [f32; 3] {
    let mix = |k: f32| from.map(|v| v + (to - v) * k);
    if passes(luminance(from)) {
        return from;
    }
    let (mut low, mut high) = (0.0f32, 1.0);
    for _ in 0..12 {
        let k = (low + high) / 2.0;
        if passes(luminance(mix(k))) { high = k } else { low = k }
    }
    mix(high)
}

/// The colours the background is painted with: base and silk for the dark theme, then base and
/// silk for the light one. None: the usual black and white. Text stays readable whatever was
/// chosen: the dark theme keeps its base dark, and the light theme takes both colours pale.
pub fn tones(base: Option<[u8; 3]>, silk: Option<[u8; 3]>) -> Option<[[f32; 4]; 4]> {
    if base.is_none() && silk.is_none() {
        return None;
    }
    let part = |c: [u8; 3]| c.map(|v| v as f32 / 255.0);
    let (base, silk) = (base.map(part), silk.map(part));
    let all = [
        toward(base.unwrap_or([0.022; 3]), 0.0, |l| l <= 0.15),
        toward(silk.unwrap_or([1.0; 3]), 0.0, |l| l <= 0.62),
        toward(base.unwrap_or([1.0; 3]), 1.0, |l| l >= 0.45),
        toward(silk.unwrap_or([0.58; 3]), 1.0, |l| l >= 0.25),
    ];
    Some(all.map(|c| [c[0], c[1], c[2], 1.0]))
}

pub fn rgb(hex: u32) -> [u8; 3] {
    let [_, r, g, b] = hex.to_be_bytes();
    [r, g, b]
}

pub fn state()->u8 {0}
pub fn take_new()->bool {false}
pub static HAS_FILE:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub fn exists()->bool {HAS_FILE.load(crate::Relaxed)}
pub fn choose() {crate::ipc::action(3);}
pub fn remove() {crate::ipc::action(4);}
pub static COLOUR:std::sync::Mutex<Option<(u8,[u8;3])>>=std::sync::Mutex::new(None);
pub fn take_colour(row:u8)->Option<[u8;3]>{
    COLOUR.lock().ok()?.take_if(|(key,_)|*key==row).map(|(_,v)|v)
}
pub fn pick_colour(row:u8,_:[u8;3]){crate::ipc::action(10+row);}

/// Which part of the picture, across and down, fills a window when the rest is cut off.
pub fn cover(window: (u32, u32), picture: (u32, u32)) -> [f32; 2] {
    let k = (window.0 as f32 * picture.1 as f32) / (window.1.max(1) as f32 * picture.0.max(1) as f32);
    if k > 1.0 { [1.0, 1.0 / k] } else { [k, 1.0] }
}

/// The level of detail to draw with: at least the one that does not flicker at this size, and up to
/// six halvings of blur.
pub fn level(window: (u32, u32), picture: (u32, u32), blur: f32) -> f32 {
    let shrunk = picture.0 as f32 * cover(window, picture)[0] / window.0.max(1) as f32;
    (blur.clamp(0.0, 1.0) * 6.0).max(shrunk.max(1.0).log2())
}
