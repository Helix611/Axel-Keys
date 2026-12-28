#!/usr/bin/python3
"""Decisions of the input adapter and the rules, with stand-ins: no desktop, no IBus, no engine."""
import os, subprocess, sys, tempfile, unittest
from pathlib import Path
from unittest.mock import patch
sys.path.insert(0, str(Path(__file__).resolve().parent))
import app_rules
import bridge
from bridge import Axel, IBus, MOD, Xatom


class X:
    """An X server that owns PRIMARY and reports changes as XFixes does."""
    def __init__(self, xfixes=True):
        self.owner, self.events, self.xfixes = object(), [], xfixes
    def has_extension(self, name): return name == 'XFIXES' and self.xfixes
    def xfixes_query_version(self): pass
    def xfixes_select_selection_input(self, *a): pass
    def screen(self): return type('S', (), {'root': None})
    def get_selection_owner(self, atom): return self.owner
    def pending_events(self): return len(self.events)
    def next_event(self): return self.events.pop(0)
    def select(self): self.events.append(type('E', (), {'selection': Xatom.PRIMARY}))


class Engine:
    """The methods of Axel on a plain object: a program without surrounding text, or with it."""
    for name in ('selection', 'watch_primary', 'note_selection', 'field', 'eligible', 'audible', 'arm_tap',
                 'compose', 'helium_key', 'process_key', 'do_process_key_event'):
        locals()[name] = Axel.__dict__[name]
    composition, skip_token, tail, primary, x11, proposal, undo, ctrl_tap = '', False, '', None, None, None, None, None
    enabled = focused = auto = True

    def __init__(self, mode='on', preedit=True, caps=IBus.Capabilite.PREEDIT_TEXT):
        self.client_capabilities, self.sounds, self.committed, self.switched = caps, [], [], 0
        self.purpose = IBus.InputPurpose.FREE_FORM
        rules = type('R', (), {'mode': lambda _, x, helium=False: mode if preedit or not helium else 'off'})()
        self.channel = type('C', (), {})()
        self.channel.__dict__.update(ready=True, options=dict(auto=True, confirm=False, fix_on_enter=True), rules=rules,
            pause=None, caps_hotkey=(ord('K'), 3), layout_key=2, count=None, on_word=None, audio=self.sounds.append,
            ask=lambda ctx, word, **k: None)

    def get_content_type(self): return self.purpose, IBus.InputHints(0)
    def fullscreen(self): return False
    def update_preedit_text_with_mode(self, *a): pass
    def commit_text(self, text): self.committed.append(text.get_text())
    def switch_group(self, layout=None): self.switched += 1
    def clear_preview(self): pass

    def press(self, *keys, state=0):
        for key in keys:
            self.process_key(ord(key) if isinstance(key, str) else key, 0, state)


class Selection(unittest.TestCase):
    """input0: PRIMARY that outlived typing is not a selection."""
    def test_left_over_owner_ends_with_typing(self):
        e = Engine(); e.x11 = x = X()
        self.assertTrue(e.selection())  # unknown: keep out
        e.note_selection(ord('a'), 0)
        self.assertFalse(e.selection())
        x.select()
        self.assertTrue(e.selection())
        e.note_selection(IBus.KEY_BackSpace, 0)
        self.assertFalse(e.selection())

    def test_selection_made_before_the_key_stays_old(self):
        e = Engine(); e.x11 = x = X(); e.note_selection(ord('a'), 0)
        x.select()  # nobody asked in between: the event still waits
        e.note_selection(ord('b'), 0)
        self.assertFalse(e.selection())

    def test_shortcuts_and_other_keys(self):
        e = Engine(); e.x11 = X(); e.note_selection(ord('a'), 0)
        for key, state in ((IBus.KEY_Left, 0), (IBus.KEY_F8, 0), (IBus.KEY_c, MOD.CONTROL_MASK),
                           (ord('a'), MOD.RELEASE_MASK)):
            e.note_selection(key, state); self.assertFalse(e.selection())
        for key, state in ((IBus.KEY_Left, MOD.SHIFT_MASK), (IBus.KEY_End, MOD.SHIFT_MASK | MOD.CONTROL_MASK),
                           (IBus.KEY_a, MOD.CONTROL_MASK), (IBus.KEY_Cyrillic_ef, MOD.CONTROL_MASK)):
            e.note_selection(ord('a'), 0)
            e.note_selection(key, state); self.assertTrue(e.selection(), (key, state))

    def test_without_xfixes_every_owner_counts(self):
        e = Engine(); e.x11 = X(xfixes=False); e.note_selection(ord('a'), 0)
        self.assertTrue(e.selection())


class SingleWord(unittest.TestCase):
    """input1: letters after an erased or moved caret belong to an old word."""
    def test_erase_into_a_word(self):
        e = Engine()
        e.press(*'hi', IBus.KEY_space, IBus.KEY_BackSpace, IBus.KEY_BackSpace, *'ey')
        self.assertEqual(e.composition, '')
        e.press(IBus.KEY_space, *'ok')
        self.assertEqual(e.composition, 'ok')

    def test_a_word_in_an_emptied_field_is_new(self):
        e = Engine()
        e.press(*'hi', IBus.KEY_space, IBus.KEY_BackSpace, IBus.KEY_BackSpace, IBus.KEY_BackSpace, 'n')
        self.assertEqual(e.composition, 'n')
        e = Engine(); e.press(*'hi', IBus.KEY_space)
        e.press('a', state=MOD.CONTROL_MASK); e.press(IBus.KEY_BackSpace, 'n')
        self.assertEqual(e.composition, 'n')
        e = Engine(); e.press(IBus.KEY_BackSpace, 'n')
        self.assertEqual(e.composition, 'n')

    def test_arrows(self):
        for key in (IBus.KEY_Left, IBus.KEY_Home, IBus.KEY_End, IBus.KEY_Page_Up):
            e = Engine(); e.press(key, 'a'); self.assertEqual(e.composition, '', key)
        e = Engine(); e.press(IBus.KEY_Delete, 'a'); self.assertEqual(e.composition, 'a')
        e = Engine(); e.press(IBus.KEY_Left, state=MOD.CONTROL_MASK); e.press('a')
        self.assertEqual(e.composition, '')

    def test_erasing_the_composed_word_starts_over(self):
        e = Engine(); e.press('a', IBus.KEY_BackSpace, 'b')
        self.assertEqual(e.composition, 'b')
        e = Engine(); e.press(IBus.KEY_BackSpace, state=MOD.CONTROL_MASK); e.press('a')
        self.assertEqual(e.composition, 'a')


class WithoutText(unittest.TestCase):
    """input2: sounds, 'sound only', the Ctrl layout key and CAPS in programs without surrounding text."""
    def test_sounds(self):
        for mode, preedit, count in (('on', True, 2), ('sound', True, 2), ('on', False, 2), ('off', True, 0)):
            e = Engine(mode, preedit); e.press('a', IBus.KEY_space)
            self.assertEqual(len(e.sounds), count, (mode, preedit))
        e = Engine(); e.purpose = IBus.InputPurpose.PASSWORD; e.press('a')
        self.assertEqual((e.sounds, e.composition), ([], ''))
        e = Engine('sound'); e.press('a')
        self.assertEqual(e.composition, '')

    def test_ctrl_switches_the_layout_and_ends_the_word(self):
        e = Engine(); e.press('a', IBus.KEY_Control_R)
        self.assertEqual(e.composition, 'a')
        e.press(IBus.KEY_Control_R, state=MOD.RELEASE_MASK)
        self.assertEqual((e.switched, e.composition, e.committed), (1, '', ['a']))

    def test_caps(self):
        e = Engine(); e.press(*'ab', IBus.KEY_Control_L)
        self.assertTrue(e.process_key(ord('k'), 0, MOD.CONTROL_MASK | MOD.MOD1_MASK))
        self.assertEqual(e.composition, 'AB')


class Connect(unittest.TestCase):
    """install0: IBus that is not running is started; each failure names itself."""
    def session(self, connected=False):
        bus = type('B', (), {'is_connected': lambda s: connected, 'set_watch_ibus_signal': lambda s, v: None})()
        return type('S', (), {'bus': bus})()

    def reason(self, session, which, run=None):
        with patch.object(bridge.shutil, 'which', return_value=which), \
                patch.object(bridge.subprocess, 'run', side_effect=run), \
                patch.object(bridge.time, 'monotonic', side_effect=range(0, 10000, 3)), \
                self.assertRaises(bridge.Trouble) as caught:
            bridge.Session.start(session)
        return caught.exception

    def test_reasons(self):
        missing = self.reason(self.session(), None)
        broken = self.reason(self.session(), 'ibus-daemon', subprocess.CalledProcessError(1, 'x'))
        silent = self.reason(self.session(), 'ibus-daemon')
        self.assertIn('not installed', missing.en)
        self.assertIn('did not start', broken.en)
        self.assertEqual(silent.en, broken.en)
        with patch.dict(os.environ, LC_ALL='en_US.UTF-8'):
            self.assertEqual(str(missing), missing.en)
        with patch.dict(os.environ, LC_ALL='ru_RU.UTF-8'):
            self.assertEqual(str(missing), missing.ru)

    def test_started(self):
        with patch.object(bridge.shutil, 'which', return_value='ibus-daemon'), \
                patch.object(bridge.subprocess, 'run') as run:
            bridge.Session.start(self.session(connected=True))
        self.assertEqual(run.call_args[0][0], ['ibus-daemon', '-drx'])


class Settings(unittest.TestCase):
    def rules(self, folder, names):
        rules = app_rules.Rules(folder / 'rules.json')
        return rules, rules.mode(type('X', (), {'names': lambda _: set(names)})(), helium=True)

    def test_chromium_names(self):
        """input3: the names Wayland and Flatpak give follow the Chromium switch."""
        with tempfile.TemporaryDirectory() as tmp:
            app_rules.Rules(Path(tmp) / 'rules.json')._save(dict(chromium=False))
            for name in ('google chrome', 'chrome', 'brave browser', 'brave', 'msedge', 'vivaldi-bin',
                         'com.brave.browser', 'com.microsoft.edge', 'com.vivaldi.vivaldi'):
                self.assertEqual(self.rules(Path(tmp), [name])[1], 'off', name)

    def test_private_group_folder(self):
        """input6: 0775 with the user's own group is fine, a shared group or the world is not."""
        with tempfile.TemporaryDirectory() as tmp:
            for mode, private, ok in ((0o775, True, True), (0o775, False, False), (0o777, True, False)):
                os.chmod(tmp, mode)
                with patch.object(app_rules, '_private_group', return_value=private):
                    self.assertEqual(app_rules.Rules(Path(tmp) / 'rules.json').error is None, ok, (oct(mode), private))
        self.assertFalse(app_rules._private_group(65534))

    def test_linked_parent(self):
        """install8: a symlinked folder on the way does not switch everything off."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / 'disk' / 'state' / 'axel').mkdir(mode=0o700, parents=True)
            (root / 'state').symlink_to(root / 'disk' / 'state')
            app_rules.Rules(root / 'state' / 'axel' / 'rules.json')._save(dict(deny=['vesktop']))
            self.assertTrue((root / 'disk/state/axel/rules.json').is_file())
            rules, mode = self.rules(root / 'state' / 'axel', ['unlisted'])
            self.assertEqual((rules.error, mode), (None, 'on'))


class Autostart(unittest.TestCase):
    def test_every_error_has_its_english_words(self):
        import re
        text = Path(app_rules.__file__).read_text(encoding='utf-8')
        said = set(re.findall(r"raise (?:ValueError|PermissionError|OSError)\('([^']*)'\)", text))
        self.assertTrue(said)
        self.assertEqual(said - set(app_rules._EN), set())

    def test_the_entry_of_1_9_2_is_still_ours(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder).resolve()
            path = folder / app_rules._FILE
            path.write_bytes(app_rules._PLAIN)
            path.chmod(0o600)
            with app_rules._directory(folder) as fd:
                self.assertIsNotNone(app_rules._entry(fd))


if __name__ == '__main__':
    unittest.main()
