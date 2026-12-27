"""The one test of correction quality, the same for everybody: `python tests/exam.py`.

It builds the engine of this folder, types every message of exam.tsv word by word, as the program
does, and compares the result with exam.json: the numbers of the last accepted version. Runs on
Windows and on Linux and needs Rust, a C compiler and Python 3.

  python tests/exam.py --show 20       also print 20 messages that came out wrong, of each section
  python tests/exam.py --bench <file> --model <file>    test another build
  python tests/exam.py --accept 1.9.0  write the numbers down as the ones to beat (the author does it)"""
import argparse, collections, difflib, json, os, re, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
ENDINGS = "word endings"
JOBS = max(1, min(8, (os.cpu_count() or 2) // 2))
# Hyphens and the letter ё are the writer's choice, so they do not count.
fold = lambda s: s.lower().replace("ё", "е").replace("’", "'")
CUT = re.compile(r"[^\W_]+(?:['’][^\W_]+)*")


def words(s, wanted=None):
    """The words of a text in small letters. Where `wanted` has a capital, as in a name, a loss of it
    is a mistake; a capital that the program adds is not."""
    raw = CUT.findall(s)
    out = [fold(w) for w in raw]
    big = CUT.findall(wanted) if wanted else []
    if len(big) == len(raw):
        out = [f if w == w.lower() or w == g or fold(g) != fold(w) else g for f, g, w in zip(out, raw, big)]
    return out


def build():
    env = {**os.environ, "CARGO_TARGET_DIR": str(ROOT / "target")}
    subprocess.run(["cargo", "build", "--profile", "tool", "-p", "prep", "--bin", "bench"], cwd=ROOT, env=env, check=True)
    return ROOT / "target" / "tool" / ("bench.exe" if os.name == "nt" else "bench")


def answers(bench, model, mode, items):
    """The engine's answer to every item, in order. The settings are always the built-in ones."""
    keep = ("PATH", "SYSTEMROOT", "TEMP", "TMP", "HOME", "LD_LIBRARY_PATH")
    env = {k: v for k, v in os.environ.items() if k.upper() in keep}
    with tempfile.TemporaryDirectory() as d:
        def one(k):
            a, b = Path(d) / f"{k}.in", Path(d) / f"{k}.out"
            a.write_text("".join(json.dumps(i, ensure_ascii=False) + "\n" for i in items[k::JOBS]), encoding="utf-8")
            subprocess.run([str(bench), mode, str(model), str(a), str(b)], env=env, check=True)
            return b.read_text(encoding="utf-8").split("\n")
        with ThreadPoolExecutor(JOBS) as pool:
            parts = list(pool.map(one, range(JOBS)))
    return [parts[i % JOBS][i // JOBS] for i in range(len(items))]


def spoiled(typed, wanted, got):
    """How many words that were typed right are not in the result any more."""
    kept = lambda a, b: {i for m in difflib.SequenceMatcher(None, a, b, autojunk=False).get_matching_blocks() for i in range(m.a, m.a + m.size)}
    return len(kept(wanted, typed) - kept(wanted, got))


def score(n):
    """One number out of 100. A message that came out right gives a point, a slip left alone gives
    nothing, a slip turned into another mistake takes a point, a right word spoiled takes five."""
    return round(100 * (n["right"] - n["wrong changes"] - 5 * n["spoiled words"]) / n["tasks"], 2)


def run(bench, model, show):
    rows = [l.split("\t") for l in (HERE / "exam.tsv").read_text(encoding="utf-8").splitlines()]
    typing = [r for r in rows if r[0] != ENDINGS]
    ends = [r for r in rows if r[0] == ENDINGS]
    out = answers(bench, model, "lines", [[[w, w] for w in t.split(" ")] for _, t, _ in typing])
    total, right, bad = collections.Counter(), collections.Counter(), collections.defaultdict(list)
    harm = wrong = 0
    for (section, typed, wanted), got in zip(typing, out):
        got = got.strip()
        done = words(got, wanted)
        if section == "commas":
            same = " ".join(re.findall(r"\w+|,", fold(got))) == " ".join(re.findall(r"\w+|,", fold(wanted)))
        else:
            same = done == words(wanted)
        total[section] += 1
        right[section] += same
        harm += (h := spoiled(words(typed), words(wanted), done))
        wrong += not same and not h and done != words(typed)
        if not same:
            bad[section].append((typed, got, wanted))
    asked = [{"id": str(i), "task": "complete", "context": t, "truth": "", "typed": ""} for i, (_, t, _) in enumerate(ends)]
    for (section, typed, wanted), l in zip(ends, answers(bench, model, "items", asked)):
        rest = json.loads(l)["output"]
        ok = bool(rest) and fold(wanted).startswith(fold(typed + rest))
        total[section] += 1
        right[section] += ok
        wrong += bool(rest) and not ok
        if not ok and rest:
            bad[section].append((typed, typed + rest, wanted))
    for s in bad if show else ():
        print(f"\n{s}")
        for typed, got, wanted in bad[s][:show]:
            print(f"  typed  {typed}\n  got    {got}\n  wanted {wanted}\n")
    now = {
        "sections": {s: [right[s], total[s]] for s in total},
        "tasks": sum(total.values()),
        "right": sum(right.values()),
        "wrong changes": wrong,
        "spoiled words": harm,
    }
    return {"score": score(now), **now}


def main():
    for s in (sys.stdout, sys.stderr):
        s.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--bench")
    p.add_argument("--model", default=str(ROOT / "model" / "compact.bin"))
    p.add_argument("--show", type=int, default=0)
    p.add_argument("--accept", metavar="VERSION")
    a = p.parse_args()
    now = run(Path(a.bench).resolve() if a.bench else build(), Path(a.model).resolve(), a.show)
    saved = HERE / "exam.json"
    if a.accept:
        saved.write_text(json.dumps({"version": a.accept, **now}, indent=1) + "\n", encoding="utf-8", newline="\n")
    old = json.loads(saved.read_text(encoding="utf-8"))
    print(f"\n| Axel Keys exam | {old['version']} | this build | |\n|---|---|---|---|")
    line = lambda n, x, y, d: print(f"| {n} | {x} | {y} | {'=' if not d else f'{d:+}'} |")
    for s, (r, n) in now["sections"].items():
        was = old["sections"][s][0]
        line(s, f"{was} / {n}", f"{r} / {n}", r - was)
    line("all right", f"{old['right']} / {now['tasks']}", f"{now['right']} / {now['tasks']}", now["right"] - old["right"])
    for k in ("wrong changes", "spoiled words"):
        line(f"{k} (fewer is better)", old[k], now[k], now[k] - old[k])
    line("**SCORE out of 100**", f"**{old['score']}**", f"**{now['score']}**", round(now["score"] - old["score"], 2))
    worse = now["score"] < old["score"]
    print(f"\n{'WORSE' if worse else 'OK, not worse'} than {old['version']}")
    return worse


if __name__ == "__main__":
    sys.exit(main())
