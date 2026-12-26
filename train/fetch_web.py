"""Stream a bounded slice of web text (FineWeb) without downloading whole parquet files."""
import sys
import zstandard
import pyarrow.parquet as pq
from huggingface_hub import HfFileSystem

OUT = sys.argv[1]
JOBS = [
    ("datasets/HuggingFaceFW/fineweb-2/data/rus_Cyrl/train/000_00000.parquet", "ru_web.txt.zst", 1_500_000_000),
    ("datasets/HuggingFaceFW/fineweb/sample/10BT/000_00000.parquet", "en_web.txt.zst", 900_000_000),
]
fs = HfFileSystem()
for src, name, limit in JOBS:
    done = 0
    with fs.open(src, "rb", block_size=16 << 20) as f, open(f"{OUT}/{name}", "wb") as raw:
        with zstandard.ZstdCompressor(level=3, threads=4).stream_writer(raw) as w:
            pf = pq.ParquetFile(f)
            for rg in range(pf.num_row_groups):
                col = pf.read_row_group(rg, columns=["text"]).column(0)
                for t in col:
                    b = (t.as_py().replace("\r", "") + "\n").encode("utf-8")
                    w.write(b)
                    done += len(b)
                if done >= limit:
                    break
    print("OK", name, done, flush=True)
