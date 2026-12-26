"""How much better `он приехал` must read than `он приехала` before the ending is changed: every
margin with the endings mended and the right ones spoiled.  agree.py <bench> <model>"""
import json, os, random, re, sys
import messages as M

SUBJ = {"он": 0, "она": 1, "они": 3, "мы": 3}
FORM = re.compile(r"^([а-яё]{2,})(л|ла|ло|ли)(с[ья])?$")


def make():
    rnd = random.Random(3)
    rows = []
    for name in ("lines-punct", "lines-train"):
        for l in open(M.T + name + ".jsonl", encoding="utf-8"):
            ws = [w for _, w in json.loads(l)]
            for i in range(len(ws) - 1):
                k = SUBJ.get(ws[i].lower())
                m = FORM.match(ws[i + 1].lower().rstrip(".,!?"))
                if k is None or not m or ["л", "ла", "ло", "ли"].index(m[2]) != k:
                    continue
                other = rnd.choice([x for x in range(4) if x not in (k, 2)])
                stem = ws[i + 1].lower().rstrip(".,!?")
                tail = ws[i + 1][len(stem):]
                end = ("ся" if other == 0 else "сь") if m[3] else ""
                wrong = m[1] + ["л", "ла", "ло", "ли"][other] + end + tail
                rows += [([[w, w] for w in ws[: i + 3]], None), ([[wrong if j == i + 1 else w, w] for j, w in enumerate(ws[: i + 3])], i + 1)]
                break
            if len(rows) > 6000 and name == "lines-punct":
                break
        rows = rows[:12000]
    return rows


def main(bench, model):
    rows = make()
    name = "tmp-agree"
    with open(M.T + name + ".jsonl", "w", encoding="utf-8") as f:
        f.writelines(json.dumps(r[0], ensure_ascii=False) + "\n" for r in rows)
    os.environ["OFF"] = "look,commas,doubles"
    for margin in (99, 0, 0.5, 1, 1.5, 2, 3):
        os.environ["AGREE"] = str(margin)
        _, parts = M.run(bench, model, "lines", name)
        mended = spoiled = 0
        shown = []
        for i, (pairs, at) in enumerate(rows):
            out = M.words(parts[i % len(parts)][i // len(parts)].split())
            right = M.words(w for _, w in pairs)
            if at is None:
                if out != right:
                    spoiled += 1
                    shown.append(" ".join(out))
            else:
                mended += out == right
        if margin == 99:
            base = spoiled
            before = set(shown)
        n = len(rows) / 2
        print(f"margin {margin}: mended {mended / n:.1%}, spoiled {1000 * (spoiled - base) / n:.1f} per 1000 right ones", [s for s in shown if s not in before][:4], flush=True)
    os.remove(M.T + name + ".jsonl")


if __name__ == "__main__":
    main(*sys.argv[1:])
