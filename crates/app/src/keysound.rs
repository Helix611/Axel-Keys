//! The sound of keys: recordings from `train/sounds.py`. The way to the loudspeakers opens with the
//! first press, sleeps when nobody types and is closed after a minute.
use crate::shared::*;
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::core::Interface;

/// The recorded sets. Empty without the file: then those sets are silent.
fn data() -> &'static [u8] {
    crate::assets::bytes("keys.bin").unwrap_or_default()
}
pub const RATE: u32 = 44_100;
/// Fast typing overlaps a few presses, no more.
const VOICES: usize = 10;

pub const SETS: usize = 10;
/// The names of the sets, in the order of the file.
pub fn names() -> [(&'static str, &'static str); SETS] {
    use crate::tr;
    [
        (tr("Сочная", "Thock"), tr("Глухой и плотный удар", "Dull and full")),
        (tr("Механика", "Mechanical"), tr("Запись клавиатуры Cherry", "A recorded Cherry keyboard")),
        (tr("Кремовая", "Cream"), tr("Гладкая, без звона", "Smooth, no ringing")),
        (tr("Щёлкающая", "Clicky"), tr("Звонкий щелчок на каждой клавише", "A bright click on every key")),
        (tr("Глубокая", "Deep"), tr("Низкая и тяжёлая", "Low and heavy")),
        (tr("Печатная машинка", "Typewriter"), tr("Запись настоящей машинки", "A recorded typewriter")),
        (tr("Чёткая", "Crisp"), tr("Короткая и сухая", "Short and dry")),
        (tr("Кнопка", "Button"), tr("Как хороший переключатель", "Like a good switch")),
        (tr("Тихая", "Quiet"), tr("Мягкая, для ночи", "Soft, for the night")),
        (tr("Пузырьки", "Bubbles"), tr("Лопаются под пальцами", "They pop under your fingers")),
    ]
}

fn number(i: usize) -> usize {
    data().get(i * 4..i * 4 + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap_or_default()) as usize)
}
/// One press of a set as raw samples.
fn press(set: usize, n: usize) -> &'static [u8] {
    let (sets, each) = (number(0), number(1));
    if sets == 0 || each == 0 {
        return &[];
    }
    let at = set.min(sets - 1) * each + n % each;
    let from = (2 + sets * each) * 4 + (0..at).map(|i| number(2 + i) * 2).sum::<usize>();
    data().get(from..from + number(2 + at) * 2).unwrap_or_default()
}

/// A press that waited for the loudspeakers longer than this is not played: it would sound late,
/// and several of them at once.
const FRESH: Duration = Duration::from_millis(200);
/// No more than these are played when the loudspeakers come back.
const LATE: usize = 3;

#[derive(Clone, Copy)]
struct Press {
    /// Space, Enter and the like have larger caps and sound lower.
    large: bool,
    /// Not a key at all: a word was corrected.
    chime: bool,
    at: Instant,
}

pub fn play(large: bool) {
    send(Press { large, chime: false, at: Instant::now() });
}
pub fn chime() {
    send(Press { large: false, chime: true, at: Instant::now() });
}

fn send(p: Press) {
    static TO: OnceLock<Sender<Press>> = OnceLock::new();
    let to = TO.get_or_init(|| {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("keys".into()).spawn(move || run(&rx));
        tx
    });
    let _ = to.send(p);
}

/// Why there is no sound: none, or one of the reasons in `words`.
static TROUBLE: AtomicU8 = AtomicU8::new(0);
const NO_DEVICE: u8 = 1;
const BUSY: u8 = 2;
const NO_SERVICE: u8 = 3;
const FORMAT: u8 = 4;
const MUTED: u8 = 5;
const OTHER: u8 = 6;
const NO_FILE: u8 = 7;

fn reason(code: windows::core::HRESULT) -> u8 {
    // ERROR_NOT_FOUND: there is no device to play through.
    if code.0 as u32 == 0x8007_0490 {
        NO_DEVICE
    } else if code == AUDCLNT_E_DEVICE_IN_USE {
        BUSY
    } else if code == AUDCLNT_E_SERVICE_NOT_RUNNING {
        NO_SERVICE
    } else if code == AUDCLNT_E_UNSUPPORTED_FORMAT {
        FORMAT
    } else {
        OTHER
    }
}

fn words(why: u8) -> Option<&'static str> {
    use crate::tr;
    Some(match why {
        NO_DEVICE => tr("Windows не видит, куда играть звук", "Windows has no device to play sound through"),
        BUSY => tr("Звуковую карту занимает другая программа", "Another program holds the sound card"),
        NO_SERVICE => tr("Служба звука Windows не запущена", "The Windows audio service is not running"),
        FORMAT => tr("Звуковая карта не принимает звук программы", "The sound card refuses the program's sound"),
        MUTED => tr("Axel Keys выключен в микшере громкости Windows", "Axel Keys is muted in the Windows volume mixer"),
        OTHER => tr("Не удаётся открыть звуковую карту", "The sound card cannot be opened"),
        NO_FILE => tr("Нет файла со звуками: переустановите программу", "The sound file is missing: install the program again"),
        _ => return None,
    })
}

/// Why no key sound is heard now, in the language of the program. None while all is well.
pub fn trouble() -> Option<&'static str> {
    let set = read(&shared().settings).keys_set as usize;
    words(if set < SETS && data().is_empty() { NO_FILE } else { TROUBLE.load(Relaxed) })
}

/// A press a little later, to let a set be heard.
pub fn later(ms: u64, large: bool) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        play(large);
    });
}

enum Data {
    Ready(&'static [u8]),
    Own(Arc<[u8]>),
}
impl std::ops::Deref for Data {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Data::Ready(d) => d,
            Data::Own(d) => d,
        }
    }
}

/// A press that sounds right now.
struct Voice {
    data: Data,
    /// 1, or 2 for a recording with left and right in turn.
    sides: usize,
    /// Place in the recording, in samples, and how far it moves with every sample of the output.
    at: f64,
    step: f64,
    volume: f32,
    /// The part of the recording that is heard; its second half dies away.
    length: f32,
}

/// Add the voices to a stretch of output. Those that have ended go away.
fn mix(voices: &mut Vec<Voice>, out: &mut [f32], channels: usize) {
    let sample = |d: &[u8], i: usize| d.get(i * 2..i * 2 + 2).map_or(0.0, |b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0);
    let many = voices.len() > 1;
    for frame in out.chunks_exact_mut(channels) {
        let mut sum = [0.0; 2];
        for v in voices.iter_mut() {
            let (i, part, d) = (v.at as usize, v.at.fract() as f32, &*v.data);
            let whole = (d.len() / 2 / v.sides) as f32 * v.length;
            let fade = if v.length < 1.0 { ((1.0 - v.at as f32 / whole) * 2.0).clamp(0.0, 1.0) } else { 1.0 };
            let side = |s| (sample(d, i * v.sides + s) * (1.0 - part) + sample(d, (i + 1) * v.sides + s) * part) * v.volume * fade;
            let left = side(0);
            sum[0] += left;
            sum[1] += if v.sides == 2 { side(1) } else { left };
            v.at += v.step;
        }
        // Several loud presses together must not crackle; a single one cannot.
        let soft = |x: f32| if many && x.abs() > 0.8 { x.signum() * (0.8 + 0.2 * ((x.abs() - 0.8) * 5.0).tanh()) } else { x };
        // Left and right; a surround system leaves the other loudspeakers alone.
        if channels == 1 {
            frame[0] += soft((sum[0] + sum[1]) / 2.0);
        } else {
            frame.iter_mut().zip(sum).for_each(|(o, x)| *o += soft(x));
        }
    }
    voices.retain(|v| v.at < (v.data.len() / 2 / v.sides) as f64 * v.length as f64);
}

/// The way to the loudspeakers, with the shortest period the sound card allows: a click has to come
/// together with the key, not after it.
struct Output {
    client: IAudioClient,
    render: IAudioRenderClient,
    /// The place of the program in the volume mixer of Windows.
    mixer: Option<ISimpleAudioVolume>,
    ready: HANDLE,
    frames: u32,
    channels: usize,
    rate: u32,
    running: bool,
    /// Which loudspeakers these are.
    device: String,
}

/// The loudspeakers Windows plays through now.
unsafe fn default_device() -> windows::core::Result<(IMMDevice, String)> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let id = device.GetId()?;
        let name = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as _));
        Ok((device, name))
    }
}

impl Output {
    unsafe fn open() -> windows::core::Result<Output> {
        // Some headphones and virtual devices refuse the short period. They played nothing at all,
        // so the ordinary stream of Windows stands in: a few thousandths later, but heard.
        unsafe { Output::stream(true).or_else(|_| Output::stream(false)) }
    }

    unsafe fn stream(short: bool) -> windows::core::Result<Output> {
        unsafe {
            let (device, name) = default_device()?;
            // A client that has failed to start cannot be used again: each attempt takes its own.
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            let (channels, rate, bits) = ((*format).nChannels as usize, (*format).nSamplesPerSec, (*format).wBitsPerSample);
            let opened = if short {
                client.cast::<IAudioClient3>().and_then(|fast| {
                    let (mut usual, mut unit, mut least, mut most) = (0, 0, 0, 0);
                    fast.GetSharedModeEnginePeriod(format, &mut usual, &mut unit, &mut least, &mut most)?;
                    // Shorter than three thousandths nobody hears, but the processor would wake for it.
                    let period = (rate * 3 / 1000).div_ceil(unit.max(1)) * unit;
                    let period = period.max(least).min(usual.max(least));
                    fast.InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, period, format, None)
                })
            } else {
                // 20 ms of buffer, in units of 100 ns.
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 200_000, 0, format, None)
            };
            CoTaskMemFree(Some(format as _));
            opened?;
            // The mixer of Windows always works in 32-bit fractions.
            if bits != 32 || channels == 0 {
                return Err(E_FAIL.into());
            }
            let ready = CreateEventW(None, false, false, None)?;
            let made = client.SetEventHandle(ready).and_then(|_| Ok((client.GetBufferSize()?, client.GetService()?)));
            match made {
                Ok((frames, render)) => {
                    let mixer = client.GetService().ok();
                    Ok(Output { client, render, mixer, ready, frames, channels, rate, running: false, device: name })
                }
                Err(e) => {
                    let _ = CloseHandle(ready);
                    Err(e)
                }
            }
        }
    }

    fn muted(&self) -> bool {
        self.mixer.as_ref().is_some_and(|m| unsafe { m.GetMute() }.is_ok_and(|m| m.as_bool()))
    }

    unsafe fn fill(&self, voices: &mut Vec<Voice>) -> windows::core::Result<()> {
        unsafe {
            let free = self.frames - self.client.GetCurrentPadding()?.min(self.frames);
            if free > 0 {
                let to = self.render.GetBuffer(free)? as *mut f32;
                let out = std::slice::from_raw_parts_mut(to, free as usize * self.channels);
                out.fill(0.0);
                mix(voices, out, self.channels);
                self.render.ReleaseBuffer(free, 0)?;
            }
            Ok(())
        }
    }

    unsafe fn wake(&mut self, on: bool) -> windows::core::Result<()> {
        unsafe {
            if self.running != on {
                if on {
                    self.client.Start()?;
                } else {
                    self.client.Stop()?;
                    self.client.Reset()?;
                }
                self.running = on;
            }
            Ok(())
        }
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.ready);
        }
    }
}

fn run(rx: &Receiver<Press>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
    let mut seed = 0x9e3779b9u32;
    serve(rx, |waiting, fails| unsafe { session(rx, waiting, fails, &mut seed) });
}

/// How long to leave the loudspeakers alone after `fails` failures in a row.
fn pause(fails: u32) -> Duration {
    Duration::from_millis((20u64 << fails.saturating_sub(1).min(6)).min(1000))
}

/// Drop what is too old to be heard, and all but the newest few.
fn freshest(waiting: &mut Vec<Press>, now: Instant) {
    waiting.retain(|p| now.saturating_duration_since(p.at) <= FRESH);
    waiting.drain(..waiting.len().saturating_sub(LATE));
}

/// Keep a way to the loudspeakers for as long as there are presses. A session takes them from
/// `waiting` and leaves there what it could not play; it resets `fails` once sound has gone out.
fn serve(rx: &Receiver<Press>, mut session: impl FnMut(&mut Vec<Press>, &mut u32) -> windows::core::Result<()>) {
    let mut waiting: Vec<Press> = vec![];
    let mut fails = 0;
    let mut retry = Instant::now();
    loop {
        if waiting.is_empty() {
            let Ok(p) = rx.recv() else { return };
            waiting.push(p);
        }
        // After a failure wait a little, without losing what is pressed meanwhile.
        while fails > 0 {
            let Some(left) = retry.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { break };
            match rx.recv_timeout(left) {
                Ok(p) => waiting.push(p),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        if fails > 0 {
            waiting.extend(rx.try_iter());
            freshest(&mut waiting, Instant::now());
            if waiting.is_empty() {
                continue;
            }
        }
        // Headphones unplugged, another device chosen: every error only means to begin anew.
        if let Err(e) = session(&mut waiting, &mut fails) {
            TROUBLE.store(reason(e.code()), Relaxed);
            fails += 1;
            retry = Instant::now() + pause(fails);
        }
    }
}

unsafe fn session(rx: &Receiver<Press>, waiting: &mut Vec<Press>, fails: &mut u32, seed: &mut u32) -> windows::core::Result<()> {
    unsafe {
        let mut out = Output::open()?;
        let mut voices: Vec<Voice> = Vec::with_capacity(VOICES);
        let mut last = Instant::now();
        let mut checked = None::<Instant>;
        // Turned into voices, but not yet handed to the sound card: not lost if that fails.
        let mut taken: Vec<Press> = vec![];
        loop {
            waiting.extend(rx.try_iter());
            while !waiting.is_empty() {
                let p = waiting[0];
                last = Instant::now();
                // Choosing other loudspeakers is no error for the old ones: it has to be asked.
                if checked.is_none_or(|c| c.elapsed() > Duration::from_secs(1)) {
                    // A session just opened plays through the right ones.
                    let changed = checked.is_some() && default_device().is_ok_and(|(_, name)| name != out.device);
                    checked = Some(last);
                    if changed {
                        // The press that found other loudspeakers chosen is played on them.
                        return Ok(());
                    }
                    TROUBLE.store(if out.muted() { MUTED } else { 0 }, Relaxed);
                }
                waiting.remove(0);
                taken.push(p);
                let (set, volume, tone, length, vary, lower, raw) = {
                    let s = read(&shared().settings);
                    (s.keys_set as usize, s.keys_volume, s.keys_tone, s.keys_length.clamp(0.1, 1.0), s.keys_vary.clamp(0.0, 1.0), s.keys_large, s.keys_raw)
                };
                if p.chime {
                    let data = Data::Ready(crate::sound::chime());
                    voices.push(Voice { data, sides: 1, at: 0.0, step: RATE as f64 / out.rate as f64, volume, length: 1.0 });
                    continue;
                }
                *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                // No two presses of a real key are quite the same.
                let wobble = 1.0 + ((*seed >> 16 & 255) as f32 / 127.5 - 1.0) * 0.12 * vary;
                let pitch = tone * wobble * if p.large && lower { 0.80 } else { 1.0 };
                if voices.len() >= VOICES {
                    voices.remove(0);
                }
                // Unchanged means unchanged: only the volume is the person's.
                if let Some((data, rate)) = (set == SETS && raw).then(crate::ownsound::whole).flatten() {
                    voices.push(Voice { data: Data::Own(data), sides: 2, at: 0.0, step: rate as f64 / out.rate as f64, volume, length: 1.0 });
                    continue;
                }
                let step = (pitch.clamp(0.3, 3.0) * RATE as f32 / out.rate as f32) as f64;
                let n = if vary > 0.0 { (*seed >> 24) as usize } else { 0 };
                let own = if set == SETS { crate::ownsound::press(n) } else { None };
                let data = own.map_or_else(|| Data::Ready(press(set, n)), Data::Own);
                voices.push(Voice { data, sides: 1, at: 0.0, step, volume, length });
                if cfg!(debug_assertions) {
                    let queued = out.client.GetCurrentPadding().unwrap_or(0) as f32 * 1000.0 / out.rate as f32;
                    eprintln!("key heard after {:.1} ms, {queued:.1} ms queued, {} frames", p.at.elapsed().as_secs_f32() * 1000.0, out.frames);
                }
            }
            if let Err(e) = out.fill(&mut voices).and_then(|_| out.wake(true)) {
                waiting.splice(0..0, taken.drain(..));
                return Err(e);
            }
            taken.clear();
            *fails = 0;
            if voices.is_empty() && last.elapsed() > Duration::from_secs(4) {
                out.wake(false)?;
                match rx.recv_timeout(Duration::from_secs(60)) {
                    Ok(p) => waiting.push(p),
                    Err(_) => return Ok(()),
                }
            } else {
                WaitForSingleObject(out.ready, 100);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presses_are_mixed_and_end() {
        let data: &'static [u8] = Box::leak(vec![0u8, 64].repeat(100).into_boxed_slice());
        let voice = |step| Voice { data: Data::Ready(data), sides: 1, at: 0.0, step, volume: 0.5, length: 1.0 };
        let mut v = vec![voice(1.0), voice(2.0)];
        let mut out = vec![0.0; 60 * 2];
        mix(&mut v, &mut out, 2);
        assert!((out[0] - 0.5).abs() < 1e-3 && out[0] == out[1]);
        // The faster one is over.
        assert_eq!(v.len(), 1);
        assert!((out[59 * 2] - 0.25).abs() < 1e-3);
        let mut loud: Vec<Voice> = (0..8).map(|_| voice(1.0)).collect();
        mix(&mut loud, &mut out[..2], 2);
        assert!(out[0] < 1.6);
        // Half the length: silent and gone after half of the samples.
        let mut v = vec![Voice { length: 0.5, ..voice(1.0) }];
        let mut out = vec![0.0; 49 * 2];
        mix(&mut v, &mut out, 2);
        assert!(v.len() == 1 && out[0] > 0.2 && out[48 * 2] < 0.05);
        mix(&mut v, &mut out, 2);
        assert!(v.is_empty());
        // A recording with two sides comes out as it went in, even at full loudness.
        let data: Vec<u8> = [32767i16, -8192, 16384, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let mut v = vec![Voice { data: Data::Own(data.into()), sides: 2, at: 0.0, step: 1.0, volume: 1.0, length: 1.0 }];
        let mut out = vec![0.0; 2 * 2];
        mix(&mut v, &mut out, 2);
        assert_eq!(out, [32767.0 / 32768.0, -0.25, 0.5, 0.0]);
        assert!(v.is_empty());
    }

    fn press_at(at: Instant) -> Press {
        Press { large: false, chime: false, at }
    }

    #[test]
    fn old_presses_are_not_played_in_a_heap() {
        let now = Instant::now();
        let ago = |ms| press_at(now - Duration::from_millis(ms));
        let mut w = vec![ago(900), ago(150), ago(100), ago(60), ago(10)];
        freshest(&mut w, now);
        assert_eq!(w.iter().map(|p| (now - p.at).as_millis()).collect::<Vec<_>>(), [100, 60, 10]);
        assert_eq!((pause(1), pause(2), pause(30)), (Duration::from_millis(20), Duration::from_millis(40), Duration::from_secs(1)));
    }

    #[test]
    fn a_press_survives_a_failing_sound_card() {
        let (tx, rx) = channel();
        tx.send(press_at(Instant::now())).unwrap();
        drop(tx);
        let (mut calls, mut played) = (0, 0);
        serve(&rx, |waiting, _| {
            calls += 1;
            if calls == 1 {
                return Err(E_FAIL.into());
            }
            played += waiting.len();
            waiting.clear();
            Ok(())
        });
        assert_eq!((calls, played), (2, 1));
    }

    #[test]
    fn every_trouble_has_words() {
        for why in NO_DEVICE..=NO_FILE {
            assert!(words(why).is_some(), "{why}");
        }
        assert!(words(0).is_none());
        assert_eq!(reason(AUDCLNT_E_DEVICE_IN_USE), BUSY);
        assert_eq!(reason(E_FAIL), OTHER);
    }

    /// Both ways to the loudspeakers must open on a computer with sound.
    #[test]
    #[ignore = "needs a sound device"]
    fn both_streams_open() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            for short in [true, false] {
                let mut out = Output::stream(short).unwrap_or_else(|e| panic!("short {short}: {e}"));
                out.fill(&mut vec![]).unwrap();
                out.wake(true).unwrap();
                out.wake(false).unwrap();
            }
        }
    }

    #[test]
    fn all_presses_are_there() {
        assert_eq!(number(0), SETS);
        for set in 0..SETS {
            for n in 0..number(1) {
                let p = press(set, n);
                assert!(p.len() > 2000 && p.len() < 40_000 && p.as_ptr() as usize % 2 == 0);
                let top = p.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap();
                assert!(top > 5000 && top < 32_000, "{set} {n} {top}");
            }
        }
        assert_eq!(press(SETS - 1, number(1) - 1).as_ptr_range().end, data().as_ptr_range().end);
    }
}
