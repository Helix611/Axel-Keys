"""score.py <model.bin> <sets,comma> [KEY=VALUE ...]: run the engine on test sets and score it.
Completion: right = length-1, wrong = -2, silence = 0, averaged. Fix: share fixed, share turned
into another wrong word, spoiled clean words per 10,000."""
import collections, json, os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
T, P = "train/data/tests/", "train/data/orig/eval/"
BENCH = os.path.abspath(os.environ.get("BENCH", "target/b2/tool/bench.exe"))
ORIG = {"chat": "complete-oasst2", "commits": "complete-commits", "fixchat": "fix-oasst2", "fixcommits": "fix-commits", "fixreal": "fix-real"}
pool = ThreadPoolExecutor(int(os.environ.get("JOBS", 8)))


def load(p): return [json.loads(l) for l in open(p, encoding="utf-8")]


def items(s):
    if s in ORIG: return [i for k in (1, 2, 3) for i in load(P + f"data/{ORIG[s]}-seed{k}.jsonl")]
    return load(T + s + ".jsonl")


def run(model, its, env):
    """Answers in order; the work is cut into pieces that run at the same time."""
    n = max(1, min(8, len(its) // 300)); d = tempfile.mkdtemp()
    def one(k):
        a, b = f"{d}/{k}.in", f"{d}/{k}.out"
        with open(a, "w", encoding="utf-8") as f:
            for i in its[k::n]: f.write(json.dumps(i, ensure_ascii=False) + "\n")
        subprocess.run([BENCH, "items", model, a, b], check=True, env={**os.environ, **env})
        return [r["output"] for r in load(b)]
    out = [None] * len(its)
    for k, r in enumerate(pool.map(one, range(n))): out[k::n] = r
    return out


def score(its, out):
    if its[0]["task"] == "complete":
        s = shown = right = 0
        for i, o in zip(its, out):
            if o:
                ok = i["truth"].startswith(o); shown += 1; right += ok; s += len(o) - 1 if ok else -2
        return dict(score=round(s / len(its), 3), shown=round(shown / len(its), 3), right=round(right / max(shown, 1), 3))
    c = collections.Counter()
    for i, o in zip(its, out):
        o = i["typed"] if o is None else o
        # `кого нибудь` -> `кого-нибудь` is right writing, though the set was typed without the hyphen.
        head, dash, tail = o.rpartition("-")
        if dash and tail.lower() == i["truth"].lower() and tail.lower() in ("то", "нибудь", "либо", "таки", "ка"):
            o = i["truth"]
        if i["typed"] == i["truth"]: c["clean"] += 1; c["spoiled"] += o != i["typed"]
        else: c["slip"] += 1; c["fixed"] += o == i["truth"]; c["wrong"] += o not in (i["truth"], i["typed"])
    return dict(fixed=round(100 * c["fixed"] / max(c["slip"], 1), 1), wrong=round(100 * c["wrong"] / max(c["slip"], 1), 1), spoiled=round(1e4 * c["spoiled"] / max(c["clean"], 1), 1))


if __name__ == "__main__":
    env = dict(a.split("=", 1) for a in sys.argv[3:])
    for s in sys.argv[2].split(","):
        its = items(s); e = {**env, "TROLL": "1"} if "troll" in s and "PLAIN" not in env else env
        out = run(sys.argv[1], its, e); print(f"{s:20}", score(its, out), flush=True)
        if "SHOW" in env:
            k = 0
            for i, o in zip(its, out):
                bad = (o or i["typed"]) != i["truth"] if i["task"] == "fix" else bool(o) and not i["truth"].startswith(o)
                if bad and (env["SHOW"] == "all" or (env["SHOW"] == "spoil") == (i["typed"] == i["truth"]) or i["task"] == "complete"):
                    print("   ", i["context"][-60:], "|", i["truth"][:25], "->", o); k += 1
                    if k > int(env.get("N", 40)): break
