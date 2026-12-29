"""Memory and speed of the engine: `python tests/load.py`. Windows only. The engine may take 100 MB at
most. Speed differs from processor to processor, so it has no hard limit: keep it as low as you can,
and to compare, measure `main` on the same computer with `python tests/load.py --bench <bench of main>`."""
import argparse, os, sys, tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path[:0] = [str(HERE), str(ROOT / "train")]
LIMIT = 100


def main():
    if os.name != "nt":
        print("The measurement needs Windows, skipped")
        return 0
    import exam, versions
    a = argparse.ArgumentParser()
    a.add_argument("--bench")
    a.add_argument("--model", default=str(ROOT / "model" / "compact.bin"))
    a = a.parse_args()
    bench = Path(a.bench).resolve() if a.bench else exam.build()
    versions.T = str(HERE / "sets") + os.sep
    with tempfile.TemporaryDirectory() as d:
        d = Path(d)
        lines, rows = versions.sample("lines-dev.jsonl", 400, d)
        words = sum(r.count("[") - 1 for r in rows)
        items, asked = versions.sample("dev-complete-ru.jsonl", 800, d)
        a_s, a_mb = versions.load(bench, ["lines", a.model, lines, d / "lines.out"], 3)
        b_s, b_mb = versions.load(bench, ["items", a.model, items, d / "items.out"], 3)
    peak = max(a_mb, b_mb)
    print(f"correction {1000 * a_s / words:.3f} ms a word, suggestion {1000 * b_s / len(asked):.3f} ms, "
          f"peak memory {peak:.1f} MB (limit {LIMIT})")
    return int(peak > LIMIT)


if __name__ == "__main__":
    sys.exit(main())
