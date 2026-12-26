"""Two lists learned from how people really write. Usage: wild.py <train/out>
  wild.txt   rare words that are not slips of other words: never 'corrected'
  habits.tsv frequent misspellings with one obvious right form: always corrected"""
import sys
src = open("train/vocab.py", encoding="utf-8").read()
import json
args = json.load(open("train/out/vocab_args.json"))
sys.argv = ["vocab.py"] + args
exec(src[:src.index("sel = {")])
OUT = args_out = "train/out"
voc = {l.split("\t")[0] for l in open(OUT + "/vocab.tsv", encoding="utf-8")}
base = {l.strip() for l in open(OUT + "/valid.txt", encoding="utf-8")} | voc
SOUND = collections.defaultdict(set)
for a, b in ["оа", "еи", "ия", "ея", "ыи", "шщ", "зс", "тд", "ьъ", "эе", "жш", "ei", "ea", "ao", "sc", "iy", "чщ", "цс"]:
    SOUND[a].add(b); SOUND[b].add(a)


def around(w):
    """Every form one slip away."""
    L = RU if w[0] in RU else EN
    for i in range(len(w) + 1):
        a, b = w[:i], w[i:]
        for c in L: yield a + c + b
        if b:
            yield a + b[1:]
            for c in L: yield a + c + b[1:]
            if len(b) > 1: yield a + b[1] + b[0] + b[2:]


def near_forms(w):
    for i, c in enumerate(w):
        for d in SOUND[c]: yield w[:i] + d + w[i + 1:]
        yield w[:i] + c + w[i:]                              # a lost double letter
        if i and w[i - 1] == c: yield w[:i] + w[i + 1:]      # a needless double letter
        if w[i:i + 3] == "ийд": yield w[:i + 1] + w[i + 2:]  # прийдем
        if w[i:i + 2] == "ую" and i < len(w) - 2: yield w[:i + 1] + w[i + 2:]  # будующее
    for i in range(1, len(w)):
        for d in "тдвлью":                                   # чуства, грусный, следущий, скучаеш
            x = w[:i] + d + w[i:]
            if x[max(0, i - 2):i + 3].find({"т": "стн", "д": "здн", "в": "вств", "л": "лнц", "ь": "шься", "ю": "ующ"}[d]) >= 0 or d == "т" and "нтств" in x or d == "д" and "рдц" in x: yield x
    for a, b in (("шн", "чн"), ("тся", "ться"), ("ться", "тся"), ("цц", "тц"), ("здел", "сдел"), ("сдес", "здес"), ("учав", "учас"), ("учавств", "участв"), ("сумаш", "сумасш"), ("придти", "прийти"), ("расч", "рассч"), ("без", "бес"), ("бес", "без"), ("раз", "рас"), ("рас", "раз"), ("обь", "объ"), ("сьем", "съем"), ("вст", "ств"), ("ово", "ого"), ("шся", "шься"), ("ишь", "ешь"), ("ыш", "иш")):
        if a in w: yield w.replace(a, b, 1)


habits, wild = {}, []
for w, c in cnt.items():
    ru = w[0] in RU; dic = ru_dic if ru else en_dic
    if c < 6 or w in dic or w in ALLOW or len(w) < (5 if ru else 6) or len(w) > 24 or not (ru_re.match(w) or en_re.match(w) if "en_re" in globals() else True): continue
    cap, allc, mid = caps.get(w, (0, 0, 0))
    name = mid >= 4 and cap + allc > .6 * mid
    british = not ru and re.search(r"[ei]nce|practi[sc]|enquir|arte?fact|stalment|enrol|despatch|foc|our|tre$|[iy]s[ei]|ll(ed|ing|or|ors|er|ers)$|ae|oe|^affect|^destress|allright", w)
    if british: continue
    if not name:
        r = {}
        for x in near_forms(w):
            # Endings differ for a reason, so a changed last letter proves nothing.
            same_end = x[-1] == w[-1] and (ru or len(w) >= 7)
            if x != w and x in dic and same_end and cnt.get(x, 0) >= max(40, (4 if w in voc else 6) * c): r[x] = cnt[x]
        if r:
            best = max(r, key=lambda x: r[x])
            if all(cnt.get(x, 0) * 10 < r[best] for x in around(w) if x != best and x != w and x in dic): habits[w] = best
            continue
    if w in base: continue
    if c >= 12 and c > 6 * explained(w) and not glued(w, dic) and (w[0] in RU or not misread(w)) and not re.search(r"(.)\1\1", w) and w not in DENY:
        wild.append(w)
open(OUT + "/wild.txt", "w", encoding="utf-8", newline="\n").write("\n".join(wild))
open(OUT + "/habits.tsv", "w", encoding="utf-8", newline="\n").write("".join(f"{a}\t{b}\n" for a, b in habits.items()))
import random
random.seed(3)
ru = [(a, b) for a, b in habits.items() if a[0] in RU]; en = [(a, b) for a, b in habits.items() if a[0] not in RU]
print("habits", len(ru), len(en), "wild", len(wild))
print("top", ru[:70]); print("random", random.sample(ru, 60)); print("en", en[:60], random.sample(en, min(30, len(en))))
print("wild", wild[:60], random.sample(wild, 120))
for w in "искуственный помошник будующее прийдем сумашедший успокаеваешься придти следущий учавствовать дефектация диспансеризация фурнитуре миллиардеру сидорову util fonttools testcases namespace formatter обрыгаю чтоли вобще".split():
    print(w, cnt.get(w), w in base, habits.get(w), w in wild)
