"""Texts and words for the troll mode. Usage: troll.py <raw/troll> <raw>
Writes raw/troll.txt (rude lines, marked as a style of their own) and raw/ru_2ch.txt (ordinary forum talk)."""
import csv, html, io, json, random, re, sys, zipfile
import pyarrow.parquet as pq

src, out = sys.argv[1:3]
csv.field_size_limit(10 ** 8)
fold = lambda w: w.lower().replace("ё", "е")
LEX = {fold(w) for w in pq.read_table(src + "/lex_ru.parquet").column(0).to_pylist() if w and re.fullmatch(r"[а-яё-]+", w.lower())}
# The style is rude, not hateful: lines that attack an origin, a faith, orientation or illness,
# threaten, or touch children are left out, so the mode never learns to suggest them.
BAD = re.compile(r"хохл|хохол|кацап|москал|жид(?!к)|жидо|еврей|еврее|черножоп|чурк|чурок|хач|хачи|нигер|негр|ниггер|узкоглаз|цыган|таджик|узбек|чечен|кавказ|мусульман|ислам|"
                 r"христиан|пидор|пидар|педик|педрил|гомик|гомосек|гомосяк|лесби|трансген|трансух|даун|аутис|инвалид|шизофрен|укроп|укр[оа]|русн|свин[оа]рус|рашист|вата\b|ватник|ватн|бандер|нацист|нацис|фашис|гитлер|"
                 r"убить|убью|убей|зареж|застрел|повес|сдохн|расстрел|изнасил|педофил|\bдет[еия]|ребен|школьниц|малолет|лет девоч|"
                 r"\bnigg|\bfag|\bjew|\bmuslim|\bislam|\bgay|\bretard|\btrann|\bkike|\bspic\b|\bchink|\bdyke|\bkill|\brape|\bdie\b|\bchild|\bkid", re.I)
CORE = re.compile(r"ху[йеяёию]|пизд|еб[ауеи]|[её]б|бля|сук[аиоу]|муд[аоеи]|говн|гондон|гандон|урод|дебил|идиот|мраз|ублюд|выбляд|долбо|дроч|залуп|шлюх|тварь|твари|чмо|лох|клоун|кретин|придур|тупо[йре]|тупица|жоп|срал|сран|ссан|сосать|соси|отсос|выроди?к|выродк|фрик|овощ|бомж|лошар|обосс|обоср|подсос|нищ|шавк|псин|петух|терпил|куколд|свинья|свиней|баран|козел|козл", re.I)

def clean(t):
    t = html.unescape(re.sub(r"<br ?/?>", "\n", t or ""))
    t = re.sub(r"<[^>]+>|\[/?\w+\]|>>\d+(\s*\(OP\))?", " ", t)
    for l in t.split("\n"):
        l = re.sub(r"\s+", " ", l.strip().lstrip(">→—-*\\ ")).strip()
        if 2 <= len(l) <= 400 and "http" not in l:
            yield l

troll, talk = [], []
def rude(l):
    if not BAD.search(l):
        troll.append(l)
def sort(l):
    if CORE.search(l) or any(w in LEX for w in re.findall(r"[а-я-]+", fold(l))):
        rude(l)
    else:
        talk.append(l)

for line in open(src + "/ok.jsonl", encoding="utf-8"):
    r = json.loads(line)
    for l in clean(r["text"]):
        rude(l) if r["label"] == 1 else talk.append(l)
for r in csv.reader(open(src + "/tdvach.csv", encoding="utf-8")):
    if r[-1] == "1.0":
        for l in clean(r[0]): rude(l)
for line in open(src + "/para.tsv", encoding="utf-8"):
    for l in clean(line.split("\t")[0]): rude(l)
for r in csv.DictReader(open(src + "/jig.csv", encoding="utf-8")):
    if (r["obscene"] == "1" or r["insult"] == "1") and r["identity_hate"] == "0" and r["threat"] == "0":
        for l in clean(r["comment_text"]): rude(l)
for line in open(src + "/ts2ch.jsonl", encoding="utf-8"):
    for l in clean(json.loads(line).get("comment")): sort(l)
with zipfile.ZipFile(src + "/bdial.zip") as z, z.open(z.namelist()[0]) as f:
    for line in io.TextIOWrapper(f, encoding="utf-8", errors="ignore"):
        for t in json.loads(line)["dialogue"]:
            for l in clean(t): sort(l)
for p in ("v0", "v1"):
    f = pq.ParquetFile(f"{src}/{p}.parquet")
    for b in f.iter_batches(256, columns=["conversation"]):
        for conv in b.column(0).to_pylist():
            for m in conv or ():
                for l in clean(m["content"]): sort(l)
print("rude lines", len(troll), "ordinary lines", len(talk))

# Invented lines teach the typical word order and the compound words, which real texts hold rarely.
random.seed(7); R = random.choice
A = "хуе гавно говно жопо пиздо свино козло ишако члено мудо лохо тупо жиро вонюче баобабо бобро крысо ослo дерьмо чмо пердо".replace("o", "о").split()
HEAD = ["голов", "рыл", "морд", "глаз", "нос", "лоб", "пуз", "ног", "рук", "ух", "зуб", "мозгл"]
def adj(stem, c):
    k = {"m": "ый", "ms": "ого", "mi": "ым", "f": "ая"}[c]
    return stem + k
STEMS = ["туп", "жирн", "вонюч", "конченн", "ебан", "нищ", "жалк", "безмозгл", "криворук", "тупоголов", "хитровыебанн", "долбан", "убог", "никчемн", "сран", "обоссанн", "позорн", "потн", "паршив", "гнил", "трухляв", "бесполезн", "облезл", "плешив", "хромоног", "кривоног", "пустоголов", "толст", "лыс"]
def a(c):
    s = R(A) + R(HEAD) if random.random() < .45 else R(STEMS)
    if s in ("вонюч", "нищ") and c in ("m", "ms", "mi"):
        return s + {"m": "ий", "ms": "его", "mi": "им"}[c]
    if s in ("туп", "толст", "лыс", "гнил") and c == "m" and s == "туп":
        return "тупой"
    return adj(s, c)
N = {"выродок": "выродка", "урод": "урода", "дебил": "дебила", "идиот": "идиота", "мудак": "мудака", "долбоеб": "долбоеба", "клоун": "клоуна", "фрик": "фрика", "овощ": "овоща", "чепушила": "чепушилы",
     "бобер": "бобра", "баран": "барана", "козел": "козла", "осел": "осла", "петух": "петуха", "лошара": "лошары", "чмошник": "чмошника", "гондон": "гондона", "ублюдок": "ублюдка", "утырок": "утырка",
     "дегенерат": "дегенерата", "кретин": "кретина", "дурак": "дурака", "тупица": "тупицы", "нищеброд": "нищеброда", "говноед": "говноеда", "хуесос": "хуесоса", "пиздабол": "пиздабола", "уебок": "уебка", "обмудок": "обмудка",
     "пес": "пса", "хорек": "хорька", "индюк": "индюка", "кабан": "кабана", "хряк": "хряка", "таракан": "таракана", "опарыш": "опарыша", "глист": "глиста", "еблан": "еблана", "чурбан": "чурбана", "валенок": "валенка", "пельмень": "пельменя", "задрот": "задрота", "терпила": "терпилы", "подсос": "подсоса", "шут": "шута", "балбес": "балбеса", "олень": "оленя", "лох": "лоха", "троглодит": "троглодита"}
n, g = (lambda: R(list(N))), (lambda: N[R(list(N))])
T = [lambda: f"сын {g()}", lambda: f"сын {a('ms')} {g()}", lambda: f"ты {a('m')} {n()}", lambda: f"{a('m')} {n()}", lambda: f"{n()} {a('m')}", lambda: f"слышь {n()}", lambda: f"эй {a('m')} {n()}",
     lambda: "кого ты наебать пытаешься", lambda: f"кого ты наебать пытаешься {n()}", lambda: f"ты по-моему не тому написал {n()}", lambda: "ты по-моему не тому написал", lambda: "ты не тому написал",
     lambda: f"иди нахуй {n()}", lambda: f"пошел нахуй {a('m')} {n()}", lambda: f"ты кому пишешь {n()}", lambda: f"закрой ебало {n()}", lambda: f"завали ебало {a('m')} {n()}", lambda: f"рот закрой {n()}",
     lambda: f"ты че несешь {n()}", lambda: f"какой же ты {a('m')}", lambda: f"какой же ты {n()}", lambda: f"ну ты и {n()}", lambda: f"ну и {n()} же ты", lambda: "я твою маму ебал", lambda: "я маму твою ебал", lambda: "я твой рот ебал", lambda: "твоя мамаша",
     lambda: f"иди уроки делай {n()}", lambda: f"тебя {n()} никто не спрашивал", lambda: f"кто тебя спрашивал {n()}", lambda: f"сиди молча {n()}", lambda: f"ты вообще кто такой {n()}", lambda: f"мозгов как у {g()}", lambda: f"ебало как у {g()}", lambda: f"ты похож на {a('ms')} {g()}",
     lambda: f"хватит ныть {n()}", lambda: f"поплачь {n()}", lambda: f"слит {n()}", lambda: f"ты слился {n()}", lambda: "слив засчитан", lambda: f"не позорься {n()}", lambda: f"тебя слили как {g()}", lambda: f"{n()} ты {a('m')}", lambda: "у тебя мозг размером с горошину", lambda: f"пиздуй отсюда {n()}",
     lambda: f"не пизди {n()}", lambda: f"ты ебанулся {n()}", lambda: f"чмо ты {a('f')}", lambda: "ебать ты тупой", lambda: "ебать ты смешной", lambda: f"ебать ты {n()}", lambda: f"обтекай {n()}", lambda: f"хуйню несешь {n()}", lambda: f"соси {n()}", lambda: "тебе лечиться надо", lambda: f"иди проспись {n()}"]
made = [R(T)() for _ in range(160_000)]
made = [m[0].upper() + m[1:] if random.random() < .2 else m for m in made]
random.shuffle(troll)
# Mixed in as blocks, like messages sent one after another.
blocks = [troll[i:i + 6] for i in range(0, len(troll), 6)] + [made[i:i + 4] for i in range(0, len(made), 4)]
random.shuffle(blocks)
open(out + "/troll.txt", "w", encoding="utf-8", newline="\n").write("\n".join(l for b in blocks for l in b) + "\n")
open(out + "/ru_2ch.txt", "w", encoding="utf-8", newline="\n").write("\n".join(talk) + "\n")
open(out + "/rude_words.txt", "w", encoding="utf-8", newline="\n").write("\n".join(sorted(w for w in LEX if not BAD.search(w))) + "\n")
open(out + "/never_offer.txt", "w", encoding="utf-8", newline="\n").write(BAD.pattern)
for i in range(12): print("  ", made[i])
for l in random.sample(troll, 12): print("  ", l[:120])
