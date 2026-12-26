"""Turn parquet sources into plain text lines: English WildChat user turns, Russian chat logs."""
import sys, glob, os
import pyarrow.parquet as pq
import zstandard

raw = sys.argv[1]
def writer(name):
    return zstandard.ZstdCompressor(level=3, threads=4).stream_writer(open(os.path.join(raw, name), "wb"))

with writer("en_wild.txt.zst") as w:
    for p in sorted(glob.glob(raw + "/wild_*.parquet")):
        f = pq.ParquetFile(p)
        for rg in range(f.num_row_groups):
            t = f.read_row_group(rg, columns=["conversation", "language"])
            conv = t.column("conversation").combine_chunks()
            lang = t.column("language").to_pylist()
            off = conv.offsets.to_pylist()
            role = conv.values.field("role").to_pylist()
            text = conv.values.field("content").to_pylist()
            for i, l in enumerate(lang):
                if l != "English":
                    continue
                for k in range(off[i], off[i + 1]):
                    if role[k] == "user" and text[k] and len(text[k]) < 1500:
                        w.write((text[k].replace("\r", "") + "\n").encode("utf-8", "ignore"))
with writer("ru_small.txt.zst") as w:
    for name in ("ru_chatlogs", "ru_toxic"):
        t = pq.read_table(f"{raw}/{name}.parquet")
        print(name, t.schema.names, t.num_rows)
        col = next(c for c in t.schema.names if str(t.schema.field(c).type) in ("string", "large_string"))
        for v in t.column(col):
            if v.as_py():
                w.write((v.as_py().replace("\r", "") + "\n").encode("utf-8", "ignore"))
print("OK")
