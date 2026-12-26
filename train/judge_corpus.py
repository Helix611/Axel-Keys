"""Typed messages for training the judge: train/data/judge/corpus-K.jsonl, lines of [[typed, meant], ...].
Only the first 90 % of each text is read, so nothing comes near the tails that dev and test are cut
from. Most slips are made up the way fingers and ears err; a share is taken from the open pairs of
real mistakes (train/data/raw/pairs/all.tsv, which holds no test data).
  judge_corpus.py <lines> <pieces>"""
import collections, json, os, random, re, sys

R, OUT = "train/data/raw/", "train/data/judge/"
os.makedirs(OUT, exist_ok=True)
rnd = random.Random(1717)
low = lambda w: w.lower().replace("ё", "е")
RUS = re.compile("[А-Яа-яЁё]+(?:-[А-Яа-яЁё]+)*")
CORE = re.compile(r"(\W*)(.*?)(\W*)", re.S)
ROWS = ["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю"]
NEAR = {}
_at = {c: (x + y * 0.35, y) for y, r in enumerate(ROWS) for x, c in enumerate(r)}
for c, (x, y) in _at.items():
    NEAR[c] = [d for d, (u, v) in _at.items() if d != c and abs(u - x) < 1.2 and abs(v - y) < 1.1]
EAR = {"о": "а", "а": "о", "е": "и", "и": "еы", "я": "еи", "ы": "и", "з": "с", "с": "з", "д": "т", "т": "д", "г": "кв", "к": "г", "б": "п", "п": "б", "в": "фг", "ф": "в", "ж": "ш", "ш": "жщ", "щ": "ш", "э": "е", "ю": "у", "ё": "ео"}
# The mistakes of people who do not know the spelling, on top of those of the fingers.
RULES = [("тся", "ться"), ("ться", "тся"), ("нн", "н"), ("н", "нн"), ("жи", "жы"), ("ши", "шы"), ("ть", "т"), ("ого", "ова"), ("его", "ево"),
         ("что", "што"), ("сч", "щ"), ("зд", "зз"), ("стн", "сн"), ("ь", ""), ("ъ", "ь"), ("чн", "шн"), ("вств", "ств")]


def one(w):
    k = rnd.random()
    i = rnd.randrange(len(w))
    c = w[i]
    if k < 0.34:
        return w[:i] + rnd.choice(NEAR.get(c) or "о") + w[i + 1:]
    if k < 0.54:
        return w[:i] + w[i + 1:]
    if k < 0.70:
        return w[: i + 1] + rnd.choice((NEAR.get(c) or ["о"]) + [c, c]) + w[i + 1:]
    if k < 0.82:
        if len(w) < 2:
            return w
        i = rnd.randrange(len(w) - 1)
        return w[:i] + w[i + 1] + w[i] + w[i + 2:]
    if k < 0.93:
        at = [i for i, c in enumerate(w) if c in EAR]
        if at:
            i = rnd.choice(at)
            return w[:i] + rnd.choice(EAR[w[i]]) + w[i + 1:]
        return w
    fit = [(a, b) for a, b in RULES if a in w]
    if fit:
        a, b = rnd.choice(fit)
        return w.replace(a, b, 1)
    return w


def slip(w):
    y = one(w)
    if len(w) > 4 and rnd.random() < 0.14:
        y = one(y or w)
    if len(w) > 7 and rnd.random() < 0.08:
        y = one(y or w)
    return y


def real_pairs():
    pairs = collections.defaultdict(list)
    for l in open(R + "pairs/all.tsv", encoding="utf-8"):
        p = l.rstrip("\n").split("\t")
        if len(p) < 3 or p[2].startswith("made:"):
            continue
        meant, typed = low(p[0]), low(p[1])
        if meant != typed and RUS.fullmatch(meant) and RUS.fullmatch(typed):
            pairs[meant].append(typed)
    return pairs


# Where in each text the lines are taken from, as shares of its length.
FROM, TO = map(float, os.environ.get("REGION", "0,0.9").split(","))


def texts(name, want):
    path = R + name
    size = os.path.getsize(path)
    got = []
    with open(path, "rb") as f:
        while len(got) < want:
            f.seek(rnd.randrange(int(size * FROM), int(size * TO)))
            f.readline()
            for raw in f.read(40000).decode("utf-8", "ignore").splitlines()[:-1]:
                if name.endswith("jsonl"):
                    try:
                        v = json.loads(raw)
                    except ValueError:
                        continue
                    parts = [v[k] for k in ("question", "answer", "itn", "text", "line") if isinstance(v.get(k), str)]
                else:
                    parts = [raw]
                for x in parts:
                    for l in x.splitlines():
                        ws = l.split()
                        if 3 <= len(ws) <= 30 and len(l) <= 220 and "http" not in l and sum(bool(re.search("[а-яё]", w.lower())) for w in ws) > 0.8 * len(ws):
                            got.append(ws)
    rnd.shuffle(got)
    return got[:want]


def main(total, pieces):
    valid = {l.strip() for l in open("train/out/big/valid.txt", encoding="utf-8")}
    pairs = real_pairs()
    lines = []
    for name, share in (("ru_dialogues.jsonl", 0.5), ("ru_2ch.txt", 0.17), ("ru_pikabu2.jsonl", 0.17), ("ru_pikabu_part.jsonl", 0.16)):
        lines += texts(name, int(total * share))
    rnd.shuffle(lines)

    def typed(w, q):
        core = CORE.fullmatch(w)
        x = core[2]
        lx = low(x)
        if not RUS.fullmatch(x) or x.isupper() and len(x) > 1 or lx not in valid:
            return w
        k = rnd.random()
        if lx in pairs and k < 0.12:
            y = rnd.choice(pairs[lx])
            return core[1] + y + core[3]
        if rnd.random() < 1 - (1 - q) ** len(x):
            y = slip(x.lower())
            if y and y != x.lower():
                return core[1] + (y[0].upper() + y[1:] if x[0].isupper() else y) + core[3]
        return w

    for k in range(pieces):
        with open(f"{OUT}{os.environ.get('NAME', 'corpus')}-{k}.jsonl", "w", encoding="utf-8") as f:
            for ws in lines[k::pieces]:
                f.write(json.dumps([[typed(w, 0.03), w] for w in ws], ensure_ascii=False) + "\n")
    print("lines", len(lines), "pairs words", len(pairs))


main(int(sys.argv[1]), int(sys.argv[2]))
