"""Train the judge that decides about the previous word once the next one is known.
Rows come from `messages.py looks`: row 0 is what stands on screen, the rest are other readings."""
import json, sys
import numpy as np, torch
import torch.nn.functional as F

SRC, OUT = "train/out/rank/looks.jsonl", "crates/engine/src/look.bin"
K, FEATURES = 9, 24


def load():
    """Words of the original text that no dictionary has are mostly slips of its writer: useless as truth."""
    valid = {l.strip() for p in ("big/valid", "valid") for l in open(f"train/out/{p}.txt", encoding="utf-8")}
    xs, ys, base = [], [], []
    for line in open(SRC, encoding="utf-8"):
        d = json.loads(line)
        rows = d["rows"][:K]
        words = [r[0] for r in rows]
        meant = d["meant"].lower().replace("ё", "е")
        if not all(p in valid for p in meant.split("-")):
            # Unless many people write it so (feature 10 is how often it was seen): then it is slang.
            typed = d["typed"].lower().replace("ё", "е")
            if typed != meant or rows[0][1][10] * 8 < 8.5:
                continue
        x = np.zeros((K, FEATURES + 1), np.float32)
        for i, r in enumerate(rows):
            x[i, :FEATURES], x[i, FEATURES] = r[1], 1
        xs.append(x)
        # A wrong word is not worth trading for another wrong one.
        ys.append(words.index(meant) if meant in words else 0)
        base.append(words[0] == meant)
    return np.stack(xs), np.array(ys), np.array(base)


class Judge(torch.nn.Module):
    def __init__(self):
        super().__init__()
        self.a, self.b, self.c = torch.nn.Linear(FEATURES, 32), torch.nn.Linear(32, 16), torch.nn.Linear(16, 1)

    def forward(self, x):
        s = self.c(F.relu(self.b(F.relu(self.a(x[..., :FEATURES]))))).squeeze(-1)
        return s.masked_fill(x[..., FEATURES] == 0, -1e9)


def main():
    x, y, right = load()
    print(f"{len(y)} doubts, change needed {np.mean(y > 0):.3f}, screen right {right.mean():.3f}")
    dev = "cuda" if torch.cuda.is_available() else "cpu"
    # The tail of the file comes from other messages than the head.
    cut = int(len(y) * 0.93)
    tx, ty = torch.tensor(x, device=dev), torch.tensor(y, device=dev)
    torch.manual_seed(1)
    net = Judge().to(dev)
    steps, size = int(sys.argv[1]) if len(sys.argv) > 1 else 12000, 1024
    opt = torch.optim.AdamW(net.parameters(), 4e-3, weight_decay=1e-3)
    plan = torch.optim.lr_scheduler.OneCycleLR(opt, 6e-3, total_steps=steps)
    for step in range(steps):
        i = torch.randint(0, cut, (size,), device=dev)
        loss = F.cross_entropy(net(tx[i]), ty[i])
        opt.zero_grad(); loss.backward(); opt.step(); plan.step()
        if step % 3000 == 2999:
            with torch.no_grad():
                print(step + 1, f"train {loss.item():.4f} held out {F.cross_entropy(net(tx[cut:]), ty[cut:]).item():.4f}")
    with torch.no_grad():
        p = net(tx[cut:]).softmax(-1).cpu().numpy()
    y, right = y[cut:], right[cut:]
    best = p.argmax(1)
    print("threshold  mended of wrong  spoiled of right  per 1000 doubts: +good -bad")
    for t in (.4, .5, .6, .7, .8, .9, .95):
        go = (best > 0) & (p.max(1) > t)
        good, bad = (go & (best == y)).sum(), (go & right).sum()
        print(f"{t:.2f}  {good / max((~right).sum(), 1):.3f}  {bad / right.sum():.4f}  +{1000 * good / len(y):.1f} -{1000 * bad / len(y):.1f}")
    with open(OUT, "wb") as f:
        for l in (net.a, net.b, net.c):
            for w in (l.weight, l.bias):
                f.write(w.detach().cpu().numpy().astype("<f4").tobytes())


main()
