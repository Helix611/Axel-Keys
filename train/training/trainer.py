import math
import time

import torch

from .checkpoint import save
from .config import FIRST_WORD
from .evaluation import evaluate
from .runtime import Polite, autocast, prevent_sleep


def train_step(model, batch, optimizer, scaler, loss_fn, polite, args):
    device = batch.device
    optimizer.zero_grad(set_to_none=True)
    quiet = polite()
    parts = batch.chunk(4 if quiet else 1)
    for part in parts:
        began = time.time()
        x = part[:, :-1]
        if args.unk:  # only the input: the answers stay true
            x = x.masked_fill(
                (x >= FIRST_WORD) & (torch.rand(x.shape, device=device) < args.unk), 0
            )
        with autocast(device):
            h = model(x, drop=0.05)
        loss = loss_fn(h, part[:, 1:])
        scaler.scale(loss * (len(part) / len(batch))).backward()
        if quiet:
            if device.type == "cuda":
                torch.cuda.synchronize(device)
            time.sleep(2 * (time.time() - began))
    scaler.unscale_(optimizer)
    torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
    scaler.step(optimizer)
    scaler.update()
    return loss


def train(model, batch, held, loss_fn, args):
    device = model.bias.device
    use_cuda = device.type == "cuda"
    decay, rest = [], []
    for name, parameter in model.named_parameters():
        if parameter.ndim == 2 and "emb" not in name and "pos" not in name:
            decay.append(parameter)
        else:
            rest.append(parameter)
    optimizer = torch.optim.AdamW(
        [{"params": decay, "weight_decay": 0.02}, {"params": rest, "weight_decay": 0}],
        lr=args.lr,
        betas=(0.9, 0.99),
        fused=use_cuda,
    )
    scaler = torch.amp.GradScaler(enabled=use_cuda)
    polite = Polite(args.loud)
    prevent_sleep()
    if args.until:
        end = time.mktime(
            time.strptime(time.strftime("%Y-%m-%d ") + args.until, "%Y-%m-%d %H:%M")
        )
        end += 86400 * (end < time.time())
    t0 = time.time()
    step = 0
    avg = None
    total = args.steps or None
    t100 = None
    while True:
        if args.until:
            progress = (time.time() - t0) / (end - t0)
            if progress >= 1 and total is None:
                total = step + 1
        elif total is None and step == 400:
            rate = 300 / (time.time() - t100)
            total = int(args.hours * 3600 * rate)
            print(f"rate {rate:.1f} steps/s, planned steps {total}", flush=True)
        if not args.until:
            progress = step / (total or 100_000)
        warmup = min(1, (step + 1) / args.hours_warm)
        cosine = 0.5 * (1 + math.cos(math.pi * min(1, progress)))
        lr = args.lr * warmup * (0.03 + 0.97 * cosine)
        for g in optimizer.param_groups:
            g["lr"] = lr
        loss = train_step(model, batch(), optimizer, scaler, loss_fn, polite, args)
        if step % 20 == 0:
            value = loss.item()
            avg = value if avg is None else 0.97 * avg + 0.03 * value
        if step == 100:
            if device.type == "cuda":
                torch.cuda.synchronize(device)
            t100 = time.time()
        if step == 300:
            if device.type == "cuda":
                torch.cuda.synchronize(device)
            message = f"speed {200 / (time.time() - t100):.2f} steps/s"
            if use_cuda:
                message += (
                    f", memory {torch.cuda.max_memory_allocated(device) / 2**30:.1f} GB"
                )
            print(message, flush=True)
        step += 1
        if step % 1000 == 0:
            print(
                f"{step} loss {avg:.3f} lr {lr:.2e} {(time.time() - t0) / 60:.1f} min",
                flush=True,
            )
        if step % (5000 if args.until else 10000) == 0 or step == total:
            print(step, "held-out", evaluate(model, held, args), flush=True)
            save(model, args)
        if step == total:
            break
    print("DONE", flush=True)
