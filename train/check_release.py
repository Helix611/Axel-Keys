"""Check release.py with a key made for the occasion, in a folder of its own: the note has the form every
installed version reads, and a wrong version, key or step back writes nothing. The real key is not touched.
Usage: python train/check_release.py"""
import ctypes, hashlib, os, shutil, subprocess, sys, tempfile
from pathlib import Path
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec, utils

# Any program with a version of its own does for a setup.
PROGRAM = Path(os.environ["SystemRoot"]) / "System32" / "notepad.exe"


def main():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for d in ["train", ".keys", "crates/app/src"]:
            (root / d).mkdir(parents=True)
        script = root / "train" / "release.py"
        shutil.copy(Path(__file__).with_name("release.py"), script)
        setup = root / "AxelKeysSetup.exe"
        shutil.copy(PROGRAM, setup)
        updater = root / "crates" / "app" / "src" / "update.rs"

        def run(*args, ok=True):
            r = subprocess.run([sys.executable, str(script), *map(str, args)], capture_output=True, text=True)
            assert (r.returncode == 0) == ok, (args, r.stdout, r.stderr)
            return r.stdout.strip() if ok else r.stderr.strip()

        public = run("key")
        updater.write_text(f'const KEY: &str = "{public}";\n', encoding="utf-8")
        # What the copied program says of itself, asked the way release.py asks.
        told = run(setup, "0.0.0", root / "no.txt", ok=False)
        version = told.split("the setup is ")[1].split(",")[0]
        assert not (root / "no.txt").exists()

        note = root / "latest.txt"
        run(setup, version, note)
        text = note.read_bytes()
        lines = text.decode("ascii").split("\n")
        data = setup.read_bytes()
        assert b"\r" not in text and len(lines) == 6 and lines[5] == "", lines
        assert lines[:4] == [
            version,
            f"https://github.com/axelsadovv/Axel-Keys/releases/download/v{version}/AxelKeysSetup.exe",
            str(len(data)), hashlib.sha256(data).hexdigest()]
        sig = bytes.fromhex(lines[4])
        key = bytes.fromhex(public)
        ec.EllipticCurvePublicNumbers(int.from_bytes(key[:32], "big"), int.from_bytes(key[32:], "big"),
                                      ec.SECP256R1()).public_key().verify(
            utils.encode_dss_signature(int.from_bytes(sig[:32], "big"), int.from_bytes(sig[32:], "big")),
            text[:-len(lines[4]) - 1], ec.ECDSA(hashes.SHA256()))
        # The same release may be signed again.
        run(setup, version, note)
        # Back: a newer version is already named.
        note.write_text("999999.0.0\n", encoding="ascii")
        assert "newer version" in run(setup, version, note, ok=False)
        assert note.read_text("ascii") == "999999.0.0\n"
        assert "not a version" in run(setup, "1.0", root / "no.txt", ok=False)
        # A key programs do not know.
        updater.write_text(f'const KEY: &str = "{"0" * 128}";\n', encoding="utf-8")
        assert "not the key" in run(setup, version, root / "no.txt", ok=False)
        assert not (root / "no.txt").exists()
        print("release.py OK")


main()
