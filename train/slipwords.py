"""Finds frequent misspellings that sit in the big dictionary as if they were words (`представте`, `отвественность`)
and turns them into `misspelling -> ~word` entries. Run after grow.py. Usage: slipwords.py <train/out>"""
import collections, random, re, sys
out = sys.argv[1]; big = out + "/big"; random.seed(2)
base = {l.strip() for l in open(out + "/valid.txt", encoding="utf-8")}
valid = {l.strip() for l in open(big + "/valid.txt", encoding="utf-8")}
rows = [l.rstrip("\n").split("\t") for l in open(big + "/vocab.tsv", encoding="utf-8")]
forced = [l.rstrip("\n").split("\t") for l in open(big + "/forced.tsv", encoding="utf-8")]; has = {f[0] for f in forced}
cnt = collections.Counter()
for p in ("counts.tsv", "counts_troll.tsv"):
    for l in open(f"{out}/{p}", encoding="utf-8"):
        w, c = l.split("\t")[:2]; cnt[w] += int(c)
SOUND = {}
for a, b in "оа еи еа ия ея эе ыи шщ зс ьъ".split(): SOUND.setdefault(a, set()).add(b); SOUND.setdefault(b, set()).add(a)
def ear(w):                                    # what a person spelling by ear meant, and how much more common it must be
    for i, c in enumerate(w):
        for d in SOUND.get(c, ()): yield w[:i] + d + w[i+1:], 3 if c in "ъь" and d in "ъь" else 12
        yield w[:i] + c + w[i:], 3 if c == "н" else 12            # a lost double
        if i and w[i-1] == c: yield w[:i] + w[i+1:], 12
        if i: yield w[:i] + "ь" + w[i:], 25; yield w[:i] + "ъ" + w[i:], 12
        if c == "ь": yield w[:i] + w[i+1:], 25
        if i: 
            for d in "твдлсн": yield w[:i] + d + w[i:], 60       # отвественность, чуства
    if w[-1] != "т": yield w + "ь", 12
    for a, b in (("тся", "ться"), ("ться", "тся")):
        if w.endswith(a): yield w[:-len(a)] + b, 10**9           # both are words
words = {r[0] for r in rows} | {w for w in valid if cnt[w]}
found = {}
for w in words:
    if w in base or w in has or re.match("моддер|фраг|дезерт|кек|валико", w) or len(w) < 6 or not re.fullmatch("[а-я]+", w): continue
    best = None
    for x, k in ear(w):
        c = cnt[x]
        if x == w or x not in valid or c < 40 or c < k * max(cnt[w], 1): continue
        if x not in base: 
            if c < 2 * k * max(cnt[w], 1): continue
        # Another form of the same word (`книги`/`книге`) differs at the very end.
        if x[:-2] == w[:-2] and len(x) == len(w) and k != 3: continue
        if best is None or c > cnt[best]: best = x
    if best and best not in has: found[w] = best
for w in list(found):
    if found[w] in found: found[w] = found[found[w]]
print(len(found), "of them learned", sum(r[0] in found for r in rows))
for w in random.sample(sorted(found), 110): print(f"{w}>{found[w]}({cnt[w]}/{cnt[found[w]]})", end=" ")
print([(w, found.get(w)) for w in "представте отвественность обосраный мудазвон сьебись комментах стример".split()])
if "write" in sys.argv:
    open(big + "/valid.txt", "w", encoding="utf-8", newline="\n").write("\n".join(sorted(valid - set(found))))
    with open(big + "/vocab.tsv", "w", encoding="utf-8", newline="\n") as f:
        for r in rows: f.write("\t".join([r[0], r[1], "3" if r[0] in found else r[2]]) + "\n")
    with open(big + "/forced.tsv", "w", encoding="utf-8", newline="\n") as f:
        for r in forced: f.write("\t".join(r) + "\n")
        for w, x in sorted(found.items()): f.write(f"{w}\t~{x}\n")
