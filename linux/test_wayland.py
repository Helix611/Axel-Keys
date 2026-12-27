#!/usr/bin/python3
"""Real typing in GNOME under Wayland, without a screen: GNOME runs headless in a session of its own,
its text editor gets the keys through GNOME's remote input, the text is read back by accessibility.
Usage: python3 -B test_wayland.py [sway]. Needs gnome-shell and gnome-text-editor, or sway and wtype."""
import os, subprocess as sp, sys, tempfile, time
from pathlib import Path
HERE = Path(__file__).resolve().parent


FIELDS = '''
import os, gi
gi.require_version('Gtk', '3.0')
from gi.repository import Gtk, Atk
w = Gtk.Window(title='fields'); box = Gtk.Box(orientation=1); w.add(box)
def note(e, name):
    with open(os.environ['HOME'] + '/fields', 'a') as f: f.write(name + ':' + e.get_text() + chr(10))
for name in ('plain', 'password', 'terminal'):
    e = Gtk.Entry(); box.add(e); e.connect('changed', note, name)
    if name == 'password': e.set_visibility(False); e.set_input_purpose(Gtk.InputPurpose.PASSWORD)
    if name == 'terminal': e.get_accessible().set_role(Atk.Role.TERMINAL)
    if name == os.environ.get('FOCUS'): w.set_focus(e)
w.show_all(); w.present(); Gtk.main()
'''


def outside():
    with tempfile.TemporaryDirectory(prefix='axel-wl-') as tmp:
        env = dict(PATH='/usr/bin:/bin', LANG='C.UTF-8', HOME=tmp, XDG_SESSION_TYPE='wayland', XDG_CURRENT_DESKTOP='GNOME',
                   LIBGL_ALWAYS_SOFTWARE='1', TMPDIR=tmp)
        for name, sub in (('XDG_RUNTIME_DIR', 'run'), ('XDG_CONFIG_HOME', 'config'), ('XDG_DATA_HOME', 'data'),
                          ('XDG_STATE_HOME', 'state'), ('XDG_CACHE_HOME', 'cache')):
            (Path(tmp) / sub).mkdir(mode=0o700)
            env[name] = f'{tmp}/{sub}'
        r = sp.run(['dbus-run-session', '--', 'timeout', '-k', '5', '110', '/usr/bin/python3', '-B', __file__, 'sway inside' if 'sway' in sys.argv else 'inside', tmp],
                   env=env, capture_output=True, text=True, cwd=tmp)
        lines = (r.stdout + r.stderr).splitlines()
        report = [x for x in lines if x.startswith(('OK', 'FAIL', 'NOTE', 'RESULT'))]
        print('\n'.join(report if any(x.startswith('RESULT') for x in report) else report + lines[-25:]))
        return r.returncode


def inside(tmp):
    import gi
    gi.require_version('Atspi', '2.0')
    from gi.repository import Atspi, Gio, GLib
    wl = 'wayland-axel'
    sp.run(['gsettings', 'set', 'org.gnome.desktop.input-sources', 'sources', "[('xkb','us'),('xkb','ru')]"])
    sp.run(['gsettings', 'set', 'org.gnome.shell', 'welcome-dialog-last-shown-version', '99'])
    shell = sp.Popen(['gnome-shell', '--headless', '--wayland', '--no-x11', '--wayland-display', wl, '--virtual-monitor', '1280x800'],
                     stdout=open(f'{tmp}/shell.log', 'w'), stderr=sp.STDOUT)
    os.environ['WAYLAND_DISPLAY'] = wl
    loop = GLib.MainContext.default()

    def rest(seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            loop.iteration(False) or time.sleep(.01)
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    for _ in range(60):
        rest(.5)
        if bus.call_sync('org.freedesktop.DBus', '/', 'org.freedesktop.DBus', 'NameHasOwner', GLib.Variant('(s)', ('org.gnome.Mutter.RemoteDesktop',)),
                         None, 0, 1000, None).unpack()[0] and Path(os.environ['XDG_RUNTIME_DIR'], wl).exists():
            break
    rest(4)
    R = 'org.gnome.Mutter.RemoteDesktop'
    path = bus.call_sync(R, '/org/gnome/Mutter/RemoteDesktop', R, 'CreateSession', None, None, 0, 3000, None).unpack()[0]

    def remote(method, args=None):
        bus.call_sync(R, path, R + '.Session', method, args, None, 0, 3000, None)
    remote('Start')

    def key(code, hold=()):
        for k in (*hold, code):
            remote('NotifyKeyboardKeycode', GLib.Variant('(ub)', (k, True)))
        rest(.02)
        for k in (code, *hold):
            remote('NotifyKeyboardKeycode', GLib.Variant('(ub)', (k, False)))
        rest(.09)
    codes = dict(zip("qwertyuiop[]", range(16, 28))) | dict(zip("asdfghjkl;'", range(30, 41))) | dict(zip("zxcvbnm,.", range(44, 53))) | {' ': 57}
    key(1)  # leaves the overview
    apps = []

    def start(*args):
        apps.append(sp.Popen(args, stdout=open(f'{tmp}/{len(apps)}.log', 'w'), stderr=sp.STDOUT))
        return apps[-1]
    state = Path(os.environ['XDG_STATE_HOME']) / 'axel-keys'
    state.mkdir(mode=0o700)
    (state / 'input.on').touch()
    axel = start('/usr/bin/python3', '-I', '-B', str(HERE / 'desktop.py'))
    rest(7)
    start('gnome-text-editor', '--standalone', '--new-window')
    rest(6)

    def field():
        def walk(a, depth=0):
            try:
                if a.get_state_set().contains(Atspi.StateType.FOCUSED) and (a.is_text() if hasattr(a, 'is_text') else a.get_text_iface() is not None):
                    return a
                for i in range(min(a.get_child_count(), 60)):
                    if depth < 25 and (b := walk(a.get_child_at_index(i), depth + 1)):
                        return b
            except (GLib.Error, AttributeError):
                pass
        desk = Atspi.get_desktop(0)
        for i in range(desk.get_child_count()):
            app = desk.get_child_at_index(i)
            if app and 'text-editor' in (app.get_name() or '').lower() and (f := walk(app)):
                return f
    failures = 0

    def check(name, got, want):
        nonlocal failures
        failures += got != want
        print(('OK  ' if got == want else 'FAIL') + f' {name}: {got!r}' + ('' if got == want else f', wanted {want!r}'), flush=True)
    engine = sp.run(['ibus', 'engine'], capture_output=True, text=True).stdout.strip()
    check('IBus engine', engine, 'axelkeys-desktop-180')
    f = field()
    check('field found', f is not None, True)

    def typed(text):
        key(30, (29,))  # Ctrl+A
        key(14)
        rest(.3)
        for c in text:
            key(codes[c])
        rest(.6)
        return Atspi.Text.get_text(f, 0, Atspi.Text.get_character_count(f))
    if f:
        check('typo', typed('helo '), 'Hello ')
        check('typo inside', typed('i recieved it '), 'I received it ')
        check('wrong layout with a slip', typed('ghtdtn '), 'Привет ')
        key(57, (125,))  # Super+Space: Russian
        rest(1.5)
        print('NOTE engine after the layout key:', sp.run(['ibus', 'engine'], capture_output=True, text=True).stdout.strip())
        check('Russian layout', typed('ghbdtn '), 'Привет ')
        check('Russian typo', typed('ghdbtn rfr ltkf '), 'Привет как дела ')
    check('Axel Keys is alive', axel.poll(), None)
    # A password and a terminal stay untouched, a plain field next to them does not.
    apps[-1].terminate()
    key(57, (125,))
    rest(1)
    (Path(tmp) / 'form.py').write_text(FIELDS)
    start('/usr/bin/python3', '-B', f'{tmp}/form.py')
    rest(4)
    for name in ('plain', 'password', 'terminal'):
        for c in 'helo ':
            key(codes[c])
        rest(.8)
        found = [x for x in (Path(tmp) / 'fields').read_text().splitlines() if x.startswith(name + ':')] if (Path(tmp) / 'fields').exists() else []
        got = found[-1].partition(':')[2] if found else ''
        check(name, got, {'plain': 'Hello ', 'password': 'helo ', 'terminal': 'helo '}[name])
        key(15)
        rest(.6)
    for log in sorted(Path(tmp).glob('*.log')):
        if failures:
            print('\n'.join('NOTE ' + log.name + ' ' + x[:200] for x in log.read_text(errors='replace').splitlines()[-8:]))
    print('RESULT failures', failures)
    for a in (*apps, shell):
        a.terminate()
    return bool(failures)


def sway(tmp):
    """The same in a compositor without an input method of its own: programs talk to IBus themselves."""
    os.environ.update(WLR_BACKENDS='headless', WLR_LIBINPUT_NO_DEVICES='1', WLR_RENDERER='pixman', GTK_IM_MODULE='ibus',
                      XDG_CURRENT_DESKTOP='sway', GSETTINGS_BACKEND='memory')
    (Path(tmp) / 'sway.conf').write_text('xwayland disable\n')
    (Path(tmp) / 'form.py').write_text(FIELDS)
    state = Path(os.environ['XDG_STATE_HOME']) / 'axel-keys'
    state.mkdir(mode=0o700)
    (state / 'input.on').touch()
    apps = [sp.Popen(['sway', '-c', f'{tmp}/sway.conf'], stdout=open(f'{tmp}/sway.log', 'w'), stderr=sp.STDOUT)]
    time.sleep(3)
    os.environ['WAYLAND_DISPLAY'] = next(p.name for p in Path(os.environ['XDG_RUNTIME_DIR']).glob('wayland-*') if p.suffix != '.lock')
    apps.append(sp.Popen(['ibus-daemon', '--panel', 'disable', '--config', 'disable']))
    time.sleep(2)
    sp.run(['ibus', 'engine', 'xkb:us::eng'])
    apps.append(sp.Popen(['/usr/bin/python3', '-I', '-B', str(HERE / 'desktop.py')], stdout=open(f'{tmp}/0.log', 'w'), stderr=sp.STDOUT))
    time.sleep(6)
    failures = 0
    for name, want in (('plain', 'Hello '), ('password', 'helo '), ('terminal', 'helo ')):
        form = sp.Popen(['/usr/bin/python3', '-B', f'{tmp}/form.py'], env={**os.environ, 'FOCUS': name}, stderr=open(f'{tmp}/1.log', 'w'))
        time.sleep(4)
        # One keyboard for the whole word: a new one starts with a layout of its own.
        sp.run(['wtype', '-s', '500', '-d', '120', 'helo '])
        time.sleep(1)
        form.terminate()
        found = [x for x in (Path(tmp) / 'fields').read_text().splitlines() if x.startswith(name + ':')]
        got = found[-1].partition(':')[2] if found else ''
        failures += got != want
        print('OK  ' if got == want else 'FAIL', name, repr(got), repr(want), flush=True)
    print('NOTE engine', sp.run(['ibus', 'engine'], capture_output=True, text=True).stdout.strip())
    if failures:
        for log in ('0', '1', 'sway'):
            print('\n'.join(f'NOTE {log} ' + x[:200] for x in (Path(tmp) / f'{log}.log').read_text(errors='replace').splitlines()[-6:]))
    print('RESULT failures', failures)
    for a in reversed(apps):
        a.terminate()
    return bool(failures)


raise SystemExit(sway(sys.argv[2]) if sys.argv[1:2] == ['sway inside'] else inside(sys.argv[2]) if sys.argv[1:2] == ['inside'] else outside())
