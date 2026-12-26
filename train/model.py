import torch, torch.nn as nn, torch.nn.functional as F


class Norm(nn.Module):
    def __init__(self, d):
        super().__init__()
        self.g = nn.Parameter(torch.ones(d))

    def forward(self, x):
        x = x.float()
        return x * torch.rsqrt(x.pow(2).mean(-1, keepdim=True) + 1e-5) * self.g


class Block(nn.Module):
    def __init__(self, d, h, ff):
        super().__init__()
        self.h = h
        self.n1, self.n2 = Norm(d), Norm(d)
        self.qkv = nn.Linear(d, 3 * d, bias=False)
        self.out = nn.Linear(d, d, bias=False)
        self.up = nn.Linear(d, ff)
        self.down = nn.Linear(ff, d, bias=False)

    def forward(self, x, drop):
        B, T, D = x.shape
        q, k, v = self.qkv(self.n1(x)).view(B, T, 3, self.h, D // self.h).permute(2, 0, 3, 1, 4)
        a = F.scaled_dot_product_attention(q, k, v, is_causal=True)
        x = x + F.dropout(self.out(a.transpose(1, 2).reshape(B, T, D)), drop, self.training)
        return x + F.dropout(self.down(F.relu(self.up(self.n2(x))).square()), drop, self.training)


class WordLM(nn.Module):
    """Word-level causal transformer with tied input and output vectors."""

    def __init__(self, vocab, d=256, layers=4, heads=4, ff=768, ctx=64):
        super().__init__()
        self.cfg = dict(vocab=vocab, d=d, layers=layers, heads=heads, ff=ff, ctx=ctx)
        self.emb = nn.Embedding(vocab, d)
        self.pos = nn.Parameter(torch.zeros(ctx, d))
        self.bias = nn.Parameter(torch.zeros(vocab))
        self.blocks = nn.ModuleList(Block(d, heads, ff) for _ in range(layers))
        self.norm = Norm(d)
        nn.init.normal_(self.emb.weight, std=d ** -0.5)
        nn.init.normal_(self.pos, std=0.01)
        for b in self.blocks:
            nn.init.zeros_(b.out.weight)
            nn.init.zeros_(b.down.weight)

    def forward(self, x, drop=0.0):
        h = self.emb(x) * self.cfg["d"] ** 0.5 + self.pos[: x.shape[1]]
        for b in self.blocks:
            h = b(h, drop)
        return self.norm(h)
