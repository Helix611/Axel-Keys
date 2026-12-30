import argparse

FIRST_WORD = 15


def parse_args():
    ap = argparse.ArgumentParser()
    ap.add_argument("tokens")
    ap.add_argument(
        "--device",
        choices=("auto", "cpu", "cuda"),
        default="auto",
        help="auto selects CUDA when available, otherwise CPU",
    )
    ap.add_argument("vocab")
    ap.add_argument("out")
    ap.add_argument("--hours", type=float, default=3)
    ap.add_argument("--steps", type=int, default=0)
    ap.add_argument("--d", type=int, default=256)
    ap.add_argument("--layers", type=int, default=4)
    ap.add_argument("--heads", type=int, default=4)
    ap.add_argument("--ff", type=int, default=768)
    ap.add_argument("--batch", type=int, default=160)
    ap.add_argument("--ctx", type=int, default=64)
    ap.add_argument("--lr", type=float, default=2e-3)
    ap.add_argument("--neg", type=int, default=4096)
    ap.add_argument("--head", type=int, default=4096)
    ap.add_argument("--start", help="go on from this model.pt")
    ap.add_argument(
        "--donors",
        help="word<TAB>donor words, for words added to the end of the vocabulary",
    )
    ap.add_argument(
        "--chats", action="store_true", help="more weight on chat-like texts"
    )
    ap.add_argument(
        "--russian",
        action="store_true",
        help="mostly Russian, English only as a base",
    )
    ap.add_argument(
        "--until", help="HH:MM, stop at this time; the learning rate follows the clock"
    )
    ap.add_argument("--hours_warm", type=int, default=1000)
    ap.add_argument(
        "--loud",
        action="store_true",
        help="full speed even when someone is at the computer",
    )
    ap.add_argument(
        "--unk",
        type=float,
        default=0.03,
        help="share of input words hidden as unknown, so typos do not confuse the model",
    )
    return ap.parse_args()
