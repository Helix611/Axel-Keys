"""Takes scraps (`th`, `ot`, `fr`, `tat`) off the list of real words in out/final/valid.txt, so they can be corrected.
Run after extra.py and before code_words.py. Usage: scraps.py <train/out> <train/data/raw>"""
import collections, random, re, sys
out, raw = sys.argv[1:3]; random.seed(1)
path = out + "/final/valid.txt"; v = {l.strip() for l in open(path, encoding="utf-8")}
wild = {l.strip() for l in open(out + "/wild.txt", encoding="utf-8")}
new = {l.split("\t")[0] for l in open(out + "/final/donors.tsv", encoding="utf-8")}
# Two letters are a word only if everybody knows them.
SHORT = set("""не на но он по то ты мы вы да до за из от об ну ни бы же ли со во ко ее их им ей ею ем еще ок ща тя мя че чо щас ух ах ох эх эй ай ой ум уж еж ус яд як юг щи хз мб го лс пк тв бл чс др тг вк тк тп уф хе фу ля до ре ми фа си
of to in is it on no he me we be by my up so do go if as at an or us am ok hi oh uh um ha eh ex id tv pc ai ya yo ah pa ma re vs uk eu la de dm pm ps ui ux js io os ip yr mr ms dr st ad ed ow aw er hm mm рф ул мм см км кг гр мг гб тб кб мл вт шт""".split()) | set(re.search(r'ALLOW = set\("""(.*?)"""', open("train/vocab.py", encoding="utf-8").read(), re.S).group(1).split())

count = collections.Counter()
for p in ("counts.tsv", "counts_troll.tsv"):
    for l in open(out + "/" + p, encoding="utf-8"):
        w, c = l.split("\t")[:2]; count[w] += int(c)
en = {l.split("/")[0].strip().lower() for l in open(raw + "/en_US.dic", encoding="utf-8", errors="ignore")}
AZ = "abcdefghijklmnopqrstuvwxyz"
def near(w):
    for i in range(len(w) + 1):
        for c in AZ: yield w[:i] + c + w[i:]
        if i < len(w):
            yield w[:i] + w[i+1:]
            for c in AZ: yield w[:i] + c + w[i+1:]
            if i + 1 < len(w): yield w[:i] + w[i+1] + w[i] + w[i+2:]
junk = {w for w in v if len(w) == 1 and w not in set("aiаивксоуяжбэ") or len(w) == 2 and w not in SHORT
        or len(w) == 3 and w not in new and count[w] < (15 if w not in wild else 1500)}
# English only: short words no dictionary knows, one slip away from a word hundreds of times as common.
for w in v:
    if 3 <= len(w) <= 5 and w.isascii() and w.isalpha() and w not in en and w not in new:
        if max((count[x] for x in near(w) if x != w), default=0) > 300 * max(count[w], 3): junk.add(w)
# Russian words seen rarely on the web, one slip away from a word hundreds of times as common: соответсвует, проститука.
RU = "абвгдежзийклмнопрстуфхцчшщъыьэюя"
def near_ru(w):
    for i in range(len(w) + 1):
        for c in RU: yield w[:i] + c + w[i:]
        if i < len(w):
            yield w[:i] + w[i+1:]
            for c in RU: yield w[:i] + c + w[i+1:]
            if i + 1 < len(w): yield w[:i] + w[i+1] + w[i] + w[i+2:]
base = {l.strip() for l in open(out + "/valid.txt", encoding="utf-8")}
slips = {w for w in wild & v if w not in base and w not in new and len(w) >= 6 and "а" <= w[0] <= "я" and "-" not in w
         and max(count[x] for x in near_ru(w) if x != w) > 400 * max(count[w], 2)}
print(len(slips), "rare words that look like slips", random.sample(sorted(slips), min(50, len(slips))))
junk |= slips
print(len(junk), "scraps", random.sample(sorted(junk), 60), [w for w in ("th","ot","fr","tat","wan","tull","lol","bro","omg","yeah","gonna","рф","щас","чо","нах") if w in v - junk])
open(path, "w", encoding="utf-8", newline="\n").write("\n".join(sorted(v - junk)))
