"""Adds everyday programming words (util, formatter...) to the list of words that are never 'corrected'.
They come from the source code of the installed Python and of this project's Rust packages: a word counts when many files use it."""
import collections, glob, os, re, sys
out = sys.argv[1]; files = collections.defaultdict(set)
src = glob.glob(os.path.dirname(os.__file__) + "/**/*.py", recursive=True)[:9000] + glob.glob(os.path.expanduser("~/.cargo/registry/src/*/*/src/**/*.rs"), recursive=True)
for i, p in enumerate(src):
    pkg = re.split(r"/Lib/|/index[^/]*/|/registry/src/[^/]*/", p.replace("\\", "/"), flags=re.I)[-1].split("/")
    t = open(p, encoding="utf-8", errors="ignore").read()
    for w in set(re.findall(r"[a-z]{4,14}", re.sub(r"(?<=[a-z])(?=[A-Z])", " ", t).lower())): files[w].add("/".join(pkg[:3]))
path = out + "/final/valid.txt"; v = {l.strip() for l in open(path, encoding="utf-8")}
bad = {l.split("\t")[0] for f in ("habits.tsv",) for l in open(out + "/" + f, encoding="utf-8")}
def edits(w):
    for i in range(len(w)):
        yield w[:i] + w[i+1:]
        if i + 1 < len(w): yield w[:i] + w[i+1] + w[i] + w[i+2:]
        for c in "abcdefghijklmnopqrstuvwxyz": yield w[:i] + c + w[i+1:]; yield w[:i] + c + w[i:]
new = []
for w, f in files.items():
    if w in v or w in bad or len(f) < 25: continue
    near = max((len(files.get(e, ())) for e in edits(w) if e in v), default=0)
    if near < len(f) * 12: new.append(w)          # otherwise it looks like a slip or a cut-off of a common word
print(len(src), "files,", len(new), "words", sorted(new, key=lambda w: -len(files[w]))[:60], sorted(new, key=lambda w: len(files[w]))[:60])
open(path, "w", encoding="utf-8", newline="\n").write("\n".join(sorted(v | set(new))))
