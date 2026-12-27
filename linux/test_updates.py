#!/usr/bin/python3
"""Updates from beginning to end on this computer: a key of its own, a local server, no real address.
Usage: python3 -B test_updates.py AxelKeys-linux-amd64.tar.gz (made by package.sh)"""
import hashlib, http.server, io, os, secrets, subprocess, sys, tarfile, tempfile, threading
from pathlib import Path
tmp = Path(tempfile.mkdtemp(prefix='axel-up-'))
os.environ['XDG_DATA_HOME'], os.environ['XDG_STATE_HOME'] = f'{tmp}/data', f'{tmp}/state'
(tmp / 'state/axel-keys').mkdir(parents=True)
sys.path.insert(0, str(Path(__file__).resolve().parent))
import launch, updates as u

secret = secrets.randbelow(u.N - 1) + 1
q = u._times(secret, u.G)
u.KEY = (q[0].to_bytes(32, 'big') + q[1].to_bytes(32, 'big')).hex()


def sign(text):
    k = secrets.randbelow(u.N - 1) + 1
    r = u._times(k, u.G)[0] % u.N
    s = pow(k, -1, u.N) * (int.from_bytes(hashlib.sha256(text).digest(), 'big') + r * secret) % u.N
    return (r.to_bytes(32, 'big') + s.to_bytes(32, 'big')).hex()


files = {}


class Server(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = files.get(self.path)
        self.send_response(200 if body else 404)
        self.end_headers()
        self.wfile.write(body or b'')

    def log_message(self, *args):
        pass


server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Server)
threading.Thread(target=server.serve_forever, daemon=True).start()
base = f'http://127.0.0.1:{server.server_port}'
real, u.allowed = u.allowed, lambda url: None
u.FEED, u.URL, u.VERSION = base + '/note', base + '/{}', '1.9.0'
launch.VERSION = '1.9.0'
whole = Path(sys.argv[1]).read_bytes()


def archive(version, extra=None, drop=()):
    """The real archive under another number."""
    out = io.BytesIO()
    with tarfile.open(fileobj=io.BytesIO(whole)) as a, tarfile.open(fileobj=out, mode='w:gz', compresslevel=1) as b:
        for m in a:
            if m.name in drop:
                continue
            data = a.extractfile(m).read() if m.isfile() else None
            if m.name == 'AxelKeys/VERSION':
                data = version.encode() + b'\n'
                m.size = len(data)
            b.addfile(m, io.BytesIO(data) if data is not None else None)
        if extra:
            b.addfile(extra, io.BytesIO(b'x' * extra.size))
    return out.getvalue()


def offer(version, data, told=None, signature=None):
    files['/' + version] = data
    text = f'{version}\n{u.URL.format(version)}\n{len(data)}\n{told or hashlib.sha256(data).hexdigest()}\n'.encode()
    files['/note'] = text + (signature or sign(text)).encode() + b'\n'


def refused(why):
    try:
        got = u.update()
    except (ValueError, OSError, subprocess.SubprocessError, tarfile.TarError):
        got = ''
    assert got == '' and u.read(u.HOME / 'current') != '1.9.9', why
    assert not list(u.HOME.glob('new-*')), why
    print('refused:', why)


good = archive('1.9.1')
bad = archive('1.9.9')
offer('1.9.9', bad, signature='11' * 64); refused('a wrong signature')
offer('1.9.9', bad, told='0' * 64); refused('another file than the note names')
offer('1.9.9', good); refused('another version inside')
offer('1.9.9', archive('1.9.9', drop=('AxelKeys/axel-linux',))); refused('a version that does not work')
up = tarfile.TarInfo('AxelKeys/../../up'); up.size = 1
offer('1.9.9', archive('1.9.9', up)); refused('a path out of the folder')
link = tarfile.TarInfo('AxelKeys/link'); link.type = tarfile.SYMTYPE; link.linkname = '/etc/passwd'
offer('1.9.9', archive('1.9.9', link)); refused('a link')
offer('1.8.0', archive('1.8.0')); refused('an older version')
for url in ('http://github.com/x', 'https://github.com.evil.org/x', 'https://evil.org/https://github.com/'):
    try:
        real(url)
        raise SystemExit('allowed ' + url)
    except ValueError:
        pass
assert launch.pick() == u.BASE

offer('1.9.1', good)
assert u.update() == '1.9.1' and u.update() == '1.9.1'
new = u.folder('1.9.1')
assert (new / 'desktop.py').is_file() and os.access(new / 'axel-linux', os.X_OK)
print('installed:', u.read(u.HOME / 'current'))
assert launch.pick() == new and u.read(u.HOME / 'trying') == '1.9.1'
u.VERSION = '1.9.1'; u.started(); u.VERSION = '1.9.0'
assert launch.pick() == new and not (u.HOME / 'trying').exists()
print('started and trusted')
offer('1.9.2', archive('1.9.2'))
assert u.update() == '1.9.2' and launch.pick() == u.folder('1.9.2') and not new.exists()
# It never said that it works: the next start goes back and the version is not taken again.
assert launch.pick() == u.BASE and u.read(u.HOME / 'bad') == '1.9.2' and u.update() == ''
print('went back from a version that did not start')
print('Updates OK')
subprocess.run(['rm', '-r', '--', str(tmp)])
