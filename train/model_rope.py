import torch, torch.nn as nn, torch.nn.functional as F


def rotary(x, cos, sin):
    """Rotate adjacent channel pairs in [batch, heads, time, head_dim]."""
    even, odd = x[..., ::2], x[..., 1::2]
    return torch.stack((even * cos - odd * sin, odd * cos + even * sin), dim=-1).flatten(-2)


class Block(nn.Module):
    def __init__(self, d, h, ff, kv_heads, qk_norm):
        super().__init__()
        self.h, self.kv_heads = h, kv_heads
        self.kv_dim = d // h * kv_heads
        self.n1, self.n2 = nn.RMSNorm(d, eps=1e-5), nn.RMSNorm(d, eps=1e-5)
        self.qkv = nn.Linear(d, d + 2 * self.kv_dim, bias=False)
        # Normalize each head independently, sharing gains across heads.
        self.qk_norm = qk_norm
        if qk_norm:
            self.q_norm = nn.RMSNorm(d // h, eps=1e-5)
            self.k_norm = nn.RMSNorm(d // h, eps=1e-5)
        # The output projections start at zero, so both gains must start nonzero.
        self.attn_scale = nn.Parameter(torch.ones(()))
        self.ffn_scale = nn.Parameter(torch.ones(()))
        self.out = nn.Linear(d, d, bias=False)
        self.gate_up = nn.Linear(d, 2 * ff, bias=False)
        self.down = nn.Linear(ff, d, bias=False)

    def forward(self, x, drop, cos, sin):
        B, T, D = x.shape
        q, k, v = self.qkv(self.n1(x)).split((D, self.kv_dim, self.kv_dim), dim=-1)
        hd = D // self.h
        q = q.view(B, T, self.h, hd).transpose(1, 2)
        k = k.view(B, T, self.kv_heads, hd).transpose(1, 2)
        v = v.view(B, T, self.kv_heads, hd).transpose(1, 2)
        if self.qk_norm:
            # Match RMSNorm weights under autocast, then restore the attention dtype.
            q = self.q_norm(q.to(self.q_norm.weight.dtype)).to(v.dtype)
            k = self.k_norm(k.to(self.k_norm.weight.dtype)).to(v.dtype)
        q, k = rotary(q, cos, sin), rotary(k, cos, sin)
        a = F.scaled_dot_product_attention(q, k, v, is_causal=True, enable_gqa=self.kv_heads != self.h)
        attn = self.out(a.transpose(1, 2).reshape(B, T, D))
        x = x + self.attn_scale * F.dropout(attn, drop, self.training)
        gate, up = self.gate_up(self.n2(x)).chunk(2, dim=-1)
        ffn = self.down(F.silu(gate) * up)
        return x + self.ffn_scale * F.dropout(ffn, drop, self.training)


class WordLM(nn.Module):
    """Word-level causal transformer with tied input and output vectors."""

    def __init__(self, vocab, d=256, layers=4, heads=4, ff=512, ctx=64, rope_theta=10000.0, kv_heads=2, qk_norm=True):
        super().__init__()
        if heads <= 0 or d <= 0 or d % (2 * heads):
            raise ValueError("RoPE requires an even integer head dimension")
        if kv_heads <= 0 or heads % kv_heads:
            raise ValueError("kv_heads must be a positive divisor of heads")
        if ctx <= 0 or rope_theta <= 0:
            raise ValueError("ctx and rope_theta must be positive")
        self.cfg = dict(vocab=vocab, d=d, layers=layers, heads=heads, ff=ff, ctx=ctx, rope_theta=rope_theta,
                        kv_heads=kv_heads, qk_norm=qk_norm)
        self.emb = nn.Embedding(vocab, d)
        # Shared across layers. Rebuild from cfg on load.
        hd = d // heads
        inv_freq = rope_theta ** (-torch.arange(0, hd, 2, dtype=torch.float32) / hd)
        angles = torch.outer(torch.arange(ctx, dtype=torch.float32), inv_freq)
        self.register_buffer("cos", angles.cos(), persistent=False)
        self.register_buffer("sin", angles.sin(), persistent=False)
        self.bias = nn.Parameter(torch.zeros(vocab))
        self.blocks = nn.ModuleList(Block(d, heads, ff, kv_heads, qk_norm) for _ in range(layers))
        self.norm = nn.RMSNorm(d, eps=1e-5)
        nn.init.normal_(self.emb.weight, std=d ** -0.5)
        for b in self.blocks:
            nn.init.zeros_(b.out.weight)
            nn.init.zeros_(b.down.weight)

    def forward(self, x, drop=0.0):
        t = x.size(1)
        if t > self.cfg["ctx"]:
            raise ValueError("sequence exceeds configured context")
        h = self.emb(x) * self.cfg["d"] ** 0.5
        dtype = torch.get_autocast_dtype(x.device.type) if torch.is_autocast_enabled(x.device.type) else h.dtype
        cos, sin = self.cos[:t].to(dtype), self.sin[:t].to(dtype)
        for b in self.blocks:
            h = b(h, drop, cos, sin)
        return self.norm(h)
