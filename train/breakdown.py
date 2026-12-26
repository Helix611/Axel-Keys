"""breakdown.py <bench> <model> <set>: which kind of mistakes are left after correction."""
import collections, json, sys
sys.path.insert(0, "train")
from messages import run, words, known
rows, parts = run(sys.argv[1], sys.argv[2], "lines", sys.argv[3])
valid, c = known(), collections.Counter()
for i, l in enumerate(rows):
    out = words(parts[i % len(parts)][i // len(parts)].split()); pairs = json.loads(l)
    truth, was = words(w for _, w in pairs), words(w for w, _ in pairs)
    if not all(p in valid for w in truth for p in w.split("-")) or not len(was) == len(truth) == len(out):
        continue
    for w, t, o in zip(was, truth, out):
        if o == t: continue
        c["left"] += 1
        kind = "spoiled" if w == t else ("valid-typed" if w in valid else "nonword") + (" silent" if o == w else " wrong")
        c[kind] += 1
        c[kind + f" len{min(len(t), 6)}"] += 1
for k in sorted(c): print(k, c[k])
