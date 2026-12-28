"""The program in front under Wayland, which tells it to nobody but the accessibility service.

It gives the name of the program with the keyboard, the kind of the field (a password, a terminal) and
whether something is selected; never the text. No answer means that Axel Keys keeps out."""
import os
import time
from pathlib import Path
import gi
gi.require_version('Atspi', '2.0')
from gi.repository import Atspi, Gio, GLib

SECRET = (Atspi.Role.PASSWORD_TEXT, Atspi.Role.TERMINAL)
EVENTS = ('object:state-changed:focused', 'window:activate', 'window:deactivate')
# How long an answer is good for while no event came.
FRESH = .4


def _program(pid):
    """What the program file is called: a sandboxed or scripted one hides behind its loader."""
    try:
        name = Path(f'/proc/{pid}/exe').resolve().name
        if name.startswith(('python', 'perl', 'ruby', 'node', 'java', 'bwrap', 'gjs')):
            line = Path(f'/proc/{pid}/cmdline').read_bytes().split(b'\0')
            name = next((Path(os.fsdecode(a)).name for a in line[1:] if a and not a.startswith(b'-')), name)
        return name if len(name) <= 80 and name.isprintable() else ''
    except (OSError, ValueError):
        return ''


class Desk:
    def __init__(self):
        if Atspi.init() not in (0, 1):
            raise OSError('accessibility')
        Atspi.set_timeout(120, 400)
        self.field = None
        self.checked = 0
        self.answer = (frozenset(), True)
        self.keyboard = None
        self.used = {}
        self.listener = Atspi.EventListener.new(self.heard)
        for name in EVENTS:
            if not self.listener.register(name):
                raise OSError('accessibility')
        self.allow()

    def allow(self):
        """Browsers and Qt programs answer only when some assistive program is there."""
        try:
            Gio.bus_get_sync(Gio.BusType.SESSION, None).call(
                'org.a11y.Bus', '/org/a11y/bus', 'org.freedesktop.DBus.Properties', 'Set',
                GLib.Variant('(ssv)', ('org.a11y.Status', 'IsEnabled', GLib.Variant('b', True))),
                None, Gio.DBusCallFlags.NONE, 1000, None, None)
        except GLib.Error:
            pass

    def close(self):
        for name in EVENTS:
            try:
                self.listener.deregister(name)
            except GLib.Error:
                pass
        self.field = None

    def heard(self, event):
        if event.type.startswith('object:state-changed:focused'):
            if event.detail1:
                self.field = event.source
            elif self.field is not None and event.source == self.field:
                self.field = None
        elif event.type.startswith('window:deactivate') and self.field is not None:
            # A window of another program may tell of its leaving after the field of the new one has
            # told of itself. `look` asks every time whether the field still has the keyboard.
            try:
                if event.source.get_application() == self.field.get_application():
                    self.field = None
            except GLib.Error:
                self.field = None
        self.checked = 0

    def look(self):
        now = time.monotonic()
        if now - self.checked < FRESH:
            return self.answer
        self.checked = now
        self.answer = (frozenset(), True)
        field = self.field
        if field is None:
            return self.answer
        try:
            states = field.get_state_set()
            if (not states.contains(Atspi.StateType.FOCUSED) or states.contains(Atspi.StateType.DEFUNCT)
                    or field.get_role() in SECRET):
                return self.answer
            app = field.get_application()
            names = {(app.get_name() or '').strip().casefold(), _program(field.get_process_id()).casefold()} - {''}
            text = Atspi.Text
            has_text = field.is_text() if hasattr(field, 'is_text') else field.get_text_iface() is not None
            picked = has_text and any(
                r.start_offset != r.end_offset
                for r in (text.get_selection(field, i) for i in range(min(text.get_n_selections(field), 4))))
            self.answer = (frozenset(names), picked)
        except GLib.Error:
            pass
        return self.answer

    def names(self):
        return set(self.look()[0])

    def selected(self):
        return self.look()[1]

    def change(self, lang=None, *, restore=None):
        """KDE lets a program choose the layout. GNOME does not: there only the text is changed."""
        try:
            bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)

            def ask(method, args=None, kind=None):
                return bus.call_sync('org.kde.keyboard', '/Layouts', 'org.kde.KeyboardLayouts', method, args,
                                     GLib.VariantType(kind) if kind else None, Gio.DBusCallFlags.NO_AUTO_START, 150, None)
            layouts = [x[0] for x in ask('getLayoutsList', None, '(a(sss))').unpack()[0]]
            here = ask('getLayout', None, '(u)').unpack()[0]
            if restore:
                old, goal, expected = restore
                if layouts != old or here != expected:
                    return None
            else:
                now = 'ru' if layouts[here] == 'ru' else 'us'
                lang = lang or ('us' if now == 'ru' else 'ru')
                codes = ('ru',) if lang == 'ru' else ('us', 'gb')
                if layouts[here] in codes or layouts[here] not in ('ru', 'us', 'gb'):
                    return None
                last = self.used.get(lang)
                goal = last if last in range(len(layouts)) and layouts[last] in codes else next(
                    (i for i, x in enumerate(layouts) if x in codes), None)
                if goal is None:
                    return None
                self.used[now] = here
            ask('setLayout', GLib.Variant('(u)', (goal,)))
            return layouts, here, goal
        except (GLib.Error, IndexError):
            return None
