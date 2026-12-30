"""Train the word model with sampled softmax."""

from concurrent.futures import ThreadPoolExecutor

from training.config import FIRST_WORD, parse_args


def main():
    args = parse_args()
    import torch
    from training.checkpoint import restore
    from training.data import load_counts, load_data
    from training.loss import make_loss
    from training.runtime import resolve_device
    from training.trainer import train

    from model import WordLM

    device = resolve_device(args.device)
    print("device", device, flush=True)
    torch.manual_seed(1)
    counts = load_counts(args.vocab)
    vocab_size = FIRST_WORD + len(counts)
    with ThreadPoolExecutor(max_workers=1) as pool:
        batch, held = load_data(args, vocab_size, pool, device)
        model = WordLM(
            vocab_size, args.d, args.layers, args.heads, args.ff, args.ctx
        ).to(device)
        if args.start:
            restore(model, args, counts)
        print("parameters", sum(p.numel() for p in model.parameters()), flush=True)
        loss_fn = make_loss(model, counts, args)
        train(model, batch, held, loss_fn, args)


if __name__ == "__main__":
    main()
