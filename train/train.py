"""Train the word model with sampled softmax. Usage: train.py <token dir> <vocab.tsv> <out> --hours H"""
import argparse, glob, json, math, os, time
import numpy as np, torch, torch.nn.functional as F
from concurrent.futures import ThreadPoolExecutor

ap = argparse.ArgumentParser()
ap.add_argument("tokens"); ap.add_argument("vocab"); ap.add_argument("out")
ap.add_argument("--hours", type=float, default=3)
ap.add_argument("--steps", type=int, default=0)
ap.add_argument("--d", type=int, default=256); ap.add_argument("--layers", type=int, default=4)
ap.add_argument("--heads", type=int, default=4); ap.add_argument("--ff", type=int)
ap.add_argument("--kv-heads", type=int, help="KV heads for --swiglu-rope (default 2, or infer from --start)")
ap.add_argument("--qk-norm", action=argparse.BooleanOptionalAction, default=None,
                help="per-head Q/K RMSNorm for --swiglu-rope (on for new models, inferred for --start)")
ap.add_argument("--swiglu-rope", action="store_true", help="experimental PyTorch model with SwiGLU, RoPE and RMSNorm (no Rust export)")
ap.add_argument("--batch", type=int, default=160); ap.add_argument("--ctx", type=int, default=64)
ap.add_argument("--lr", type=float, default=2e-3); ap.add_argument("--neg", type=int, default=4096)
ap.add_argument("--head", type=int, default=4096)
ap.add_argument("--start", help="go on from this model.pt")
ap.add_argument("--donors", help="word<TAB>donor words, for words added to the end of the vocabulary")
ap.add_argument("--chats", action="store_true", help="more weight on chat-like texts")
ap.add_argument("--russian", action="store_true", help="mostly Russian, English only as a base")
ap.add_argument("--until", help="HH:MM, stop at this time; the learning rate follows the clock")
ap.add_argument("--hours_warm", type=int, default=1000)
ap.add_argument("--loud", action="store_true", help="full speed even when someone is at the computer")
ap.add_argument("--unk", type=float, default=0.03, help="share of input words hidden as unknown, so typos do not confuse the model")
a = ap.parse_args()
if a.swiglu_rope:
    from model_rope import WordLM
else:
    if a.qk_norm is not None:
        ap.error("--qk-norm and --no-qk-norm require --swiglu-rope")
    if a.kv_heads is not None:
        ap.error("--kv-heads requires --swiglu-rope")
    from model import WordLM
if a.ff is None:
    a.ff = 512 if a.swiglu_rope else 768
torch.manual_seed(1); rng = np.random.default_rng(1)
dev = "cuda"
FIRST = 15
counts = np.array([int(l.split("\t")[1]) for l in open(a.vocab, encoding="utf-8")], dtype=np.float64)
V = FIRST + len(counts)

# Share of each source in a batch. Chat-like text matters most.
W = {"troll_extra": .035, "troll": .09, "ru_2ch": .05, "ru_dialogues": .16, "ru_pikabu_part": .06, "ru_pikabu2": .07, "ru_small": .004, "ru_subs": .12, "ru_web": .15,
     "en_wild": .05, "en_ms_lines": .03, "en_ms_more-lines-mixed": .05, "en_subs_part": .13, "en_web": .17}
if a.chats:
    W.update({"troll_extra": .03, "troll": .11, "ru_2ch": .07, "ru_dialogues": .18, "ru_pikabu_part": .05, "ru_pikabu2": .06, "ru_subs": .09, "ru_web": .10,
              "en_wild": .07, "en_ms_lines": .06, "en_ms_more-lines-mixed": .11, "en_subs_part": .06, "en_web": .11})
if a.russian:
    W.update({"troll_extra": .03, "troll": .17, "ru_2ch": .11, "ru_dialogues": .20, "ru_pikabu_part": .08, "ru_pikabu2": .08, "ru_subs": .09, "ru_web": .13,
              "en_wild": .02, "en_ms_lines": .015, "en_ms_more-lines-mixed": .025, "en_subs_part": .03, "en_web": .03})
src, held = [], []
for p in sorted(glob.glob(a.tokens + "/*.u32")):
    n = os.path.basename(p)[:-4]
    m = np.memmap(p, dtype=np.uint32, mode="r")
    cut = max(len(m) - 200_000, int(len(m) * .99))
    src.append((n, m[:cut], W.get(n, .02))); held.append((n, m[cut:]))
w = np.array([s[2] for s in src]); w /= w.sum()
print({s[0]: (len(s[1]) // 1_000_000, round(float(x), 3)) for s, x in zip(src, w)}, "vocab", V, flush=True)


class Feed:
    """Windows of one source. The texts lie on a slow disk, so big pieces are read in a row and
    kept in memory; each is replaced in the background once it has been used about once."""
    SEG, KEEP = 3_000_000, 8

    def __init__(self, m):
        self.m, self.used = m, 0
        self.small = len(m) <= self.SEG * self.KEEP
        self.segs = [np.array(m)] if self.small else [self.read() for _ in range(self.KEEP)]
        self.next = None

    def read(self):
        st = int(feed_rng.integers(0, len(self.m) - self.SEG))
        return np.array(self.m[st: st + self.SEG])

    def window(self):
        s = self.segs[int(rng.integers(0, len(self.segs)))]
        st = int(rng.integers(0, len(s) - a.ctx - 1))
        if not self.small:
            self.used += a.ctx
            if self.used >= self.SEG:
                if self.next is None:
                    self.next = pool.submit(self.read)
                elif self.next.done():
                    self.segs.pop(0); self.segs.append(self.next.result()); self.next = None; self.used = 0
        return s[st: st + a.ctx + 1]


feed_rng = np.random.default_rng(2)
pool = ThreadPoolExecutor(1)
t = time.time(); feeds = [Feed(s[1]) for s in src]; held = [(n, np.array(m[:48 * a.ctx + 1])) for n, m in held]
print(f"texts ready in {time.time() - t:.0f} s", flush=True)


def batch():
    which = rng.choice(len(src), a.batch, p=w)
    out = np.empty((a.batch, a.ctx + 1), dtype=np.int64)
    for i, s in enumerate(which):
        out[i] = feeds[s].window()
    return torch.from_numpy(out).pin_memory().to(dev, non_blocking=True)


options = {}
if a.start:
    ck = torch.load(a.start, map_location="cpu")
    if ("rope_theta" in ck["cfg"]) != a.swiglu_rope:
        ap.error("checkpoint architecture does not match --swiglu-rope setting")
    if a.swiglu_rope:
        cfg = ck["cfg"]
        # Earlier RoPE checkpoints used one KV head per query head.
        saved_kv = cfg.get("kv_heads", cfg["heads"])
        if a.heads != cfg["heads"] or a.kv_heads not in (None, saved_kv):
            ap.error("attention heads do not match the checkpoint")
        a.kv_heads = saved_kv
        options["rope_theta"] = cfg["rope_theta"]
        if a.qk_norm is None:
            a.qk_norm = cfg.get("qk_norm", False)
if a.swiglu_rope and a.qk_norm is not None:
    options["qk_norm"] = a.qk_norm
if a.swiglu_rope and a.kv_heads is not None:
    options["kv_heads"] = a.kv_heads
model = WordLM(V, a.d, a.layers, a.heads, a.ff, a.ctx, **options).to(dev)
if a.start:
    old = ck["model"]
    n = old["emb.weight"].shape[0]
    with torch.no_grad():
        for k, p in model.named_parameters():
            if k in ("emb.weight", "bias"): p[:n] = old[k].float().to(dev)
            elif k == "pos":                                  # a longer context: the new places start at zero
                c = min(len(p), len(old[k])); p.zero_(); p[:c] = old[k][:c].float().to(dev)
            elif k in old: p.copy_(old[k].float().to(dev))   # extra layers begin as "change nothing"
        if a.donors:
            # How biased a word is follows from how common it is.
            lc = np.log(counts[:n - FIRST] + 1); some = slice(4096, None)
            slope, level = np.polyfit(lc[some], old["bias"][FIRST:].float().numpy()[some], 1); print("bias", slope, level)
            ids = {l.split("\t")[0]: FIRST + i for i, l in enumerate(open(a.vocab, encoding="utf-8"))}
            for l in open(a.donors, encoding="utf-8"):
                word, d = l.rstrip("\n").split("\t"); d = [ids[x] for x in d.split()]
                v = model.emb.weight[d].mean(0)
                model.emb.weight[ids[word]] = v + torch.randn_like(v) * v.std() * .15
                model.bias[ids[word]] = slope * math.log(counts[ids[word] - FIRST] + 1) + level
print("parameters", sum(p.numel() for p in model.parameters()), flush=True)
decay = [p for n, p in model.named_parameters() if p.ndim == 2 and "emb" not in n and "pos" not in n]
rest = [p for n, p in model.named_parameters() if not (p.ndim == 2 and "emb" not in n and "pos" not in n)]
opt = torch.optim.AdamW([{"params": decay, "weight_decay": .02}, {"params": rest, "weight_decay": 0}], lr=a.lr, betas=(.9, .99), fused=True)
scaler = torch.amp.GradScaler()

H = a.head
tail = torch.tensor(counts[H - FIRST:] ** .6, device=dev, dtype=torch.float32)
tail /= tail.sum()
cum = tail.double().cumsum(0)
logq = torch.zeros(V, device=dev)
logq[H:] = torch.log(tail * a.neg)
headids = torch.arange(H, device=dev)


def loss_fn(h, y):
    h, y = h.reshape(-1, a.d), y.reshape(-1)
    neg = (torch.searchsorted(cum, torch.rand(a.neg, device=dev, dtype=torch.double)).clamp_(max=len(tail) - 1) + H)
    with torch.autocast("cuda", torch.float16):
        head = h @ model.emb.weight[:H].T
        tl = h @ model.emb.weight[neg].T
    # Sums of exponents are taken separately, so the big tables are never copied together.
    def lse(t, b):
        return torch.logsumexp(t.float() + b, 1)
    tail_hit = neg[None] == y[:, None]
    tl = tl.masked_fill(tail_hit, -1e4)
    pos = (h.float() * model.emb(y)).sum(-1) + model.bias[y] - logq[y]
    own = torch.where(y < H, torch.full_like(pos, -1e4), pos)
    Z = torch.logsumexp(torch.stack([lse(head, model.bias[:H]), lse(tl, model.bias[neg] - logq[neg]), own], 1), 1)
    return (Z - pos).mean()


@torch.no_grad()
def evaluate():
    model.eval()
    res = {}
    for n, m in held:
        k = min((len(m) - 1) // a.ctx, 48)
        if k < 1:
            continue
        x = torch.from_numpy(np.stack([m[i * a.ctx: (i + 1) * a.ctx + 1] for i in range(k)]).astype(np.int64)).to(dev)
        tot = c = 0
        for xb in x.split(8):
            with torch.autocast("cuda", torch.float16):
                h = model(xb[:, :-1])
            h = h.float().reshape(-1, a.d); y = xb[:, 1:].reshape(-1)
            for hh, yy in zip(h.split(256), y.split(256)):
                tot += F.cross_entropy(hh @ model.emb.weight.T + model.bias, yy, reduction="sum").item(); c += len(yy)
        res[n] = round(tot / c, 3)
    model.train()
    return res


def save():
    os.makedirs(a.out, exist_ok=True)
    torch.save({"cfg": model.cfg, "model": {k: v.half().cpu() for k, v in model.state_dict().items()}}, a.out + "/model.tmp")
    os.replace(a.out + "/model.tmp", a.out + "/model.pt")


import ctypes
from ctypes import wintypes
U, K = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")
U.GetForegroundWindow.restype = wintypes.HWND; K.GetCurrentProcess.restype = wintypes.HANDLE
U.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
K.SetPriorityClass.argtypes = [wintypes.HANDLE, wintypes.DWORD]
D = ctypes.WinDLL("gdi32").D3DKMTSetProcessSchedulingPriorityClass; D.argtypes = [wintypes.HANDLE, ctypes.c_int]


class Last(ctypes.Structure):
    _fields_ = [("size", wintypes.UINT), ("at", wintypes.DWORD)]


class Polite:
    """Someone is at the computer (keys or mouse in the last 5 minutes, or a full-screen program):
    work in small pieces with pauses. Nobody is there: full speed."""
    on = None; at = 0
    def __call__(self):
        if a.loud:
            if self.on is None:
                self.on = False; K.SetPriorityClass(K.GetCurrentProcess(), 0x4000); print("full speed (asked for)", flush=True)
            return False
        if time.time() - self.at > 2:
            self.at = time.time()
            l = Last(8, 0); U.GetLastInputInfo(ctypes.byref(l))
            idle = ((K.GetTickCount() & 0xffffffff) - l.at & 0xffffffff) / 1000
            w = U.GetForegroundWindow(); q = wintypes.RECT(); U.GetWindowRect(w, ctypes.byref(q))
            name = ctypes.create_unicode_buffer(64); U.GetClassNameW(wintypes.HWND(w), name, 64)
            full = q.right - q.left >= U.GetSystemMetrics(0) and q.bottom - q.top >= U.GetSystemMetrics(1) and name.value not in ("Progman", "WorkerW", "")
            now = idle < 300 or full
            if now != self.on:
                self.on = now
                me = K.GetCurrentProcess()
                K.SetPriorityClass(me, 0x40 if now else 0x4000)
                print("quiet" if now else "full speed", "gpu priority", D(me, 0 if now else 1), flush=True)
        return self.on


polite = Polite()
K.SetThreadExecutionState(0x80000001)                       # no sleep while this runs
if a.until:
    end = time.mktime(time.strptime(time.strftime("%Y-%m-%d ") + a.until, "%Y-%m-%d %H:%M"))
    end += 86400 * (end < time.time())
t0 = time.time(); step = 0; avg = None; total = a.steps or None; best = None
while True:
    if a.until:
        part = (time.time() - t0) / (end - t0)
        if part >= 1 and total is None: total = step + 1
    elif total is None and step == 400:
        rate = 300 / (time.time() - t100)
        total = int(a.hours * 3600 * rate)
        print(f"rate {rate:.1f} steps/s, planned steps {total}", flush=True)
    T = total or 100_000
    lr = a.lr * min(1, (step + 1) / a.hours_warm) * (0.03 + 0.97 * 0.5 * (1 + math.cos(math.pi * (min(1, part) if a.until else min(1, step / T)))))
    for g in opt.param_groups:
        g["lr"] = lr
    b = batch()
    opt.zero_grad(set_to_none=True)
    quiet = polite(); parts = b.chunk(4 if quiet else 1)
    for part in parts:
        began = time.time()
        x = part[:, :-1]
        if a.unk:                                             # only the input: the answers stay true
            x = x.masked_fill((x >= FIRST) & (torch.rand(x.shape, device=dev) < a.unk), 0)
        with torch.autocast("cuda", torch.float16):
            h = model(x, drop=0.05)
        loss = loss_fn(h, part[:, 1:])
        scaler.scale(loss * (len(part) / len(b))).backward()
        if quiet:
            torch.cuda.synchronize(); time.sleep(2 * (time.time() - began))
    scaler.unscale_(opt)
    torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
    scaler.step(opt); scaler.update()
    if step % 20 == 0:
        l = loss.item(); avg = l if avg is None else .97 * avg + .03 * l
    if step == 100:
        torch.cuda.synchronize(); t100 = time.time()
    if step == 300:
        torch.cuda.synchronize(); print(f"speed {200 / (time.time() - t100):.2f} steps/s, memory {torch.cuda.max_memory_allocated() / 2**30:.1f} GB", flush=True)
    step += 1
    if step % 1000 == 0:
        print(f"{step} loss {avg:.3f} lr {lr:.2e} {(time.time() - t0) / 60:.1f} min", flush=True)
    if step % (5000 if a.until else 10000) == 0 or step == total:
        print(step, "held-out", evaluate(), flush=True); save()
    if step == total:
        break
print("DONE", flush=True)
