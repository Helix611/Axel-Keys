"""sweep.py <model> <settings file> [items per set]: one line of scores for each line of KEY=VALUE settings."""
import json, os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from score import items, score
model, f = sys.argv[1:3]; cap = int(sys.argv[3]) if len(sys.argv) > 3 else 700
BENCH = os.path.abspath(os.environ.get("BENCH", "target/b2/tool/bench.exe"))
SETS = os.environ.get("SETS", "two,twotroll,three,slang,ru,troll,rureal,long").split(",")
ps = [dict((k, float(v)) for k, v in (a.split("=") for a in l.split())) for l in open(f, encoding="utf-8") if l.strip()]
d = tempfile.mkdtemp(); open(d + "/p", "w").write("\n".join(map(json.dumps, ps)))
def one(s):
    its = items(os.environ.get("PART", "dev") + "-fix-" + s)
    if s != "slang": its = its[:cap * (3 if s in ("ru", "rureal") else 1)]
    open(f"{d}/{s}.i", "w", encoding="utf-8").write("\n".join(json.dumps(i, ensure_ascii=False) for i in its))
    subprocess.run([BENCH, "multi", model, f"{d}/{s}.i", f"{d}/{s}.o", d + "/p"], check=True, env={**os.environ, **({"TROLL": "1"} if "troll" in s else {})})
    outs = [json.loads(l) for l in open(f"{d}/{s}.o", encoding="utf-8")]
    return [score(its, [o[n] for o in outs]) for n in range(len(ps))]
res = list(ThreadPoolExecutor(len(SETS)).map(one, SETS))
print("  ".join(f"{s:>15}" for s in SETS), "  fixed/wrong/spoiled")
for n, p in enumerate(ps):
    print("  ".join(f"{r[n]['fixed']:5}/{r[n]['wrong']:4}/{r[n]['spoiled']:4.0f}" for r in res), " ", " ".join(f"{k}={v:g}" for k, v in p.items()), flush=True)
