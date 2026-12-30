"""Device selection and platform-specific training controls."""

import sys
from contextlib import nullcontext

import torch

if sys.platform == "win32":
    from .runtime_windows import Polite, prevent_sleep
else:

    def prevent_sleep():
        """Sleep prevention is only implemented on Windows."""

    class Polite:
        def __init__(self, loud):
            pass

        def __call__(self):
            return False


def resolve_device(requested):
    if requested == "auto":
        requested = "cuda" if torch.cuda.is_available() else "cpu"
    elif requested == "cuda" and not torch.cuda.is_available():
        raise SystemExit(
            "CUDA is unavailable. Use --device cpu or install a CUDA-enabled PyTorch build and driver."
        )
    return torch.device(requested)


def autocast(device):
    if device.type == "cuda":
        return torch.autocast("cuda", torch.float16)
    return nullcontext()
