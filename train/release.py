"""release.py <AxelKeysSetup.exe> <version> <latest.txt>, and the same with AxelKeys-linux-amd64.tar.gz and
latest-linux.txt for Linux: the note by which installed programs learn of a new
version. It is signed with the key in .keys/update.pem, which exists only on the owner's computer; programs
hold the public half and install nothing without a right signature. `release.py key` makes the key once.

A mistake here reaches every copy at once, so nothing is written unless the setup carries that very version
(a setup under a higher number would be installed again and again), the key is the one programs know and the
note does not go back. A fourth argument, another address, is for tests on this computer and skips the checks."""
import ctypes as C, hashlib, os, re, sys, tarfile
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, utils
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
KEY = os.path.join(ROOT, ".keys", "update.pem")
UPDATER = os.path.join(ROOT, "crates", "app", "src", "update.rs")
URL = "https://github.com/axelsadovv/Axel-Keys/releases/download/v{0}/"
LINUX = "AxelKeys-linux-amd64.tar.gz"


def numbers(version):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version): sys.exit(f"not a version: {version}")
    return tuple(map(int, version.split(".")))


def version_of(path):
    """The version written in a program file or in the Linux archive."""
    if path.endswith(LINUX):
        with tarfile.open(path) as t: return numbers(t.extractfile("AxelKeys/VERSION").read().decode().strip())
    v, path = C.WinDLL("version.dll"), os.path.abspath(path)
    n = v.GetFileVersionInfoSizeW(path, None)
    data, at, size = C.create_string_buffer(n or 1), C.c_void_p(), C.c_uint()
    if not (n and v.GetFileVersionInfoW(path, 0, n, data) and v.VerQueryValueW(data, "\\", C.byref(at), C.byref(size))):
        sys.exit(f"no version in {path}")
    d = C.cast(at, C.POINTER(C.c_uint32 * 4)).contents
    return (d[2] >> 16, d[2] & 0xffff, d[3] >> 16)


def check(setup, size, version, public, note):
    if setup.endswith(LINUX) != os.path.basename(note).startswith("latest-linux"): sys.exit("the file and the note are for different systems")
    if version_of(setup) != numbers(version):
        sys.exit(f"the setup is {'.'.join(map(str, version_of(setup)))}, not {version}")
    # The updater refuses a larger one (MOST).
    if size >= 300 << 20: sys.exit("too large: programs would refuse it")
    known = re.search(r'const KEY: &str = "([0-9a-f]{128})";', open(UPDATER, encoding="utf-8").read())
    if not known or known[1] != public: sys.exit("this is not the key programs know: none would accept the note")
    if os.path.exists(note):
        told = open(note, encoding="ascii").readline().strip()
        if numbers(version) < numbers(told): sys.exit(f"the note already names {told}, a newer version")


def main():
    if sys.argv[1] == "key":
        if os.path.exists(KEY): sys.exit("there is a key already; without it installed programs cannot be updated")
        k = ec.generate_private_key(ec.SECP256R1())
        open(KEY, "wb").write(k.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
    k = serialization.load_pem_private_key(open(KEY, "rb").read(), None)
    p = k.public_key().public_numbers()
    public = (p.x.to_bytes(32, "big") + p.y.to_bytes(32, "big")).hex()
    if sys.argv[1] in ("key", "public"):
        return print(public)
    setup, version, out = sys.argv[1:4]
    data = open(setup, "rb").read()
    if len(sys.argv) > 4:
        url = sys.argv[4]
    else:
        url = URL.format(version) + (LINUX if setup.endswith(LINUX) else "AxelKeysSetup.exe")
        check(setup, len(data), version, public, out)
    note = f"{version}\n{url}\n{len(data)}\n{hashlib.sha256(data).hexdigest()}\n"
    r, s = utils.decode_dss_signature(k.sign(note.encode(), ec.ECDSA(hashes.SHA256())))
    open(out, "w", encoding="ascii", newline="\n").write(note + (r.to_bytes(32, "big") + s.to_bytes(32, "big")).hex() + "\n")
    print(note)


main()
