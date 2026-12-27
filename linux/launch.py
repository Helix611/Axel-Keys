#!/usr/bin/python3
"""Starts the newest version: the installed one or an update (updates.py) that proved to work."""
import fcntl, os, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from run import BASE, STATE
from updates import HOME, VERSION, folder, newer, read, write


def running():
    try:
        with open(STATE / 'desktop.lock', 'a') as f:
            fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        return True
    except OSError:
        pass
    return False


def pick():
    version = read(HOME / 'current')
    if not newer(version, VERSION) or version == read(HOME / 'bad') or not (folder(version) / 'desktop.py').is_file():
        return BASE
    if not running():
        if read(HOME / 'trying') == version:
            # It was started once and never got as far as updates.started().
            write(HOME / 'bad', version)
            (HOME / 'trying').unlink(missing_ok=True)
            return BASE
        if read(HOME / 'good') != version:
            write(HOME / 'trying', version)
            write(HOME / 'good', version)
    return folder(version)


if __name__ == '__main__':
    os.environ['AXEL_KEYS_LAUNCHER'] = str(BASE / 'launch.py')
    os.execv('/usr/bin/python3', ['/usr/bin/python3', '-I', '-B', str(pick() / 'desktop.py'), *sys.argv[1:]])
