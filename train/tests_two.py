"""{dev,test}-fix-two: short words with two slips (fingers, or ear and fingers). {dev,test}-fix-odd: words no dictionary has,
mostly names and slang, that should stay as typed. Lines come from the same unseen tails as tests.py."""
src = open("train/tests.py", encoding="utf-8").read(); exec(src[:src.index('\nboth("ru"')])
rnd.seed(11)
valid = {l.strip() for l in open("train/out/big/valid.txt", encoding="utf-8")}
low = lambda w: w.lower().replace("ё", "е")
EAR = {"о": "а", "а": "о", "е": "и", "и": "е", "я": "и", "ы": "и", "з": "с", "с": "з", "д": "т", "т": "д", "г": "к", "б": "п", "в": "ф", "ж": "ш"}
def ear(w):
    at = [i for i, c in enumerate(w) if c in EAR]
    if not at: return None
    i = rnd.choice(at); return w[:i] + EAR[w[i]] + w[i + 1:]
def two(w):
    if len(w) > 9:                                          # two or three in a long word
        for _ in range(20):
            t = w
            for _ in range(rnd.choice((2, 3, 3))): t = (ear(t) if rnd.random() < .4 else slip(t)[0]) or t
            if low(t) not in valid and t != w: return t
        return None
    for _ in range(20):
        a = ear(w) if rnd.random() < .4 else slip(w)[0]
        b = a and (ear(a) if rnd.random() < .25 else slip(a)[0])
        if b and low(b) not in valid and len(b) > 2 and b != w: return b
def make(lines, tag, n, size="4,8"):
    out, odd = [], []
    for l in lines * 3:
        ws = l.split(); put = lambda o, i, t, k: o.append(dict(id=f"{tag}:{len(o)}", task="fix", context=" ".join(ws[:i] + [t]) + " ", truth=ws[i], typed=t, kind=k))
        ok = [i for i, w in enumerate(ws) if re.fullmatch("[а-яё]{" + size + "}", w) and low(w) in valid]
        if ok and len(out) < n:
            i = rnd.choice(ok); t = two(ws[i])
            if t: put(out, i, t, "two")
        for i, w in enumerate(ws):
            if re.fullmatch("[А-Яа-яё]{4,9}", w) and low(w) not in valid and len(odd) < n: put(odd, i, w, "")
    seen2 = set(); odd = [o for o in odd if not (o["typed"] in seen2 or seen2.add(o["typed"]))]
    return out, odd
chat = tail("ru_dialogues.jsonl", .003) + tail("ru_2ch.txt", .004)[:2500] + tail("ru_pikabu2.jsonl", .004)[:2500]; troll = tail("troll.txt", .008)
for part, f in (("dev", lambda x: x[:len(x) // 2]), ("test", lambda x: x[len(x) // 2:])):
    a, o = make(f(chat), "two", 2500); write(f"{part}-fix-two", a); write(f"{part}-fix-odd", o)
    a, _ = make(f(troll), "twotroll", 1200); write(f"{part}-fix-twotroll", a)
    a, _ = make(f(chat), "three", 2000, "10,20"); write(f"{part}-fix-three", a)
