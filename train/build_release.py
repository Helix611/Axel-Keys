"""Build the release with every flag it needs, then check the three programs.
Usage: python train/build_release.py [AxelKeysSetup.exe] [-j N]
The model is AXELKEYS_MODEL, or model/compact.bin.

One command, so that no flag can be forgotten: 1.7.3 had its setup and uninstaller built without
Control Flow Guard, because RUSTFLAGS was set for the first of the two commands only.
-Zlocation-detail=none is not used for the program: Microsoft flagged it.
"""
import hashlib
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent


def flags():
    home = os.environ["USERPROFILE"]
    return [f"--remap-path-prefix={home}=src", "-Ccontrol-flow-guard=yes",
            "-Clink-arg=/CETCOMPAT", "-Clink-arg=/RELEASE"]


# What the uninstaller is made of.
UNINSTALLER = ["crates/setup/src/uninstall.rs", "crates/setup/src/system.rs", "crates/setup/build.rs", "crates/dll_link.rs",
               "crates/app/assets/icon.ico", "crates/app/assets/app.manifest"]
NOTE = ROOT / "crates" / "setup" / "uninstall.txt"


def kept():
    """The released uninstaller, kept/Uninstall.exe, while its code is unchanged. A new build differs
    only in the version number, yet Microsoft flagged that of 1.9.0 and not the one of 1.8.0, and a
    file many people have already is trusted sooner. NOTE holds the hash of the code and of the file.
    None when either differs or the file is not here: then a new one is built."""
    code = hashlib.sha256(b"".join((ROOT / f).read_bytes().replace(b"\r\n", b"\n") for f in UNINSTALLER)).hexdigest()
    file = ROOT / "kept" / "Uninstall.exe"
    if not file.exists() or not NOTE.exists():
        return None
    return file if NOTE.read_text("ascii").split() == [code, hashlib.sha256(file.read_bytes()).hexdigest()] else None


def main():
    args = sys.argv[1:]
    jobs = []
    if "-j" in args:
        i = args.index("-j")
        jobs = ["-j", args[i + 1]]
        del args[i:i + 2]
    paths = [a for a in args if not a.startswith("--")]
    setup = Path(paths[0] if paths else ROOT / "AxelKeysSetup.exe").resolve()
    model = Path(os.environ.get("AXELKEYS_MODEL") or ROOT / "model" / "compact.bin").resolve(strict=True)
    target = ROOT / "target" / "clean"
    env = dict(os.environ, AXELKEYS_MODEL=str(model), CARGO_TARGET_DIR=str(target),
               CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags()))

    def run(*command, environment=env):
        subprocess.run(command, cwd=ROOT, env=environment, check=True)

    target.mkdir(parents=True, exist_ok=True)
    run("cargo", "build", *jobs, "--release", "-p", "axelkeys")
    # `prep` itself is a tool: built without the flags and elsewhere.
    plain = {k: v for k, v in os.environ.items() if k not in ("CARGO_ENCODED_RUSTFLAGS", "RUSTFLAGS")}
    plain["CARGO_TARGET_DIR"] = str(ROOT / "target")
    run("cargo", "build", *jobs, "--profile", "tool", "-p", "prep", environment=plain)
    release = target / "release"
    setup_env = dict(env)
    if jobs:
        setup_env["CARGO_BUILD_JOBS"] = jobs[1]
    if old := kept():
        setup_env["AXELKEYS_UNINSTALLER"] = str(old)
    print("uninstaller:", "kept from an earlier release" if old else "built anew", flush=True)
    run(str(ROOT / "target" / "tool" / "prep.exe"), "installer", str(release / "axelkeys.exe"),
        str(model), str(setup), environment=setup_env)
    check = [sys.executable, str(ROOT / "train" / "check_binary.py"), str(release / "axelkeys.exe"),
             str(release / "uninstall.exe"), str(setup)]
    run(*check)


if __name__ == "__main__":
    main()
