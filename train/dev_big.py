"""A large second dev set for whole messages: train/data/tests/lines-devbig.jsonl, typed as
messages.py types, from a part of the texts (90-98 % of each) that the judge never learned from."""
import json, os, random, re, sys
sys.path.insert(0, "train")
src = open("train/tests.py", encoding="utf-8").read()
g = {}
exec(src[: src.index('\nboth("ru"')], g)
slip, rnd = g["slip"], g["rnd"]
from messages import EAR, RUS, T, low

valid = {l.strip() for l in open("train/out/big/valid.txt", encoding="utf-8")}
rnd.seed(2024)


def ear(w):
    at = [i for i, c in enumerate(w) if c in EAR]
    if not at:
        return slip(w)[0]
    i = rnd.choice(at)
    return w[:i] + EAR[w[i]] + w[i + 1:]


def typed(w):
    core = re.fullmatch(r"(\W*)(.*?)(\W*)", w)
    x = core[2]
    if not RUS.fullmatch(x) or low(x) not in valid or rnd.random() < 0.98 ** len(x):
        return w
    k = rnd.random()
    y = ear(x) if k < 0.2 else slip(x)[0]
    if k > 0.9 and len(x) > 4:
        y = slip(y)[0]
    return core[1] + y + core[3] if y and y != x else w


def good(l):
    ws = l.split()
    return 4 <= len(ws) <= 30 and sum(bool(re.search("[а-яё]", w.lower())) for w in ws) > 0.8 * len(ws) and "http" not in l


lines = []
for name, want in (("ru_dialogues.jsonl", 9000), ("ru_2ch.txt", 3000), ("ru_pikabu2.jsonl", 3000)):
    path = "train/data/raw/" + name
    size = os.path.getsize(path)
    got = []
    with open(path, "rb") as f:
        while len(got) < want:
            f.seek(rnd.randrange(int(size * 0.91), int(size * 0.975)))
            f.readline()
            for raw in f.read(20000).decode("utf-8", "ignore").splitlines()[:-1]:
                if name.endswith("jsonl"):
                    try:
                        v = json.loads(raw)
                    except ValueError:
                        continue
                    parts = [v[k] for k in ("question", "answer", "itn", "text", "line") if isinstance(v.get(k), str)]
                else:
                    parts = [raw]
                got += [l.strip() for x in parts for l in x.splitlines() if good(l)]
    lines += got[:want]
rnd.shuffle(lines)
with open(T + "lines-devbig.jsonl", "w", encoding="utf-8") as f:
    for l in lines:
        f.write(json.dumps([[typed(w), w] for w in l.split()], ensure_ascii=False) + "\n")
print(len(lines), "lines")
