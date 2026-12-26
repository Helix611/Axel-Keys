"""The chooser: a tiny network over the numbers the engine has about each reading of a word (the word
model, the price of the slips, how often the words stand together) that says which reading stands.
  chooser.py train <out.bin> <ex.jsonl ...>   (dumps of `bench judge`)
  chooser.py score <chooser.bin> <full dump> <lines set> <engine out>   errors left on dev messages"""
import json, re, sys
import numpy as np
import torch, torch.nn as nn, torch.nn.functional as F

sys.path.insert(0, "train")
from messages import words, errors

FEATURES, CHOICES = 32, 12
CORE = re.compile(r"(\W*)(.*?)(\W*)$", re.S)
SIZES = [2 * FEATURES, 32, 1]
fold = lambda s: s.lower().replace("ё", "е")


def trim(w):
    return fold(re.sub(r"^[\W_]+|[\W_]+$", "", w))


def records(dump, lines, out):
    """The records of a dump made with CLEAN=1, each with its place and the word the whole engine
    left there, which is one more number of every reading: "this stands there now"."""
    it = iter(open(dump, encoding="utf-8"))
    r = json.loads(next(it))
    for n, (l, o) in enumerate(zip(open(lines, encoding="utf-8"), open(out, encoding="utf-8"))):
        p, o = json.loads(l), o.split()
        before = ""
        for i, (typed, y) in enumerate(p):
            if r and r["l"] == before and fold(r["t"]) == trim(typed) and r["y"] == trim(y):
                r["line"], r["pos"] = n, i
                r["now"] = trim(o[i]) if len(o) == len(p) else None
                # What stands there now, as the program will tell it: the flags of the rules' own
                # choice (10) and of there being one (31) are set from it.
                if r["now"] is not None and r["now"] in [fold(c) for c in r["c"]]:
                    changed = float(r["now"] != fold(r["c"][0]))
                    for c, x in zip(r["c"], r["x"]):
                        x[10], x[31] = float(fold(c) == r["now"]), changed
                for x in r["x"]:
                    del x[FEATURES:]
                yield r
                s = next(it, None)
                r = json.loads(s) if s else None
            before += y + " "
    assert r is None, ("unmatched", r["l"], r["t"])


def load(files):
    """files: triples of dump, lines, engine output."""
    X, N, Y = [], [], []
    for path, lines, out in zip(files[::3], files[1::3], files[2::3]):
        for v in records(path, lines, out):
            c, x, y = v["c"], v["x"], v["y"]
            label = c.index(y) if y in c else 0
            if label >= CHOICES:
                c, x = c[: CHOICES - 1] + [c[label]], x[: CHOICES - 1] + [x[label]]
                label = CHOICES - 1
            x = x[:CHOICES]
            a = np.zeros((CHOICES, FEATURES), np.float16)
            a[: len(x)] = x
            X.append(a), N.append(len(x)), Y.append(label)
        print(path, len(Y), flush=True)
    return torch.from_numpy(np.stack(X)), torch.tensor(N), torch.tensor(Y)


def net():
    layers = []
    for a, b in zip(SIZES, SIZES[1:]):
        layers += [nn.Linear(a, b), nn.ReLU()]
    return nn.Sequential(*layers[:-1])


def forward(model, x, n):
    """x: (B, CHOICES, FEATURES); the same numbers also against the best reading of the word."""
    have = torch.arange(CHOICES, device=x.device)[None] < n[:, None]
    top = x.masked_fill(~have[..., None], -1e4).amax(1, keepdim=True)
    s = model(torch.cat([x, x - top], 2)).squeeze(-1)
    return s.masked_fill(~have, -1e4)


def train(out, files):
    X, N, Y = load(files)
    dev = "cuda"
    X, N, Y = X.float().to(dev), N.to(dev), Y.to(dev)
    torch.manual_seed(3)
    model = net().to(dev)
    opt = torch.optim.AdamW(model.parameters(), lr=3e-3, weight_decay=0.01)
    epochs, B = 12, 4096
    sched = torch.optim.lr_scheduler.CosineAnnealingLR(opt, epochs * (len(Y) // B))
    for epoch in range(epochs):
        total = 0.0
        order = torch.randperm(len(Y), device=dev)
        for i in order[: len(Y) // B * B].split(B):
            loss = F.cross_entropy(forward(model, X[i], N[i]), Y[i])
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
            sched.step()
            total += loss.item()
        print(epoch, round(total / (len(Y) // B), 4), flush=True)
    w = np.concatenate([p.detach().cpu().numpy().ravel() for p in model.parameters()])
    w.astype("<f4").tofile(out)
    print("numbers", w.size)


def read(path):
    w = torch.from_numpy(np.fromfile(path, "<f4").copy())
    model, at = net(), 0
    with torch.no_grad():
        for p in model.parameters():
            p.copy_(w[at: at + p.numel()].view_as(p))
            at += p.numel()
    return model


def score(path, dump, name, engine_out):
    model = read(path)
    lines = f"train/data/tests/{name}.jsonl"
    rows = [json.loads(l) for l in open(lines, encoding="utf-8")]
    eng = [l.split() for l in open(engine_out, encoding="utf-8").read().splitlines()]
    truth = [words(w for _, w in p) for p in rows]
    recs = list(records(dump, lines, engine_out))
    core = CORE

    def left(changes):
        total = 0
        for n in range(len(rows)):
            o = list(eng[n])
            if len(o) == len(rows[n]):
                for i, w in changes.get(n, {}).items():
                    m = core.match(o[i])
                    o[i] = m[1] + w + m[3]
            total += errors(words(o), truth[n])
        return total

    x = torch.zeros(len(recs), CHOICES, FEATURES)
    for k, r in enumerate(recs):
        a = torch.tensor(r["x"][:CHOICES])
        x[k, : len(a)] = a
    n = torch.tensor([min(len(r["c"]), CHOICES) for r in recs])
    with torch.no_grad():
        s = forward(model, x, n)
    best = s.argmax(1).tolist()
    print("engine", left({}))
    for tau in (0, 0.5, 1, 2, 3, 4):
        changes = {}
        for k, r in enumerate(recs):
            c = [fold(w) for w in r["c"][:CHOICES]]
            o = eng[r["line"]]
            if len(o) != len(rows[r["line"]]):
                continue
            now = trim(o[r["pos"]])
            if now in c and c[best[k]] != now and s[k, best[k]] - s[k, c.index(now)] > tau:
                changes.setdefault(r["line"], {})[r["pos"]] = r["c"][best[k]]
        print("over the engine, margin", tau, "left", left(changes), flush=True)


if __name__ == "__main__":
    if sys.argv[1] == "train":
        train(sys.argv[2], sys.argv[3:])
    else:
        score(*sys.argv[2:6])
