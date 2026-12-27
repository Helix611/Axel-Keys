"""make_exam.py: write exam.tsv from the sentences in src/. Only the author runs it: a changed exam
starts a new count, and numbers of the old one cannot be compared with it. Needs train/out."""
import json, random, re
from pathlib import Path

HERE = Path(__file__).resolve().parent
rnd = random.Random(2027)
ROWS = ["qwertyuiop[]", "asdfghjkl;'", "zxcvbnm,."], ["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю"]
NEAR = {}
for rows in ROWS:
    at = {c: (x + y * 0.35, y) for y, r in enumerate(rows) for x, c in enumerate(r)}
    for c, (x, y) in at.items():
        NEAR[c] = [d for d, (u, v) in at.items() if d != c and d.isalpha() and abs(u - x) < 1.2 and abs(v - y) < 1.1]
NEAR["ё"] = NEAR["е"]
LAT, CYR = "".join(ROWS[0]) + "`", "".join(ROWS[1]) + "ё"
TO_LAT, TO_CYR = str.maketrans(CYR, LAT), str.maketrans(LAT, CYR)
valid = {l.strip() for p in ("big/valid", "valid") for l in open(HERE.parent / f"train/out/{p}.txt", encoding="utf-8")}
fold = lambda w: w.lower().replace("ё", "е")


def slip(w):
    """One slip of the fingers: a key next to the right one, a lost, an extra or a swapped letter."""
    kind = rnd.choices(["wrong", "missing", "extra", "swapped"], [48, 20, 20, 12])[0]
    i = rnd.randrange(len(w))
    if kind == "wrong":
        return w[:i] + rnd.choice(NEAR[w[i]]) + w[i + 1 :]
    if kind == "missing":
        return w[:i] + w[i + 1 :]
    if kind == "extra":
        return w[: i + 1] + rnd.choice(NEAR[w[i]] + [w[i]]) + w[i + 1 :]
    return w[:i] + w[i + 1 : i + 2] + w[i] + w[i + 2 :]


def typed(w, slips):
    """The word with that many slips. Never another real word: that no program could notice."""
    for _ in range(200):
        t = w
        for _ in range(slips):
            t = slip(t) if len(t) > 1 else t
        if len(t) > 1 and fold(t) != fold(w) and fold(t) not in valid:
            return t


rows = []


def hit(section, line, change, lengths):
    """Change one word of the line, of a length from `lengths`."""
    ws = line.split(" ")
    at = [i for i, w in enumerate(ws) if (m := re.fullmatch(r"([a-zа-яё]+)(\W*)", w)) and len(m[1]) in lengths and fold(m[1]) in valid]
    rnd.shuffle(at)
    for i in at:
        core, tail = re.fullmatch(r"(\w+)(\W*)", ws[i]).groups()
        if t := change(core):
            rows.append((section, " ".join(ws[:i] + [t + tail] + ws[i + 1 :]), line))
            return


def lines(name):
    return (HERE / "src" / name).read_text(encoding="utf-8").splitlines()


ru, en = lines("ru.txt"), lines("en.txt")
for l in ru:
    hit("ru one slip", l, lambda w: typed(w, 1), range(4, 30))
    hit("ru two slips", l, lambda w: typed(w, 2), range(6, 30))
    hit("ru many slips", l, lambda w: typed(w, rnd.choice((3, 4))), range(8, 30))
    hit("ru short word", l, lambda w: typed(w, 1), range(3, 6))
for l in en:
    hit("en one slip", l, lambda w: typed(w, 1), range(4, 30))
    hit("en two slips", l, lambda w: typed(w, 2), range(6, 30))
    hit("en short word", l, lambda w: typed(w, 1), range(3, 6))
letters = lambda t: t if t.isalpha() else None  # `,tp` for `без` would look like a comma of the line
for l in ru[::2]:
    hit("wrong layout", l, lambda w: letters(w.translate(TO_LAT)), range(4, 30))
for l in en[::2]:
    hit("wrong layout", l, lambda w: letters(w.translate(TO_CYR)), range(4, 30))
for l in ru[1::2]:
    hit("layout and slip", l, lambda w: letters((typed(w, 1) or "1").translate(TO_LAT)), range(6, 30))
for l in lines("ear.tsv"):
    rows.append(("spelling", *l.split("\t")))
for l in lines("comma.tsv"):
    rows.append(("commas", *l.split("\t")))
for l in lines("clean.txt") + ru + en:
    rows.append(("nothing to fix", l, l))
# Everyday cases of the Linux version: addresses, names, commands, words run together.
for label, before, word, wanted in json.loads((HERE.parent / "linux/quality.json").read_text(encoding="utf-8")):
    if "\n" not in before + word + wanted:
        rows.append(("everyday cases", (before + word).strip(), (before + wanted).strip()))
# The start of a sentence, cut inside a word: what is offered to finish it.
for l in ru + en:
    ws = l.split(" ")
    at = [i for i, w in enumerate(ws) if i and len(w) > 5 and w.isalpha()]
    if at:
        i = rnd.choice(at)
        rows.append(("word endings", " ".join(ws[:i] + [ws[i][: rnd.choice((2, 3))]]), l))
with open(HERE / "exam.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.writelines("\t".join(r) + "\n" for r in rows)
print(len(rows))
