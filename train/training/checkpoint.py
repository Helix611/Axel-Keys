import math
import os

import numpy as np
import torch

from .config import FIRST_WORD


def restore(model, args, counts):
    device = model.bias.device
    old = torch.load(args.start, map_location="cpu")["model"]
    n = old["emb.weight"].shape[0]
    with torch.no_grad():
        for k, p in model.named_parameters():
            if k in ("emb.weight", "bias"):
                p[:n] = old[k].float().to(device)
            elif k == "pos":  # a longer context: the new places start at zero
                c = min(len(p), len(old[k]))
                p.zero_()
                p[:c] = old[k][:c].float().to(device)
            elif k in old:
                p.copy_(
                    old[k].float().to(device)
                )  # extra layers begin as "change nothing"
        if args.donors:
            # How biased a word is follows from how common it is.
            lc = np.log(counts[: n - FIRST_WORD] + 1)
            some = slice(4096, None)
            slope, level = np.polyfit(
                lc[some], old["bias"][FIRST_WORD:].float().numpy()[some], 1
            )
            print("bias", slope, level)
            with open(args.vocab, encoding="utf-8") as vocab:
                ids = {
                    line.split("\t")[0]: FIRST_WORD + i for i, line in enumerate(vocab)
                }
            with open(args.donors, encoding="utf-8") as donors:
                for line in donors:
                    word, d = line.rstrip("\n").split("\t")
                    d = [ids[x] for x in d.split()]
                    v = model.emb.weight[d].mean(0)
                    model.emb.weight[ids[word]] = (
                        v + torch.randn_like(v) * v.std() * 0.15
                    )
                    model.bias[ids[word]] = (
                        slope * math.log(counts[ids[word] - FIRST_WORD] + 1) + level
                    )


def save(model, args):
    os.makedirs(args.out, exist_ok=True)
    torch.save(
        {
            "cfg": model.cfg,
            "model": {k: v.half().cpu() for k, v in model.state_dict().items()},
        },
        args.out + "/model.tmp",
    )
    os.replace(args.out + "/model.tmp", args.out + "/model.pt")
