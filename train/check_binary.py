"""Fail a release whose programs tell about the computer they were built on or lost a protection.
Usage: python train/check_binary.py FILE.exe ... [--table]
Checks: no Windows user folder, project path or PDB path, no debug symbols or exports, ASLR with high entropy, DEP, Control Flow Guard, CET shadow stack, a checksum.
--table only prints the counts (to compare two builds).
"""
import os
from pathlib import Path
import re
import struct
import sys

ROOT = Path(__file__).resolve().parent.parent
# PE header flags (DllCharacteristics), debug directory types.
HIGH_ENTROPY, DYNAMIC_BASE, NX_COMPAT, GUARD_CF = 0x20, 0x40, 0x100, 0x4000
CODEVIEW, EX_DLL = 2, 20


class Image:
    def __init__(self, data):
        self.data = data
        pe = struct.unpack_from("<I", data, 0x3C)[0]
        assert data[pe:pe + 4] == b"PE\0\0"
        count = struct.unpack_from("<H", data, pe + 6)[0]
        self.symbols = struct.unpack_from("<I", data, pe + 16)[0]
        size = struct.unpack_from("<H", data, pe + 20)[0]
        opt = pe + 24
        assert struct.unpack_from("<H", data, opt)[0] == 0x20B, "not a 64-bit program"
        self.checksum, _, self.flags = struct.unpack_from("<IHH", data, opt + 64)
        self.sections = []
        for i in range(count):
            at = opt + size + i * 40
            name = data[at:at + 8].rstrip(b"\0").decode("latin-1")
            vsize, va, raw, place = struct.unpack_from("<IIII", data, at + 8)
            self.sections.append((name, va, max(vsize, raw), place))
        self.dirs = [struct.unpack_from("<II", data, opt + 112 + i * 8) for i in range(16)]

    def offset(self, va):
        for _, start, size, place in self.sections:
            if start <= va < start + size:
                return place + va - start
        raise ValueError(f"address {va:#x} is in no section")

    def debug(self):
        va, size = self.dirs[6]
        if not va:
            return []
        at, found = self.offset(va), []
        for i in range(size // 28):
            _, _, _, _, kind, length, _, place = struct.unpack_from("<IIHHIIII", self.data, at + i * 28)
            found.append((kind, self.data[place:place + length]))
        return found

    def guard_functions(self):
        va, _ = self.dirs[10]
        if not va:
            return 0
        return struct.unpack_from("<Q", self.data, self.offset(va) + 136)[0]


def both(text):
    """The text as bytes and as UTF-16."""
    return [text.encode("utf-8"), text.encode("utf-16le")]


def occurrences(data, texts):
    low = data.lower()
    return sum(low.count(b) for t in texts for b in both(t.lower()))


def measure(path):
    data = path.read_bytes()
    pe = Image(data)
    home = os.environ.get("USERPROFILE", "")
    # A short user name alone would match by chance, so only paths are looked for: any user folder,
    # written in bytes or in UTF-16.
    folder = r"[A-Za-z]:[\\/]{1,2}Users[\\/]"
    wide = "".join(c + "\\x00" for c in "Users")
    users = len(re.findall(folder.encode(), data, re.I))
    users += len(re.findall(rb"[A-Za-z]\x00:\x00[\\/]\x00" + wide.encode(), data, re.I))
    mine = [home] if home else []
    project = [str(ROOT), ROOT.as_posix()]
    # The folder of the project itself, also when this runs from a copy under `target`.
    for parent in [ROOT, *ROOT.parents]:
        if parent.name.startswith("T9"):
            project += [parent.name, str(parent)]
    debug = pe.debug()
    pdb = [d[24:].split(b"\0")[0] for kind, d in debug if kind == CODEVIEW and d[:4] == b"RSDS"]
    cet = any(kind == EX_DLL and len(d) >= 4 and d[0] & 1 for kind, d in debug)
    sources = sorted(set(re.findall(rb"crates[\\/][A-Za-z0-9_.\\/]*?\.rs", data)))
    return {
        "size": len(data),
        "user folder": users + occurrences(data, mine),
        "project path": occurrences(data, project),
        "PDB with a path": sum(b"\\" in p or b"/" in p or b":" in p for p in pdb),
        "COFF symbols": int(pe.symbols != 0),
        "debug sections": sum(n.startswith(".debug") for n, *_ in pe.sections),
        "exports": int(pe.dirs[0][0] != 0),
        "our source files": len(sources),
        "library paths": len(re.findall(rb"index\.crates\.io-", data)),
        "debug entries": " ".join(str(k) for k, _ in debug),
        "ASLR, high entropy": int(pe.flags & (DYNAMIC_BASE | HIGH_ENTROPY) == DYNAMIC_BASE | HIGH_ENTROPY),
        "DEP": int(bool(pe.flags & NX_COMPAT)),
        "Control Flow Guard": int(bool(pe.flags & GUARD_CF)),
        "guarded functions": pe.guard_functions(),
        "CET shadow stack": int(cet),
        "checksum": int(pe.checksum != 0),
    }


def problems(m, setup=False):
    bad = [name for name in ["user folder", "project path", "PDB with a path", "COFF symbols",
                             "debug sections", "exports"] if m[name]]
    bad += [f"no {name}" for name in ["ASLR, high entropy", "DEP", "Control Flow Guard",
                                      "guarded functions", "CET shadow stack", "checksum"]
            if not m[name]
            # The setup goes without the checksum, see `installer` in crates/prep.
            and not (setup and name == "checksum")]
    return bad


if __name__ == "__main__":
    args = sys.argv[1:]
    table = "--table" in args
    files = [Path(a) for a in args if not a.startswith("--")]
    assert files, __doc__
    found = [measure(f) for f in files]
    width = max(len(f.name) for f in files) + 2
    print(" " * 28 + "".join(f.name.rjust(width) for f in files))
    for name in found[0]:
        print(name.ljust(28) + "".join(str(m[name]).rjust(width) for m in found))
    failed = False
    for i, (f, m) in enumerate(zip(files, found)):
        if bad := problems(m, i == 2):  # the order of build_release: the setup is third
            failed = True
            print(f"{f.name}: {', '.join(bad)}", file=sys.stderr)
    sys.exit(failed and not table)
