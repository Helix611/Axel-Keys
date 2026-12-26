"""Whole messages typed with realistic slips, and their score.
  messages.py make                         train/dev/test messages into train/data/tests/lines-*.jsonl
  messages.py score <bench> <model> <set>  errors left per 1000 words, slips fixed, right words spoiled
A slip is as likely on every key, so long words get more of them. Lines of dev and test come from
the tails of the texts, which the network never saw, and are not used by the other dev-* sets."""
import collections, difflib, json, os, random, re, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

T = "train/data/tests/"
EAR = {"о": "а", "а": "о", "е": "и", "и": "е", "я": "и", "ы": "и", "з": "с", "с": "з", "д": "т", "т": "д", "г": "к", "б": "п", "в": "ф", "ж": "ш"}
RUS = re.compile("[А-Яа-яё]{2,20}")
low = lambda w: w.lower().replace("ё", "е")


def make():
    src = open("train/tests.py", encoding="utf-8").read()
    g = {}
    exec(src[: src.index('\nboth("ru"')], g)
    tail, slip = g["tail"], g["slip"]
    rnd = g["rnd"]
    valid = {l.strip() for l in open("train/out/big/valid.txt", encoding="utf-8")}

    def ear(w):
        at = [i for i, c in enumerate(w) if c in EAR]
        if not at:
            return slip(w)[0]
        i = rnd.choice(at)
        return w[:i] + EAR[w[i]] + w[i + 1 :]

    def typed(w, q):
        core = re.fullmatch(r"(\W*)(.*?)(\W*)", w)
        x = core[2]
        if not RUS.fullmatch(x) or low(x) not in valid or rnd.random() < (1 - q) ** len(x):
            return w
        k = rnd.random()
        y = ear(x) if k < 0.2 else slip(x)[0]
        if k > 0.9 and len(x) > 4:
            y = slip(y)[0]
        return core[1] + y + core[3] if y and y != x else w

    def write(name, lines, q):
        n = slips = 0
        with open(T + name + ".jsonl", "w", encoding="utf-8") as f:
            for l in lines:
                ws = [[typed(w, q), w] for w in l.split()]
                n += len(ws)
                slips += sum(a != b for a, b in ws)
                f.write(json.dumps(ws, ensure_ascii=False) + "\n")
        print(name, len(lines), "lines", n, "words", slips, "slips", flush=True)

    def good(l):
        ws = l.split()
        return 4 <= len(ws) <= 30 and sum(bool(re.search("[а-яё]", w.lower())) for w in ws) > 0.8 * len(ws)

    rnd.seed(77)
    used = set()
    for n in os.listdir(T):
        if n.startswith("dev-") and n.split("-")[2].split(".")[0] in ("ru", "two", "three", "odd", "long", "slang"):
            used |= {json.loads(l)["context"][:12] for l in open(T + n, encoding="utf-8")}
    pool = tail("ru_dialogues.jsonl", 0.003) + tail("ru_2ch.txt", 0.004)[:2500] + tail("ru_pikabu2.jsonl", 0.004)[:2500]
    pool = [l for l in pool if good(l) and l[:12] not in used]
    rnd.shuffle(pool)
    print("unused tail lines", len(pool))
    write("lines-dev", pool[:1500], 0.02)
    write("lines-test", pool[1500:4500], 0.02)
    write("lines-clean", pool[4500:7500], 0.0)

    lines = []
    for name, want in (("ru_dialogues.jsonl", 40000), ("ru_2ch.txt", 10000), ("ru_pikabu2.jsonl", 10000), ("ru_pikabu_part.jsonl", 10000)):
        p = "train/data/raw/" + name
        size = os.path.getsize(p)
        got = []
        with open(p, "rb") as f:
            for _ in range(4000):
                if len(got) >= want:
                    break
                f.seek(rnd.randrange(int(size * 0.98)))
                f.readline()
                for raw in f.read(60000).decode("utf-8", "ignore").splitlines()[:-1]:
                    if name.endswith("jsonl"):
                        try:
                            v = json.loads(raw)
                        except ValueError:
                            continue
                        parts = [v[k] for k in ("question", "answer", "itn", "text", "line") if isinstance(v.get(k), str)]
                    else:
                        parts = [raw]
                    got += [l.strip() for x in parts for l in x.splitlines() if good(l) and "http" not in l]
        lines += got[:want]
    rnd.shuffle(lines)
    write("lines-train", lines, 0.025)


def run(bench, model, mode, name, jobs=6):
    rows = open(T + name + ".jsonl", encoding="utf-8").read().splitlines()
    n = jobs
    d = tempfile.mkdtemp()

    def one(k):
        a, b = f"{d}/{k}.in", f"{d}/{k}.out"
        open(a, "w", encoding="utf-8").write("\n".join(rows[k::n]) + "\n")
        subprocess.run([os.path.abspath(bench), mode, model, a, b], check=True)
        return open(b, encoding="utf-8").read().splitlines()

    with ThreadPoolExecutor(jobs) as pool:
        return rows, list(pool.map(one, range(n)))


# Particles written with or without a hyphen (`кто-то`, `кто то`): the texts people wrote often skip
# the hyphen, so neither spelling counts against the program.
PARTICLE = re.compile(r"^(.+)-(то|нибудь|либо|таки|ка)$|^(во)-(.+)$")


def words(ws):
    v = [re.sub(r"^\W+|\W+$", "", low(w)) for w in ws]
    out = []
    for w in v:
        m = PARTICLE.match(w)
        out.extend(p for p in (m.groups() if m else (w,)) if p)
    return [w for w in out if w]


def known():
    """Every form of the big list and of the small one, which has the shortest words."""
    return {l.strip() for p in ("big/valid", "valid") for l in open(f"train/out/{p}.txt", encoding="utf-8")}


def score(bench, model, name, show=0):
    """`name+pure`: only lines made of dictionary words, so that a mistake of the writer in the
    original text is not counted against the program."""
    name, pure = name.removesuffix("+pure"), name.endswith("+pure")
    rows, parts = run(bench, model, "lines", name)
    valid = known() if pure else None
    c = collections.Counter()
    bad = []
    for i, l in enumerate(rows):
        out = words(parts[i % len(parts)][i // len(parts)].split())
        pairs = json.loads(l)
        # A word with inner signs may be cut in two on both sides alike.
        truth, was = words(w for _, w in pairs), words(w for w, _ in pairs)
        if pure and not all(p in valid for w in truth for p in w.split("-")):
            continue
        c["words"] += len(truth)
        c["typed"] += (a := errors(was, truth))
        c["left"] += (b := errors(out, truth))
        if len(was) == len(truth) == len(out):
            for w, t, o in zip(was, truth, out):
                c["slips"] += w != t
                c["fixed"] += w != t and o == t
                c["wrong"] += w != t and o not in (t, w)
                c["clean"] += w == t
                c["spoiled"] += w == t and o != t
                if o != t:
                    bad.append((w, t, o, " ".join(out)))
    k = lambda a, b: round(1000 * c[a] / max(c[b], 1), 2)
    print(f"{name + ('+pure' if pure else ''):17} typed with {k('typed', 'words')} errors per 1000 words, left {k('left', 'words')} | fixed "
          f"{k('fixed', 'slips') / 10:.1f} %, wrong {k('wrong', 'slips') / 10:.1f} %, spoiled {k('spoiled', 'clean')} per 1000", flush=True)
    random.Random(5).shuffle(bad)
    for b in bad[:show]:
        print("   ", *b[:3], "|", b[3][:110])


def errors(a, b):
    m = difflib.SequenceMatcher(None, a, b, autojunk=False)
    return sum(max(j - i, l - k) for t, i, j, k, l in m.get_opcodes() if t != "equal")


def looks(bench, model):
    """Every doubt about a previous word in the training messages."""
    # Made-up slips in many lines, and the real slips of people (RUSpellRU, MultidomainGold train).
    _, parts = run(bench, model, "looks", "lines-train")
    _, real = run(bench, model, "looks", "lines-realtrain") if os.environ.get("REAL", "1") == "1" else (0, [])
    with open("train/out/rank/looks.jsonl", "w", encoding="utf-8") as f:
        for part in parts + real:
            f.writelines(l + "\n" for l in part)
    print("doubts", sum(map(len, parts)), "real", sum(map(len, real)))


if __name__ == "__main__":
    if sys.argv[1] == "looks":
        looks(*sys.argv[2:4])
    elif sys.argv[1] == "make":
        make()
    else:
        for s in sys.argv[4].split(","):
            score(sys.argv[2], sys.argv[3], s, int(sys.argv[5]) if len(sys.argv) > 5 else 0)
