//! The person's colours and own picture behind the window. The picture is kept as a ready copy next
//! to the settings: plain pixels, so opening the window decodes nothing.
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::SeqCst};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToUInt16};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, PCWSTR, w};

/// The largest copy that is kept.
const MOST: (u32, u32) = (2560, 1600);
const FILE: &str = "background.bgra";
const MAGIC: &[u8; 4] = b"AKBG";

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

/// BGRA, row after row.
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// 0 nothing to tell, 1 choosing, 2 a new picture is kept, 3 could not read the file.
static STATE: AtomicU8 = AtomicU8::new(0);
/// Grows with every new copy, so the window knows to read it again.
static GENERATION: AtomicU32 = AtomicU32::new(1);

pub fn state() -> u8 {
    STATE.load(SeqCst)
}
pub fn generation() -> u32 {
    GENERATION.load(SeqCst)
}
/// A new picture has just been kept; told once.
pub fn take_new() -> bool {
    STATE.compare_exchange(2, 0, SeqCst, SeqCst).is_ok()
}
pub fn exists() -> bool {
    crate::store::dir().join(FILE).is_file()
}
pub fn remove() {
    let _ = std::fs::remove_file(crate::store::dir().join(FILE));
}

/// A colour of the person's own, from the palette of Windows: which row asked, and the answer.
static PICKED: std::sync::Mutex<Option<(u8, [u8; 3])>> = std::sync::Mutex::new(None);
static PICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Open the colour palette for row `kind`, starting at `from`, away from the window.
pub fn pick_colour(kind: u8, from: [u8; 3]) {
    if PICKING.swap(true, SeqCst) {
        return;
    }
    let made = std::thread::Builder::new().name("colour".into()).spawn(move || {
        use windows::Win32::Foundation::COLORREF;
        use windows::Win32::UI::Controls::Dialogs::*;
        // The sixteen own colours of the palette live as long as the program.
        static OWN: std::sync::Mutex<[u32; 16]> = std::sync::Mutex::new([0x00ff_ffff; 16]);
        let mut own = OWN.lock().map(|o| *o).unwrap_or([0x00ff_ffff; 16]);
        let rgb = |c: [u8; 3]| c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16;
        let mut cc = CHOOSECOLORW {
            lStructSize: size_of::<CHOOSECOLORW>() as u32,
            rgbResult: COLORREF(rgb(from)),
            lpCustColors: own.as_mut_ptr() as *mut COLORREF,
            Flags: CC_FULLOPEN | CC_RGBINIT | CC_ANYCOLOR,
            ..Default::default()
        };
        if unsafe { ChooseColorW(&mut cc) }.as_bool() {
            let v = cc.rgbResult.0;
            if let Ok(mut p) = PICKED.lock() {
                *p = Some((kind, [v as u8, (v >> 8) as u8, (v >> 16) as u8]));
            }
        }
        if let Ok(mut o) = OWN.lock() {
            *o = own;
        }
        PICKING.store(false, SeqCst);
        // The window may be asleep.
        crate::window::updates_changed();
    });
    if made.is_err() {
        PICKING.store(false, SeqCst);
    }
}

/// The colour picked for row `kind`, once.
pub fn take_colour(kind: u8) -> Option<[u8; 3]> {
    let mut p = PICKED.lock().ok()?;
    if p.is_some_and(|x| x.0 == kind) { p.take().map(|x| x.1) } else { None }
}

/// Ask for a picture and keep a copy, away from the window.
pub fn choose() {
    if STATE.swap(1, SeqCst) == 1 {
        return;
    }
    let made = std::thread::Builder::new().name("background".into()).spawn(|| {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let state = match unsafe { ask() } {
            None => 0,
            Some(path) => match unsafe { decode(&path) }.filter(keep) {
                Some(_) => {
                    GENERATION.fetch_add(1, SeqCst);
                    2
                }
                None => 3,
            },
        };
        unsafe { CoUninitialize() };
        STATE.store(state, SeqCst);
        // The window may be asleep.
        crate::window::updates_changed();
    });
    if made.is_err() {
        STATE.store(3, SeqCst);
    }
}

unsafe fn ask() -> Option<String> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let name = HSTRING::from(crate::tr("Картинки", "Pictures"));
        let kinds = [COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.gif") }];
        let options = d.GetOptions().ok()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST;
        d.SetOptions(options).ok()?;
        let _ = d.SetFileTypes(&kinds);
        let _ = d.SetTitle(&HSTRING::from(crate::tr("Картинка для фона", "A picture for the background")));
        d.Show(None).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        path
    }
}

/// Read with the codecs of Windows, made small enough and turned as the camera meant.
unsafe fn decode(path: &str) -> Option<Picture> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        // Photos from phones lie on their side and say so.
        let mut turn = 1;
        if let Ok(data) = frame.GetMetadataQueryReader() {
            let mut v = PROPVARIANT::default();
            if data.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut v).is_ok() {
                turn = PropVariantToUInt16(&v).unwrap_or(1);
            }
        }
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        let sideways = turn >= 5;
        let (fw, fh) = if sideways { fit(h, w) } else { fit(w, h) };
        let (sw, sh) = if sideways { (fh, fw) } else { (fw, fh) };
        let scaler = f.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant).ok()?;
        let bgra = f.CreateFormatConverter().ok()?;
        // Premultiplied: see-through places turn black.
        bgra.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0; (sw * sh * 4) as usize];
        bgra.CopyPixels(std::ptr::null(), sw * 4, &mut px).ok()?;
        Some(orient(Picture { w: sw, h: sh, px }, turn))
    }
}

fn keep(p: &Picture) -> bool {
    let d = crate::store::dir();
    let _ = std::fs::create_dir_all(&d);
    let mut data = Vec::with_capacity(12 + p.px.len());
    data.extend_from_slice(MAGIC);
    data.extend_from_slice(&p.w.to_le_bytes());
    data.extend_from_slice(&p.h.to_le_bytes());
    data.extend_from_slice(&p.px);
    // Never leave a half-written file behind.
    let tmp = d.join(format!("{FILE}.new"));
    std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, d.join(FILE))).is_ok()
}

fn parse(mut data: Vec<u8>) -> Option<Picture> {
    if data.get(..4)? != MAGIC {
        return None;
    }
    let number = |at| data.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
    let (w, h) = (number(4)?, number(8)?);
    if w == 0 || h == 0 || w > MOST.0 || h > MOST.1 || data.len() != 12 + (w * h * 4) as usize {
        return None;
    }
    data.drain(..12);
    Some(Picture { w, h, px: data })
}

pub fn load() -> Option<Picture> {
    let most = 12 + u64::from(MOST.0 * MOST.1 * 4);
    parse(crate::store::read_capped(&crate::store::dir().join(FILE), most)?)
}

/// The size of the copy: within the limit, same shape, never enlarged.
fn fit(w: u32, h: u32) -> (u32, u32) {
    let k = (MOST.0 as f64 / w.max(1) as f64).min(MOST.1 as f64 / h.max(1) as f64).min(1.0);
    (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1))
}

/// Apply the orientation mark of a photo, 1 to 8.
fn orient(p: Picture, turn: u16) -> Picture {
    if !(2..=8).contains(&turn) {
        return p;
    }
    let (w, h) = (p.w as usize, p.h as usize);
    let (nw, nh) = if turn >= 5 { (h, w) } else { (w, h) };
    let mut px = Vec::with_capacity(p.px.len());
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = match turn {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let at = (sy * w + sx) * 4;
            px.extend_from_slice(&p.px[at..at + 4]);
        }
    }
    Picture { w: nw as u32, h: nh as u32, px }
}

/// The picture and every half of it down to one pixel: a box of four makes one.
pub fn mips(first: Picture) -> Vec<Picture> {
    let mut all = vec![first];
    loop {
        let p = &all[all.len() - 1];
        if p.w == 1 && p.h == 1 {
            return all;
        }
        let (w, h) = ((p.w / 2).max(1), (p.h / 2).max(1));
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let rows = [(y * 2).min(p.h - 1), (y * 2 + 1).min(p.h - 1)];
            for x in 0..w {
                let cols = [(x * 2).min(p.w - 1), (x * 2 + 1).min(p.w - 1)];
                let at = |row: u32, col: u32| ((row * p.w + col) * 4) as usize;
                let four = [at(rows[0], cols[0]), at(rows[0], cols[1]), at(rows[1], cols[0]), at(rows[1], cols[1])];
                for c in 0..4 {
                    let sum: u32 = four.iter().map(|&i| p.px[i + c] as u32).sum();
                    px.push(((sum + 2) / 4) as u8);
                }
            }
        }
        all.push(Picture { w, h, px });
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_colour_leaves_text_readable() {
        assert!(tones(None, None).is_none());
        for hex in [0x000000u32, 0xffffff, 0xff5fa8, 0x0000ff, 0xffff00, 0x808080] {
            let c = Some(rgb(hex));
            let [dark, silk, paper, shade] = tones(c, c).unwrap().map(|c| luminance([c[0], c[1], c[2]]));
            assert!(dark <= 0.151 && silk <= 0.621 && paper >= 0.449 && shade >= 0.249, "{hex:06x}");
        }
        // What is dark or pale enough already stays as chosen.
        let t = tones(Some([0, 0, 0]), Some([0xff, 0x5f, 0xa8])).unwrap();
        assert_eq!(t[0], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(t[1], [1.0, 0x5f as f32 / 255.0, 0xa8 as f32 / 255.0, 1.0]);
    }

    #[test]
    fn hue_and_back() {
        for hex in [0x000000u32, 0xffffff, 0xff5fa8, 0x0000ff, 0x34e08a, 0x808080, 0x2a0815] {
            assert_eq!(from_hsv(to_hsv(rgb(hex))), rgb(hex), "{hex:06x}");
        }
        assert_eq!(from_hsv([360.0, 1.0, 1.0]), [255, 0, 0]);
    }

    #[test]
    fn halves_down_to_a_pixel() {
        let px = [0u8, 10, 200, 255].iter().flat_map(|&v| [v, v, v, 255]).collect();
        let all = mips(Picture { w: 2, h: 2, px });
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].px, [116, 116, 116, 255]);
        let all = mips(Picture { w: 5, h: 2, px: vec![7; 40] });
        let sizes: Vec<_> = all.iter().map(|p| (p.w, p.h)).collect();
        assert_eq!(sizes, [(5, 2), (2, 1), (1, 1)]);
        assert!(all.iter().all(|p| p.px.len() == (p.w * p.h * 4) as usize && p.px.iter().all(|&v| v == 7)));
    }

    #[test]
    fn fills_the_window_and_fits_the_copy() {
        assert_eq!(cover((100, 100), (100, 100)), [1.0, 1.0]);
        assert_eq!(cover((200, 100), (100, 100)), [1.0, 0.5]);
        assert_eq!(cover((100, 200), (100, 100)), [0.5, 1.0]);
        assert_eq!(level((1000, 500), (2000, 1000), 0.0), 1.0);
        assert_eq!(level((1000, 500), (500, 250), 0.5), 3.0);
        assert_eq!(fit(800, 600), (800, 600));
        assert_eq!(fit(5120, 2880), (2560, 1440));
        assert_eq!(fit(3000, 6000), (800, 1600));
    }

    #[test]
    fn turned_photos_and_kept_copies() {
        let row = || Picture { w: 2, h: 1, px: vec![1, 1, 1, 1, 2, 2, 2, 2] };
        assert_eq!(orient(row(), 3).px, [2, 2, 2, 2, 1, 1, 1, 1]);
        let side = orient(row(), 6);
        assert_eq!((side.w, side.h, side.px), (1, 2, vec![1, 1, 1, 1, 2, 2, 2, 2]));
        assert_eq!(orient(row(), 8).px, [2, 2, 2, 2, 1, 1, 1, 1]);
        let mut data = b"AKBG\x02\0\0\0\x01\0\0\0".to_vec();
        data.extend([9; 8]);
        assert_eq!(parse(data.clone()).map(|p| (p.w, p.h, p.px.len())), Some((2, 1, 8)));
        data.pop();
        assert!(parse(data).is_none());
        assert_eq!(rgb(0x0a84ff), [0x0a, 0x84, 0xff]);
    }
}
