"""model.pt -> raw weight files for `prep pack`. Word vectors become int8 with one scale per word."""
import os, sys
import numpy as np, torch

src, out = sys.argv[1:3]
os.makedirs(out, exist_ok=True)
ck = torch.load(src, map_location="cpu")
if "rope_theta" in ck["cfg"]:
    sys.exit("SwiGLU/RoPE checkpoints are not supported by the Rust model format.")
c, m = ck["cfg"], {k: v.float() for k, v in ck["model"].items()}
np.array([c["vocab"], c["d"], c["layers"], c["heads"], c["ff"], c["ctx"]], np.uint32).tofile(out + "/config.u32")
e = m["emb.weight"]
s = e.abs().amax(1).clamp(min=1e-8) / 127
(e / s[:, None]).round().clamp(-127, 127).numpy().astype(np.int8).tofile(out + "/emb.i8")
s.numpy().astype(np.float32).tofile(out + "/scale.f32")
m["bias"].numpy().astype(np.float32).tofile(out + "/bias.f32")
parts = [m["pos"]]
for i in range(c["layers"]):
    b = f"blocks.{i}."
    parts += [m[b + k] for k in ("n1.g", "n2.g", "qkv.weight", "out.weight", "up.weight", "up.bias", "down.weight")]
parts.append(m["norm.g"])
np.concatenate([p.numpy().astype(np.float32).ravel() for p in parts]).tofile(out + "/dense.f32")
print("exported", c)
