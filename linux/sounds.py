"""Axel Keys: короткие звуки клавиш и сигнал исправления, только вывод.

Адаптация sound.rs, keysound.rs и ownsound.rs из Axel Keys 1.8 для личного
использования. © 2026 Axel (github.com/axelsadovv). Все права защищены.
https://github.com/axelsadovv/Axel-Keys — условия в прилагаемом LICENSE.

После присвоения audio.raw = screen.state[0] доступны play(large=False,
preview=False) и correct(preview=False). custom(абсолютный_путь) выбирает
локальный PCM WAV как свой набор (он звучит, когда в настройках выбран набор 10),
возвращает число выделенных нажатий. При OSError/ValueError прежний остаётся.
custom(None) убирает свой. Копию файла между запусками хранит desktop.py.
stop() закрывает вывод.
"""

from array import array
from functools import lru_cache
import math
import os
import random
import stat
import struct
import threading
import time

from run import BASE


RATE = 44100
BLOCK = 220  # ~5 ms
VOICES = 10
MAX_WAV = 5 << 20
MAX_SECONDS = 3


def _bank():
    with (BASE / 'AxelKeys' / 'keys.bin').open('rb') as f:
        data = f.read(248 + 60 * 40000 + 1)
    if len(data) < 248 or struct.unpack_from('<II', data) != (10, 6):
        raise ValueError('Неверный заголовок keys.bin')
    sizes = struct.unpack_from('<60I', data, 8)
    if not (0 < min(sizes) <= max(sizes) <= 20000 and 248 + 2 * sum(sizes) == len(data)):
        raise ValueError('Неверная длина звуков в keys.bin')
    clips = []
    pos = 248
    for n in sizes:
        clips.append(data[pos:pos + 2 * n])
        pos += 2 * n
    return clips


@lru_cache(maxsize=1)
def _chime():
    """Сигнал из sound.rs: 55 мс до первого удара, 60 мс между ударами."""
    def hit(t, hz):
        if t < 0:
            return 0.0
        phase = t * hz * math.tau
        return min(t / .002, 1.) * (
            math.sin(phase) * math.exp(-16 * t)
            + .35 * math.sin(phase * 2.7) * math.exp(-34 * t)
            + .12 * math.sin(phase * 5.2) * math.exp(-70 * t))

    n = RATE * 42 // 100
    wave = []
    for i in range(n):
        t = i / RATE - .055
        wave.append(.7 * hit(t, 1480) + hit(t - .060, 2217))
    gain = .6 * 32767 / max(map(abs, wave))
    return array('h', (int(x * gain * min(1., (n - i) / (.020 * RATE)))
                       for i, x in enumerate(wave))).tobytes()


def _local_wav(path):
    path = os.fsdecode(path)
    if not path.startswith('/') or path.startswith('//') or not path.lower().endswith('.wav'):
        raise ValueError('Нужен абсолютный путь к локальному файлу .wav')
    info = os.lstat(path)
    if not stat.S_ISREG(info.st_mode) or not 44 <= info.st_size <= MAX_WAV:
        raise ValueError('Нужен обычный файл WAV до 5 МиБ без символьной ссылки')
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_NOCTTY
    with os.fdopen(os.open(path, flags), 'rb') as f:
        current = os.fstat(f.fileno())
        if not stat.S_ISREG(current.st_mode) or not os.path.samestat(info, current):
            raise ValueError('Файл изменился при открытии')
        data = f.read(info.st_size + 1)
    if len(data) != info.st_size or struct.unpack_from('<4sI4s', data) != (b'RIFF', len(data) - 8, b'WAVE'):
        raise ValueError('Повреждённый заголовок RIFF/WAVE')

    # Не отправляем имена файлов, метаданные или сжатые данные в GStreamer.
    pos = 12
    chunks = {}
    for _ in range(256):
        if pos == len(data):
            break
        if pos + 8 > len(data):
            raise ValueError('Оборванный заголовок блока WAV')
        name, size = struct.unpack_from('<4sI', data, pos)
        pos += 8
        if pos + size > len(data):
            raise ValueError('Оборванный блок WAV')
        if name in (b'fmt ', b'data'):
            if name in chunks:
                raise ValueError('Повторный блок WAV')
            chunks[name] = memoryview(data)[pos:pos + size]
        pos += size
        if pos < len(data):
            pos += size & 1
    fmt, pcm = chunks.get(b'fmt ', b''), chunks.get(b'data', b'')
    if pos != len(data) or len(fmt) < 16 or not pcm:
        raise ValueError('Неверная структура WAV')
    tag, channels, rate, speed, align, bits = struct.unpack_from('<HHIIHH', fmt)
    if (tag == 0xfffe and len(fmt) >= 40 and fmt[16:18] == b'\x16\0'
            and fmt[24:40] == bytes.fromhex('0100000000001000800000aa00389b71')):
        tag = 1  # WAVE_FORMAT_EXTENSIBLE, KSDATAFORMAT_SUBTYPE_PCM
    if (tag != 1 or channels not in (1, 2) or bits not in (8, 16, 24, 32)
            or not 4000 <= rate <= 192000 or align != channels * (bits // 8)
            or speed != rate * align or len(pcm) % align):
        raise ValueError('Нужен PCM WAV: моно/стерео, 8/16/24/32 бит, 4–192 кГц')
    if len(pcm) > MAX_SECONDS * rate * align:
        raise ValueError('Для клавиш нужен короткий WAV до 3 секунд')
    if bits == 8:
        pcm = array('h', ((x - 128) << 8 for x in pcm)).tobytes()
    elif bits > 16:
        # Два старших байта каждого знакового отсчёта, little-endian.
        width = bits // 8
        out = bytearray(len(pcm) // width * 2)
        out[::2], out[1::2] = pcm[width - 2::width], pcm[width - 1::width]
        pcm = bytes(out)
    return memoryview(pcm).cast('h'), rate, channels


def _presses(pcm, rate, channels):
    """Как в ownsound.rs: до 8 ударов, отступ 2 мс, пауза 70 мс."""
    mono = pcm if channels == 1 else array('f', ((a + b) * .5 for a, b in zip(pcm[::2], pcm[1::2])))
    peak = max(map(abs, mono))
    if peak < .003 * 32768:
        raise ValueError('В WAV нет различимого звука клавиши')
    starts = []
    gap = rate * 70 // 1000
    last = -gap - 1
    for i, x in enumerate(mono):
        if abs(x) > peak * .18:
            if i - last > gap:
                starts.append(max(0, i - rate * 2 // 1000))
                if len(starts) == 8:
                    break
            last = i
    clips = []
    for start, end in zip(starts, starts[1:] + [len(mono)]):
        end = min(end, start + rate * 350 // 1000)
        n = (end - start) * RATE // rate
        if n < RATE // 200:
            continue
        wave = []
        fade = n // 2
        for j in range(n):
            frame, frac = divmod(j * rate, RATE)
            i = start + frame
            x = mono[i] + ((mono[i + 1] if i + 1 < end else 0) - mono[i]) * (frac / RATE)
            if j >= n - fade:
                x *= math.cos((j - n + fade) * math.pi / (2 * fade)) ** 2
            wave.append(x)
        head = wave[:RATE // 20]
        rms = math.sqrt(sum(x * x for x in head) / len(head))
        gain = 32767 * min(.115 / max(rms, 1e-6), .89 / max(max(map(abs, wave)), 1e-6))
        clips.append(array('h', (int(x * gain) for x in wave)).tobytes())
    if not clips:
        raise ValueError('Звук клавиши слишком короткий')
    return clips


class _Voice:
    def __init__(self, data, volume, step=1., length=1., channels=1):
        self.pcm = data if isinstance(data, memoryview) else memoryview(data).cast('h')
        self.channels = channels
        self.gain = volume / 32768
        self.end = len(self.pcm) // channels * length
        self.fade = length < 1.
        self.step = step
        self.at = 0.
        self.created = time.monotonic()

    def mix(self, out):
        data, step, at, channels = self.pcm, self.step, self.at, self.channels
        gain, end, fade = self.gain, self.end, self.fade
        for j in range(0, len(out), 2):
            if at >= end:
                break
            frame = int(at)
            i = frame * channels
            frac = at - frame
            level = gain * min(1., 2 * (1 - at / end)) if fade else gain
            following = i + channels
            a = data[i]
            left = (a + ((data[following] if following < len(data) else 0) - a) * frac) * level
            out[j] += left
            if channels == 1:
                out[j + 1] += left
            else:
                b = data[i + 1]
                out[j + 1] += (b + ((data[following + 1] if following < len(data) else 0) - b) * frac) * level
            at += step
        self.at = at


def _mix(voices):
    out = [0.] * (BLOCK * 2)
    for voice in voices:
        voice.mix(out)
    if len(voices) > 1:
        for i, x in enumerate(out):
            if abs(x) > .8:
                out[i] = math.copysign(.8 + .2 * math.tanh((abs(x) - .8) * 5), x)
    return array('f', out).tobytes()


class Sounds:
    """Один переиспользуемый выход на экземпляр. silent=True — только fakesink."""

    def __init__(self, silent=False):
        self.silent = silent
        self.raw = None
        self.playing = set()
        self.error = None
        self._own = None
        self._wake = threading.Condition()
        self._thread = None
        self._chime = _chime()
        try:
            self.samples = _bank()
        except (OSError, ValueError) as exc:
            self.samples = []
            self.error = str(exc)

    def custom(self, path_or_none, *, unchanged=None):
        """Выбрать WAV либо сбросить выбор. unchanged=True — весь файл с исходной высотой."""
        if path_or_none is None:
            self._own = None
            return 0
        pcm, rate, channels = _local_wav(path_or_none)
        clips = _presses(pcm, rate, channels)
        self._own = (clips, pcm, rate, channels, unchanged)
        return len(clips)

    def correct(self, preview=False):
        raw = self.raw
        if raw is None or (not preview and (raw[412] or not raw[408])):
            return
        volume, = struct.unpack_from('<f', raw, 364)
        if 0 < volume <= 1:
            self._queue(_Voice(self._chime, volume))

    def play(self, large=False, preview=False):
        raw = self.raw
        if raw is None or (not preview and (raw[412] or not raw[409])):
            return
        volume, pitch, length, vary = struct.unpack_from('<4f', raw, 364)
        if not 0 < volume <= 1:
            return
        # One past the ready sets: the person's own sound. Without it the first set sounds.
        own = self._own if raw[425] >= 10 else None
        if own is not None:
            clips, pcm, rate, channels, unchanged = own
            if (raw[410] if unchanged is None else unchanged):
                self._queue(_Voice(pcm, volume, rate / RATE, channels=channels))
                return
        else:
            if not self.samples:
                return
            start = raw[425] * 6 if raw[425] < 10 else 0
            clips = self.samples[start:start + 6]
        vary = min(1., max(0., vary))
        clip = random.choice(clips) if vary else clips[0]
        if large and raw[411]:
            pitch *= .8
        pitch *= 1 + random.uniform(-.12, .12) * vary
        self._queue(_Voice(clip, volume, min(3., max(.3, pitch)), min(1., max(.1, length))))

    def _queue(self, voice):
        with self._wake:
            if len(self.playing) >= VOICES:
                self.playing.remove(min(self.playing, key=lambda v: v.created))
            self.playing.add(voice)
            if self._thread is None:
                self._thread = threading.Thread(target=self._run, name='Axel sounds', daemon=True)
                self._thread.start()
            self._wake.notify()

    def _run(self):
        worker = threading.current_thread()
        pipe = None
        try:
            import gi
            gi.require_version('Gst', '1.0')
            from gi.repository import Gst
            if not Gst.is_initialized():
                Gst.init(None)
            # Часы системы продолжают идти и в паузах между нажатиями.
            sink = ('fakesink sync=true' if self.silent else
                    'pulsesink provide-clock=false buffer-time=20000 latency-time=5000')
            pipe = Gst.parse_launch(
                'appsrc name=src is-live=true format=time emit-signals=false ! '
                'audio/x-raw,format=F32LE,rate=44100,channels=2,layout=interleaved ! '
                'audioconvert ! audioresample ! ' + sink + ' async=false')
            src = pipe.get_by_name('src')
            bus = pipe.get_bus()
            if pipe.set_state(Gst.State.PLAYING) == Gst.StateChangeReturn.FAILURE:
                raise RuntimeError('Не удалось открыть звуковой выход')
            duration = BLOCK * Gst.SECOND // RATE
            pts = 0
            while True:
                msg = bus.pop_filtered(Gst.MessageType.ERROR)
                if msg:
                    raise RuntimeError(msg.parse_error()[0].message)
                with self._wake:
                    if self._thread is not worker:
                        return
                    if not self.playing:
                        self._wake.wait_for(lambda: self.playing or self._thread is not worker, 4.)
                        if self._thread is not worker:
                            return
                        if not self.playing:
                            self._thread = None
                            return
                        continue
                    now = src.get_current_running_time()
                    if now == Gst.CLOCK_TIME_NONE:
                        raise RuntimeError('Нет часов звукового выхода')
                    # Не ставить длинную очередь вперёд: следующий удар должен
                    # попасть уже в ближайший блок, в том числе во время звона.
                    ahead = pts - now - 2 * duration
                    if ahead > 0:
                        self._wake.wait(ahead / Gst.SECOND)
                        continue
                    cutoff = time.monotonic() - .2
                    stale = [v for v in self.playing if not v.at and v.created < cutoff]
                    self.playing.difference_update(stale)
                    voices = tuple(self.playing)
                if not voices:
                    continue
                buf = Gst.Buffer.new_wrapped(_mix(voices))
                if pts < now or not pts:
                    pts = now + duration
                    buf.set_flags(Gst.BufferFlags.DISCONT)
                buf.pts, buf.duration = pts, duration
                if src.emit('push-buffer', buf) != Gst.FlowReturn.OK:
                    raise RuntimeError('Не удалось передать звук в GStreamer')
                pts += duration
                with self._wake:
                    if self._thread is not worker:
                        return
                    self.error = None
                    self.playing.difference_update(v for v in voices if v.at >= v.end)
        except Exception as exc:
            with self._wake:
                if self._thread is worker:
                    self.error = str(exc)
                    self.playing.clear()
                    self._thread = None
        finally:
            if pipe is not None:
                pipe.set_state(Gst.State.NULL)

    def stop(self):
        with self._wake:
            worker, self._thread = self._thread, None
            self.playing.clear()
            self._wake.notify_all()
        if worker is not None and worker is not threading.current_thread():
            worker.join(timeout=1.)
