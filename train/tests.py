"""Make test sets from lines the model never saw: the last pieces of each text, and the open
Russian sets of real mistakes. dev-* is for tuning, test-* only for the final numbers."""
import json, os, random, re, sys
R = "train/data/raw/"; OUT = "train/data/tests/"
os.makedirs(OUT, exist_ok=True)
rnd = random.Random(7)
WORD = re.compile(r"^[А-Яа-яЁёA-Za-z]+(?:[-'][А-Яа-яЁёA-Za-z]+)*$")
ROWS = ["qwertyuiop[]", "asdfghjkl;'", "zxcvbnm,."], ["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю"]
NEAR = {}
for rows in ROWS:
    at = {c: (x + y * .35, y) for y, r in enumerate(rows) for x, c in enumerate(r)}
    for c, (x, y) in at.items():
        NEAR[c] = [d for d, (u, v) in at.items() if d != c and d.isalpha() and abs(u - x) < 1.2 and abs(v - y) < 1.1]


def tail(name, share):
    p = R + name; n = os.path.getsize(p)
    with open(p, "rb") as f:
        f.seek(int(n * (1 - share))); f.readline()
        raw = f.read().decode("utf-8", "ignore").splitlines()
    out = []
    for l in raw:
        if name.endswith("jsonl"):
            try: v = json.loads(l)
            except ValueError: continue
            for k in ("question", "answer", "itn", "text", "line"):
                if isinstance(v.get(k), str): out += v[k].splitlines()
        else: out.append(l)
    out = [l.strip() for l in out]
    out = [l for l in out if 12 <= len(l) <= 220 and "http" not in l and sum(c.isalpha() for c in l) > .7 * len(l)]
    rnd.shuffle(out)
    return list(dict.fromkeys(out))


def slip(w):
    """One slip of the fingers, as the original tests do it."""
    lo = w.lower()
    for _ in range(20):
        kind = rnd.choices(["wrong", "missing", "extra", "swapped"], [48, 20, 20, 12])[0]
        i = rnd.randrange(len(w)); c = lo[i]
        if not c.isalpha() or c not in NEAR: continue
        if kind == "wrong": t = w[:i] + (rnd.choice(NEAR[c])) + w[i + 1:]
        elif kind == "missing": t = w[:i] + w[i + 1:]
        elif kind == "extra": t = w[:i + 1] + rnd.choice(NEAR[c] + [c]) + w[i + 1:]
        else:
            if i + 1 >= len(w): continue
            t = w[:i] + w[i + 1] + w[i] + w[i + 2:]
        if t != w and t: return t, kind
    return w, ""


def clean(w):
    m = re.match(r"^(\W*)(.*?)(\W*)$", w); return m.group(2)


known = set(l.split("\t")[0] for l in open("train/out/vocab.tsv", encoding="utf-8")) | set(l.strip() for l in open("train/out/valid.txt", encoding="utf-8"))


# Clean words may be rare names and terms too, but not somebody's own misspelling.
seen = {l.strip() for l in open("train/out/final/valid.txt", encoding="utf-8")}


def fix_items(lines, tag, n):
    out = []
    for l in lines * 4:
        ws = l.split()
        ok = [i for i, w in enumerate(ws) if WORD.match(w) and len(w) > 1 and w.lower() in known]
        if not ok: continue
        i = rnd.choice(ok); typo = rnd.random() < .5
        if not typo:
            # Half of the clean words are the risky ones: long, rare or capitalised.
            any_ = [j for j, x in enumerate(ws) if WORD.match(x) and x.lower().replace("ё", "е") in seen]
            risky = [j for j in any_ if len(ws[j]) > 6 or j and ws[j][0].isupper()]
            i = rnd.choice(risky if risky and rnd.random() < .5 else any_ or ok)
        w = ws[i]; before = " ".join(ws[:i]) + (" " if i else "")
        t, kind = slip(w) if typo else (w, "")
        out.append(dict(id=f"{tag}:{len(out)}", task="fix", context=before + t + " ", truth=w, typed=t, kind=kind))
        if len(out) == n: break
    return out


def complete_items(lines, tag, n):
    out = []
    for l in lines * 4:
        if len(l) < 16: continue
        i = rnd.randrange(1, len(l) - 2)
        out.append(dict(id=f"{tag}:{len(out)}", task="complete", context=l[:i], truth=l[i:], typed="", kind=""))
        if len(out) == n: break
    return out


def real_items(sets, tag, n):
    """Words people really mistyped, with the rest of the line as it should be."""
    out = []
    for s in sets:
        for l in open(R + f"spell_{s}.json", encoding="utf-8"):
            v = json.loads(l); a, b = v["source"].strip("\ufeff ").split(), v["correction"].strip("\ufeff ").split()
            if len(a) != len(b): continue
            for i, (x, y) in enumerate(zip(a, b)):
                x, y = clean(x), clean(y)
                if not WORD.match(x) or not WORD.match(y) or x.lower() == y.lower() and x != y: continue
                if x == y and (y.lower() not in known or rnd.random() > .35): continue
                out.append(dict(id=f"{tag}:{len(out)}", task="fix", context=" ".join(b[:i]) + (" " if i else "") + x + " ", truth=y, typed=x, kind="real" if x != y else ""))
    rnd.shuffle(out)
    return out[:n]


def write(name, items):
    with open(OUT + name + ".jsonl", "w", encoding="utf-8") as f:
        for i in items: f.write(json.dumps(i, ensure_ascii=False) + "\n")
    print(name, len(items), sum(i["typed"] != i["truth"] for i in items if i["task"] == "fix"))


def both(name, lines, n):
    h = len(lines) // 2
    for part, ls in (("dev", lines[:h]), ("test", lines[h:])):
        write(f"{part}-fix-{name}", fix_items(ls, name, n)); write(f"{part}-complete-{name}", complete_items(ls, name, n))


both("ru", tail("ru_dialogues.jsonl", .003) + tail("ru_2ch.txt", .004)[:2500] + tail("ru_pikabu2.jsonl", .004)[:2500], 4000)
both("en", tail("en_ms_lines.jsonl", .0085) + tail("en_ms_more-lines-mixed.jsonl", .0085), 4000)
both("troll", tail("troll.txt", .008), 3000)
G = "MultidomainGold_"
write("dev-fix-rureal", real_items([G + d + "_train" for d in ("reviews", "social_media", "subtitles", "web")], "rureal", 9000))
write("test-fix-rureal", real_items([G + d + "_test" for d in ("reviews", "social_media", "subtitles", "web")], "rureal", 9000))
write("test-fix-rusocial", real_items(["RUSpellRU_test"], "rusocial", 9000))
