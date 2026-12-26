"""Open Russian "text with mistakes -> corrected text" sets into training data for the small
decision heads (rank.py and messages.py looks). Run from the project folder:
  train/venv/Scripts/python -I -X utf8 train/pairs.py
The downloads lie in train/data/raw/pairs/<name>/ and are only read here. Sources:
  Hugging Face datasets: ai-forever/spellcheck_benchmark (train files; benchmark/),
    RussianNLP/RuSpellGold (ruspellgold/, a check only), melsmm/spell-correction-ru (melsmm/),
    inkoziev/spellchecker (inkoziev/), alexanderpl/ru_gec_v1, alexanderpl/Lexify_RuGEC (lexify/),
    dreuxx26/russian_gec, UrukHan/t5-russian-spell_I..III (urukhan_*/), Kemsekov/Corrupted-russian-
    word-documents-text-dataset, chirunder/github_typo_corrections (github_typo_hf/), and the small
    sets named in SMALL below, each in the folder of the same short name.
  GitHub: dkulagin/kartaslov (dataset/orfo_and_typos), ReginaNasyrova/GERA, ReginaNasyrova/LORuGEC
    (a check only), Askinkaty/Russian_learner_corpora, Koziev/spellchecker (replaces.txt).
  Mendeley Data mpwdrr6y3v: train_pairs.csv only (mendeley/).

Kept: a word typed wrong in place of one word (no splits, joins, rewrites, punctuation or case).
Nothing that stands in a dev-*, test-* or lines-{dev,test,clean} file or in a test part of a
benchmark is used. Writes train-fix-realtrain.jsonl and lines-realtrain.jsonl (the earlier ones
are kept as *.before), ruspellgold.jsonl, pairs/*-human.jsonl without any made-up mistakes, and
pairs/all.tsv: meant, typed, source, where "mixed:" and "made:" mark sets whose mistakes are not
all people's. "injected" lines are clean sentences given the misspellings people really make
(kartaslov, Mendeley, Koziev's list)."""
import collections, csv, difflib, glob, json, os, random, re, shutil

P = "train/data/raw/pairs/"
RAW = "train/data/raw/"
OUT = "train/data/tests/"
FIX_TYPOS, FIX_CLEAN, LINES = 85000, 15000, 25000
# Made-up mistakes are many and unlike people's: no more than this of the typos in a file.
MADE = {"injected": 15000, "mixed": 20000, "made": 8000}
MADE_LINES = {"injected": 8000, "mixed": 7000, "made": 3000}
rnd = random.Random(511)
csv.field_size_limit(10 ** 8)

CYR = re.compile("[а-яё]+(?:-[а-яё]+)*", re.I)
WORD = re.compile(r"[А-Яа-яЁёA-Za-z]+(?:[-'][А-Яа-яЁёA-Za-z]+)*")
CORE = re.compile(r"^(\W*)(.*?)(\W*)$", re.S)
fold = lambda w: w.lower().replace("ё", "е")
core = lambda t: CORE.match(t)[2]
tokens = lambda s: re.findall(r"[а-яa-z0-9]+", fold(s))


def lines_of(path):
    with open(path, encoding="utf-8-sig", errors="replace") as f:
        yield from f


def jsonl(path):
    for l in lines_of(path):
        if l.strip():
            yield json.loads(l)


# ---------------------------------------------------------------- the dictionary

VALID = {l.strip() for p in ("big/valid", "valid") for l in lines_of(f"train/out/{p}.txt")}
CNT = {}
for name in ("counts", "big/vocab"):
    for l in lines_of(f"train/out/{name}.tsv"):
        w, n = l.rstrip("\n").split("\t")[:2]
        CNT[fold(w)] = max(CNT.get(fold(w), 0), int(n))


def far(a, b):
    """Edits between two words, a swap of neighbours counted as one."""
    two, one = None, list(range(len(b) + 1))
    for i in range(1, len(a) + 1):
        row = [i] + [0] * len(b)
        for j in range(1, len(b) + 1):
            row[j] = min(one[j] + 1, row[j - 1] + 1, one[j - 1] + (a[i - 1] != b[j - 1]))
            if i > 1 and j > 1 and a[i - 1] == b[j - 2] and a[i - 2] == b[j - 1]:
                row[j] = min(row[j], two[j - 2] + 1)
        two, one = one, row
    return one[-1]


def typo(x, y, spelling):
    """Is `x` a mistyping of `y`? `spelling`: the source says this is a spelling mistake; without
    that a change between two good words is taken for grammar or style and left out."""
    if not (CYR.fullmatch(x) and CYR.fullmatch(y)):
        return False
    a, b = fold(x), fold(y)
    if a == b or len(b) < 2 or abs(len(a) - len(b)) > 3 or b not in VALID:
        return False
    if far(a, b) > (1 if len(b) <= 3 else 2 if len(b) <= 7 else 3):
        return False
    if not spelling and a in VALID:
        if CNT.get(a, 0) * 8 > CNT.get(b, 0):
            return False
        same = len(os.path.commonprefix([a, b]))
        if same >= max(len(a), len(b)) - 2:
            return False
    return True


# ---------------------------------------------------------------- what must not be learned

EXACT, GRAMS = set(), set()


def forbid(text):
    w = tokens(text)
    if w:
        EXACT.add("".join(w))
        GRAMS.update(" ".join(w[i:i + 5]) for i in range(len(w) - 4))


def forbidden(text):
    w = tokens(text)
    return "".join(w) in EXACT or any(" ".join(w[i:i + 5]) in GRAMS for i in range(len(w) - 4))


def m2(path):
    """Sentences of an M2 file as (tokens, [(from, to, kind, correction)])."""
    words, edits = None, []
    for l in lines_of(path):
        if l.startswith("S "):
            words, edits = l[2:].split(), []
        elif l.startswith("A ") and words is not None:
            at, kind, new = l[2:].rstrip("\n").split("|||")[:3]
            i, j = map(int, at.split())
            if i >= 0:
                edits.append((i, j, kind, new))
        elif not l.strip() and words:
            yield words, edits
            words = None
    if words:
        yield words, edits


def apply(words, edits):
    out = list(words)
    for i, j, _, new in sorted(edits, reverse=True):
        out[i:j] = [] if new in ("None", "-NONE-") else new.split()
    return out


def read_forbidden():
    for path in glob.glob(OUT + "*.jsonl"):
        n = os.path.basename(path)
        if not (n.startswith(("dev-", "test-")) or n in ("lines-dev.jsonl", "lines-test.jsonl", "lines-clean.jsonl")):
            continue
        for v in jsonl(path):
            if isinstance(v, list):
                forbid(" ".join(a for a, _ in v))
                forbid(" ".join(b for _, b in v))
            else:
                before = v["context"]
                if v.get("typed") and before.rstrip().endswith(v["typed"]):
                    forbid(before)
                    before = before.rstrip()[: -len(v["typed"])]
                forbid(before + v["truth"] if v["task"] == "complete" else before + " " + v["truth"])
    tests = glob.glob(RAW + "spell_*_test.json") + glob.glob(P + "ruspellgold/*.json") + glob.glob(P + "benchmark/*_test.json")
    for path in tests:
        for v in jsonl(path):
            forbid(v["source"])
            forbid(v["correction"])
    for path in (P + "gera/GERA.test.m2", P + "lorugec/LORuGEC.test.m2", P + "lorugec/LORuGEC.val.m2"):
        for words, edits in m2(path):
            forbid(" ".join(words))
            forbid(" ".join(apply(words, edits)))

# ---------------------------------------------------------------- sentences

def glue(words):
    """Punctuation that stands alone (tokenized sets) goes back to its word."""
    out, open_ = [], ""
    for w in words:
        if re.search(r"\w", w):
            out.append(open_ + w)
            open_ = ""
        elif w in ("(", "«", "[", "„"):
            open_ += w
        elif out and w not in ("—", "–", "-", "‒"):
            out[-1] += w
    return out


def align(wrong, right, spelling, loose=0.25):
    """[(typed, meant)] over the words of the right text; None when the text was rewritten."""
    a, b = glue(wrong.split()), glue(right.split())
    if not 1 <= len(b) <= 300 or len(a) > 300:
        return None
    ka, kb = [fold(core(w)) for w in a], [fold(core(w)) for w in b]
    out, other = [], 0
    if ka == kb:
        return list(zip(a, b))
    for tag, i, j, k, l in difflib.SequenceMatcher(None, ka, kb, autojunk=False).get_opcodes():
        if tag == "equal":
            out += zip(a[i:j], b[k:l])
        elif tag == "replace" and j - i == l - k:
            for x, y in zip(a[i:j], b[k:l]):
                if typo(core(x), core(y), spelling):
                    out.append((x, y))
                else:
                    out.append((y, y))
                    other += 1
        else:
            out += [(y, y) for y in b[k:l]]
            other += max(j - i, l - k)
    return out if other <= max(2, len(b) * loose) else None


def differs(x, y):
    return fold(core(x)) != fold(core(y))


def chunks(pairs):
    """Sentences of 3 to 40 words."""
    part = []
    for p in pairs:
        part.append(p)
        if len(part) >= 40 or len(part) >= 8 and p[1].endswith((".", "!", "?", "…")):
            yield part
            part = []
    if len(part) >= 3:
        yield part


# ---------------------------------------------------------------- sources: (wrong, right) texts

def benchmark(name):
    for v in jsonl(P + f"benchmark/data_{name}_train.json"):
        yield v["source"], v["correction"]


def tagged(path, kinds):
    for words, edits in m2(path):
        right = apply(words, edits)
        # Typos only where the edit says spelling; other mistakes are corrected on both sides.
        wrong = list(words)
        keep = [e for e in edits if e[2] not in kinds]
        yield " ".join(apply(wrong, keep)), " ".join(right)


def relco_nonword():
    d = P + "learner_corpora/automatically_extracted_errors/nonword_errors/"
    bad, good = list(lines_of(d + "nonword_err.csv"))[1:], list(lines_of(d + "correct_nonword_err.csv"))[1:]
    assert len(bad) == len(good)
    for x, y in zip(bad, good):
        yield x.split("|", 3)[-1].replace("__", ""), y.split("|", 3)[-1].replace("__", "")


def parquet(path, *columns):
    import pyarrow.parquet as pq
    for batch in pq.ParquetFile(path).iter_batches(columns=list(columns)):
        yield from zip(*(batch.column(c).to_pylist() for c in columns))


def github():
    for x, y in parquet(P + "github_typo_hf/train.parquet", "text", "correction"):
        if len(re.findall("[а-яА-Я]", y)) > 12 and not re.search("[іїєґўІЇЄҐЎ]", y):
            yield x, y


def sample(rows, share):
    for r in rows:
        if rnd.random() < share:
            yield r


def table(path, wrong, right):
    with open(path, encoding="utf-8-sig", errors="replace", newline="") as f:
        for r in csv.DictReader(f):
            if r[wrong] and r[right]:
                yield r[wrong], r[right]


def fields(path, wrong, right):
    if path.endswith(".parquet"):
        yield from parquet(path, wrong, right)
    elif path.endswith(".csv"):
        yield from table(path, wrong, right)
    elif path.endswith(".arrow"):
        import pyarrow.ipc as ipc
        with open(path, "rb") as f:
            t = ipc.open_stream(f).read_all()
        yield from zip(t.column(wrong).to_pylist(), t.column(right).to_pylist())
    else:
        for v in jsonl(path):
            yield v[wrong], v[right]


SMALL = {  # folder: (file, column with mistakes, column without)
    "sergeiperel": ("data_train-00000-of-00001.parquet", "misspelt", "correct"),
    "nikitarat": ("data_train-00000-of-00001.parquet", "incorrect", "correct"),
    "kirillrudeev": ("data_train-00000-of-00001.parquet", "input", "target"),
    "tayar902": ("data_train-00000-of-00001.parquet", "corrupted", "original"),
    "serejkap": ("data_train-00000-of-00001.parquet", "input", "output"),
    "nt89": ("data_train-00000-of-00001.parquet", "input", "target"),
    "chainiy": ("generated_data.csv", "input", "output"),
    "nchechulin": ("spell_correction_dataset.csv", "incorrect", "correct"),
    "vladospb": ("ru_spell_correction_media_titles.csv", "source", "target"),
    "aculanma": ("Gen_for_HW1_1000examples.csv", "wrong", "right"),
    "innaboby": ("my_dataset.jsonl", "original_text", "corrected_text"),
    "arinagovorova": ("data-00000-of-00001.arrow", None, None),
}


def small(name):
    file, wrong, right = SMALL[name]
    path = P + f"{name}/{file}"
    if wrong is None:
        import pyarrow.ipc as ipc
        with open(path, "rb") as f:
            names = ipc.open_stream(f).schema.names
        first = next((n for n in names if re.search("incorr|wrong|error|noisy|input|misspel|corrupt", n, re.I)), names[0])
        wrong, right = first, next(n for n in names if n != first)
    yield from fields(path, wrong, right)


def gec_json():
    with open(P + "ru_gec_v1/gec.json", encoding="utf-8") as f:
        for v in json.load(f):
            yield v["input"], v["output"]


def inkoziev():
    with open(P + "inkoziev/train.json", encoding="utf-8") as f:
        for v in json.load(f):
            if v.get("text") and v.get("fixed_text"):
                yield v["text"], v["fixed_text"]


def kemsekov():
    for path in glob.glob(P + "kemsekov/*.json"):
        for v in jsonl(path):
            asked = None
            for m in v["messages"]:
                if m["role"] == "user":
                    asked = m["content"]
                elif m["role"] != "system" and asked and asked.startswith("%% grammar_fix\n"):  # "assistent" there
                    a, b = asked.split("\n")[1:], m["content"].split("\n")
                    if len(a) == len(b):
                        yield from zip(a, b)


def melsmm_made():
    with open(P + "melsmm/synth_spell_correction_1m.csv", encoding="utf-8", newline="") as f:
        for r in csv.DictReader(f):
            if re.search("sbsc|char|word|mixed", r["method"], re.I) and rnd.random() < 0.15:
                yield r["text_corrupt"], r["text"]


def urukhan(part):
    with open(P + "urukhan_tokenizer/tokenizer.json", encoding="utf-8") as f:
        pieces = [p for p, _ in json.load(f)["model"]["vocab"]]

    def text(ids):
        s = "".join("\ufffd" if i == 1 else pieces[i] for i in ids if i not in (0, 2) and i < len(pieces))
        return s.replace("▁", " ").strip()

    for path in sorted(glob.glob(P + f"urukhan_{part}/train-*.parquet")):
        for a, b in sample(parquet(path, "input_ids", "labels"), 0.03):
            yield text(a).removeprefix("Spell correct:"), text(b)


# name, tier, the source marks spelling mistakes, rows
def sources():
    learner = P + "learner_corpora/errors_tagged.m2"
    yield "ruspellru", "human", True, benchmark("RUSpellRU")
    yield "multidomaingold", "human", True, benchmark("MultidomainGold")
    for part in ("train", "dev"):
        yield "gera", "human", True, tagged(P + f"gera/GERA.{part}.m2", ("S:ORTH", "S:TYPO"))
    yield "relco", "human", True, tagged(learner, ("R:SPELL",))
    yield "relco", "human", True, relco_nonword()
    yield "github_typo", "human", False, github()
    for name in SMALL:
        yield name, "made", False, small(name)
    yield "dreuxx26", "mixed", False, fields(P + "dreuxx26/russian_gec_dataset_final_(1).csv", "incorrect", "correct")
    yield "melsmm_30k", "mixed", False, fields(P + "melsmm/spell_correction_30k.csv", "text_corrupt", "text")
    yield "ru_gec_v1", "mixed", False, sample(gec_json(), 0.45)
    yield "lexify", "mixed", False, sample(parquet(P + "lexify/data_train-00000-of-00001.parquet", "input", "output"), 0.45)
    yield "inkoziev", "made", False, inkoziev()
    yield "melsmm_1m", "made", False, melsmm_made()
    yield "kemsekov", "made", False, kemsekov()
    for part in ("I", "II", "III"):
        yield f"urukhan_{part}", "made", False, urukhan(part)


# ---------------------------------------------------------------- lists of words without sentences

def word_lists():
    """(name, meant, typed, weight). Hand lists are taken as they are."""
    for x, y in table(P + "mendeley/train_pairs.csv", "incorrect", "correct"):
        if typo(x.strip(), y.strip(), False):
            yield "mendeley", fold(y.strip()), fold(x.strip()), 0.1
    for file in ("orfo_and_typos.L1_5.csv", "orfo_and_typos.L1_5+PHON.csv"):
        for l in list(lines_of(P + "kartaslov/dataset/orfo_and_typos/" + file))[1:]:
            y, x, w = l.strip().split(";")
            if typo(x, y, False):
                yield "kartaslov", fold(y), fold(x), float(w)
    block = []
    for l in list(lines_of(P + "koziev_gh/data/speller/dict/replaces.txt")) + [""]:
        if l.strip():
            block.append(l.strip())
            continue
        if len(block) == 2 and typo(block[0], block[1], True) and CNT.get(fold(block[1]), 0) > CNT.get(fold(block[0]), 0):
            yield "koziev_list", fold(block[1]), fold(block[0]), 0.1
        block = []


# ---------------------------------------------------------------- work

def collect():
    seen, kept, stats = set(), collections.defaultdict(list), collections.defaultdict(collections.Counter)
    pool = []  # right sentences for the injected typos of kartaslov
    alone = collections.defaultdict(set)
    for name, tier, spelling, rows in sources():
        c = stats[name]
        loose = 0.5 if name.startswith("urukhan") or name == "melsmm_1m" else 0.25
        for wrong, right in rows:
            c["rows"] += 1
            if not wrong or not right or "\ufffd" in right:
                continue
            pairs = align(wrong, right, spelling, loose)
            if pairs is None:
                c["rewritten"] += 1
                continue
            for part in chunks(pairs) if len(pairs) > 40 else [pairs]:
                if len(part) == 1:  # a word alone teaches no judge, but it does count as a mistake seen
                    (x, y), = part
                    if differs(x, y) and WORD.fullmatch(core(x)) and WORD.fullmatch(core(y)) and not forbidden(core(y)):
                        alone[name, tier].add((fold(core(y)), fold(core(x))))
                    continue
                meant = " ".join(y for _, y in part)
                key = "".join(tokens(meant))
                if key in seen or 10 * sum(bool(re.search("[а-яё]", y, re.I)) for _, y in part) < 7 * len(part):
                    continue
                seen.add(key)
                if forbidden(meant) or forbidden(" ".join(x for x, _ in part)):
                    c["in tests"] += 1
                    continue
                bad = sum(differs(x, y) for x, y in part)
                if bad > max(2, len(part) * (0.5 if loose > 0.25 else 0.34)):
                    continue
                if bad or tier == "human":
                    kept[tier].append((name, part))
                    c["sentences"] += 1
                    c["pairs"] += bad
                elif len(pool) < 150000:
                    pool.append(part)
        print(name, dict(c), flush=True)
    return kept, stats, pool, alone


def inject(pool, words):
    """People's own misspellings (kartaslov, Mendeley, Koziev) put into clean sentences."""
    of = collections.defaultdict(list)
    for _, y, x, w in words:
        of[y].append((x, w))
    out, used = [], collections.Counter()
    rnd.shuffle(pool)
    for part in pool:
        at = [i for i, (_, y) in enumerate(part) if fold(core(y)) in of and used[fold(core(y))] < 4]
        if not at:
            continue
        i = rnd.choice(at)
        head, word, tail = CORE.match(part[i][1]).groups()
        xs, ws = zip(*of[fold(word)])
        x = rnd.choices(xs, ws)[0]
        if word[0].isupper():
            x = x[0].upper() + x[1:]
        used[fold(word)] += 1
        out.append(("injected", part[:i] + [(head + x + tail, part[i][1])] + part[i + 1:]))
        if len(out) == LINES:
            break
    return out


def mixed_up(rows):
    """Shuffled so that the sources take turns and none fills a cap alone."""
    by = collections.defaultdict(list)
    for r in rows:
        by[r[0]].append(r)
    for v in by.values():
        rnd.shuffle(v)
    out = []
    for i in range(max(map(len, by.values()), default=0)):
        out += [v[i] for v in by.values() if i < len(v)]
    return out


def fix_item(name, part, i, tier):
    x, y = core(part[i][0]), core(part[i][1])
    before = "".join(t + " " for _, t in part[:i])
    return name, dict(task="fix", context=before + x + " ", truth=y, typed=x, kind="" if x == y else "real" if tier in ("human", "injected") else "made")


def typo_items(rows, tier):
    for name, part in rows:
        for i, (a, b) in enumerate(part):
            x, y = core(a), core(b)
            if differs(a, b) and WORD.fullmatch(x) and WORD.fullmatch(y):
                yield fix_item(name, part, i, tier)


def write(path, rows):
    with open(path + ".tmp", "w", encoding="utf-8", newline="\n") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    os.replace(path + ".tmp", path)


def keep_before(path):
    if os.path.exists(path) and not os.path.exists(path + ".before"):
        shutil.copyfile(path, path + ".before")


def build(kept, injected, human_only):
    tiers = ["human"] if human_only else ["human", "injected", "mixed", "made"]
    have = dict(kept, injected=injected)
    typos, lines, used = [], [], collections.defaultdict(collections.Counter)
    for tier in tiers:
        rows = have.get(tier, [])
        items = list(typo_items(rows, tier))
        items = mixed_up(items)[: min(MADE.get(tier, FIX_TYPOS), FIX_TYPOS - len(typos))]
        typos += items
        withtypo = [r for r in rows if any(differs(x, y) for x, y in r[1])]
        lines += mixed_up(withtypo)[: max(0, min(MADE_LINES.get(tier, LINES), LINES - len(lines)))]
    # Clean words and clean lines: a judge must also see text that needs nothing.
    clean = []
    for name, part in kept["human"]:
        for i, (a, b) in enumerate(part):
            y = core(b)
            if core(a) == y and WORD.fullmatch(y) and fold(y) in VALID and rnd.random() < 0.35:
                clean.append(fix_item(name, part, i, "human"))
    rnd.shuffle(clean)
    clean = clean[: min(FIX_CLEAN, len(typos))]
    spare = [r for r in kept["human"] if not any(differs(x, y) for x, y in r[1])]
    rnd.shuffle(spare)
    lines += spare[: min(len(lines) // 4, LINES + 3000 - len(lines))]
    fix = typos + clean
    rnd.shuffle(fix)
    rnd.shuffle(lines)
    for name, item in fix:
        used[name]["typo items" if item["typed"] != item["truth"] else "clean items"] += 1
    for name, _ in lines:
        used[name]["lines"] += 1
    items = [dict(id=f"realtrain:{i}", **item) for i, (_, item) in enumerate(fix)]
    # A typed word as it stood, the meant word bare, as messages.py and look.py expect.
    out = [[[x, core(y) or y] for x, y in part] for _, part in lines]
    return items, out, used


def check_set(path):
    """RuSpellGold as a dev-fix set: every mistake and a third of the right words."""
    out = []
    for v in jsonl(path):
        pairs = align(v["source"].strip("\ufeff "), v["correction"].strip("\ufeff "), True, 1.0) or []
        a, b = v["source"].split(), v["correction"].split()
        if len(a) == len(b):
            pairs = list(zip(a, b))  # as tests.py does it: any mistake, also one not in the dictionary
        for i, (s, t) in enumerate(pairs):
            x, y = core(s), core(t)
            if not WORD.fullmatch(x) or not WORD.fullmatch(y) or x.lower() == y.lower() and x != y:
                continue
            if x != y and far(fold(x), fold(y)) > 3 or x == y and (fold(y) not in CNT or rnd.random() > 0.35):
                continue
            before = "".join(w + " " for _, w in pairs[:i])
            out.append(dict(id=f"ruspellgold:{len(out)}", task="fix", context=before + x + " ", truth=y, typed=x, kind="real" if x != y else ""))
    rnd.shuffle(out)
    return out


def main():
    read_forbidden()
    print("forbidden: sentences", len(EXACT), "five-word runs", len(GRAMS), flush=True)
    words = list(word_lists())
    kept, stats, pool, alone = collect()
    injected = inject(pool, words)

    for name in ("train-fix-realtrain", "lines-realtrain"):
        keep_before(OUT + name + ".jsonl")
    items, lines, used = build(kept, injected, False)
    write(OUT + "train-fix-realtrain.jsonl", items)
    write(OUT + "lines-realtrain.jsonl", lines)
    human_items, human_lines, _ = build(kept, injected, True)
    write(P + "train-fix-human.jsonl", human_items)
    write(P + "lines-human.jsonl", human_lines)
    gold = check_set(P + "ruspellgold/data_complete_test_test.json")
    write(OUT + "ruspellgold.jsonl", gold)

    tsv, known = collections.Counter(), set()
    mark = {"human": "", "mixed": "mixed:", "made": "made:"}  # where the mistakes are not all people's
    with open(P + "all.tsv.tmp", "w", encoding="utf-8", newline="\n") as f:
        for tier in mark:
            for name, part in kept[tier]:
                for x, y in part:
                    a, b = core(x).lower(), core(y).lower()
                    if differs(x, y) and WORD.fullmatch(a) and WORD.fullmatch(b):
                        f.write(f"{b}\t{a}\t{mark[tier]}{name}\n")
                        tsv[name] += 1
        for name, y, x, _ in words:
            if (y, x) not in known and not forbidden(y):
                known.add((y, x))
                f.write(f"{y}\t{x}\t{name}\n")
                tsv[name] += 1
        for (name, tier), found in alone.items():
            for y, x in sorted(found - known):
                if typo(x, y, False) and not forbidden(y):
                    known.add((y, x))
                    f.write(f"{y}\t{x}\t{mark[tier]}{name}\n")
                    tsv[name] += 1
    os.replace(P + "all.tsv.tmp", P + "all.tsv")

    print(f"\n{'source':16}{'rows':>9}{'kept':>8}{'pairs':>8}{'in tests':>9}{'all.tsv':>9}{'fix typo':>9}{'fix clean':>10}{'lines':>7}")
    for name in list(stats) + ["injected", "mendeley", "kartaslov", "koziev_list"]:
        c, u = stats.get(name, {}), used.get(name, {})
        cell = lambda d, k: d.get(k, 0)
        print(f"{name:16}{cell(c, 'rows'):9}{cell(c, 'sentences'):8}{cell(c, 'pairs'):8}{cell(c, 'in tests'):9}"
              f"{tsv[name]:9}{cell(u, 'typo items'):9}{cell(u, 'clean items'):10}{cell(u, 'lines'):7}")
    for label, it, ln in (("realtrain", items, lines), ("human only", human_items, human_lines)):
        print(f"{label}: fix items {len(it)} ({sum(v['typed'] != v['truth'] for v in it)} typos), lines {len(ln)} "
              f"({sum(map(len, ln))} words, {sum(differs(a, b) for l in ln for a, b in l)} typos)")
    print("all.tsv", sum(tsv.values()), "ruspellgold", len(gold), "typos", sum(v["typed"] != v["truth"] for v in gold))


main()
