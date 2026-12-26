"""Train a listwise correction head on public Russian dialogs and dev cases, never test-*."""
import argparse
import json
import os
import random
import re
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

OUT = Path("train/out/rank")
OUT.mkdir(exist_ok=True)
FOLD = lambda s: s.lower().replace("ё", "е")


def dialogs(count):
    rnd = random.Random(143)
    rows = ["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю"]
    xy = {c: (x+y*.35, y) for y, row in enumerate(rows) for x, c in enumerate(row)}
    near = {c: [b for b,(u,v) in xy.items() if c != b and abs(x-u)<1.1 and abs(y-v)<=1]
            for c,(x,y) in xy.items()}
    pairs = ["оа","ие","ыя","еи","бп","дт","вф","гк","шщ","зс","ыи","оа","ия","ьъ"]

    def slip(w):
        i = rnd.randrange(len(w))
        c = w[i]
        k = rnd.random()
        if k < .23:
            replace = rnd.choice([p.replace(c,"") for p in pairs if c in p] or near[c])
        elif k < .5:
            replace = rnd.choice(near[c])
        elif k < .7:
            replace = ""
        elif k < .86 and i + 1 < len(w):
            return w[:i] + w[i+1] + c + w[i+2:]
        else:
            replace = c + rnd.choice(near[c]+[c,c])
        return w[:i] + replace + w[i+1:]

    known = {s.split("\t")[0] for s in Path("train/out/big/vocab.tsv").read_text(encoding="utf8").splitlines()}
    seen = set()
    with open("train/data/raw/ru_dialogues.jsonl", encoding="utf8") as f:
        for i, line in enumerate(f):
            if i > 300000:
                break
            v = json.loads(line)
            words = (v[rnd.choice(["question", "answer"])] or "").split()
            ok = [j for j,w in enumerate(words) if re.fullmatch("[а-я]{3,16}", w) and w in known]
            if not ok:
                continue
            j = rnd.choice(ok)
            w = words[j]
            typed = w
            for _ in range(rnd.choice([1,1,2,2,2,3]) if len(w) > 4 else rnd.choice([1,1,2])):
                typed = slip(typed)
            ctx = " ".join(words[max(0,j-9):j] + [typed])
            if typed != w and len(typed) >= 2 and ctx not in seen:
                yield dict(typed=typed, truth=w, context=ctx, id=i)
                seen.add(ctx)
                if len(seen) == count:
                    break


def extract(args):
    cases = []
    # Real slips of people (RUSpellRU and MultidomainGold train parts) next to the made-up ones.
    names = ("dev-fix-ru", "dev-fix-two", "dev-fix-three", "dev-fix-twotroll", "dev-fix-long", "dev-fix-odd",
             "dev-fix-slang", "dev-fix-rureal")
    names += ("train-fix-realtrain",) if os.environ.get("REAL", "1") == "1" else ()
    for name in names:
        real = name.endswith(("rureal", "realtrain"))
        for line in Path(f"train/data/tests/{name}.jsonl").read_text(encoding="utf8").splitlines():
            v = json.loads(line)
            if not real or v["typed"] != v["truth"]:
                cases.append(v)
    cases.extend(dialogs(18000))
    print("Inputs", len(cases), flush=True)
    random.Random(21).shuffle(cases)

    def one(i):
        rows = cases[i:i+500]
        with tempfile.TemporaryDirectory() as d:
            inp, out = Path(d)/"input", Path(d)/"out"
            inp.write_text("".join(json.dumps(x, ensure_ascii=False)+"\n" for x in rows),encoding="utf8")
            subprocess.run([args.bench, "rank", args.model, inp, out], check=True)
            batch = []
            for row, line in zip(rows, out.read_text(encoding="utf8").splitlines(), strict=True):
                candidates = json.loads(line)["output"]
                if not candidates:
                    continue
                words, features = zip(*candidates)
                truth = FOLD(row["truth"])
                label = words.index(truth)+1 if truth in words else 0
                batch.append(json.dumps([label, features], separators=(",",":"))+"\n")
            return batch

    with ThreadPoolExecutor(args.jobs) as pool, (OUT/"samples.jsonl").open("w") as f:
        n = 0
        for i, batch in enumerate(pool.map(one, range(0, len(cases), 500))):
            n += len(batch)
            f.writelines(batch)
            if i % 5 == 0:
                print(i, n, flush=True)
        print("Groups", n, flush=True)


def train():
    import numpy as np
    import torch
    from torch import nn
    torch.set_num_threads(2)
    torch.manual_seed(83)
    x, y, mask = [], [], []
    with (OUT/"samples.jsonl").open() as f:
        for line in f:
            label, rows = json.loads(line)
            mask.append([False]*len(rows)+[True]*(12-len(rows)))
            x.append(rows + [[0.]*32]*(12-len(rows)))
            y.append(label)
    x, mask, y = torch.tensor(x), torch.tensor(mask), torch.tensor(y)
    print(x.shape, "keep", (y==0).sum().item())
    # Inputs are already scaled in the engine. The identity (leave unchanged) logit is fixed at zero.
    model = nn.Sequential(nn.Linear(32, 32), nn.ReLU(), nn.Linear(32, 16), nn.ReLU(), nn.Linear(16, 1))
    opt = torch.optim.AdamW(model.parameters(), lr=.006, weight_decay=.015)
    end = int(.9*len(x))
    val = torch.arange(end, len(x))

    def logits(i):
        a = model(x[i]).squeeze(-1).masked_fill(mask[i], -1e4)
        return nn.functional.pad(a, (1,0))

    best = float("inf")
    for epoch in range(34):
        if epoch in (18,27):
            opt.param_groups[0]["lr"] *= .33
        for i in torch.randperm(end).split(256):
            loss = nn.functional.cross_entropy(logits(i), y[i])
            opt.zero_grad()
            loss.backward()
            opt.step()
        with torch.no_grad():
            z = logits(val)
            loss = nn.functional.cross_entropy(z, y[val]).item()
            if loss < best:
                best = loss
                prob, choice = z.softmax(1)[:,1:].max(1)
                print(epoch, round(loss,5), "rank1", ((y[val]==choice+1).sum()/(y[val]>0).sum()).item())
                weights = np.concatenate([p.detach().numpy().ravel() for p in model.parameters()])
                assert weights.size == 1601 and np.isfinite(weights).all()
                weights.astype("<f4").tofile(OUT/"rank.bin")
                torch.save((prob, choice+1, y[val], x[val]), OUT/"validation.pt")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bench", default="target/tool/bench.exe")
    parser.add_argument("--model", default="train/out/model.bin")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--reuse", action="store_true")
    args = parser.parse_args()
    if not args.reuse:
        extract(args)
    train()
