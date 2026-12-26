"""strict.py <model> [KEY=value ...]: every dev number of a version next to 1.5.2's, and whether it is
better (+), the same (=) or worse (-). A release needs no minus. Settings go to bench by environment."""
import os, re, subprocess, sys

# 1.5.2: its own bench, model, heads and rules (BENCH=target/v152-build/tool/bench.exe strict.py
# train/out/compact-1.5.2.bin), measured on 23.12.2026 with these scripts and sets.
OLD = {
    "lines left": 8.54, "lines fixed": 91.6, "lines wrong": 2.4, "lines spoiled": 0.47,
    "ru fixed": 82.3, "ru wrong": 1.4, "troll fixed": 76.5, "troll wrong": 2.6, "en fixed": 75.5, "en wrong": 3.3,
    "two fixed": 79.2, "two wrong": 5.8, "rureal fixed": 39.8, "rureal wrong": 4.6, "rureal spoiled": 0.0,
    "complete-ru": 0.552, "complete-en": 0.439,
}
LOWER = ("left", "wrong", "spoiled")
model = sys.argv[1]
env = {"JOBS": "4", "BENCH": "target/tool/bench.exe", **os.environ, "PYTHONUTF8": "1"}
for a in sys.argv[2:]:
    k, v = a.split("="); env[k] = v
now = {}
out = subprocess.run([sys.executable, "train/messages.py", "score", env["BENCH"], model, "lines-dev+pure"],
                     env=env, capture_output=True, text=True, encoding="utf-8").stdout
m = re.search(r"left ([\d.]+) \| fixed ([\d.]+) %, wrong ([\d.]+) %, spoiled ([\d.]+)", out)
now.update(zip(("lines left", "lines fixed", "lines wrong", "lines spoiled"), map(float, m.groups())))
sets = "dev-fix-ru,dev-fix-troll,dev-fix-en,dev-fix-two,dev-fix-rureal,dev-complete-ru,dev-complete-en"
out = subprocess.run([sys.executable, "train/score.py", model, sets], env=env, capture_output=True, text=True, encoding="utf-8").stdout
for l in out.splitlines():
    m = re.match(r"dev-(fix|complete)-(\w+)\s+(\{.*\})", l)
    if not m: continue
    r = eval(m.group(3))
    if m.group(1) == "complete":
        now[f"complete-{m.group(2)}"] = r["score"]
    else:
        for k in ("fixed", "wrong", "spoiled"):
            if f"{m.group(2)} {k}" in OLD: now[f"{m.group(2)} {k}"] = r[k]
bad = 0
for k, v in OLD.items():
    x = now.get(k)
    s = "?" if x is None else "=" if x == v else "+" if (x < v) == k.endswith(LOWER) else "-"
    bad += s in "-?"
    print(f"{k:16} {v:7} {x!s:7} {s}")
print("settings", " ".join(sys.argv[2:]) or "default", "| worse:", bad, flush=True)
