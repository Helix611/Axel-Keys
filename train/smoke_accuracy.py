"""Run the same small, original fixture against one or two native bench/model pairs."""

import argparse
import csv
import json
import os
from pathlib import Path
import subprocess
import tempfile


FIXTURE = Path(__file__).with_suffix(".tsv")
# bench has environment-driven tuning knobs; avoid inherited tuning and personalization.
RULE_ENV = set(
    "LM REACH VALID NAME MARGIN SPLIT LAYOUT TSYA MISS UNKP HEAT VFLOOR RARE ENDING "
    "HABIT EASE LONG RAREW NONW FAR COSTS SOUND DOUBLE AGAIN EAR FIRST BOLD TROLL LAYER".split()
)


def fixture():
    with FIXTURE.open(encoding="utf-8", newline="") as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    ids = set()
    for row in rows:
        case = row["id"]
        typed, truth = row["typed"], row["truth"]
        task, kind = row["task"], row["slice"]
        if case in ids or not typed or any(c.isspace() for c in typed):
            raise ValueError(f"duplicate or invalid case: {case}")
        ids.add(case)
        if task == "complete" and kind == "completion" and truth.startswith(typed) and truth != typed:
            continue
        if task == "fix" and kind in ("typo", "clean", "literal") and (typed != truth) == (kind == "typo"):
            continue
        raise ValueError(f"invalid expectation: {case}")
    return rows


def score(rows, outputs):
    typo = [r for r in rows if r["slice"] == "typo"]
    clean = [r for r in rows if r["slice"] == "clean"]
    literal = [r for r in rows if r["slice"] == "literal"]
    comp = [r for r in rows if r["task"] == "complete"]
    repaired = sum(outputs[r["id"]] == r["truth"] for r in typo)
    missed = sum(outputs[r["id"]] == r["typed"] for r in typo)
    wrong = len(typo) - repaired - missed
    spoiled = sum(outputs[r["id"]] != r["typed"] for r in clean)
    changed_literal = sum(outputs[r["id"]] != r["typed"] for r in literal)
    shown = sum(outputs[r["id"]] is not None for r in comp)
    matched = sum(
        (rest := outputs[r["id"]]) is not None and r["truth"].startswith(r["typed"] + rest)
        for r in comp
    )
    return dict(
        typos=len(typo), repaired=repaired, missed=missed, wrong_replacement=wrong,
        clean=len(clean), spoiled_clean=spoiled, literals=len(literal),
        changed_literal=changed_literal, completions=len(comp), shown=shown, matched=matched,
    )


def run(label, bench, model, layer, rows):
    bench, model = Path(bench).resolve(), Path(model).resolve()
    env = {k: v for k, v in os.environ.items() if k not in RULE_ENV}
    if layer is not None:
        env["LAYER"] = str(Path(layer).resolve())
    with tempfile.TemporaryDirectory() as directory:
        inp, out = Path(directory) / "in.jsonl", Path(directory) / "out.jsonl"
        items = [{**r, "context": r["before"] + (" " if r["before"] else "") + r["typed"]} for r in rows]
        inp.write_text("".join(json.dumps(i, ensure_ascii=False) + "\n" for i in items), encoding="utf-8")
        subprocess.run([str(bench), "items", str(model), str(inp), str(out)], env=env, check=True)
        records = [json.loads(line) for line in out.read_text(encoding="utf-8").splitlines()]
    outputs = {}
    for row, rec in zip(rows, records, strict=True):
        result = rec["output"]
        if rec["id"] != row["id"] or rec["task"] != row["task"]:
            raise ValueError(f"result mismatch for {row['id']}")
        if row["task"] == "fix" and not isinstance(result, str):
            raise ValueError(f"unexpected correction result for {row['id']}")
        if row["task"] == "complete" and result is not None and (not isinstance(result, str) or not result):
            raise ValueError(f"unexpected completion result for {row['id']}")
        outputs[row["id"]] = result
    subsets = {lang: [r for r in rows if r["lang"] == lang] for lang in ("ru", "en", "shared")}
    report = {
        "label": label, "model_bytes": model.stat().st_size,
        "layer_bytes": Path(layer).stat().st_size if layer is not None else 0,
        "all": score(rows, outputs), **{k: score(v, outputs) for k, v in subsets.items()},
        "spoiled_or_changed_literals": [
            {"id": r["id"], "output": outputs[r["id"]]} for r in rows
            if r["slice"] in ("clean", "literal") and outputs[r["id"]] != r["typed"]
        ],
    }
    return report


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--bench")
    p.add_argument("--model")
    p.add_argument("--layer")
    p.add_argument("--candidate-bench")
    p.add_argument("--candidate-model")
    p.add_argument("--candidate-layer")
    p.add_argument("--check-fixture", action="store_true")
    args = p.parse_args()
    rows = fixture()
    if args.check_fixture:
        print(f"{len(rows)} smoke cases validated")
        return 0
    if not args.bench or not args.model:
        p.error("--bench and --model are required unless --check-fixture is set")
    if not args.candidate_model and (args.candidate_bench or args.candidate_layer):
        p.error("--candidate-bench and --candidate-layer require --candidate-model")
    reports = [run("baseline" if args.candidate_model else "model", args.bench, args.model, args.layer, rows)]
    if args.candidate_model:
        reports.append(run(
            "candidate", args.candidate_bench or args.bench, args.candidate_model, args.candidate_layer, rows,
        ))
    print(json.dumps(reports, indent=2, ensure_ascii=False))
    return 1 if any(r["all"]["changed_literal"] for r in reports) else 0


if __name__ == "__main__":
    raise SystemExit(main())
