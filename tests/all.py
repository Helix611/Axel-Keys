"""Every test of this folder at once: `python tests/all.py`. Works on Windows and on Linux.

The tests of the engine, of the program for this system, the exam of quality (exam.py), the large
sets (sets.py) and the memory and speed (load.py), then a summary to paste into a pull request. `python tests/all.py --quick` runs the exam alone."""
import os, platform, subprocess, sys, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WINDOWS = os.name == "nt"
env = {**os.environ, "MODEL": str(ROOT / "model" / "compact.bin"), "AXELKEYS_MODEL": str(ROOT / "model" / "compact.bin"), "PYTHONUTF8": "1"}
exam = ("Quality: the exam", [sys.executable, "tests/exam.py"], ROOT)
steps = [("Engine", ["cargo", "test", "-p", "engine", "--profile", "tool", "--", "--include-ignored"], ROOT)]
if WINDOWS:
    steps += [
        ("Program for Windows", ["cargo", "test", "-p", "axelkeys"], ROOT),
        ("Setup for Windows", ["cargo", "test", "-p", "axelkeys-setup"], ROOT),
    ]
else:
    if not (ROOT / "linux" / "axel-linux").exists():
        print("Linux: run linux/build-rust.sh first to test the program itself, see linux/README.md\n")
    else:
        steps += [(f"Linux: {n}", ["/usr/bin/python3", "-B", n], ROOT / "linux") for n in ("quality.py", "test_layout.py", "test_recovery.py", "test_rules.py")]
# On Linux the live typing tests too, one after another: each opens a screen of its own.
if not WINDOWS and (ROOT / "linux" / "axel-linux").exists():
    live = [["test_learning.py"], ["test_ibus.py", "--advanced"], ["test_wayland.py"], ["test_wayland.py", "sway"], ["test_ui.py"]]
    package = ROOT / "linux" / "dist" / "AxelKeys-linux-amd64.tar.gz"
    if package.exists():
        live.append(["test_updates.py", str(package)])
    steps += [("Linux: " + " ".join(n[:1] + [x for x in n[1:] if x != str(package)]), ["/usr/bin/python3", "-B", *n], ROOT / "linux") for n in live]
steps.append(exam)
steps += [
    ("Quality: the large sets", [sys.executable, "tests/sets.py"], ROOT),
    ("Memory and speed", [sys.executable, "tests/load.py"], ROOT),
]
if "--quick" in sys.argv:
    steps = [exam]


def main():
    for s in (sys.stdout, sys.stderr):
        s.reconfigure(encoding="utf-8")
    done = []
    for name, command, where in steps:
        print(f"\n=== {name}\n", flush=True)
        start = time.time()
        code = subprocess.run(command, cwd=where, env=env).returncode
        done.append((name, code, time.time() - start))
    print(f"\n=== Summary: {platform.system()} {platform.release()}, {platform.machine()}\n")
    for name, code, spent in done:
        print(f"{'OK  ' if not code else 'FAIL'} {name} ({spent:.0f} s)")
    return any(code for _, code, _ in done)


if __name__ == "__main__":
    sys.exit(main())
