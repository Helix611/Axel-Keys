"""Axel Keys: X11 application policy and a GTK 3 settings dialog.

Share one Rules instance between the UI and the input engine. No X connection,
GTK initialization, filesystem changes or application history on import.
"""
import json
import os
import re
import stat
from contextlib import contextmanager
from pathlib import Path
from run import BASE,launch_line

from Xlib import X, Xatom


# Built-ins accept vendor prefixes, punctuation variants and Wine's .exe.
# User rules, in contrast, match a whole instance or class, case-insensitively.
_SECRET = re.compile(
    r'keepass|keepassx|bitwarden|1password|onepassword|dashlane|lastpass|enpass|'
    r'nordpass|protonpass|roboform|keeperpassword|authydesktop|stickypassword|'
    r'passwarden|multipassword|buttercup|pwsafe|password|passwd|passphrase|'
    r'qtpass|passff|gopass|passbolt|strongbox|safeincloud|padloc|vaultwarden|'
    r'pinentry|seahorse|kwallet|gcrprompter|keyring|polkit|ksshaskpass|'
    r'askpass|kscreenlocker|screensaver|i3lock|lightlocker|lockscreen|authenticator|'
    r'keypass|keepasser|keepassium|passy|protonauth|enteauth|passwarden|keyguard|'
    r'gnomekeyring|pamdialog|secureinput|secretservice|veracrypt|cryptomator|authdialog'
)
_SECRET_IDS = {'kpm', 'secrets', 'keeper', 'authy', 'pass', 'lockapp', 'logonui',
               'consent', 'credentialuibroker', 'gdm', 'sddm', 'lightdm'}
_ISOLATED = set('''
    terminal gnomeconsole console kgx gnomeptyxis ptyxis konsole yakuake tilix
    terminator guake tilda xterm uxterm rxvt urxvt urxvtd st st256color foot
    kitty alacritty wezterm weztermgui ghostty warp warpterminal warpterminalstable
    qterminal xfce4terminal terminology elementaryterminal deepinterminal contour
    coolretroterm sakura terminus hyper tabby rio blackbox kgx putty mintty
    cmd powershell powershellise pwsh conhost openconsole mobaxterm xshell
    xterm256color tilixquake coolretroterm sakura mlterm urxvtd zutty rio
    mstsc msrdc anydesk teamviewer parsec parsecd rustdesk vmware vmwareview
    vmwareworkstation vmwareplayer vmconnect virtualbox virtualboxvm moonlight
    remmina krdc vinagre connections freerdp xfreerdp xfreerdp3 wlfreerdp
    rdesktop virtmanager virtviewer remoteviewer spiceclientgtk boxes qemu
    nomachine nxplayer x2goclient thinlinc lookingglassclient
'''.split())
_FAMILY = re.compile(
    r'terminal|vnc|freerdp|remotedesktop|qemusystem|virtualboxvm'
)
_GAME=re.compile(r'steamapp\d+|steamgame|win(?:64|32)shipping|minecraft|gamescope|'
    r'^(?:valve001|unitywndclass|unrealwindow(?:class)?|launchunrealuwindowsclient|lwjgl|'
    r'yoyogames|yygamemakeryy|cryengine|grcwindow|riotwindowclass|osuwindow|'
    r'ue4|ue5|warframe|csgo|cs2|dota2|hl2|osu|supertuxkart|minetest|luanti|terraria|'
    r'factorio|robloxplayerbeta|stardewvalley|hollowknight|balatro|rimworld|hl|'
    r'eldenring|witcher3|gta5|cyberpunk2077|rustclient|overwatch|fortniteclient|'
    r'godotengine|godotgame|game|reaper_game|steamgameoverlayui|love|sdlgame)$')

# Editors with a terminal inside: a sudo password typed there cannot be told from
# text. Off, as on Windows, until the user allows the class by hand.
_CODE = set('''
    code codeinsiders codeoss codium vscodium vscode cursor windsurf
    trae positron zed zededitor sublimetext sublime subl eclipse qtcreator geany
    kate kdevelop gnomebuilder builder emacs gvim vim neovide nvimqt lapce
    litexl pulsar atom androidstudio studio netbeans arduinoide arduino spyder
'''.split())


def _default(name):
    base = name.removesuffix('.exe')
    compact = re.sub(r'[ ._-]', '', base)
    parts = set(base.split('.'))
    if _SECRET.search(compact) or parts & _SECRET_IDS:
        return 'off'
    leaf = re.sub(r'[ _-]', '', base.rsplit('.', 1)[-1]).removesuffix('64')
    if leaf in _ISOLATED or compact in _ISOLATED or _FAMILY.search(compact):
        return 'off'
    if _GAME.search(compact) or _GAME.search(leaf):return 'off'
    if leaf in _CODE or compact in _CODE or compact.startswith('jetbrains'):return 'code'
    return 'on'


def _classes(x11):
    """Follow the focus, X parents and owners of transient dialogs, excluding root."""
    root = x11.screen().root
    focus = x11.get_input_focus().focus
    if focus == X.PointerRoot:
        atom = x11.intern_atom('_NET_ACTIVE_WINDOW', only_if_exists=True)
        prop = root.get_property(atom, Xatom.WINDOW, 0, 1) if atom else None
        if not prop or prop.format != 32 or not prop.value or not prop.value[0]:
            return set()
        focus = x11.create_resource_object('window', prop.value[0])
    if not focus or focus == root:
        return set()
    pending, seen, names = [focus], set(), set()
    game = x11.intern_atom('STEAM_GAME', only_if_exists=True)
    while pending:
        window = pending.pop()
        if window == root or window.id in seen:
            continue
        if len(seen) >= 24:
            return set()  # incomplete ancestry
        seen.add(window.id)
        if game:
            steam=window.get_property(game,Xatom.CARDINAL,0,1)
            if steam and len(steam.value) and steam.value[0]:return set()
        # Bound the reply even if a client sets a gigantic WM_CLASS property.
        prop = window.get_property(Xatom.WM_CLASS, Xatom.STRING, 0, 256)
        if prop is not None:
            if prop.format != 8 or prop.bytes_after:
                return set()
            pair = prop.value.rstrip(b'\0').split(b'\0')
            if len(pair) > 2:
                return set()
            for raw in pair:
                name = raw.decode('latin-1').strip().casefold()
                if name:
                    names.add(name)
        owner = window.get_wm_transient_for()
        if owner:
            pending.append(owner)
        parent = window.query_tree().parent
        if parent:
            pending.append(parent)
    return names


_LIMIT = 128 * 1024
_LISTS = {'allow': 'Разрешить', 'deny': 'Выключить', 'sound': 'Только звук'}
_FILE = 'axel-keys-desktop.desktop'
# The path that stays the same when an update moves the program, see launch.py.
LAUNCHER = Path(os.environ.get('AXEL_KEYS_LAUNCHER') or BASE/'launch.py')
_ENTRY = f'''[Desktop Entry]
Type=Application
Name=Axel Keys
Exec=/usr/bin/python3 -I -B {launch_line(LAUNCHER)} --autostart
Terminal=false
X-AxelKeys-Managed=true
'''.encode()


_CHROMIUM={'chromium','chromium-browser','google-chrome','google-chrome-stable','brave-browser','brave-browser-stable',
           'vivaldi','vivaldi-stable','microsoft-edge','microsoft-edge-stable','org.chromium.chromium','com.google.chrome'}

def _settings(data):
    options={'switch_layout':True,'feedback':False,'helium':True,'chromium':True,'preedit':True,'reconnect':True,'opencode':True}
    if (not isinstance(data, dict) or data.keys() - _LISTS.keys() - options.keys()
            or any(type(data.get(k,False)) is not bool for k in options)):
        raise ValueError('Неверный формат настроек.')
    result = {k:data.get(k,default) for k,default in options.items()}
    for key in _LISTS:
        items = data.get(key, [])
        if not isinstance(items, list) or any(
                not isinstance(s, str) or not s.isprintable() or not 1 <= len(s.strip()) <= 256
                for s in items):
            raise ValueError('Укажите один класс окна на строку, до 256 символов.')
        result[key] = frozenset(s.strip().casefold() for s in items)
    return result


def _check_dir(fd):
    st = os.fstat(fd)
    if st.st_uid != os.getuid() or st.st_mode & 0o022:
        raise PermissionError('Каталог чужой или доступен для записи другим пользователям.')


@contextmanager
def _directory(path, create=False, check_parent=False):
    """Pin each directory by fd; never follow symlinks or change existing modes."""
    if not path.is_absolute() or '..' in path.parts or path == Path('/'):
        raise ValueError('Требуется абсолютный путь к пользовательскому каталогу.')
    flags = os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW
    fd = os.open('/', flags)
    try:
        for index, part in enumerate(path.parts[1:], 1):
            if check_parent and index == len(path.parts) - 1:
                _check_dir(fd)
            try:
                child = os.open(part, flags, dir_fd=fd)
            except FileNotFoundError:
                _check_dir(fd)
                if not create:
                    raise
                os.mkdir(part, 0o700, dir_fd=fd)
                child = os.open(part, flags, dir_fd=fd)
            os.close(fd)
            fd = child
        _check_dir(fd)
        yield fd
    finally:
        os.close(fd)


def _read(fd, name, limit):
    try:
        st = os.stat(name, dir_fd=fd, follow_symlinks=False)
    except FileNotFoundError:
        return None, None
    if (not stat.S_ISREG(st.st_mode) or st.st_uid != os.getuid() or st.st_nlink != 1
            or st.st_mode & 0o022 or st.st_size > limit):
        raise PermissionError('Небезопасный файл или слишком большой размер.')
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_NOATIME
    with os.fdopen(os.open(name, flags, dir_fd=fd), 'rb') as source:
        if not os.path.samestat(st, os.fstat(source.fileno())):
            raise OSError('Файл изменился.')
        data = source.read(limit + 1)
    if len(data) != st.st_size:
        raise OSError('Файл изменился.')
    return data, (st.st_dev, st.st_ino, st.st_ctime_ns, stat.S_IMODE(st.st_mode))


def _write(fd, name, data, *, new):
    tmp = '.axel-' + os.urandom(12).hex() + '.tmp'
    out = os.open(tmp, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600, dir_fd=fd)
    try:
        with os.fdopen(out, 'wb') as stream:
            os.fchmod(out, 0o600)
            stream.write(data)
            stream.flush()
            os.fsync(out)
        if new:
            # Publish a complete file only if the final name is still free.
            os.link(tmp, name, src_dir_fd=fd, dst_dir_fd=fd, follow_symlinks=False)
        else:
            os.replace(tmp, name, src_dir_fd=fd, dst_dir_fd=fd)
            tmp = None
    finally:
        if tmp:
            os.unlink(tmp, dir_fd=fd)


def _autostart_path():
    base = os.environ.get('XDG_CONFIG_HOME') or Path.home() / '.config'
    return Path(base) / 'autostart'


def _entry(fd):
    data, stamp = _read(fd, _FILE, len(_ENTRY))
    if data is not None and (data != _ENTRY or stamp[-1] != 0o600):
        raise PermissionError('Файл автозапуска занят или изменён вручную.')
    return stamp


def _autostart_state(path):
    try:
        with _directory(path, check_parent=True) as fd:
            return _entry(fd)
    except FileNotFoundError:
        return None


def _toggle_autostart(path, previous):
    if path != _autostart_path():
        raise OSError('Путь автозапуска изменился.')
    with _directory(path, create=previous is None, check_parent=True) as fd:
        if _entry(fd) != previous:
            raise OSError('Файл автозапуска изменился. Откройте настройки заново.')
        if previous is None:
            _write(fd, _FILE, _ENTRY, new=True)
        else:
            os.unlink(_FILE, dir_fd=fd)


class Rules:
    def __init__(self, path: Path):
        self.path = Path(path).absolute()
        self.reload()

    def reload(self):
        """Load a snapshot. On corrupt or unsafe input, disable processing and writes."""
        self.error = None
        self._data = _settings({})
        self._stamp = None
        try:
            with _directory(self.path.parent) as fd:
                raw, self._stamp = _read(fd, self.path.name, _LIMIT)
            if raw is not None:
                self._data = _settings(json.loads(raw.decode('utf-8')))
        except FileNotFoundError:
            pass
        except (OSError, ValueError, RecursionError) as exc:
            self.error = str(exc)
        return self.error is None

    @property
    def switch_layout(self) -> bool:
        return self._data['switch_layout']

    @property
    def feedback(self):return self._data['feedback']

    @property
    def reconnect(self):return not self.error and self._data['reconnect']

    @property
    def opencode(self):return not self.error and self._data['opencode'] and not {'opencode','kitty'} & (self._data['deny']|self._data['sound'])

    def mode(self, x11, helium=False) -> str:
        if self.error or x11 is None:
            return 'off'
        try:
            names = x11.names() if hasattr(x11, 'names') else _classes(x11)
        except Exception:  # Xlib: destroyed window, closed display, invalid reply
            return 'off'
        defaults = {_default(name) for name in names}
        data = self._data
        if not names or 'off' in defaults or names & data['deny']:
            return 'off'
        if 'code' in defaults and not names & (data['allow'] | data['sound']):
            return 'off'
        if helium:
            allowed=data['helium'] if 'helium' in names else data['chromium'] if names & _CHROMIUM else data['preedit']
            if not allowed:return 'off'
        if names & data['sound']:
            return 'sound'
        if names & data['allow']:
            return 'on'
        return 'on'

    def _save(self, values):
        if self.error:
            raise ValueError(self.error)
        data = _settings(values)
        if (data['allow'] & data['deny'] or data['sound'] & (data['allow'] | data['deny'])):
            raise ValueError('Один класс указан в нескольких списках.')
        if any(_default(name) == 'off' for name in data['allow'] | data['sound']):
            raise ValueError('Для защищённых приложений нельзя включать ввод или звук.')
        raw = (json.dumps(data, default=sorted, ensure_ascii=False, indent=2) + '\n').encode()
        if len(raw) > _LIMIT:
            raise ValueError('Списки слишком большие (лимит 128 КиБ).')
        with _directory(self.path.parent, create=True) as fd:
            _, stamp = _read(fd, self.path.name, _LIMIT)
            if stamp != self._stamp:
                raise OSError('Настройки изменились. Откройте окно заново.')
            _write(fd, self.path.name, raw, new=stamp is None)
            saved, self._stamp = _read(fd, self.path.name, _LIMIT)
            if saved != raw or self._stamp[-1] != 0o600:
                raise OSError('Не удалось проверить сохранённые настройки.')
        self._data = data

    def dialog(self, parent) -> bool:
        """Run on the GTK main thread. Return whether rules were saved."""
        import gi
        gi.require_version('Gtk', '3.0')
        from gi.repository import Gtk

        self.reload()
        dlg = Gtk.Dialog(title='Axel Keys · Правила приложений', transient_for=parent,
                         modal=True, destroy_with_parent=True)
        dlg.add_button('Отмена', Gtk.ResponseType.CANCEL)
        save = dlg.add_button('Сохранить', Gtk.ResponseType.OK)
        box = dlg.get_content_area()
        box.set_border_width(14)
        box.set_spacing(10)
        box.add(Gtk.Label(xalign=0, label=(
            'Введите по одному имени или классу WM_CLASS на строку, без кавычек.\n'
            'Регистр не важен. Удалите строку, чтобы вернуть обычный режим.\n'
            'В распознанных играх, менеджерах паролей и терминалах ввод выключен.\n'
            'Для OpenCode есть отдельное подключение только к полю сообщения.')))
        grid = Gtk.Grid(column_spacing=10, row_spacing=5, column_homogeneous=True)
        box.pack_start(grid, True, True, 0)
        buffers = {}
        for col, (key, title) in enumerate(_LISTS.items()):
            grid.attach(Gtk.Label(label=title, xalign=0), col, 0, 1, 1)
            view = Gtk.TextView(monospace=True, accepts_tab=False, left_margin=5, top_margin=4)
            view.set_input_hints(Gtk.InputHints.NO_SPELLCHECK)
            buf = buffers[key] = view.get_buffer()
            buf.set_text('\n'.join(sorted(self._data[key])))
            scroll = Gtk.ScrolledWindow(hexpand=True, vexpand=True, shadow_type=Gtk.ShadowType.IN)
            scroll.set_size_request(185, 110)
            scroll.add(view)
            grid.attach(scroll, col, 1, 1, 1)
        switch = Gtk.CheckButton(label='Автоматически менять раскладку после исправления')
        switch.set_active(self.switch_layout)
        box.add(switch)
        feedback=Gtk.CheckButton(label='Учитывать отмены автозамен до отключения ввода (слова остаются только в памяти)')
        feedback.set_active(self.feedback);box.add(feedback)
        helium=Gtk.CheckButton(label='Helium: показывать набираемое слово и исправлять по пробелу (IBus)')
        helium.set_active(self._data['helium']);box.add(helium)
        chromium=Gtk.CheckButton(label='Chromium, Chrome, Brave, Edge, Vivaldi: режим одного слова')
        chromium.set_active(self._data['chromium']);box.add(chromium)
        more={}
        for key,label in [('preedit','Discord, Vesktop и другие приложения без контекста: режим одного слова'),('opencode','Исправлять сообщения в OpenCode через установленный плагин'),('reconnect','Восстанавливать ввод при сбое IBus в этом сеансе')]:
            button=more[key]=Gtk.CheckButton(label=label);button.set_active(self._data[key]);box.add(button)
        auto = Gtk.CheckButton(label='Запускать Axel Keys при входе в систему')
        box.add(auto)
        path = _autostart_path()
        previous = None
        try:
            previous = _autostart_state(path)
            auto.set_active(previous is not None)
        except (OSError, ValueError) as exc:
            auto.set_sensitive(False)
            box.add(Gtk.Label(label=f'Автозапуск недоступен: {exc}', xalign=0,
                              wrap=True, max_width_chars=72))
        message = Gtk.Label(xalign=0, wrap=True, max_width_chars=72)
        box.add(message)
        if self.error:
            message.set_text('Правила отключены. Ошибка чтения: ' + self.error)
            save.set_sensitive(False)
            box.set_sensitive(False)
        saved = False
        dlg.show_all()
        try:
            while dlg.run() == Gtk.ResponseType.OK and not self.error:
                values = {key: [s.strip() for s in buf.get_text(*buf.get_bounds(), False)
                                .splitlines() if s.strip()] for key, buf in buffers.items()}
                try:
                    self._save(dict(values, switch_layout=switch.get_active(),feedback=feedback.get_active(),helium=helium.get_active(),chromium=chromium.get_active(),**{k:b.get_active() for k,b in more.items()}))
                except (OSError, ValueError) as exc:
                    message.set_text('Правила не сохранены: ' + str(exc))
                    continue
                saved = True
                if auto.get_sensitive() and auto.get_active() != (previous is not None):
                    try:
                        _toggle_autostart(path, previous)
                    except (OSError, ValueError) as exc:
                        message.set_text('Правила сохранены. Ошибка автозапуска: ' + str(exc))
                        continue
                break
        finally:
            dlg.destroy()
        return saved
