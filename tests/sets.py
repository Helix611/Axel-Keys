"""The large sets, next to the short exam: `python tests/sets.py`. About ten thousand messages and many
thousand single words, typed with slips. A change is accepted when no number here is worse than the
number of the last version in sets.json and something is better. Needs Rust, a C compiler and Python 3.

  python tests/sets.py --bench <file> --model <file>    test another build
  python tests/sets.py --accept 1.9.5  write the numbers down as the ones to beat (the author does it)"""
import argparse, json, os, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path[:0] = [str(HERE), str(ROOT / "train")]
import exam

# True: the smaller the better.
LOWER = {"left": True, "wrong": True, "spoiled": True, "fixed": False, "score": False}


def measure(bench, model):
    os.environ["BENCH"] = str(bench)
    import contextlib, io, re
    import messages, score
    messages.T = score.T = str(HERE / "sets") + os.sep
    score.BENCH = str(bench)
    now = {}
    for path in sorted((HERE / "sets").glob("*.jsonl")):
        name = path.stem
        if name.startswith("lines-"):
            said = io.StringIO()
            with contextlib.redirect_stdout(said):
                messages.score(str(bench), str(model), name)
            m = re.search(r"left ([\d.]+) \| fixed ([\d.]+) %, wrong ([\d.]+) %, spoiled ([\d.]+)", said.getvalue())
            got = dict(zip(("left", "fixed", "wrong", "spoiled"), map(float, m.groups())))
        else:
            items = score.items(name)
            env = {"TROLL": "1"} if "troll" in name else {}
            got = score.score(items, score.run(str(model), items, env))
        for key, value in got.items():
            if key in LOWER:
                now[f"{name} {key}"] = value
        print(".", end="", flush=True)
    print()
    return now


def main():
    for s in (sys.stdout, sys.stderr):
        s.reconfigure(encoding="utf-8")
    a = argparse.ArgumentParser()
    a.add_argument("--bench")
    a.add_argument("--model", default=str(ROOT / "model" / "compact.bin"))
    a.add_argument("--accept")
    a = a.parse_args()
    bench = Path(a.bench).resolve() if a.bench else exam.build()
    now = measure(bench, Path(a.model).resolve())
    record = HERE / "sets.json"
    old = json.loads(record.read_text(encoding="utf-8")) if record.exists() else None
    if a.accept:
        record.write_text(json.dumps({"version": a.accept, "numbers": now}, indent=1) + "\n", encoding="utf-8")
    if not old:
        return
    better, worse = [], []
    for key, value in old["numbers"].items():
        x = now.get(key)
        if x == value:
            continue
        line = f"| {key} | {value} | {x} |"
        (better if x is not None and (x < value) == LOWER[key.split()[-1]] else worse).append(line)
    print(f"Against {old['version']}: {len(better)} better, {len(worse)} worse, {len(old['numbers']) - len(better) - len(worse)} the same")
    for title, rows in (("Better", better), ("Worse", worse)):
        if rows:
            print(f"\n{title}\n\n| number | {old['version']} | this build |\n|---|---|---|")
            print("\n".join(rows))
    return bool(worse) and not a.accept


if __name__ == "__main__":
    sys.exit(main())
