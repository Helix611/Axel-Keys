"""versions.py <name=bench.exe,model.bin> ...: the same messages through several versions, one table.
Quality: errors left per 1000 words (lines-test+pure). Load: CPU seconds and peak memory of the engine."""
import argparse, ctypes as C, os, subprocess, sys, tempfile
from pathlib import Path
from ctypes import wintypes as W
from concurrent.futures import ThreadPoolExecutor
T = "train/data/tests/"


class Memory(C.Structure):
    _fields_ = [("cb", W.DWORD), ("faults", W.DWORD)] + [(n, C.c_size_t) for n in "peak now a b c d page peak_page own".split()]


def seconds(t): return (t.dwHighDateTime * 2**32 + t.dwLowDateTime) / 1e7


def load(bench, args, runs):
    """CPU seconds and peak megabytes; the best of the requested runs (three by default)."""
    best = (9e9, 0)
    for _ in range(runs):
        p = subprocess.Popen([os.path.abspath(bench), *args], stdout=subprocess.DEVNULL)
        if p.wait():
            raise subprocess.CalledProcessError(p.returncode, p.args)
        h, m, t = W.HANDLE(int(p._handle)), Memory(), [W.FILETIME() for _ in range(4)]
        m.cb = C.sizeof(m)
        if not C.windll.psapi.GetProcessMemoryInfo(h, C.byref(m), m.cb):
            raise C.WinError()
        if not C.windll.kernel32.GetProcessTimes(h, *map(C.byref, t)):
            raise C.WinError()
        best = min(best, (seconds(t[2]) + seconds(t[3]), m.peak / 2**20))
    return best


def quality(bench, model):
    r = subprocess.run([sys.executable, "train/messages.py", "score", bench, model, "lines-test+pure"], capture_output=True, text=True, encoding="utf-8", check=True)
    return r.stdout.strip() or r.stderr[-300:]


def sample(name, limit, directory):
    rows = Path(T, name).read_text(encoding="utf-8").splitlines()[:limit]
    path = directory / name
    path.write_text("\n".join(rows) + "\n", encoding="utf-8")
    return path, rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--timing-only", action="store_true", help="Use only dev samples. Skip the release holdout.")
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("versions", nargs="+", metavar="name=bench,model")
    options = parser.parse_args()
    if options.runs < 1:
        parser.error("--runs must be positive")
    versions = [(n, *f.split(",", 1)) for n, f in (a.split("=", 1) for a in options.versions)]
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        lines, rows = sample("lines-dev.jsonl", 400, folder)
        words = sum(r.count("[") - 1 for r in rows)
        items, rows = sample("dev-complete-ru.jsonl", 800, folder)
        for name, bench, model in versions:
            a, mb = load(bench, ["lines", model, lines, folder / "lines.out"], options.runs)
            b, _ = load(bench, ["items", model, items, folder / "items.out"], options.runs)
            print(f"{name:6} correct {1000 * a / words:.3f} ms/word, suggest {1000 * b / len(rows):.3f} ms, "
                  f"peak {mb:.2f} MiB, model {os.path.getsize(model) / 1e6:.2f} MB", flush=True)
    if not options.timing_only:
        with ThreadPoolExecutor(2) as pool:
            for (name, *_), q in zip(versions, pool.map(lambda v: quality(*v[1:]), versions)):
                print(name, q)


if __name__ == "__main__":
    main()
