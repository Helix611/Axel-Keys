import glob
import os
import time

import numpy as np
import torch


def load_counts(path):
    with open(path, encoding="utf-8") as lines:
        return np.array([int(line.split("\t")[1]) for line in lines], dtype=np.float64)


def load_data(args, vocab_size, pool, device):
    rng = np.random.default_rng(1)
    read_rng = np.random.default_rng(2)
    # Share of each source in a batch. Chat-like text matters most.
    weights = {
        "troll_extra": 0.035,
        "troll": 0.09,
        "ru_2ch": 0.05,
        "ru_dialogues": 0.16,
        "ru_pikabu_part": 0.06,
        "ru_pikabu2": 0.07,
        "ru_small": 0.004,
        "ru_subs": 0.12,
        "ru_web": 0.15,
        "en_wild": 0.05,
        "en_ms_lines": 0.03,
        "en_ms_more-lines-mixed": 0.05,
        "en_subs_part": 0.13,
        "en_web": 0.17,
    }
    if args.chats:
        weights.update(
            {
                "troll_extra": 0.03,
                "troll": 0.11,
                "ru_2ch": 0.07,
                "ru_dialogues": 0.18,
                "ru_pikabu_part": 0.05,
                "ru_pikabu2": 0.06,
                "ru_subs": 0.09,
                "ru_web": 0.10,
                "en_wild": 0.07,
                "en_ms_lines": 0.06,
                "en_ms_more-lines-mixed": 0.11,
                "en_subs_part": 0.06,
                "en_web": 0.11,
            }
        )
    if args.russian:
        weights.update(
            {
                "troll_extra": 0.03,
                "troll": 0.17,
                "ru_2ch": 0.11,
                "ru_dialogues": 0.20,
                "ru_pikabu_part": 0.08,
                "ru_pikabu2": 0.08,
                "ru_subs": 0.09,
                "ru_web": 0.13,
                "en_wild": 0.02,
                "en_ms_lines": 0.015,
                "en_ms_more-lines-mixed": 0.025,
                "en_subs_part": 0.03,
                "en_web": 0.03,
            }
        )
    sources, held = [], []
    for p in sorted(glob.glob(args.tokens + "/*.u32")):
        n = os.path.basename(p)[:-4]
        m = np.memmap(p, dtype=np.uint32, mode="r")
        cut = max(len(m) - 200_000, int(len(m) * 0.99))
        sources.append((n, m[:cut], weights.get(n, 0.02)))
        held.append((n, m[cut:]))
    w = np.array([s[2] for s in sources])
    w /= w.sum()
    print(
        {
            s[0]: (len(s[1]) // 1_000_000, round(float(x), 3))
            for s, x in zip(sources, w)
        },
        "vocab",
        vocab_size,
        flush=True,
    )

    class Feed:
        """Windows of one source. The texts lie on a slow disk, so big pieces are read in a row and
        kept in memory; each is replaced in the background once it has been used about once."""

        SEG, KEEP = 3_000_000, 8

        def __init__(self, m):
            self.m, self.used = m, 0
            self.small = len(m) <= self.SEG * self.KEEP
            self.segs = (
                [np.array(m)] if self.small else [self.read() for _ in range(self.KEEP)]
            )
            self.next = None

        def read(self):
            st = int(read_rng.integers(0, len(self.m) - self.SEG))
            return np.array(self.m[st : st + self.SEG])

        def window(self):
            s = self.segs[int(rng.integers(0, len(self.segs)))]
            st = int(rng.integers(0, len(s) - args.ctx - 1))
            if not self.small:
                self.used += args.ctx
                if self.used >= self.SEG:
                    if self.next is None:
                        self.next = pool.submit(self.read)
                    elif self.next.done():
                        self.segs.pop(0)
                        self.segs.append(self.next.result())
                        self.next = None
                        self.used = 0
            return s[st : st + args.ctx + 1]

    t = time.time()
    feeds = [Feed(s[1]) for s in sources]
    held = [(n, np.array(m[: 48 * args.ctx + 1])) for n, m in held]
    print(f"texts ready in {time.time() - t:.0f} s", flush=True)

    def batch():
        which = rng.choice(len(sources), args.batch, p=w)
        out = np.empty((args.batch, args.ctx + 1), dtype=np.int64)
        for i, s in enumerate(which):
            out[i] = feeds[s].window()
        batch_tensor = torch.from_numpy(out)
        if device.type == "cuda":
            return batch_tensor.pin_memory().to(device, non_blocking=True)
        return batch_tensor

    return batch, held
