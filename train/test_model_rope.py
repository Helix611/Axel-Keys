import unittest
import torch
import torch.nn.functional as F
from model_rope import WordLM, rotary


class ModelTests(unittest.TestCase):
    def setUp(self):
        torch.manual_seed(7)
        self.m = WordLM(64, d=32, heads=4, layers=2, ff=48, ctx=32)
        # Activate both branches so residual identity cannot mask errors.
        for b in self.m.blocks:
            torch.nn.init.normal_(b.out.weight, std=.1)
            torch.nn.init.normal_(b.down.weight, std=.1)
        self.x = torch.randint(0, 64, (3, 19))

    def test_rmsnorm(self):
        for norm in [self.m.norm, *(n for b in self.m.blocks for n in (b.n1, b.n2))]:
            self.assertIsInstance(norm, torch.nn.RMSNorm)
            self.assertEqual(norm.eps, 1e-5)
        norm = self.m.norm
        x = torch.randn(3, 19, 32, requires_grad=True)
        grad = torch.randn_like(x)
        actual = norm(x)
        expected = x * torch.rsqrt(x.square().mean(-1, keepdim=True) + 1e-5) * norm.weight
        torch.testing.assert_close(actual, expected)
        params = (x, norm.weight)
        torch.testing.assert_close(torch.autograd.grad(actual, params, grad),
                                   torch.autograd.grad(expected, params, grad))

    def test_rope_complex_reference(self):
        x = torch.randn(3, 4, 32, 8)
        m = self.m
        angles = torch.arange(32)[:, None] / 10000 ** (torch.arange(4) / 4)
        z = torch.view_as_complex(x.reshape(3, 4, 32, 4, 2))
        ref = torch.view_as_real(z * torch.polar(torch.ones_like(angles), angles)).flatten(-2)
        torch.testing.assert_close(rotary(x, m.cos, m.sin), ref)

    def test_gqa_reference(self):
        m = self.m
        b = m.blocks[0]
        self.assertEqual((b.h, b.kv_heads, b.qkv.out_features), (4, 2, 64))
        x = torch.randn(2, 32, 32, requires_grad=True)
        with torch.no_grad():
            b.q_norm.weight.uniform_(.5, 1.5)
            b.k_norm.weight.uniform_(.5, 1.5)
            b.attn_scale.fill_(.7)
            b.ffn_scale.fill_(1.3)
        actual = b(x, 0, m.cos, m.sin)
        q, k, v = b.qkv(b.n1(x)).split((32, 16, 16), -1)
        def normalized(t, weight):
            t = t.view(2, 32, -1, 8).transpose(1, 2)
            return t * torch.rsqrt(t.square().mean(-1, keepdim=True) + 1e-5) * weight

        q = rotary(normalized(q, b.q_norm.weight), m.cos, m.sin)
        k = rotary(normalized(k, b.k_norm.weight), m.cos, m.sin)
        v = v.view(2, 32, 2, 8).transpose(1, 2)
        a = F.scaled_dot_product_attention(
            q, k.repeat_interleave(2, 1), v.repeat_interleave(2, 1), is_causal=True
        )
        h = x + b.attn_scale * b.out(a.transpose(1, 2).reshape_as(x))
        gate, up = b.gate_up(b.n2(h)).chunk(2, -1)
        ref = h + b.ffn_scale * b.down(F.silu(gate) * up)
        torch.testing.assert_close(actual, ref)
        grad = torch.randn_like(x)
        params = (x, b.qkv.weight, b.q_norm.weight, b.k_norm.weight, b.attn_scale, b.ffn_scale)
        torch.testing.assert_close(torch.autograd.grad(actual, params, grad),
                                   torch.autograd.grad(ref, params, grad), atol=1e-5, rtol=1e-4)

    def test_residual_identity(self):
        m = self.m
        b = m.blocks[0]
        self.assertEqual((b.attn_scale.item(), b.ffn_scale.item()), (1., 1.))
        with torch.no_grad():
            b.attn_scale.zero_()
            b.ffn_scale.zero_()
        x = torch.randn(2, 32, 32, requires_grad=True)
        y = b(x, 0, m.cos, m.sin)
        torch.testing.assert_close(y, x)
        torch.testing.assert_close(torch.autograd.grad(y.sum(), x)[0], torch.ones_like(x))

    def test_disable_qk_norm(self):
        m = WordLM(**dict(self.m.cfg, qk_norm=False))
        self.assertFalse(any("_norm.weight" in key for key in m.state_dict()))
        self.assertEqual(m(self.x).shape, (3, 19, 32))

    def test_head_counts(self):
        for kv in (0, 3, 5):
            with self.assertRaises(ValueError):
                WordLM(64, heads=4, kv_heads=kv)
        for kv in (1, 2, 4):
            m = WordLM(64, d=32, layers=1, heads=4, kv_heads=kv)
            self.assertEqual(m.blocks[0].qkv.out_features, 32 + 16 * kv)
            self.assertEqual(m(self.x).shape, (3, 19, 32))

    def test_swiglu(self):
        b = self.m.blocks[0]
        torch.nn.init.zeros_(b.out.weight)
        x = torch.randn(2, 32, 32)
        w, u = b.gate_up.weight.chunk(2)
        h = b.n2(x)
        ref = x + b.down(F.silu(h @ w.T) * (h @ u.T))
        torch.testing.assert_close(b(x, 0, self.m.cos, self.m.sin), ref)

    def test_causal(self):
        m = self.m.eval()
        torch.testing.assert_close(m(self.x)[:, :11], m(self.x[:, :11]))

    def test_amp(self):
        with torch.autocast("cpu", dtype=torch.bfloat16):
            loss = self.m(self.x, drop=.05).square().mean()
        loss.backward()
        self.assertTrue(torch.isfinite(self.m.blocks[0].qkv.weight.grad).all())

    def test_checkpoint(self):
        state = self.m.state_dict()
        self.assertFalse({"cos", "sin", "pos"} & state.keys())
        copy = WordLM(**self.m.cfg)
        copy.load_state_dict(state)
        torch.testing.assert_close(copy(self.x), self.m(self.x))

    def test_bounds(self):
        with self.assertRaises(ValueError):
            WordLM(64, d=36, heads=4)
        with self.assertRaises(ValueError):
            self.m(torch.zeros(1, 33, dtype=torch.long))

    def test_release_dimensions(self):
        m = WordLM(128, layers=8, ctx=128)
        for t in (1, 64, 128):
            self.assertEqual(m(torch.zeros(2, t, dtype=torch.long)).shape, (2, t, 256))

    def test_training(self):
        m = WordLM(**self.m.cfg)
        opt = torch.optim.AdamW(m.parameters(), lr=.005)
        losses = []
        # The next token depends on the preceding tokens.
        x = torch.arange(32).repeat(4, 1)
        for _ in range(30):
            opt.zero_grad()
            logits = F.linear(m(x[:, :-1]), m.emb.weight, m.bias)
            loss = F.cross_entropy(logits.transpose(1, 2), x[:, 1:])
            loss.backward()
            opt.step()
            losses.append(loss.item())
        for p in m.parameters():
            self.assertTrue(torch.isfinite(p.grad).all() and p.grad.abs().sum() > 0)
        print(f"Toy CE: {losses[0]:.4f} -> {losses[-1]:.4f}")
        self.assertLess(losses[-1], losses[0] * .5)


if __name__ == "__main__":
    torch.set_num_threads(2)
    unittest.main(verbosity=2)
