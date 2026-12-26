"""Choose the vocabulary and build the list of valid word forms.

out/vocab.tsv   word <tab> count <tab> flags     (line order = token id order; 1 = Capitalised, 2 = ALL CAPS)
out/valid.txt   sorted valid forms (dictionary + vocabulary), ё folded
"""
import re, sys, collections, math

raw, counts_path, out = sys.argv[1:4]
N_RU, N_EN = int(sys.argv[4]), int(sys.argv[5])


def expand(base, enc):
    """Expand a hunspell dictionary into surface forms (prefixes, suffixes, cross products)."""
    rules, cross = collections.defaultdict(list), {}
    flag_long = flag_num = False
    with open(base + ".aff", encoding=enc, errors="ignore") as f:
        for line in f:
            p = line.split()
            if len(p) >= 2 and p[0] == "FLAG":
                flag_long, flag_num = p[1] == "long", p[1] == "num"
            if len(p) < 4 or p[0] not in ("PFX", "SFX"):
                continue
            if len(p) == 4 and p[3].isdigit() and p[2] in "YN":
                cross[p[1]] = p[2] == "Y"
                continue
            add = p[3].split("/")[0]
            cond = p[4] if len(p) > 4 else "."
            rx = None if cond == "." else re.compile(cond + "$" if p[0] == "SFX" else "^" + cond)
            rules[p[1]].append((p[0], "" if p[2] == "0" else p[2], "" if add == "0" else add, rx))

    def flags(s):
        if flag_long:
            return [s[i:i + 2] for i in range(0, len(s), 2)]
        return s.split(",") if flag_num else list(s)

    forms = set()
    with open(base + ".dic", encoding=enc, errors="ignore") as f:
        next(f)
        for line in f:
            line = line.strip().split("\t")[0].split(" ")[0]
            w, _, fl = line.partition("/")
            if not w:
                continue
            forms.add(w)
            sfx, pfx = [w], []
            for a in flags(fl):
                for kind, strip, add, rx in rules.get(a, ()):
                    if rx and not rx.search(w):
                        continue
                    if kind == "SFX" and w.endswith(strip):
                        x = w[:len(w) - len(strip)] + add
                        forms.add(x)
                        if cross.get(a):
                            sfx.append(x)
                    elif kind == "PFX" and w.startswith(strip):
                        pfx.append((strip, add))
            for strip, add in pfx:
                for x in sfx:
                    forms.add(add + x[len(strip):])
    return forms


def enc_of(p):
    for line in open(p, encoding="latin-1"):
        if line.startswith("SET"):
            return line.split()[1]


fold = lambda w: w.lower().replace("ё", "е").replace("’", "'")
ru_re, en_re = re.compile(r"[а-я]+(-[а-я]+)*$"), re.compile(r"[a-z]+('[a-z]+)*$")
ru_dic = {f for f in map(fold, expand(raw + "/ru_RU", enc_of(raw + "/ru_RU.aff"))) if ru_re.match(f)}
en_dic = {f for f in map(fold, expand(raw + "/en_US", enc_of(raw + "/en_US.aff"))) if en_re.match(f)}
print("dictionary forms", len(ru_dic), len(en_dic))
en_dic |= {w + "'s" for w in en_dic if "'" not in w}

cnt, caps, troll = {}, {}, {}
for path in (counts_path, counts_path.replace(".tsv", "_troll.tsv")):
    for line in open(path, encoding="utf-8"):
        w, c, cap, allc, mid = line.rstrip("\n").split("\t")
        cnt[w] = cnt.get(w, 0) + int(c)
        o = caps.get(w, (0, 0, 0))
        caps[w] = (o[0] + int(cap), o[1] + int(allc), o[2] + int(mid))
        if path != counts_path:
            troll[w] = int(c)
cnt = dict(sorted(cnt.items(), key=lambda x: (-x[1], x[0])))
rude = {w for w in map(fold, open(raw + "/rude_words.txt", encoding="utf-8").read().split("\n")) if ru_re.match(w)}
# Never suggested on our own initiative; typed by hand they are left alone.
SLUR = re.compile(r"хохл(?!ом)|кацап|москал|^жид(?!к)|черножоп|чурк|^хачи(?!к|п)|нигер(?!и)|ниггер|узкоглаз|пидор|пидар|пидр|гомосек|гомосят|трансух|nigg|^fag|faggot|^kike|^chink|^spic$")

RU, EN = "абвгдежзийклмнопрстуфхцчшщъыьэюя", "abcdefghijklmnopqrstuvwxyz"
ROWS = ["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю", "qwertyuiop", "asdfghjkl", "zxcvbnm"]
near = collections.defaultdict(set)
for grp in (ROWS[:3], ROWS[3:]):
    pos = {ch: (x + 0.5 * y, y) for y, r in enumerate(grp) for x, ch in enumerate(r)}
    for a in pos:
        for b in pos:
            if a != b and abs(pos[a][0] - pos[b][0]) <= 1.01 and abs(pos[a][1] - pos[b][1]) <= 1:
                near[a].add(b)
VOW = [set("оа"), set("еия"), set("ыи"), set("шщ"), set("зс"), set("тд"), set("ьъ"), set("ei"), set("ea"), set("ao"), set("sc"), set("sz")]


def explained(w):
    """Expected number of times w would appear purely as a slip of some other form."""
    total = 0.0
    letters = RU if w[0] in RU else EN
    for i in range(len(w) + 1):
        a, b = w[:i], w[i:]
        for c in letters:                                   # w lost a letter
            n = cnt.get(a + c + b)
            if n:
                total += n * (3e-3 if (a and a[-1] == c) or (b and b[0] == c) else 6e-4)
        if b:
            n = cnt.get(a + b[1:])                          # w has an extra letter
            if n and len(w) > 2:
                total += n * (1e-3 if (a and (a[-1] == b[0] or b[0] in near[a[-1]])) else 1e-4)
            for c in letters:
                if c != b[0]:
                    n = cnt.get(a + c + b[1:])
                    if n:
                        ph = any(c in s and b[0] in s for s in VOW)
                        total += n * (2e-3 if ph else 4e-4 if c in near[b[0]] else 3e-5)
            if len(b) > 1 and b[0] != b[1]:
                n = cnt.get(a + b[1] + b[0] + b[2:])
                if n:
                    total += n * 6e-4
    for x, y in (("тся", "ться"), ("ться", "тся")):
        if w.endswith(x):
            total += cnt.get(w[:-len(x)] + y, 0) * 2e-2
    if w.startswith("не") and cnt.get(w[2:], 0) > cnt[w] * 20:
        total += cnt[w]
    return total


ALLOW = set("""чо че ща щас неа тя мя зп тг тк спс пж плиз плз норм кек лол кринж чел имхо го изи рофл вайб хайп краш рил бро лан оч мб хз пон збс ок окей дз др
инфа комп ноут тикток телега инста вк ютуб дискорд стим катка катку скилл нуб донат скам лс кст ваще нах нихера похер пох хер блин хах хаха ахах ахаха ахахах аха ага угу
ммм мда нда эх ух ох ура ну-ну ппц пздц бл бля блять сука ебать пиздец хуйня нахуй похуй заебись охуенно охуеть ебаный долбоеб еблан мудак зумер бумер пруф пруфы фейк фид
сторис сторисы рилс рилсы мем мемы мемас гайд лут рандом чилить чилим чиллить агриться баг баги фича фичи деплой прод таска таски созвон дедлайн фидбек кейс апдейт апи
айфон айфона андроид винда винду комменты коммент лайк лайки репост подкаст стрим стримы стример ютубер блогер чат-бот нейросеть нейронка нейронку промпт промпты чатгпт
lol btw idk tbh omg lmao lmfao brb imo imho fyi asap aka ok okay js css html api ui ux url usd eur gpt ai seo pdf usb gps vpn sql ios iphone ipad youtube google
gonna wanna gotta kinda sorta dunno lemme gimme ain't y'all yeah yep nope nah bruh dude bro thx pls plz ty np wtf ngl smh rn irl dm app apps wifi emoji selfie vlog
github linux ubuntu docker python javascript typescript reddit discord telegram whatsapp instagram tiktok chatgpt claude openai nvidia microsoft""".split())


def misread(w):
    """Subtitle scans confuse capital I with small l: `l'm`, `iike`, `we'ii`."""
    if "i" not in w and "l" not in w:
        return False
    spots = [i for i, ch in enumerate(w) if ch in "il"][:6]
    for mask in range(1, 1 << len(spots)):
        x = list(w)
        for b, i in enumerate(spots):
            if mask >> b & 1:
                x[i] = "l" if x[i] == "i" else "i"
        x = "".join(x)
        if x in en_dic and cnt.get(x, 0) > 3 * cnt[w]:
            return True
    return False


DENY = set("вики-текст теб врн щрн ето етот ета ети ето-то".split())


def glued(w, dic):
    """`ofthe`, `чтото`, `dont`: frequent words that lost a space, a hyphen or an apostrophe."""
    for i in range(1, len(w)):
        a, b = w[:i], w[i:]
        for sign in "-'":
            x = a + sign + b
            if (x in dic or sign == "-") and cnt.get(x, 0) > 5 * cnt[w]:
                return True
        if min(len(a), len(b)) >= 2 and a in dic and b in dic and min(cnt.get(a, 0), cnt.get(b, 0)) > 200 * cnt[w]:
            return True
    return False


sel = {"ru": [], "en": []}
dropped = []
for w, c in cnt.items():                                    # counts file is sorted by frequency
    ru = w[0] in RU
    k = "ru" if ru else "en"
    lim = N_RU if ru else N_EN
    if len(sel[k]) >= lim:
        continue
    ok = w in (ru_dic if ru else en_dic)
    if not ok and w not in ALLOW:
        if len(w) <= 2 or c < 60 or len(w) > 24:
            continue
        if re.search(r"(.)\1\1", w):
            continue
        if c < 4 * explained(w) or not ru and misread(w) or w in DENY or glued(w, ru_dic if ru else en_dic):
            dropped.append((w, c))
            continue
    sel[k].append(w)
# Swear words seen in real texts; the invented compounds of troll.py come from there too.
heads = ("головый", "рылый", "мордый", "глазый", "носый", "лобый", "пузый", "ногий", "рукий", "ухый", "зубый", "мозглый")
have = set(sel["ru"])
extra = [w for w, c in troll.items() if w[0] in RU and w not in have and (w in rude and c >= 4 or c >= 8 and w not in DENY and (w.endswith(heads) or w[:-3].endswith(tuple(h[:-2] for h in heads))))]
print("rude words added", len(extra), extra[:60])
sel["ru"] += extra
for w in sorted(ALLOW):
    k = "ru" if w[0] in RU else "en"
    if w not in sel[k]:
        sel[k].append(w)
for w in ("я", "и", "в", "с", "к", "у", "о", "а", "i", "a"):
    k = "ru" if w in RU else "en"
    if w not in sel[k]:
        sel[k].append(w)

voc = sorted(set(sel["ru"]) | set(sel["en"]), key=lambda w: -cnt.get(w, 1))
with open(out + "/vocab.tsv", "w", encoding="utf-8", newline="\n") as f:
    for w in voc:
        cap, allc, mid = caps.get(w, (0, 0, 0))
        fl = 2 if mid >= 20 and allc > 0.7 * mid else 1 if mid >= 20 and cap + allc > 0.75 * mid else 0
        if w == "i" or w.startswith("i'"):
            fl = 1
        if SLUR.search(w):
            fl = 3
        f.write(f"{w}\t{cnt.get(w, 1)}\t{fl}\n")
valid = sorted(ru_dic | en_dic | rude | set(voc))
open(out + "/valid.txt", "w", encoding="utf-8", newline="\n").write("\n".join(valid))
tot = {"ru": 0, "en": 0}; cov = dict(tot)
vs = set(voc)
for w, c in cnt.items():
    k = "ru" if w[0] in RU else "en"
    tot[k] += c
    cov[k] += c * (w in vs)
print("vocab", len(voc), "ru", len(sel["ru"]), "en", len(sel["en"]), "valid", len(valid))
print("coverage", {k: round(cov[k] / tot[k], 4) for k in tot})
print("kept non-dictionary ru:", [w for w in sel["ru"] if w not in ru_dic][:150])
print("kept non-dictionary en:", [w for w in sel["en"] if w not in en_dic][:80])
print("dropped as typos:", [w for w, _ in dropped[:200]])
