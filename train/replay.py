"""Compare native builds on identical typing streams, with CPU time on Windows."""
import argparse
import ctypes as ct
import json
import os
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from smoke_accuracy import RULE_ENV


def items(lines, mode):
    for line in lines:
        before = ""
        for w in line.split():
            if mode == "typing":
                for end in range(len(w)+1):
                    yield {"task": "complete", "context": before + w[:end]}
            yield {"task": "fix", "typed": w, "context": before + w + " "}
            before += w + " "


def measure(bench, model, source, target, count, bold):
    env = {k:v for k,v in os.environ.items() if k not in RULE_ENV}
    env["BOLD"] = str(bold)
    start = time.perf_counter()
    with subprocess.Popen([bench, "items", model, source, target], env=env) as p:
        if p.wait():
            raise SystemExit("Benchmark process failed")
        elapsed = time.perf_counter()-start
        cpu = 0.
        if os.name == "nt":
            times = [ct.c_uint64() for _ in range(4)]
            ok = ct.windll.kernel32.GetProcessTimes(ct.c_void_p(int(p._handle)), *(ct.byref(t) for t in times))
            if not ok:
                raise ct.WinError()
            cpu = (times[2].value + times[3].value) / 1e7
    assert sum(1 for _ in target.open(encoding="utf8")) == count
    return elapsed, cpu


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("old")
    cli.add_argument("old_model")
    cli.add_argument("new")
    cli.add_argument("new_model")
    cli.add_argument("--rounds", type=int, default=3)
    cli.add_argument("--bold", type=float, default=.25)
    args = cli.parse_args()
    # Unique source sentences. Every version sees the same prefix even after a different prediction.
    rows = [json.loads(s) for s in Path("train/data/tests/test-fix-ru.jsonl").read_text(encoding="utf8").splitlines()]
    lines = list(dict.fromkeys(r["context"].strip() for r in rows if 6 <= len(r["context"].split()) <= 14))
    builds = [(args.old, args.old_model), (args.new, args.new_model)]
    with tempfile.TemporaryDirectory() as tmp:
        src, out = Path(tmp)/"inputs", Path(tmp)/"answers"
        for mode, size in [("fix", 160), ("typing", 55)]:
            batch = [{**v, "id": i} for i,v in enumerate(items(lines[:size],mode))]
            src.write_text("".join(json.dumps(v, ensure_ascii=False)+"\n" for v in batch),encoding="utf8")
            results = [[], []]
            for i in range(args.rounds):
                for j in (i%2, 1-i%2):
                    results[j].append(measure(*builds[j],src,out,len(batch),args.bold))
            med = [[round(statistics.median(t),4) for t in zip(*r)] for r in results]
            print(json.dumps(dict(mode=mode, bold=args.bold, calls=len(batch), rounds=args.rounds,
                                  units=["wall_seconds","cpu_seconds"], old=med[0], new=med[1],
                                  ratios=[round(a/b,3) if b else None for a,b in zip(*med)])),flush=True)


if __name__ == "__main__":
    main()
