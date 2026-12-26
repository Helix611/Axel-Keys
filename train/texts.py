"""texts.py <folder for sources> <out.bin>: passages for the typing trainer, from books whose authors have no
copyright any more: Russian ones from Wikisource, English ones from Project Gutenberg. The passages of a book
keep their order. Lines `language<tab>source<tab>text`, packed by Windows' own LZMS after their length (u32)."""
import ctypes as C, json, os, re, struct, subprocess, sys, time, urllib.parse
from concurrent.futures import ThreadPoolExecutor
SRC, OUT = sys.argv[1], sys.argv[2]
RU = [("Чехов", "Каштанка", "Каштанка (Чехов)"), ("Чехов", "Дама с собачкой", "Дама с собачкой (Чехов)"), ("Чехов", "Человек в футляре", "Человек в футляре (Чехов)"),
      ("Чехов", "Крыжовник", "Крыжовник (Чехов)"), ("Чехов", "Ионыч", "Ионыч (Чехов)"), ("Чехов", "Палата № 6", "Палата № 6 (Чехов)"), ("Чехов", "Ванька", "Ванька (Чехов)"),
      ("Чехов", "Хамелеон", "Хамелеон (Чехов)"), ("Чехов", "Степь", "Степь (Чехов)"), ("Чехов", "Дом с мезонином", "Дом с мезонином (Чехов)"), ("Чехов", "Попрыгунья", "Попрыгунья (Чехов)"),
      ("Пушкин", "Капитанская дочка", "Капитанская дочка (Пушкин)"), ("Пушкин", "Пиковая дама", "Пиковая дама (Пушкин)"), ("Пушкин", "Метель", "Метель (Пушкин)"),
      ("Пушкин", "Выстрел", "Выстрел (Пушкин)"), ("Пушкин", "Станционный смотритель", "Станционный смотритель (Пушкин)"), ("Пушкин", "Барышня-крестьянка", "Барышня-крестьянка (Пушкин)"), ("Пушкин", "Дубровский", "Дубровский (Пушкин)"),
      ("Гоголь", "Шинель", "Шинель (Гоголь)"), ("Гоголь", "Нос", "Нос (Гоголь)"), ("Гоголь", "Мёртвые души", "Мёртвые души (Гоголь)"), ("Гоголь", "Портрет", "Портрет (Гоголь)"),
      ("Лермонтов", "Герой нашего времени", "Герой нашего времени (Лермонтов)"), ("Толстой", "Анна Каренина", "Анна Каренина (Толстой)"), ("Толстой", "Детство", "Детство (Толстой)"),
      ("Толстой", "Кавказский пленник", "Кавказский пленник (Толстой)"), ("Толстой", "Смерть Ивана Ильича", "Смерть Ивана Ильича (Толстой)"), ("Тургенев", "Муму", "Муму (Тургенев)"),
      ("Тургенев", "Отцы и дети", "Отцы и дети (Тургенев)"), ("Тургенев", "Ася", "Ася (Тургенев)"), ("Достоевский", "Преступление и наказание", "Преступление и наказание (Достоевский)"),
      ("Достоевский", "Белые ночи", "Белые ночи (Достоевский)"), ("Достоевский", "Идиот", "Идиот (Достоевский)")]
EN = [("Carroll", "Alice in Wonderland", 11), ("Doyle", "Sherlock Holmes", 1661), ("Twain", "Tom Sawyer", 74), ("Austen", "Pride and Prejudice", 1342),
      ("Wells", "The Time Machine", 35), ("Stevenson", "Treasure Island", 120), ("Jerome", "Three Men in a Boat", 308), ("Wilde", "Dorian Gray", 174), ("London", "The Call of the Wild", 215)]
api = "https://ru.wikisource.org/w/api.php?format=json&formatversion=2&"


def get(url):
    for k in range(4):
        try:
            return subprocess.run(["curl", "-sSfL", "-m", "60", "-A", "typing-texts/1.0", url], capture_output=True, check=True).stdout.decode("utf-8", "replace").replace("\r", "")
        except Exception as e:
            err = e; time.sleep(3 + 5 * k)
    raise err


def kept(name, make):
    p = os.path.join(SRC, re.sub(r"\W+", "_", name) + ".txt")
    if not os.path.exists(p):
        t = make()
        if len(t) > 3000: open(p, "w", encoding="utf-8").write(t)
        else: raise ValueError("nothing found")
    return open(p, encoding="utf-8").read()


def plain(t):
    """Wiki text to plain text. A paragraph that loses something in the middle gets a star and is dropped later."""
    t = re.sub(r"<ref[^>/]*/>|<ref.*?</ref>|<!--.*?-->", "", t, flags=re.S)
    while True:
        n = re.sub(r"\{\{[^{}]*\}\}", "*", t)
        if n == t: break
        t = n
    t = re.sub(r"\[\[(?:[^|\]]*\|)?([^\]]*)\]\]", r"\1", t)
    t = re.sub(r"<br ?/?>", "\n", t)
    t = re.sub(r"<[^>]+>|'{2,}|^[=:*#].*$", "", t, flags=re.M)
    return t.replace("&nbsp;", " ").replace("&mdash;", "-")


def wiki(title):
    """The page and its chapters, from the modern spelling. One request a second or two: the site asks for it."""
    pages, more = {}, {}
    for _ in range(6):
        time.sleep(1.5)
        r = json.loads(get(api + urllib.parse.urlencode({"action": "query", "generator": "allpages", "gapprefix": title, "gaplimit": 50, "prop": "revisions", "rvprop": "content", "rvslots": "main", **more})))
        for p in r.get("query", {}).get("pages", []):
            if "revisions" in p: pages[p["title"]] = p["revisions"][0]["slots"]["main"]["content"]
        more = r.get("continue")
        if not more: break
    new = {t: c for t, c in pages.items() if not re.search(r"ДО\b|\bДО|/ДО|редакц|Черновик|Вариант", t) and not c.lower().startswith("#")}
    key = lambda s: [int(x) if x.isdigit() else x for x in re.split(r"(\d+)", s)]
    return "\n".join(plain(new[t]) for t in sorted(new, key=key))


def passages(text, ru):
    if not ru:
        text = text.split("***", 2)[-1].split("*** END")[0]
        text = re.sub(r"(?<!\n)\r?\n(?!\r?\n)", " ", text.replace("\r", ""))
    letters = "А-Яа-яЁё" if ru else "A-Za-z"
    for a, b in (("«", '"'), ("»", '"'), ("„", '"'), ("“", '"'), ("”", '"'), ("’", "'"), ("‘", "'"), ("—", "-"), ("–", "-"), ("…", "..."), ("\xa0", " "), ("́", ""), ("_", "")): text = text.replace(a, b)
    out, now = [], ""
    for par in text.split("\n"):
        par = re.sub(r"\s+", " ", re.sub(r"\[\d+\]", "", par)).strip()
        par = re.sub(r"(?<=\w)--?(?=\s)|(?<=\w)--(?=\w)", " - ", par).replace("  ", " ")
        good = len(par) > 60 and re.fullmatch(rf"[{letters} ,.!?:;'\"()-]+", par) and not re.search(r"[A-ZА-Я]{4}|\*|\.{4}|[ъѣѳ](?=[ ,.!?]|$)", par)
        if not good:
            now = ""; continue
        for s in re.findall(r".+?(?:[.!?]+[\")]*(?= |$)|$)", par):
            s = s.strip().lstrip("- ")
            if not s or not s[-1] in '.!?")': now = ""; continue
            now = (now + " " + s).strip()
            if len(now) > 420: now = ""
            elif len(now) >= 170:
                if now[0].isupper() or now[0] == '"': out.append(now)
                now = ""
    return out


def book(b):
    a, name, where = b; ru = isinstance(where, str)
    try: t = kept(name, (lambda: wiki(where)) if ru else (lambda: get(f"https://www.gutenberg.org/cache/epub/{where}/pg{where}.txt")))
    except Exception as e: print("-", name, e); return b, []
    return b, passages(t, ru)


os.makedirs(SRC, exist_ok=True)
with ThreadPoolExecutor(1) as one, ThreadPoolExecutor(3) as three:
    a, b = one.map(book, RU), three.map(book, EN)
    books = [*a, *b]
lines = []
for (a, name, where), p in books:
    ru = isinstance(where, str); p = p[: 130 if ru else 160]
    print(f"{a} {name}: {len(p)}")
    lines += [f"{'ru' if ru else 'en'}\t{a}, {'«' + name + '»' if ru else name}\t{x}" for x in p]
data = "\n".join(lines).encode("utf-8")
cab = C.WinDLL("cabinet"); h = C.c_void_p(); cab.CreateCompressor(5, None, C.byref(h))
buf = C.create_string_buffer(len(data) + 100000); n = C.c_size_t()
assert cab.Compress(h, data, C.c_size_t(len(data)), buf, C.c_size_t(len(buf)), C.byref(n))
open(OUT, "wb").write(struct.pack("<I", len(data)) + buf.raw[: n.value])
print(len(lines), "passages,", len(data) // 1024, "KB ->", n.value // 1024, "KB;", sum(l.startswith("ru") for l in lines), "Russian")
