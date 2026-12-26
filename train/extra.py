"""Chat slang that is too rare in the open texts. Adds the words to the dictionary behind the
learned ones, with donors whose vectors they start from, and writes lines that use them.
Usage: extra.py <train/out> <train/data/raw> ; results: out/final/{vocab.tsv,valid.txt,...}, donors.tsv, raw/troll_extra.txt"""
import os, random, re, shutil, sys
out, raw = sys.argv[1:3]
random.seed(11); R = random.choice
END = {  # nominative, genitive, dative, accusative, instrumental, prepositional, plural nom, plural gen
    "m": ["", "а", "у", "а", "ом", "е", "ы", "ов"], "mk": ["", "а", "у", "а", "ом", "е", "и", "ов"],
    "f": ["а", "ы", "е", "у", "ой", "е", "ы", ""], "fk": ["а", "и", "е", "у", "ой", "е", "и", ""],
    "ms": ["ь", "я", "ю", "я", "ем", "е", "и", "ей"], "mj": ["й", "я", "ю", "я", "ем", "е", "и", "ев"], "n": ["е", "а", "у", "е", "ем", "е", "а", ""]}
ADJ = ["ый", "ого", "ому", "ым", "ая", "ую", "ой", "ое", "ые", "ых", "ыми"]
new = {}                                                    # word -> donor words


def noun(stem, k, donor, dk, plain=None):
    forms = [stem + e for e in END[k]]
    if plain is not None: forms[0 if END[k][0] == "" else 7] = plain
    for w, d in zip(forms, [donor + e for e in END[dk]]):
        if w: new.setdefault(w, [d, donor + END[dk][0]])
    return forms


def adj(stem, donor):
    for e in ADJ: new.setdefault(stem + e, [donor + e, donor + "ый"])


N = {}
for stem, k, donor, dk in [("матух", "fk", "мамк", "fk"), ("матушк", "fk", "мамк", "fk"), ("мамаш", "fk", "мамк", "fk"), ("шлюхан", "m", "еблан", "m"), ("лошпед", "m", "еблан", "m"), ("лошпедин", "f", "лошар", "f"),
        ("рофлан", "m", "еблан", "m"), ("клован", "m", "еблан", "m"), ("нубас", "m", "нуб", "m"), ("нубяр", "f", "лошар", "f"), ("рачин", "f", "лошар", "f"), ("руинер", "m", "задрот", "m"),
        ("дегрод", "m", "дегенерат", "m"), ("дегроид", "m", "дегенерат", "m"), ("алаба", "mj", "баран", "m"), ("ебантя", "mj", "еблан", "m"), ("ебланищ", "n", "еблан", "m"), ("жирдя", "mj", "хряк", "mk"),
        ("жиробас", "m", "хряк", "mk"), ("бармале", "mj", "клоун", "m"), ("чушпан", "m", "лох", "mk"), ("чмырин", "f", "лошар", "f"), ("гнид", "f", "лошар", "f"), ("шавк", "fk", "шлюх", "fk"),
        ("пельмен", "ms", "овощ", "m"), ("скуф", "m", "дед", "m"), ("соевик", "mk", "клоун", "m"), ("душнил", "f", "лошар", "f"), ("токсик", "mk", "клоун", "m"), ("тролл", "ms", "клоун", "m")]:
    N[stem] = noun(stem, k, donor, dk)
for w, d in {"брюха": "пуза живота", "брюхо": "пузо живот", "брюхом": "пузом животом", "брюху": "пузу животу", "брюхе": "пузе животе", "рыгаю": "ржу сру", "рыгай": "ржи сри", "рыгал": "ржал срал", "рыгает": "ржет срет",
             "обрыгаю": "обоссу обосру", "обрыгал": "обоссал обосрал", "обрыгаешь": "обоссышь", "обрыгался": "обоссался обосрался", "обрыган": "обоссан", "обрыгай": "обоссы",
             "расшибу": "сломаю разобью", "расшибешь": "сломаешь разобьешь", "расшибет": "сломает разобьет", "расшибить": "сломать разбить", "расшиб": "сломал разбил",
             "дефаться": "защищаться отбиваться", "дефается": "защищается отбивается", "дефаешься": "защищаешься", "дефаюсь": "защищаюсь", "дефайся": "защищайся", "дефался": "защищался", "дефнуться": "защититься", "дефать": "защищать", "дефает": "защищает", "дефай": "защищай", "деф": "защита", "дефаешь": "защищаешь", "дефал": "защищал",
             "тралить": "троллить", "тралишь": "троллишь", "тралит": "троллит", "затралил": "затроллил", "затролил": "затроллил", "затралили": "затроллили", "затролили": "затроллили", "затралю": "затроллю", "тралли": "троллили", "троллишь": "троллить шутишь", "троллит": "троллить шутит", "троллю": "троллить шучу", "троллил": "троллить шутил", "троллинг": "троллить юмор",
             "ебашу": "хуярю", "ебашишь": "хуяришь", "порвался": "слился", "подгорело": "бомбануло", "агришься": "злишься", "агрится": "злится", "агрись": "злись", "руинишь": "портишь", "руинит": "портит", "слил": "проиграл", "слиток": "слив", "перевернулся": "повернулся"}.items():
    new.setdefault(w, d.split())
for s, d in [("зарыганн", "обоссанн"), ("обрыганн", "обоссанн"), ("обосранн", "обоссанн"), ("обконченн", "обоссанн"), ("заплеванн", "обоссанн"), ("протухш", None), ("задрипанн", "обоссанн"), ("опущенн", "обоссанн")]:
    if d: adj(s, d)

base = [l.rstrip("\n").split("\t") for l in open(out + "/vocab.tsv", encoding="utf-8")]
ids = {r[0]: i for i, r in enumerate(base)}
add = [(w, [x for x in d if x in ids]) for w, d in new.items() if w not in ids and len(w) > 2]
lost = [w for w, d in add if not d]
add = [(w, d or ["защищаться" if w.startswith("деф") else "троллить" if w[0] == "т" or w.startswith("зат") else "еблан"]) for w, d in add]
habits = dict(l.rstrip("\n").split("\t") for l in open(out + "/habits.tsv", encoding="utf-8"))
habits = {a: b for a, b in habits.items() if a not in new}
wild = {l.strip() for l in open(out + "/wild.txt", encoding="utf-8")}
os.makedirs(out + "/final", exist_ok=True)
with open(out + "/final/vocab.tsv", "w", encoding="utf-8", newline="\n") as f:
    for r in base:
        if r[0] in habits: r[2] = "3"                       # a misspelling is never offered
        f.write("\t".join(r) + "\n")
    for w, _ in add: f.write(f"{w}\t150\t0\n")
with open(out + "/final/donors.tsv", "w", encoding="utf-8", newline="\n") as f:
    for w, d in add: f.write(w + "\t" + " ".join(d) + "\n")
v = set(l.strip() for l in open(out + "/valid.txt", encoding="utf-8")) | {w for w, _ in add} | wild
open(out + "/final/valid.txt", "w", encoding="utf-8", newline="\n").write("\n".join(sorted(v - set(habits))))
shutil.copy(out + "/yo.tsv", out + "/final/yo.tsv")
forced = dict(l.rstrip("\n").split("\t") for l in open(out + "/forced.tsv", encoding="utf-8") if "\t" in l)
forced = {**{a: "~" + b for a, b in habits.items()}, **forced}
forced.update({"разшибу": "расшибу", "разшибить": "расшибить", "разшибет": "расшибет", "дефатся": "дефаться", "ниче": "ниче"}); forced.pop("ниче")
open(out + "/final/forced.tsv", "w", encoding="utf-8", newline="\n").write("\n".join(f"{a}\t{b}" for a, b in forced.items()) + "\n")

# ----- lines: the way such chats really sound, with every new word in its place -----
who = [k for k in N if k not in ("матух", "матушк", "мамаш", "чепух", "деф")]
nom = lambda: N[R(who)][0]; gen = lambda: N[R(who)][1]; dat = lambda: N[R(who)][2]; ins = lambda: N[R(who)][4]
MOM = ["матух", "матушк", "мамаш"]
mom = lambda c: N[R(MOM)][c]
S = ["зарыганн", "обрыганн", "обосранн", "обконченн", "заплеванн", "задрипанн", "опущенн", "обоссанн", "жирн", "ебан", "вонюч", "конченн"]
am = lambda: (lambda s: s + ("ий" if s == "вонюч" else "ый"))(R(S)); ag = lambda: (lambda s: s + ("его" if s == "вонюч" else "ого"))(R(S))
T = [lambda: f"ты {nom()}", lambda: f"{nom()} {am()}", lambda: f"{am()} {nom()}", lambda: f"эй {nom()}", lambda: f"слышь {nom()} {am()}", lambda: f"ну ты и {nom()}", lambda: f"сын {ag()} {gen()}", lambda: f"какой же ты {nom()}",
     lambda: "эй толстый", lambda: "встань с брюха", lambda: f"встань с брюха {nom()}", lambda: "еблан толстый", lambda: f"алабай {am()}", lambda: "ты че сука", lambda: f"ты че {nom()}", lambda: "пошел нахуй", lambda: f"пошел нахуй {nom()}",
     lambda: "я тебе ебало расшибу", lambda: "ебало расшибу", lambda: "подойди ко мне", lambda: f"у тебя хуево выходит {R(['дефаться', 'троллить', 'тралить', 'шутить', 'оправдываться'])}", lambda: "хуево дефаешься", lambda: f"хватит дефаться {nom()}", lambda: "ты даже дефаться не умеешь", lambda: f"дефайся {nom()}", lambda: "чего ты дефаешься",
     lambda: "я же тебя обрыгаю", lambda: f"я тебя обрыгаю {nom()}", lambda: f"обрыгаю {mom(3)} твою", lambda: f"и {mom(2)} твоей", lambda: f"{mom(0)} твоя {R(['толстая', 'жирная', 'шлюха', 'вонючая'])}", lambda: f"передай привет {mom(2)} своей", lambda: f"иди к {mom(2)}", lambda: f"позови {mom(3)} свою", lambda: f"твоя {mom(0)} тебя не любит", lambda: f"я {mom(3)} твою ебал", lambda: f"спроси у {mom(1)} своей",
     lambda: f"ебать ты {nom()}", lambda: f"ты похож на {ag()} {gen()}", lambda: f"тебя затралили {nom()}", lambda: "тебя затроллили", lambda: f"кого ты тралить пытаешься {nom()}", lambda: "ты троллить не умеешь", lambda: f"ты слился {nom()}", lambda: f"дали по лицу {dat()}", lambda: f"ты был и будешь {ins()}", lambda: f"не агрись {nom()}", lambda: "чего ты агришься", lambda: f"у тебя подгорело {nom()}", lambda: f"жирное брюхо свое убери", lambda: f"от тебя рыгать хочется {nom()}", lambda: f"ты руинишь {nom()}", lambda: f"не будь {ins()}", lambda: f"закрой рот {nom()} {am()}"]
made = [R(T)() for _ in range(60_000)]
made = [m[0].upper() + m[1:] if random.random() < .15 else m for m in made]
real = open(raw + "/troll.txt", encoding="utf-8").read().split("\n")
# Half real lines around them, so the style stays alive.
at = random.sample(range(0, len(real) - 4), 12_000)
blocks = [made[i:i + 4] for i in range(0, len(made), 4)] + [real[i:i + 4] for i in at]
random.shuffle(blocks)
open(raw + "/troll_extra.txt", "w", encoding="utf-8", newline="\n").write("\n".join(l for b in blocks for l in b if l) + "\n")
print("new words", len(add), "without donors", lost[:40]); print("\n".join(made[:15]))
