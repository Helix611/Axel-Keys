"""Exercise the original Screen client in memory; never open a display or actual preferences."""
import json
import math
from pathlib import Path
import struct
import sys
from tempfile import TemporaryDirectory

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent
sys.path.insert(0,str(ROOT))
import screen
def frame(s, *args, **kwargs):
    data, atlas, t, light, x, y, eco = s.frame(*args, **kwargs)
    assert 0 < len(data) <= 30000*96 and len(data) % 96 == 0
    assert all(math.isfinite(n) and abs(n) < 1e10 for n in memoryview(data).cast('f'))
    if atlas is not None:
        assert len(atlas) == 1024**2 and max(atlas) == 255
    return len(data)//96


def click(s, x, y):
    frame(s, x, y, 1)
    return frame(s, x, y, 0)


def run(folder):
    path = folder / 'desktop.json'
    s = screen.Screen(None, True)
    try:
        s.counters(20555, (5, 1, 2, 12))
        counts = [frame(s)]
        assert s.state[0][2:6] == b'AK18'
        for i in range(1, 8):
            counts.append(click(s, 100, 161+i*44))
            frame(s, 680, 500, 0, -3)
        assert len(set(counts)) == 8, counts
        print('pages (home, training, correction, keys, sounds, programs, interface, general):', counts)
        assert s.drill['scale'] == 1
        frame(s, key=-1002)
        assert s.state[0][412] == 1
        frame(s, key=-1002)
        assert s.state[0][412] == 0
        frame(s, key=6)
        pasted = []
        s.paste = lambda: pasted.append(1) or 'звук'
        frame(s, key=22)
        assert pasted
        frame(s, key=-40)
        frame(s, key=13)
        raw = bytearray(s.state[0])
        raw[407] = 1  # no transitions during coordinate-based tests
    finally:
        s.close()
    assert s.p.returncode == 0
    lists = dict(own=['Линукс'], banned=['слово*'], short=[['спс', 'спасибо']], tab_only=['спс'])
    (folder/'drill.json').write_text(json.dumps(dict(scale=1, rain=123, runs=[], days={})))
    for mode in range(9):
        raw[185] = mode
        raw[184] = 1 + mode%2
        screen.save(path, raw, lists)
        s = screen.Screen(path, True)
        try:
            frame(s)
            assert s.state == (bytes(raw), lists)
            n = click(s, 100, 205)
            frame(s)
            assert s.state[0][185] == mode
            if mode == 8:
                pasted = []
                s.paste = lambda: pasted.append(1) or 'мама мыла раму'
                click(s, 351, 270)
                assert pasted
                frame(s)
                for c in 'мама мыла раму\r':
                    frame(s, key=ord(c))
                assert s.drill['days'] and s.drill['rain'] == 123
            else:
                if mode == 5:
                    frame(s, key=13)
                for c in 'те\x08ст ':
                    frame(s, key=ord(c))
                if mode == 7:
                    frame(s, key=13)
                    assert s.drill['days'] and s.drill['rain'] == 123
            frame(s, key=27)
            print('trainer mode', mode, 'quads', n)
        finally:
            s.close()
        assert s.p.returncode == 0
    print('IPC OK')
    # Files of earlier versions and a damaged look must load: the economy mode, on from the start up
    # to 1.9.1, is switched off once, and only there.
    raw[185], raw[407] = 0, 1
    old = dict(scalars=bytes(raw).hex(), lists=lists)
    for config, eco in [(old, 0), (dict(old, version=3), 0), (dict(old, version=4), 1),
                        (dict(old, version=4, look=7), 1),
                        (dict(old, version=4, look=dict(skin=dict(bend='x', edge=1e300), views={'a': 1})), 1)]:
        path.write_text(json.dumps(config))
        s = screen.Screen(path, True)
        try:
            frame(s)
            assert s.state[1] == lists and s.state[0][407] == eco
            assert s.look['skin']['edge'] <= 60 and s.look['views'] == []
        finally:
            s.close()
        assert s.p.returncode == 0
    print('old and damaged settings OK')
    raw[407]=0
    screen.save(path,raw,lists)
    s=screen.Screen(path,True)
    try:
        import time
        s.notify(-1005,0,0,0,123)
        s.notify(-1004,0,0,1)
        for _ in range(30):
            frame(s,420,249);time.sleep(.025)
        click(s,420,249)
        assert s.practice
        for char in 'при':frame(s,key=ord(char))
        assert s.predictions>0 and not any(s.state[0][84:87])
        print('live keyboard OK')
    finally:s.close()


if __name__ == '__main__':
    with TemporaryDirectory() as folder:
        run(Path(folder))
