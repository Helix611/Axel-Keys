"""How sure the model must be of a comma: gains on well-punctuated messages, sorted into
precision and recall for every word.  commas.py <bench> <model>"""
import collections, json, random, re, sys
import messages as M

NAME = "lines-punct"


def make(n=24000):
    """Lines of the ordinary texts whose writer does put commas before `что`, `но`, `а`."""
    must = re.compile(r"(?<![,\-—:(\w])\s(но|чтобы|потому что|который|которые|которая)\s", re.I)
    good = re.compile(r", (но|а|что|чтобы|если|потому|котор\w+|когда|хотя)\b", re.I)
    rows, seen = [], set()
    for path, key, skip in (("train/data/raw/ru_pikabu2.jsonl", None, 0), ("train/data/raw/ru_dialogues.jsonl", None, 0)):
        with open(path, encoding="utf-8", errors="ignore") as f:
            f.seek(300_000_000)
            f.readline()
            for l in f:
                for t in re.findall(r'"([^"]{40,400})"', l):
                    for s in re.split(r"(?<=[.!?])\s+|\\n", t):
                        if 5 <= len(s.split()) <= 30 and good.search(s) and not must.search(s) and re.fullmatch(r"[А-Яа-яЁё ,.!?:;\-—()0-9]+", s):
                            if s not in seen:
                                seen.add(s)
                                rows.append(s)
                if len(rows) >= n * (1 if path.endswith("2.jsonl") else 2):
                    break
    random.Random(5).shuffle(rows)
    with open(M.T + NAME + ".jsonl", "w", encoding="utf-8") as f:
        for s in rows:
            f.write(json.dumps([[w, w] for w in s.split()], ensure_ascii=False) + "\n")
    print(len(rows), "lines")


def main(bench, model):
    _, parts = M.run(bench, model, "commas", NAME)
    by = collections.defaultdict(list)
    for p in parts:
        for l in p:
            w, there, gain, line = json.loads(l)
            by[w].append((gain, there, line))
    group = collections.defaultdict(list)
    for w, v in by.items():
        w = w.strip(".,!?:;()-")
        group["котор*" if w.startswith("котор") else w] += v
    for w, v in sorted(group.items(), key=lambda x: -len(x[1])):
        if len(v) < 30:
            continue
        v.sort(key=lambda x: -x[0])
        total = max(sum(x[1] for x in v), 1)
        out = []
        for want in (0.99, 0.98, 0.97):
            good, best = 0, None
            for n, (g, t, _) in enumerate(v, 1):
                good += t
                if n >= 30 and good / n >= want:
                    best = (round(g, 1), round(good / total, 2))
            out.append(best)
        print(f"{w:14} {len(v):6} with comma {total:6}  need and recall at 99, 98, 97 %: {out}")
        near = [x for x in v if not x[1] and out[2] and out[2][0] <= x[0] <= out[2][0] + 1.5]
        for x in near[:: max(1, len(near) // 6)][:6]:
            print("      ", round(x[0], 1), x[2][-60:], "|", w)


if __name__ == "__main__":
    make() if sys.argv[1] == "make" else main(*sys.argv[1:3])
