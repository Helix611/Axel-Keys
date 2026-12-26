"""sounds.py <folder with recordings> <out.bin> [folder for listening]: ten sets of key sounds, six presses each.
Recordings, all CC0, from OpenGameArt.org: "Keyboard Soundpack #1" by unicaegames (cherry/x), "87 Clickety Clips"
(clicks/x), "Typewriter sounds" by Cassie-OrbitGames (typewriter), "Pop sounds" by EZduzziteh (pop/w*.wav).
File: number of sets, presses in a set, then the length of every press (u32), then 16-bit mono at 44100 Hz."""
import os, subprocess, sys
import numpy as np
from scipy.signal import butter, sosfilt
RATE, EACH = 44100, 6
src = sys.argv[1]


def load(p):
    r = subprocess.run(["ffmpeg", "-v", "error", "-i", f"{src}/{p}", "-ac", "1", "-ar", str(RATE), "-f", "f32le", "-"], capture_output=True, check=True).stdout
    x = np.frombuffer(r, np.float32).astype(np.float64)
    x = x - x.mean()
    # Two thousandths of a second before the hit: the ear must not notice a delay.
    i = int(np.argmax(np.abs(x) > np.abs(x).max() * 0.12))
    x = x[max(i - 88, 0):]
    return x / np.abs(x).max()


def cut(x, kind, hz): return sosfilt(butter(2, hz, kind, fs=RATE, output="sos"), x)
def pitch(x, k): return np.interp(np.arange(0, len(x) - 1, k), np.arange(len(x)), x)
def mix(*parts):
    out = np.zeros(max(len(x) for x, _ in parts))
    for x, a in parts: out[: len(x)] += x / np.abs(x).max() * a
    return out


def finish(x, ms, drive=0.0):
    n = min(len(x), int(RATE * ms / 1000))
    x = x[:n].copy()
    fade = int(n * 0.55)
    x[-fade:] *= np.cos(np.linspace(0, np.pi / 2, fade)) ** 2
    x[:44] *= np.linspace(0, 1, 44)
    x = cut(x, "high", 45)
    if drive: x = np.tanh(x / np.abs(x).max() * (1 + drive)) / np.tanh(1 + drive)
    # The same loudness for all: what the ear gathers in the first 50 ms, and no peak above 0.89.
    loud = np.sqrt(np.mean(cut(x, "high", 150)[: RATE // 20] ** 2))
    x *= 0.115 / max(loud, 1e-9)
    top = np.abs(x).max()
    return x * min(1.0, 0.89 / top)


key = [load(f"cherry/x/keypress-{i:03}.wav") for i in (1, 4, 6, 13, 19, 17)]
soft = [load(f"cherry/x/keypress-{i:03}.wav") for i in (10, 16, 21, 22, 28, 31)]
pop = [load(f"pop/w{i}.wav") for i in (1, 3, 4, 8, 9, 2)]
snap = [load(f"clicks/x/click{i}.wav") for i in (1, 63, 74, 75, 80, 53)]
neat = [load(f"clicks/x/click{i}.wav") for i in (57, 62, 64, 68, 75, 34)]
knob = [load(f"clicks/x/click{i}.wav") for i in (10, 15, 17, 37, 73, 28)]
round_ = [load(f"clicks/x/click{i}.wav") for i in (26, 73, 79, 28, 37, 10)]
low = [load(f"clicks/x/click{i}.wav") for i in (71, 72, 29, 71, 72, 29)]
old = [load(f"typewriter/{i}.wav") for i in (1, 2, 3, 4, 6, 7)]
sets = [
    ("thock", [finish(mix((cut(pitch(k, 0.86), "low", 4200), 1.0), (pitch(p, 0.62), 0.75)), 120, 0.6) for k, p in zip(key, pop)]),
    ("mechanical", [finish(mix((k, 1.0), (pitch(p, 0.8), 0.22)), 130) for k, p in zip(key, pop)]),
    ("cream", [finish(mix((cut(pitch(r, 0.9), "low", 5200), 1.0), (cut(k, "low", 2600), 0.45), (pitch(p, 0.75), 0.35)), 105, 0.4) for r, k, p in zip(round_, key, pop)]),
    ("clicky", [finish(mix((k, 0.8), (s, 1.0)), 120) for k, s in zip(key, snap)]),
    ("deep", [finish(mix((cut(pitch(k, 0.64), "low", 2800), 1.0), (pitch(l, 0.9), 0.55)), 150, 0.8) for k, l in zip(key, low)]),
    ("typewriter", [finish(cut(t, "low", 9000), 190) for t in old]),
    ("crisp", [finish(mix((n, 1.0), (cut(k, "low", 3000), 0.35)), 90) for n, k in zip(neat, key)]),
    ("button", [finish(k, 95) for k in knob]),
    ("quiet", [finish(mix((cut(s, "low", 1500), 1.0), (pitch(p, 0.7), 0.25)), 100) for s, p in zip(soft, pop)]),
    ("bubbles", [finish(pitch(p, k), 90) for p, k in zip(pop, (1.0, 1.1, 1.25, 0.95, 1.15, 1.05))]),
]
data = [(x * 32767).round().astype("<i2") for _, s in sets for x in s]
with open(sys.argv[2], "wb") as f:
    f.write(np.array([len(sets), EACH] + [len(x) for x in data], "<u4").tobytes())
    for x in data: f.write(x.tobytes())
print(len(sets), "sets", os.path.getsize(sys.argv[2]) // 1024, "KB")
for name, s in sets:
    X = [np.abs(np.fft.rfft(x, 8192)) ** 2 for x in s]; f = np.fft.rfftfreq(8192, 1 / RATE)
    print(f"{name:11}", " ".join(f"{(v * f).sum() / v.sum():.0f}" for v in X), "Hz | peak", " ".join(f"{np.abs(x).max():.2f}" for x in s))
if len(sys.argv) > 3:
    os.makedirs(sys.argv[3], exist_ok=True)
    rnd = np.random.default_rng(3)
    for name, s in sets:
        line = np.zeros(RATE * 4)
        for i, t in enumerate(np.arange(0.1, 3.7, 0.13)):
            x = s[rnd.integers(EACH)]; at = int(t * RATE); line[at: at + len(x)] += x
        import wave
        with wave.open(f"{sys.argv[3]}/{name}.wav", "wb") as w:
            w.setnchannels(1); w.setsampwidth(2); w.setframerate(RATE); w.writeframes((np.clip(line, -1, 1) * 32767).astype("<i2").tobytes())
