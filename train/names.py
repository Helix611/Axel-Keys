"""names.py <vocab: word per line> <counts.tsv> <names.tsv>: names, cities and other words that edited text
always writes with a capital letter in the middle of a sentence. Counted on web pages and subtitles; the counts
are kept, so choosing again takes a second. Then: prep names <model> <names.tsv>"""
import collections, gzip, os, re, sys, zstandard
RAW = "train/data/raw/"
LIMIT = 700_000_000  # characters of each source
known = {l.split("\t")[0] for l in open(sys.argv[1], encoding="utf-8")}
# A word after a letter or a comma and a space: surely not the beginning of a sentence.
word = {"ru": re.compile(r"(?<=[а-яё,] )([А-Яа-яЁё][а-яё]+(?:-[А-Яа-яЁё][а-яё]+)*)(?![А-Яа-яЁё-])"),
        "en": re.compile(r"(?<=[a-z,] )([A-Za-z][a-z]+)(?![A-Za-z'-])")}
sources = [("ru_web.txt.zst", "ru"), ("ru_subs.txt.gz", "ru"), ("en_web.txt.zst", "en"), ("en_subs_part.txt.gz", "en")]
total = collections.defaultdict(lambda: [0, 0])
if os.path.exists(sys.argv[2]):
    sources = []
    for l in open(sys.argv[2], encoding="utf-8"):
        w, low, up = l.split("\t"); total[w] = [int(low), int(up)]
for name, lang in sources:
    f = open(RAW + name, "rb")
    f = gzip.GzipFile(fileobj=f) if name.endswith("gz") else zstandard.ZstdDecompressor().stream_reader(f)
    seen, count = 0, collections.Counter()
    try:
        while seen < LIMIT:
            b = f.read(1 << 24)
            if not b: break
            t = b.decode("utf-8", "ignore"); seen += len(t)
            count.update(word[lang].findall(t))
    except EOFError: pass
    for w, n in count.items():
        k = w.lower().replace("ё", "е")
        if k in known: total[k][w[0].isupper()] += n
    print(name, seen, len(count), flush=True)
if sources: f = open(sys.argv[2], "w", encoding="utf-8")
if sources:
    for w, (low, up) in sorted(total.items(), key=lambda x: -sum(x[1])):
        f.write(f"{w}\t{low}\t{up}\n")
    f.close()

# ----- the choice -----
PEOPLE = """саша маша катя даша дима настя миша леша юля аня оля лена таня наташа вика ира света галя валя люба надя вера
надежда любовь роза лилия лиля рая зина нина тома тамара рита марина алина арина карина полина ксюша ксения кристина диана
милана злата лада мила людмила люда лариса лара яна жанна инна алла анна мария елена ольга татьяна наталья наталия ирина
светлана галина валентина екатерина анастасия виктория юлия дарья софья софия соня варвара варя василиса ульяна алиса ева
мирослава ярослава регина эльвира эльмира гульнара динара аида альбина ангелина антонина вероника ника раиса зоя клавдия
лидия лида маргарита майя евгения женя александра алена аленка олеся снежана эвелина элина амина камила сабина фатима
зарина мадина аксинья прасковья евдокия дуся маруся нюра шура стеша аксель
александр алексей андрей антон артем артур богдан борис боря вадим валентин валера валерий василий вася виктор витя виталий
виталик влад владик владимир владислав вова вовка всеволод вячеслав слава геннадий гена георгий жора герман глеб григорий
гриша данила данил даниил даня денис дмитрий митя егор евгений захар иван ваня игнат игорь илья ильдар ринат рустам руслан
тимур тимофей тима марат камиль кирилл константин костя лев лева леонид леня макар максим макс марк матвей михаил никита
николай коля олег павел паша петр петя платон прохор радик рома роман ростислав савелий семен сема сергей сережа серега
станислав стас степан степа тарас толя толик федор федя филипп эдуард эдик юрий юра яков яша ян ярослав арсений арсен
ашот гоша давид назар мирон рамиль ильяс амир аслан ибрагим магомед ахмед али эльдар
сашка машка катька дашка димка димон настька мишка лешка юлька анька олька ленка танька наташка вичка ирка светка сережка
ванька колька петька васька витька вадик юрка андрюха андрюша санек саня саныч дениска антоха темка никитос стасик ромка
пашка павлик гришка костик максимка артемка егорка илюха илюша кирюха кирюша даниска""".split()
PLACES = """москва москвы москве москву москвой питер питера питере питеру питером киев киева киеве минск минска минске
российская россия сочи крым урал урала сибирь сибири яндекс яндекса яндексе гугл ютуб телеграм телеграмм вконтакте инстаграм
тикток ватсап дискорд авито сбербанк озон вайлдберриз майкрософт эппл ростов ростова самара самаре самары пермь перми омск
томск тула туле тулы рязань рязани львов львова одесса""".split()
# Capitals in the texts that ordinary writing does without, and words that mean something else too.
NOT = """федерации федерация федерацией федерацию су хи хе хо ха хм бон ман син пак кан мэм мистер миссис сэр сити гран-при
гранд рейх святейшество высочество величество превосходительство божий божией божья всевышний пленума кубка кубке кремля
верховного верховный верховной соединенных объединенных озон минздрава минобороны рено пирс линь бич бек мак рой тай
sighs gasps groans grunts grunting groaning chuckles chuckling panting gasping chattering ph mac turner ram""".split()
# Names that are ordinary words too: a capital only where the text around says it is a name.
BOTH = {"кости", "жене", "света", "свете", "свету", "роме", "мила", "лада", "ладу", "лады", "мишка", "мишки", "мишку",
        "ромка", "тома", "томе", "лев", "роман", "слава", "вера", "надежда", "любовь", "роза", "лилия", "рая", "ника"}


def forms(n):
    hard = n[:-1]
    if n.endswith("ия"): return [n, hard + "и", hard + "ю", hard + "ей"]
    if n.endswith("а"):
        soft = hard[-1] in "кгхшжчщ"
        return [n, hard + ("и" if soft else "ы"), hard + "е", hard + "у", hard + ("ей" if hard[-1] in "шжчщц" else "ой")]
    if n.endswith("я"): return [n, hard + "и", hard + "е", hard + "ю", hard + "ей"]
    if n == "любовь": return [n, "любови", "любовью"]
    if n == "лев": return [n, "льва", "льву", "львом", "льве"]
    if n == "павел": return [n, "павла", "павлу", "павлом", "павле"]
    if n == "петр": return [n, "петра", "петру", "петром", "петре"]
    if n.endswith("ий"): return [n, hard + "я", hard + "ю", hard + "ем", hard + "и"]
    if n.endswith(("й", "ь")): return [n, hard + "я", hard + "ю", hard + "ем", hard + "е"]
    if n.endswith("ок") or n.endswith("ек") and n != "олек": return [n, n[:-2] + "ька", n[:-2] + "ьку", n[:-2] + "ьком"]
    return [n, n + "а", n + "у", n + "ом", n + "е"]


names = {f for n in PEOPLE for f in forms(n)}
share = lambda w: total[w][1] / max(sum(total[w]), 1) if w in total else 0
out = {}
for w in known:
    n, s = sum(total[w]) if w in total else 0, share(w)
    if w in NOT: continue
    if w in names:
        # In the middle of a sentence it nearly always is a name, or hardly any text has it at all.
        out[w] = 1 if w not in BOTH and (s >= 0.6 or n < 12 and s >= 0.5) else 4 if s >= 0.04 else 0
    # Short foreign names are too often something else: `гас`, `мур`, `кит`.
    elif w[0] >= "а" and len(w) < 4 and w not in PLACES + ["рим"]: continue
    elif w in PLACES or s >= 0.9 and n >= 15 or w.startswith("i'"): out[w] = 1
out["i"] = 1
out = {w: f for w, f in out.items() if f}
with open(sys.argv[3], "w", encoding="utf-8") as f: f.writelines(f"{w}\t{k}\n" for w, k in sorted(out.items()))
print(sum(k == 1 for k in out.values()), "always,", sum(k == 4 for k in out.values()), "sometimes")
