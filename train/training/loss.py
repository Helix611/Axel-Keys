import torch

from .config import FIRST_WORD
from .runtime import autocast


def make_loss(model, counts, args):
    device = model.bias.device
    vocab_size = len(model.bias)
    head_size = args.head
    tail = torch.tensor(
        counts[head_size - FIRST_WORD :] ** 0.6, device=device, dtype=torch.float32
    )
    tail /= tail.sum()
    cum = tail.double().cumsum(0)
    logq = torch.zeros(vocab_size, device=device)
    logq[head_size:] = torch.log(tail * args.neg)

    def loss_fn(h, y):
        h, y = h.reshape(-1, args.d), y.reshape(-1)
        neg = (
            torch.searchsorted(
                cum, torch.rand(args.neg, device=device, dtype=torch.double)
            ).clamp_(max=len(tail) - 1)
            + head_size
        )
        with autocast(device):
            head = h @ model.emb.weight[:head_size].T
            tl = h @ model.emb.weight[neg].T

        # Sums of exponents are taken separately, so the big tables are never copied together.
        def lse(t, b):
            return torch.logsumexp(t.float() + b, 1)

        tail_hit = neg[None] == y[:, None]
        tl = tl.masked_fill(tail_hit, -1e4)
        pos = (h.float() * model.emb(y)).sum(-1) + model.bias[y] - logq[y]
        own = torch.where(y < head_size, torch.full_like(pos, -1e4), pos)
        Z = torch.logsumexp(
            torch.stack(
                [
                    lse(head, model.bias[:head_size]),
                    lse(tl, model.bias[neg] - logq[neg]),
                    own,
                ],
                1,
            ),
            1,
        )
        return (Z - pos).mean()

    return loss_fn
