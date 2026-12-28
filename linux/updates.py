"""Updates of the Linux version: the same signed note as on Windows, one check at the start and every
four hours. The only code here that touches the network, and it only reads.

A new version is unpacked next to the person's data, tried once and used from the next start on:
no root rights are needed. launch.py picks the version and goes back if a new one does not start."""
import hashlib, os, re, shutil, subprocess, tarfile, tempfile, time, urllib.request
from pathlib import Path
from run import BASE, xdg

FEED = 'https://axelsadovv.github.io/axelkeys/latest-linux.txt'
URL = 'https://github.com/axelsadovv/Axel-Keys/releases/download/v{}/AxelKeys-linux-amd64.tar.gz'
HOSTS = ('axelsadovv.github.io', 'github.com', 'release-assets.githubusercontent.com', 'objects.githubusercontent.com')
# The public half of the key, see train/release.py and crates/app/src/update.rs.
KEY = ('1b836e6e923efc460482d4a346538282c60463bc22e9b0da4400572c4ea450c7'
       '63c7cf35d05909c74aae314bf557a4ce28bc6fed43bc238c22909ad86b47834b')
EVERY = 4 * 3600
MOST = 300 << 20
HOME = xdg('XDG_DATA_HOME', '.local/share') / 'axel-keys'


def numbers(v):
    return tuple(map(int, v.split('.'))) if re.fullmatch(r'\d{1,5}\.\d{1,5}\.\d{1,5}', v or '', re.A) else None


def newer(a, b):
    a, b = numbers(a), numbers(b)
    return bool(a and b and a > b)


def read(path):
    try:
        return path.read_text('ascii').strip()
    except (OSError, ValueError):
        return ''


def write(path, text):
    with tempfile.NamedTemporaryFile('w', dir=path.parent, delete=False, encoding='ascii') as f:
        f.write(text)
    os.replace(f.name, path)


VERSION = read(BASE / 'VERSION') or '0.0.0'

# ECDSA on P-256. Everything here is public, so the time it takes gives nothing away.
P = 0xffffffff00000001000000000000000000000000ffffffffffffffffffffffff
N = 0xffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551
B = 0x5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b
G = (0x6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296,
     0x4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5)


def _add(a, b):
    if a is None or b is None:
        return b if a is None else a
    if a[0] == b[0]:
        if (a[1] + b[1]) % P == 0:
            return None
        k = (3 * a[0] * a[0] - 3) * pow(2 * a[1], -1, P)
    else:
        k = (b[1] - a[1]) * pow(b[0] - a[0], -1, P)
    x = (k * k - a[0] - b[0]) % P
    return x, (k * (a[0] - x) - a[1]) % P


def _times(k, a):
    out = None
    while k:
        if k & 1:
            out = _add(out, a)
        a = _add(a, a)
        k >>= 1
    return out


def signed(text, signature, key=None):
    key = bytes.fromhex(key or KEY)
    if len(signature) != 64 or len(key) != 64:
        return False
    q = int.from_bytes(key[:32], 'big'), int.from_bytes(key[32:], 'big')
    r, s = int.from_bytes(signature[:32], 'big'), int.from_bytes(signature[32:], 'big')
    if not (0 < r < N and 0 < s < N and max(q) < P) or (q[1] * q[1] - q[0] ** 3 + 3 * q[0] - B) % P:
        return False
    e = int.from_bytes(hashlib.sha256(text).digest(), 'big')
    w = pow(s, -1, N)
    at = _add(_times(e * w % N, G), _times(r * w % N, q))
    return at is not None and at[0] % N == r


def note(data):
    """(version, address, size, sha256) of a note with a right signature, else None."""
    lines = data.split(b'\n')
    if len(lines) < 5:
        return None
    try:
        signature = bytes.fromhex(lines[4].decode('ascii').strip())
        version, url, size, sha = (x.decode('ascii') for x in lines[:4])
    except ValueError:
        return None
    if (not signed(b'\n'.join(lines[:4]) + b'\n', signature) or not numbers(version) or url != URL.format(version)
            or not re.fullmatch(r'\d{1,9}', size, re.A) or not 0 < int(size) < MOST or not re.fullmatch('[0-9a-f]{64}', sha)):
        return None
    return version, url, int(size), sha


class _Known(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        allowed(newurl)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def allowed(url):
    if not any(url.startswith(f'https://{h}/') for h in HOSTS):
        raise ValueError('address')


def fetch(url, most, out=None):
    """The body: returned, or written to `out` with its sha256 returned."""
    allowed(url)
    until = time.monotonic() + 60 + most / 4096
    request = urllib.request.Request(url, headers={'User-Agent': 'AxelKeys', 'Cache-Control': 'no-cache'})
    got, sha, whole = 0, hashlib.sha256(), []
    with urllib.request.build_opener(_Known).open(request, timeout=30) as r:
        while block := r.read(1 << 16):
            got += len(block)
            if got > most or time.monotonic() > until:
                raise ValueError('too long')
            sha.update(block)
            out.write(block) if out else whole.append(block)
    return (got, sha.hexdigest()) if out else b''.join(whole)


def unpack(archive, to):
    """Plain files and folders under AxelKeys/, nothing else."""
    left = 4 * MOST
    with tarfile.open(archive, 'r:gz') as t:
        for m in t:
            parts = m.name.split('/')
            if parts[0] != 'AxelKeys' or any(p in ('', '.', '..') for p in parts) or not (m.isfile() or m.isdir()):
                raise ValueError('archive')
            target = to.joinpath(*parts[1:])
            if m.isdir():
                target.mkdir(parents=True, exist_ok=True)
                continue
            left -= m.size
            if left < 0:
                raise ValueError('archive')
            target.parent.mkdir(parents=True, exist_ok=True)
            with t.extractfile(m) as a, open(target, 'xb') as b:
                shutil.copyfileobj(a, b)
            target.chmod(0o755 if m.mode & 0o100 else 0o644)


def folder(version):
    return HOME / f'app-{version}'


def update():
    """The version that waits for the next start, or '' when there is nothing newer."""
    found = note(fetch(FEED, 4096))
    if not found:
        raise ValueError('note')
    version, url, size, sha = found
    ready = read(HOME / 'current')
    if not newer(version, VERSION) or version == read(HOME / 'bad'):
        return ''
    if ready == version and (folder(version) / 'desktop.py').is_file():
        return version
    HOME.mkdir(mode=0o700, parents=True, exist_ok=True)
    for old in HOME.glob('new-*'):
        shutil.rmtree(old, ignore_errors=True)
    work = Path(tempfile.mkdtemp(prefix='new-', dir=HOME))
    try:
        with open(work / 'archive', 'w+b') as f:
            if fetch(url, size, f) != (size, sha):
                raise ValueError('file')
        app = work / 'app'
        app.mkdir()
        unpack(work / 'archive', app)
        if read(app / 'VERSION') != version:
            raise ValueError('version')
        # Everything it needs is here and its engine answers, before the old one is given up.
        subprocess.run(['/usr/bin/python3', '-I', '-B', app / 'install.py'], check=True, timeout=180,
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        shutil.rmtree(folder(version), ignore_errors=True)
        os.replace(app, folder(version))
        write(HOME / 'current', version)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    # The one that runs and the last one that worked stay: the start goes back to it.
    keep = {p.resolve() for p in (folder(version), BASE, folder(read(HOME / 'works')))}
    for old in HOME.glob('app-*'):
        if numbers(old.name[4:]) and old.resolve() not in keep:
            shutil.rmtree(old, ignore_errors=True)
    return version


def started():
    """This version works: launch.py need not doubt it any more and returns to it when a later one fails."""
    if read(HOME / 'trying') == VERSION:
        (HOME / 'trying').unlink(missing_ok=True)
    if (folder(VERSION) / 'desktop.py').is_file():
        try:
            write(HOME / 'works', VERSION)
        except OSError:
            pass
