"""tune.py <model.bin> fix|complete : walk each rule up and down and keep what helps on dev sets.
Worth of a setting for fixes: fixed% - 1.5 wrong% - 1.3 spoiled per 10,000 clean words."""
import json, os, subprocess, sys, tempfile
from score import BENCH, items, load, score
model, what = sys.argv[1:3]
if what == "fix":
    SETS = {"dev-fix-ru": 1, "dev-fix-en": 1, "dev-fix-troll": .7, "dev-fix-rureal": .8}
    KEYS = dict(LM=(.97, .05), REACH=(13.5, 1.2), VALID=(5.8, .8), NAME=(4., 1.), MARGIN=(3.1, .6), SPLIT=(7.5, .8), TSYA=(3.2, .5), COSTS=(0., .4), AGAIN=(1.4, .6), FIRST=(.2, .4), VFLOOR=(-13., 1.5), RARE=(4., 1.5), ENDING=(2., 1.), HABIT=(2.5, .8), SOUND=(6.6, .5), DOUBLE=(5.6, .5))
    worth = lambda r: r["fixed"] - 1.5 * r["wrong"] - 1.3 * r["spoiled"] * (1 if r["soft"] else .4)
else:
    SETS = {"dev-complete-ru": 1, "dev-complete-en": 1, "dev-complete-troll": .7}
    KEYS = dict(HEAT=(1., .08), UNKP=(1., .12), MISS=(2., .4), VALID=(5., .8))
    worth = lambda r: 100 * r["score"]
data = {s: items(s) for s in SETS}
now = {k: v[0] for k, v in KEYS.items()}
for a in sys.argv[3:]:
    k, v = a.split("="); now[k] = float(v)
step = {k: v[1] for k, v in KEYS.items()}
seen = {}
d = tempfile.mkdtemp()


def values(ps):
    """Worth of many settings at once."""
    key = lambda p: tuple(sorted((k, round(v, 4)) for k, v in p.items()))
    ps = [p for p in {key(p): p for p in ps}.values() if key(p) not in seen]
    if not ps: return
    with open(d + "/p", "w") as f: f.write("\n".join(map(json.dumps, ps)))
    tot, parts = [0] * len(ps), [[] for _ in ps]
    for s, w in SETS.items():
        with open(d + "/i", "w", encoding="utf-8") as f: f.write("\n".join(json.dumps(i, ensure_ascii=False) for i in data[s]))
        env = {k: v for k, v in os.environ.items() if k != "TROLL"}
        subprocess.run([BENCH, "multi", model, d + "/i", d + "/o", d + "/p"], check=True, env={**env, **({"TROLL": "1"} if "troll" in s else {})})
        outs = load(d + "/o")
        for n in range(len(ps)):
            r = score(data[s], [o[n] for o in outs]); r["soft"] = "real" not in s
            tot[n] += w * worth(r); parts[n].append(" ".join(str(v) for k, v in r.items() if k != "soft"))
    for p, t, x in zip(ps, tot, parts):
        seen[key(p)] = (t, p, " | ".join(x))


def best():
    return max(seen.values(), key=lambda x: x[0])


values([now])
last = 0
for rnd in range(int(os.environ.get("ROUNDS", 7))):
    values([{**now, k: now[k] + s * step[k]} for k in KEYS for s in (1, -1)])
    # Join the moves that helped one by one.
    b0 = [v[0] for v in seen.values() if v[1] == now][0]
    gain = {}
    for t, p, _ in seen.values():
        ch = [k for k in KEYS if abs(p[k] - now[k]) > 1e-6]
        if len(ch) == 1 and t > b0 + .03 and t > gain.get(ch[0], (0,))[0]: gain[ch[0]] = (t, p[ch[0]])
    good = sorted(gain, key=lambda k: -gain[k][0]); tries = []
    for n in range(2, len(good) + 1): tries.append({**now, **{k: gain[k][1] for k in good[:n]}})
    tries += [{**now, k: now[k] + 2 * (gain[k][1] - now[k])} for k in good[:3]]
    values(tries)
    t, p, txt = best(); print(f"round {rnd}: {b0:.2f} -> {t:.2f} {txt} {({k: round(v, 3) for k, v in p.items()})}", flush=True)
    if t <= b0 + .05:
        step = {k: v / 2 for k, v in step.items()}; last += 1
        if last == 2: break
    now = p
print("BEST", best())
