"""Run the two static Axel processes with only their pipes and the public model."""
import functools, hashlib, subprocess as sp, os
from pathlib import Path
BASE=Path(__file__).resolve().parent
def xdg(name,default):
    path=Path(os.environ.get(name,''))
    return path if path.is_absolute() else Path.home()/default

# Keep the pre-existing local installation's data in place. Never put personal
# state or a session lock inside a source checkout or a new read-only build.
STATE=(BASE if BASE==Path.home()/'.local/share/axel-keys-desktop' else
       xdg('XDG_STATE_HOME','.local/state')/'axel-keys')

def launch_line(path):
    value=str(path.resolve())
    if not value.isprintable():raise ValueError('Invalid desktop entry path')
    if all(c.isalnum() or c in '/_-.+' for c in value):return value
    value=''.join(('\\'+c if c in '\\"$`' else c) for c in value)
    return '"'+value.replace('\\','\\\\').replace('%','%%')+'"'

@functools.lru_cache(1)
def _nested():
    # bubblewrap before 0.8 (Ubuntu 22.04, Mint 21) cannot forbid user namespaces inside its own.
    try:known=b'--disable-userns' in sp.run(['bwrap','--help'],stdout=sp.PIPE,stderr=sp.STDOUT,timeout=5).stdout
    except (OSError,sp.SubprocessError):known=True
    return ['--disable-userns'] if known else []

def command(screen=False):
    model=(BASE/'compact.bin').resolve()
    with model.open('rb') as f:
        digest=hashlib.sha256()
        for block in iter(lambda:f.read(1024**2),b''):digest.update(block)
        if digest.hexdigest()!='c297bb618389324c56991ead8bacf56148225b01ee469cab8669351655b3a1bd':raise ValueError('compact.bin')
    opts=[]
    if screen:
        lang=next((os.environ[k] for k in ('LC_ALL','LC_MESSAGES','LANG') if os.environ.get(k)),'ru')
        opts=['--setenv','AXEL_UI_LANG','en' if lang.lower().startswith('en') else 'ru',
              '--setenv','AXEL_UI_THEME','light' if os.environ.get('AXEL_UI_THEME')=='light' else 'dark']
    # The package brings a copy with an AppArmor profile: Ubuntu 24.04 lets no other program
    # make user namespaces, see package.sh.
    bwrap=Path('/opt/axel-keys/bwrap')
    return [bwrap if bwrap.is_file() else 'bwrap','--unshare-all','--unshare-user',*_nested(),'--clearenv',*opts,'--new-session',
        '--die-with-parent','--cap-drop','ALL','--ro-bind',BASE/('axel-ui' if screen else 'axel-linux'),'/engine',
        '--ro-bind',model,'/compact.bin','--chdir','/','--remount-ro','/','--','/engine']
def backend():
    return sp.Popen(command(),stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.DEVNULL,bufsize=0)
