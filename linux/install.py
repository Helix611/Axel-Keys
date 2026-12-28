#!/usr/bin/python3
"""Verify a local Linux build and optionally register it in this user's menu."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
sys.path.insert(0,str(Path(__file__).resolve().parent))
from run import BASE, STATE, launch_line, xdg, command

def check():
    if sys.version_info < (3,10) or sys.byteorder!='little' or sys.maxsize<2**32:
        raise SystemExit('Requires 64-bit little-endian Linux and Python 3.10+')
    try:
        import cairo, gi, Xlib
        gi.require_version('Gtk','3.0');gi.require_version('IBus','1.0')
        from gi.repository import Gtk, IBus
        gi.require_foreign('cairo')
    except (ImportError,ValueError) as exc:
        raise SystemExit(f'GTK3 / IBus / PyGObject / python-xlib / Cairo: {exc}') from exc
    if not shutil.which('bwrap'):raise SystemExit('Install bubblewrap')
    for name in ('axel-linux','axel-ui','compact.bin','AxelKeys/keys.bin','axel.png'):
        if not (BASE/name).is_file():raise SystemExit('Missing: '+name)
    trial=subprocess.run(command(),input=b'',stdout=subprocess.PIPE,timeout=10)
    if trial.returncode or not trial.stdout.startswith(b'READY\n'):
        raise SystemExit('Sandbox unavailable. Check bubblewrap, user namespaces and binary architecture.')
    from screen import Screen
    ui=Screen(path=None,trace=True)
    try:
        data,atlas,*rest=ui.frame()
        if ui.picture:shown=ui.picture[:1080*740*4]
        else:
            from soft_render import Renderer
            shown=bytes(Renderer().draw(data,atlas,*rest,raw=ui.state[0]).get_data())
        if not atlas or len(set(shown))<20:raise SystemExit('Empty frame')
    finally:ui.close()
    print('GTK3, IBus, Cairo, bubblewrap, Rust model and UI: OK')

def install():
    directory=xdg('XDG_DATA_HOME','.local/share')/'applications'
    directory.mkdir(mode=0o700,parents=True,exist_ok=True)
    dest=directory/'axel-keys-desktop.desktop'
    exec_path=launch_line(BASE/'launch.py')
    icon=str(BASE/'axel.png').replace('\\','\\\\')
    entry=f'''[Desktop Entry]
Type=Application
Name=Axel Keys
Exec=/usr/bin/python3 -I -B {exec_path}
Icon={icon}
Categories=Utility;Accessibility;
Terminal=false
StartupNotify=true
'''
    if dest.exists() and dest.read_text()==entry:return
    if dest.is_symlink() or dest.exists():raise SystemExit(f'Existing launcher unchanged: {dest}')
    with tempfile.NamedTemporaryFile(mode='w',suffix='.desktop',dir=directory,encoding='utf8') as f:
        f.write(entry);f.flush()
        if shutil.which('desktop-file-validate'):
            subprocess.run(['desktop-file-validate',f.name],check=True)
        os.link(f.name,dest)
    print('Menu:',dest,'\nState:',STATE)

if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('--menu',action='store_true')
    args=parser.parse_args();check()
    if args.menu:install()
