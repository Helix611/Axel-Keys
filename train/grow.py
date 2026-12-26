"""A much larger Russian dictionary: long, rare and slang words from the same texts, behind the learned ones.
Usage: grow.py <train/out> <train/data/raw> <how many>; reads out/final, writes out/big/{vocab,donors,yo,forced}.tsv, valid.txt"""
import collections, os, random, re, shutil, sys
out, raw, top = sys.argv[1], sys.argv[2], int(sys.argv[3]); random.seed(1)
src = open("train/vocab.py", encoding="utf-8").read()
SLUR = re.compile(re.search(r'SLUR = re\.compile\((r".*?")\)', src).group(1)[2:-1])
word = re.compile(r"[а-я]+(-[а-я]+)*$")
base = [l.rstrip("\n").split("\t") for l in open(out + "/final/vocab.tsv", encoding="utf-8")]
have = {r[0]: i for i, r in enumerate(base)}
valid = {l.strip() for l in open(out + "/final/valid.txt", encoding="utf-8")}
bad = {l.split("\t")[0] for l in open(out + "/final/forced.tsv", encoding="utf-8")}
never = {l.strip().lower().replace("ё", "е") for l in open(raw + "/never_offer.txt", encoding="utf-8")}
cnt, rude, cap = collections.Counter(), collections.Counter(), {}
for p in ("counts.tsv", "counts_troll.tsv"):
    for l in open(f"{out}/{p}", encoding="utf-8"):
        w, c, a, b, m = l.rstrip("\n").split("\t"); cnt[w] += int(c)
        o = cap.get(w, (0, 0, 0)); cap[w] = (o[0] + int(a), o[1] + int(b), o[2] + int(m))
        if "troll" in p: rude[w] += int(c)
RU = "абвгдежзийклмнопрстуфхцчшщъыьэюя"
def near(w):
    for i in range(len(w) + 1):
        for c in RU: yield w[:i] + c + w[i:]
        if i < len(w):
            yield w[:i] + w[i+1:]
            for c in RU: yield w[:i] + c + w[i+1:]
            if i + 1 < len(w): yield w[:i] + w[i+1] + w[i] + w[i+2:]
pick, slips = [], 0
for w, c in cnt.items():
    if w in have or w in bad or not word.match(w) or not 4 <= len(w) <= 28 or re.search(r"(.)\1\1", w): continue
    known = w in valid
    if not (known and (c >= 8 or rude[w] >= 3) or not known and (c >= 30 or rude[w] >= 12)): continue
    pick.append((w, c, known))
pick.sort(key=lambda x: -x[1] * (2 if x[2] else 1) * (1 + (len(x[0]) > 8)) * (1 + 2 * (rude[x[0]] * 8 > x[1])))
keep = []
for w, c, known in pick:
    if len(keep) >= top: break
    # A form nobody's dictionary has, next to a far more common word, is a slip.
    if not known and max((cnt[x] for x in near(w) if x != w), default=0) > 25 * c: slips += 1; continue
    keep.append((w, c, known))
pre, suf = collections.defaultdict(list), collections.defaultdict(list)
for r in base:                                              # already in order of frequency
    w = r[0]
    if not word.match(w): continue
    for k in range(4, len(w) + 1):
        if len(pre[w[:k]]) < 4: pre[w[:k]].append(w)
    for k in (3, 4, 5):
        if len(w) > k + 1 and len(suf[w[-k:]]) < 6: suf[w[-k:]].append(w)
def donors(w):
    d = []
    for k in range(len(w), max(4, int(len(w) * .55)) - 1, -1):
        d = [x for x in pre.get(w[:k], []) if abs(len(x) - len(w)) <= 4][:2]
        if d: break
    for k in range(2, len(w) - 4):                          # супер-компьютер, по-наблюдать
        if w[k:] in have: d.append(w[k:]); break
    tail = next((suf[w[-k:]] for k in (5, 4, 3) if suf.get(w[-k:])), [])
    return (d * 2 + tail[:2 if d else 4]) or ["лошара" if rude[w] else "слово"]
os.makedirs(out + "/big", exist_ok=True)
with open(out + "/big/vocab.tsv", "w", encoding="utf-8", newline="\n") as f:
    for r in base: f.write("\t".join(r) + "\n")
    for w, c, _ in keep:
        a, b, m = cap[w]
        flag = 3 if SLUR.search(w) or w in never else 1 if m >= 3 and a > .75 * m else 2 if b > .7 * cnt[w] else 0
        f.write(f"{w}\t{c}\t{flag}\n")
with open(out + "/big/donors.tsv", "w", encoding="utf-8", newline="\n") as f:
    for w, _, _ in keep: f.write(w + "\t" + " ".join(donors(w)) + "\n")
open(out + "/big/valid.txt", "w", encoding="utf-8", newline="\n").write("\n".join(sorted(valid | {w for w, _, _ in keep})))
for n in ("yo.tsv", "forced.tsv"): shutil.copy(f"{out}/final/{n}", f"{out}/big/{n}")
print("candidates", len(pick), "taken", len(keep), "of them unknown to dictionaries", sum(not k for _, _, k in keep), "slips left out", slips, "rarest", keep[-1])
for name, x in (("sure", [k for k in keep if k[2]]), ("slang", [k for k in keep if not k[2]]), ("rude", [k for k in keep if rude[k[0]] * 8 > k[1]])):
    print(name, [(k[0], k[1]) for k in random.sample(x, min(28, len(x)))])
for w, _, _ in random.sample(keep, 8): print(w, donors(w))
