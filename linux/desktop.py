#!/usr/bin/python3
"""GTK frontend for Axel Keys on Linux."""
import os, sys, time, signal, struct, resource, fcntl
import json,tempfile,threading
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import gi
gi.require_version('Gtk','3.0')
from gi.repository import Gtk, Gdk, GLib, Gio, GdkPixbuf
import cairo

BASE=Path(__file__).resolve().parent
sys.path.insert(0,str(BASE))
from app_rules import Rules
from screen import Screen,CONFIG
from bridge import Session, Channel, Axel, NAME, WORD, CONTEXT, display, shortcut
from sounds import Sounds
import learning
import updates
from app_rules import LAUNCHER

def renderer():
    # Only where the window cannot share its picture: plain shapes, no glass.
    from soft_render import Renderer
    return Renderer()

VK={
    'Tab':9,'Return':13,'KP_Enter':13,'Escape':27,'BackSpace':8,
    'Delete':46,'Home':36,'End':35,'Left':37,'Up':38,'Right':39,'Down':40,
    'Page_Up':33,'Page_Down':34,'Insert':45,'space':32,
    'Shift_L':16,'Shift_R':16,'Control_L':17,'Control_R':17,
    'Alt_L':18,'Alt_R':18,'Super_L':91,'Super_R':92,
}

class AxelWindow(Gtk.Window):
    def __init__(self,path=CONFIG,silent=False):
        Gtk.Window.__init__(self, title='Axel Keys')
        self.rules=Rules(path.with_name('rules.json'))
        self.set_decorated(False)
        # A minimal GTK installation may lack the gdk-pixbuf MIME cache.
        icon=cairo.ImageSurface.create_from_png(str(BASE/'axel.png'))
        self.set_icon(Gdk.pixbuf_get_from_surface(icon,0,0,icon.get_width(),icon.get_height()))
        screen=self.get_display()
        if 'Wayland' not in type(screen).__name__ and screen.get_default_seat():
            self.set_position(Gtk.WindowPosition.CENTER)
        monitor=screen.get_primary_monitor() or screen.get_monitor(0)
        area=monitor.get_workarea() if monitor else None
        self.set_default_size(min(1080,max(680,area.width-24)) if area else 1080,
                              min(786,max(510,area.height-24)) if area else 786)
        box=Gtk.Box(orientation=Gtk.Orientation.VERTICAL);self.add(box)
        self.area=Gtk.DrawingArea()
        self.area.set_can_focus(True)
        self.area.set_size_request(650,445)
        self.area.add_events(Gdk.EventMask.POINTER_MOTION_MASK|Gdk.EventMask.SCROLL_MASK|
                        Gdk.EventMask.SMOOTH_SCROLL_MASK|Gdk.EventMask.BUTTON_PRESS_MASK|
                        Gdk.EventMask.BUTTON_RELEASE_MASK)
        box.pack_start(self.area,True,True,0)
        bar=Gtk.Box(spacing=10,margin=5);box.pack_end(bar,False,False,0)
        self.status=Gtk.Label(xalign=0);bar.pack_start(self.status,True,True,8)
        self.status.set_max_width_chars(60);self.status.set_ellipsize(3)
        rules=Gtk.Button(label='Приложения');rules.connect('clicked',lambda _:self.action(2));bar.add(rules)
        wav=Gtk.Button(label='Свой WAV');wav.connect('clicked',self.sound_dialog);bar.add(wav)
        self.teach=Gtk.Button(label='Обучить подсказки');self.teach.connect('clicked',self.teaching);bar.add(self.teach)
        info=self.info_button=Gtk.Button(label='О версии Linux');info.connect('clicked',self.info);bar.add(info)
        self.toggle=Gtk.Button(label='Включить ввод Linux');bar.add(self.toggle)
        self.local_only=('Wayland' in type(self.get_display()).__name__ or
                         os.environ.get('XDG_SESSION_TYPE','').lower()=='wayland' or
                         bool(os.environ.get('WAYLAND_DISPLAY')))
        self.desk=None
        if self.local_only:
            try:
                from wayland import Desk
                self.desk=Desk();self.local_only=False
            except Exception as error:print('Axel Keys: Wayland:',type(error).__name__,file=sys.stderr)
        if self.local_only:
            self.toggle.set_sensitive(False);self.toggle.set_label('Ввод: только X11')
            self.toggle.set_tooltip_text('Для Wayland нужны служба специальных возможностей (at-spi2) и её модуль для Python.')
        self.toggle.connect('clicked',self.switch)
        self.area.connect('draw',self.draw)
        self.area.connect('motion-notify-event',self.motion)
        self.area.connect('button-press-event',self.button)
        self.area.connect('button-release-event',self.release)
        self.area.connect('scroll-event',self.scroll)
        self.area.connect('key-press-event',self.key)
        self.area.connect('key-release-event',self.release_key)
        self.connect('delete-event',self.close)
        self.connect('key-press-event',self.window_key)
        self.connect('notify::is-active',self.focus_changed)
        self.x=self.y=0;self.held=0;self.surface=None;self.dead=False
        self.session=None;self.busy=False;self.demo=False;self.text='';self.scale=1
        self.composer=None;self.last_retry=0;self.lost=0
        self.tray=None
        self.active=0;self.training=False;self.delta=0
        self.frame_key=None;self.waiting_atlas=None;self.timer=0;self.next_tick=0
        self.clock_id=0;self.last_clock=0
        self.paint_pool=ThreadPoolExecutor(max_workers=1,thread_name_prefix='AxelCairo')
        self.painting=False;self.pending_frame=None
        fg=self.get_style_context().get_color(Gtk.StateFlags.NORMAL)
        os.environ['AXEL_UI_THEME']='light' if fg.red+fg.green+fg.blue<1.5 else 'dark'
        self.screen=Screen(path);self.renderer=None if self.screen.picture else renderer();self.lightened=False;self.photo=False;self.fresh=False
        self.picture_path=path.with_name('background.bgra')
        if self.picture_path.is_file() and 8<self.picture_path.stat().st_size<=8+2048*2048*4:
            blob=self.picture_path.read_bytes();w,h=struct.unpack_from('<II',blob)
            if 0<min(w,h) and max(w,h)<=2048 and len(blob)==8+w*h*4:
                self.set_photo(w,h,blob[8:])
        self.audio=Sounds(silent);self.channel=None
        self.layerfile=path.with_name('suggestions.layer');self.learning=False
        try:self.layer=learning.read(self.layerfile);self.layer_error=False
        except (OSError,ValueError):self.layer=None;self.layer_error=True
        self.use_layer(self.layer,False)
        self.daily=path.with_name('counters.json');self.stats={};self.modified=set()
        if self.daily.exists():
            stored=json.loads(self.daily.read_text())
            for k,values in stored.items():
                if (10000<=int(k)<=100000 and type(values)==list and len(values) in (4,5)
                    and all(type(v)==int and 0<=v<=10000000 for v in values)):
                    self.stats[int(k)]=(values+[0])[:5];self.screen.counters(int(k),values)
        self.channel.count=self.count
        self.host_status()
        self.refresh(0,0,0,0,0)
        if self.layer_error:self.status.set_text('Не удалось прочитать личные веса. Работает исходная модель.')
        self.schedule(30);GLib.timeout_add(1500,self.check)
        self.news='';self.looking=False;self.again=None;self.typed=0
        GLib.timeout_add_seconds(20,self.steady);GLib.timeout_add_seconds(30,self.look)
        GLib.timeout_add_seconds(updates.EVERY,lambda:self.look() or True);GLib.timeout_add_seconds(60,self.renew)
        # Connected to the other programs when it was last closed: do so again.
        self.memory=path.with_name('input.on')
        if self.memory.exists() and not self.local_only:GLib.timeout_add(1200,lambda:not self.session and self.switch() and False)

    def info(self,*args):
        if self.news:self.restart();return
        d=Gtk.MessageDialog(transient_for=self,modal=True,message_type=Gtk.MessageType.INFO,buttons=Gtk.ButtonsType.NONE,text='Axel Keys '+updates.VERSION+' · Linux')
        d.add_button('Проверить обновления',1);d.add_button('Закрыть',Gtk.ResponseType.CLOSE)
        d.format_secondary_text('© 2026 Axel · https://github.com/axelsadovv/Axel-Keys\nУсловия в LICENSE.\n\nIBus включается отдельно. F8 — проверка, Shift+Пробел — пропуск. Правила и автозапуск окна — в «Приложениях».\n\nХранятся настройки, списки, счётчики, результаты тренировки и веса ручного обучения. Фонового сбора текста нет. Доступность функций зависит от поддержки IBus приложением. Игровые оверлеи и автоматическое обучение не перенесены. В сеть программа выходит только за обновлениями.')
        answer=d.run();d.destroy();self.area.grab_focus()
        if answer==1:self.status.set_text('Проверяю обновления…');self.look(True)

    def steady(self):
        updates.started();return False

    def look(self,*args):
        # Only this thread waits for the network.
        if self.looking or self.news or self.dead:return False
        self.looking=True
        def work():
            try:found=updates.update()
            except Exception:found=None
            GLib.idle_add(self.looked,found,bool(args))
        threading.Thread(target=work,daemon=True).start()
        return False

    def looked(self,found,asked):
        self.looking=False;self.news=found or ''
        if self.dead:return False
        if found:
            self.info_button.set_label('Обновить до '+found)
            self.info_button.set_tooltip_text('Новая версия уже скачана и проверена. Перезапустится сама, когда вы не печатаете.')
        elif asked:self.status.set_text('У вас последняя версия.' if found=='' else 'Не удалось проверить обновления. Попробуйте позже.')
        return False

    def renew(self):
        # In a pause: the window is not in use and nothing was typed for two minutes.
        if self.dead:return False
        if self.news and not (self.is_active() or self.learning or self.busy) and time.monotonic()-self.typed>120:self.restart()
        return True

    def restart(self):
        state=self.get_window().get_state() if self.get_window() else 0
        self.again=['--autostart'] if state & Gdk.WindowState.ICONIFIED else [];self.close()

    def use_layer(self,data,save=True):
        new=Channel()
        try:
            new.ready=new.receive(6)=='READY'
            if not new.ready:raise OSError('model')
            learning.install(new,data)
            new.audio=self.play;new.count=self.count;new.pause=self.pause;new.rules=self.rules;new.on_word=self.word
            if self.screen.state:new.configure(*self.screen.state)
            if save:learning.save(self.layerfile,data)
        except Exception:
            new.stop();raise
        old=self.channel;self.channel=Axel.channel=new;self.layer=data
        if old:old.stop()

    def teaching(self,*args):
        if self.learning or self.dead:return
        if self.layer_error:
            self.status.set_text('Файл suggestions.layer повреждён. Перезапись отключена.');return
        dialog=Gtk.Dialog(title='Личные подсказки',transient_for=self,modal=True)
        dialog.set_default_size(620,370);area=dialog.get_content_area();area.set_spacing(10);area.set_border_width(14)
        title='Используется личная модель.' if self.layer else 'Используется исходная модель.'
        area.add(Gtk.Label(label=title+'\nВведите примеры фраз, каждую с новой строки. До 200 строк, всего до 32 КиБ.\nОбучение идёт на компьютере. Сохраняются числовые веса.\nНе используйте пароли, личные или конфиденциальные данные.',xalign=0))
        field=Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD_CHAR)
        field.set_input_hints(Gtk.InputHints.NO_SPELLCHECK)
        scroll=Gtk.ScrolledWindow();scroll.add(field);area.pack_start(scroll,True,True,0)
        error=Gtk.Label(xalign=0);area.add(error)
        if self.layer:dialog.add_button('Вернуть исходную',2)
        if self.layerfile.with_suffix('.prev').is_file():dialog.add_button('Предыдущие веса',3)
        dialog.add_button('Отмена',Gtk.ResponseType.CANCEL);dialog.add_button('Обучить и сохранить',1)
        dialog.show_all();field.grab_focus();buf=field.get_buffer()
        while True:
            result=dialog.run()
            if result!=1:break
            try:batch=learning.prepare(buf.get_text(*buf.get_bounds(),False));break
            except ValueError:error.set_text('Нужны непустые строки до 1024 байт каждая, всего до 32 КиБ.')
        buf.set_text('');dialog.destroy();self.area.grab_focus()
        if self.dead:return
        if result in (2,3):
            try:
                self.use_layer(None if result==2 else learning.read(self.layerfile.with_suffix('.prev')))
                self.status.set_text('Исходная модель восстановлена.' if result==2 else 'Предыдущие веса восстановлены.')
            except Exception:self.status.set_text('Не удалось сменить модель. Продолжаю с прежней.')
        elif result==1:self.start_learning(batch)

    def start_learning(self,batch):
        if self.learning or self.dead:return
        self.learning=True;self.teach.set_sensitive(False);self.teach.set_label('Идёт обучение…')
        def worker():
            try:result=learning.train(batch,self.layer)
            except Exception:result=None
            GLib.idle_add(self.learned,result)
        threading.Thread(target=worker,daemon=True).start()

    def learned(self,result):
        if self.dead:return False
        self.learning=False;self.teach.set_sensitive(True);self.teach.set_label('Обучить подсказки')
        if result is None:self.status.set_text('Ошибка обучения. Сохранена прежняя модель.')
        elif result[0] is None:self.status.set_text('Модель не приняла изменения. Попробуйте больше разных фраз.')
        else:
            try:self.use_layer(result[0]);self.status.set_text('Личные подсказки обновлены и сохранены.')
            except Exception:self.status.set_text('Не удалось сохранить обучение. Сохранена прежняя модель.')
        return False

    def word(self):
        self.typed=time.monotonic()
        day=int(time.time()//86400);self.modified.add(day)
        self.stats.setdefault(day,[0]*5)[4]+=1

    def count(self,suggest,extra,undo=False):
        day=int(time.time()//86400)
        values=self.stats.setdefault(day,[0]*5);self.modified.add(day)
        if not suggest and not undo:
            try:self.audio.correct()
            except Exception:self.status.set_text('Не удалось воспроизвести сигнал.')
        sign=-1 if undo else 1
        index=2 if suggest else 0
        values[index]=max(0,values[index]+sign)
        if undo and not suggest:values[1]+=1
        values[3]=max(0,values[3]+sign*max(0,extra))

    def flush(self):
        if not self.modified:return
        for day in self.modified:self.screen.counters(day,self.stats[day])
        try:
            with tempfile.NamedTemporaryFile(mode='w',dir=self.daily.parent,delete=False) as f:
                json.dump(self.stats,f)
            os.replace(f.name,self.daily)
            self.modified.clear()
        except OSError:self.status.set_text('Не удалось сохранить статистику.')

    def label(self):
        if self.session and self.lost:
            left=max(0,int(30-(time.monotonic()-self.last_retry))+1)
            s=f'Ввод Linux прерван · повтор через {left} с' if left else 'Ввод Linux прерван · проверяю IBus'
        elif self.channel.options.get('paused'):s='Автоисправление на паузе'
        elif self.session:s='Ввод Linux включён · IBus · F8 — исправить слово'
        else:s='Ввод Linux выключен · работает только окно Axel Keys'
        if self.status.get_text()!=s:self.status.set_text(s)
        if self.tray:
            paused=self.channel.options.get('paused')
            self.tray_pause.set_label('Продолжить исправления' if paused else 'Пауза')
            self.tray.set_tooltip_text('Axel Keys · '+s)

    def restore(self,*args):
        if not self.dead:
            self.deiconify();self.present();self.schedule(1)

    def tray_visible(self,visible):
        # The icon is only a status/control for an explicitly enabled IBus session.
        if visible and not self.tray:
            try:
                gi.require_version('XApp','1.0')
                from gi.repository import XApp
                icon=XApp.StatusIcon.new();icon.set_name('axel-keys-desktop')
                icon.set_icon_name(str(BASE/'axel.png'));icon.connect('activate',self.restore)
                menu=Gtk.Menu()
                for label,action in [('Открыть Axel Keys',self.restore),('Пауза',self.pause),
                                     ('Отключить ввод Linux',self.switch),('Выйти',self.close)]:
                    item=Gtk.MenuItem(label=label);menu.append(item)
                    item.connect('activate',lambda _,fn=action:fn())
                    if label=='Пауза':self.tray_pause=item
                menu.show_all();icon.set_secondary_menu(menu)
                self.tray_menu=menu;self.tray=icon
            except (ImportError,ValueError,GLib.Error,AttributeError):return
        if self.tray:self.tray.set_visible(visible)

    def switch(self,*args):
        if self.local_only or self.busy or self.dead:return
        self.busy=True;self.toggle.set_sensitive(False);self.area.grab_focus()
        if self.session:self.memory.unlink(missing_ok=True)
        if self.session:self.stop_composer();self.session.disconnect(self.detached);return
        try:
            if not Axel.x11:Axel.x11=self.desk or display.Display()
            self.session=Session();self.session.register();self.session.switch(NAME,self.attached)
        except Exception:
            self.attached(False)

    def attached(self,ok):
        if self.dead or not ok:
            if self.session:self.session.disconnect(self.detached)
            else:self.detached()
            if not ok:self.status.set_text('Не удалось подключить IBus. Выберите обычную раскладку XKB.')
            return
        self.lost=0;self.memory.touch(mode=0o600);self.session.on=self.rules.reconnect
        self.configure_composer()
        self.tray_visible(True)
        self.toggle.set_label('Отключить ввод Linux');self.toggle.set_sensitive(True);self.busy=False;self.label()
        self.host_status()

    def detached(self):
        self.stop_composer()
        self.session=None;self.busy=False;self.lost=0;self.last_retry=0
        self.tray_visible(False)
        if self.dead:Gtk.main_quit();return
        self.channel.feedback_reset()
        self.toggle.set_label('Включить ввод Linux');self.toggle.set_sensitive(True);self.label()
        self.host_status()

    def stop_composer(self):
        if self.composer:self.composer.close();self.composer=None

    def configure_composer(self):
        if not self.session or self.lost or not self.rules.opencode:self.stop_composer();return
        if self.composer:return
        from prompt_ipc import Composer
        try:self.composer=Composer(self,Axel.x11)
        except OSError:pass

    def host_status(self,new_photo=False):
        if self.dead or getattr(self,'pasting',False):return
        try:
            pages=0
            for pid in (os.getpid(),self.screen.p.pid,self.channel.proc.pid):
                pages+=int(Path('/proc/%d/statm'%pid).read_text().split()[1])
            mb=pages*os.sysconf('SC_PAGE_SIZE')//1048576
        except (OSError,ValueError,IndexError):mb=0
        try:
            self.screen.notify(-1005,self.photo,new_photo,bool(self.session and not self.busy and not self.lost),mb)
            self.screen.notify(-1004,self.is_maximized(),self.lightened,self.is_active())
        except OSError:self.fail('Ошибка связи с интерфейсом.')

    def check(self):
        if self.dead:return False
        if getattr(self,'pasting',False):return True
        self.host_status()
        if self.modified:
            try:self.flush()
            except (OSError,EOFError):self.fail('Ошибка связи с окном Axel Keys.');return False
        if self.channel.proc.poll() is not None or not self.channel.ready:
            self.fail('Ядро исправлений остановлено.');return False
        if self.session and not self.busy:
            try:name=self.session.name()
            except GLib.Error:name=''
            if name==NAME:
                if self.lost:
                    self.lost=0;self.configure_composer();self.label()
            elif self.rules.reconnect and name in ('',self.session.previous):
                self.lost+=1
                if self.lost==1:self.stop_composer()
                self.label()
                # While the cooldown is active, keep the session available for
                # explicit cancellation. A second reset used to detach for good.
                if self.lost>=2 and name and time.monotonic()-self.last_retry>=30:
                    self.last_retry=time.monotonic();self.busy=True;self.toggle.set_sensitive(False)
                    if self.session.bus.is_connected() and self.session.conn and not self.session.conn.is_closed():
                        self.session.switch(NAME,self.attached)
                    else:
                        self.stop_composer();self.session=None;self.busy=False;self.switch()
                elif not name and self.lost>=40:self.switch()
            else:self.switch()
        return True

    def play(self,large=False,preview=False):
        try:self.audio.play(large,preview)
        except Exception:self.status.set_text('Не удалось воспроизвести звук клавиши.')

    def sound_dialog(self,*args):
        dlg=Gtk.FileChooserDialog(title='Звук клавиш на этот сеанс · PCM WAV до 3 секунд',transient_for=self,action=Gtk.FileChooserAction.OPEN)
        dlg.set_local_only(True);dlg.add_buttons('Встроенные',2,'Отмена',Gtk.ResponseType.CANCEL,'Выбрать',1)
        fmt=Gtk.FileFilter();fmt.set_name('WAV');fmt.add_pattern('*.[Ww][Aa][Vv]');dlg.add_filter(fmt)
        result=dlg.run();path=dlg.get_filename();dlg.destroy()
        if result in (1,2):
            try:self.audio.custom(path if result==1 else None);self.play(preview=True)
            except (OSError,ValueError):self.status.set_text('Не удалось открыть WAV. Сохранён прежний звук.')
        self.area.grab_focus()

    def set_photo(self,w,h,data):
        if self.renderer:self.paint_pool.submit(self.renderer.set_photo,w,h,data).result()
        else:self.screen.photo(w,h,data or b'')
        self.photo=data is not None

    def look_dialog(self,name=None,data=None):
        """Save a look of the interface to a file, or read one."""
        saving=data is not None
        dlg=Gtk.FileChooserDialog(title='Сохранить вид' if saving else 'Загрузить вид',transient_for=self,
            action=Gtk.FileChooserAction.SAVE if saving else Gtk.FileChooserAction.OPEN)
        dlg.set_local_only(True);dlg.add_buttons('Отмена',0,'Сохранить' if saving else 'Выбрать',1)
        filt=Gtk.FileFilter();filt.set_name('Вид Axel Keys');filt.add_pattern('*.axellook');dlg.add_filter(filt)
        if saving:
            dlg.set_do_overwrite_confirmation(True)
            dlg.set_current_name(''.join('_' if c in '/\\' else c for c in name).lstrip('.')+'.axellook')
        answer=dlg.run();path=dlg.get_filename();dlg.destroy()
        if answer!=1 or not path:return self.screen.notify(-1009,button=0)
        path=Path(path)
        if saving:
            try:
                with tempfile.NamedTemporaryFile(dir=path.parent,delete=False) as f:f.write(data)
                os.replace(f.name,path);state=2
            except OSError:state=4
            return self.screen.notify(-1009,button=state)
        try:
            with path.open('rb') as f:data=f.read(65537)
        except OSError:data=b''
        # Too long, empty or foreign: the window says so and changes nothing.
        self.screen.look_file(data if len(data)<=65536 else b'')

    def load_photo(self,path):
        if not path.is_file() or path.stat().st_size>24*1024**2:raise ValueError('file')
        fmt,w,h=GdkPixbuf.Pixbuf.get_file_info(str(path))
        if not fmt or fmt.get_name() not in ('jpeg','png','bmp','webp','gif') or not 0<w*h<=40000000:raise ValueError('image')
        scale=min(1,2048/max(w,h))
        image=GdkPixbuf.Pixbuf.new_from_file_at_scale(str(path),max(1,int(w*scale)),max(1,int(h*scale)),True).apply_embedded_orientation()
        w,h=image.get_width(),image.get_height()
        surface=cairo.ImageSurface(cairo.FORMAT_ARGB32,w,h);ctx=cairo.Context(surface)
        ctx.set_source_rgb(.06,.06,.06);ctx.paint();Gdk.cairo_set_source_pixbuf(ctx,image,0,0);ctx.paint();surface.flush()
        data=bytes(surface.get_data())
        with tempfile.NamedTemporaryFile(dir=self.picture_path.parent,delete=False) as f:
            f.write(struct.pack('<II',w,h));f.write(data)
        self.set_photo(w,h,data);os.replace(f.name,self.picture_path)
        self.host_status(True);self.frame_key=None

    def action(self,code):
        if self.dead:return False
        try:
            if code==1:self.teaching()
            elif code==2:
                if self.rules.dialog(self):self.configure_composer()
                if not self.rules.feedback:self.channel.feedback_reset()
            elif code==3:
                dlg=Gtk.FileChooserDialog(title='Фон · уменьшенная копия сохранится в Axel Keys',transient_for=self,action=Gtk.FileChooserAction.OPEN)
                dlg.set_local_only(True);dlg.add_buttons('Отмена',0,'Выбрать',1)
                filt=Gtk.FileFilter();filt.set_name('Изображения')
                for ext in ('jpeg','png','bmp','webp','gif'):filt.add_mime_type('image/'+ext)
                dlg.add_filter(filt);answer=dlg.run();path=dlg.get_filename();dlg.destroy()
                if answer==1 and path:self.load_photo(Path(path))
            elif code==4:
                if self.picture_path.exists():Gio.File.new_for_path(str(self.picture_path)).trash(None)
                self.set_photo(0,0,None);self.host_status();self.frame_key=None
            elif code==5:self.audio.correct(preview=True)
            elif code==6:Gtk.show_uri_on_window(self,'https://t.me/AxelTech9',Gdk.CURRENT_TIME)
            elif code==7 and not self.layer_error and not self.learning:
                dlg=Gtk.MessageDialog(transient_for=self,modal=True,buttons=Gtk.ButtonsType.OK_CANCEL,text='Вернуть исходные подсказки?')
                dlg.format_secondary_text('Предыдущие веса можно восстановить в разделе «Обучить подсказки».')
                answer=dlg.run();dlg.destroy()
                if answer==Gtk.ResponseType.OK and self.layer:self.use_layer(None)
            elif code==8:self.iconify()
            elif code==9:self.close()
            elif code==20:
                name,data=self.screen.file;self.screen.file=None;self.look_dialog(name,data)
            elif code==21:self.look_dialog()
            elif 10<=code<=15:
                dlg=Gtk.ColorChooserDialog(title='Выберите цвет',transient_for=self);dlg.set_use_alpha(False)
                answer=dlg.run();color=dlg.get_rgba();dlg.destroy()
                if answer==Gtk.ResponseType.OK:
                    rgb=[round(255*c) for c in (color.red,color.green,color.blue)]
                    self.screen.notify(-1006,*rgb,code-10)
        except Exception:self.status.set_text('Не удалось выполнить действие. Проверьте файл или настройки.')
        if not self.dead:self.area.grab_focus();self.schedule(1)
        return False

    def refresh(self,x,y,held,scroll,key,*,present=True):
        if self.dead or getattr(self,'pasting',False):return
        try:
            self.flush()
            frame=self.screen.frame(int(x),int(y),int(held),int(scroll),int(key))
            if self.screen.action:GLib.idle_add(self.action,self.screen.action)
            if self.screen.file:GLib.idle_add(self.action,20)
            if self.screen.card:
                surface=cairo.ImageSurface.create_for_data(bytearray(self.screen.card),cairo.FORMAT_ARGB32,1200,630,4800)
                image=Gdk.pixbuf_get_from_surface(surface,0,0,1200,630)
                Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).set_image(image);self.screen.card=None
            data,atlas,t,light,px,py,eco=frame
            if self.screen.changed:
                self.channel.configure(*self.screen.state);self.audio.raw=self.screen.state[0];self.label()
            if self.screen.preview:self.play(preview=True)
            self.home=self.screen.practice
            # Replacements can generate many WM_CHAR frames in the same GTK event.
            # Keep the most recent full atlas even if the intermediate frame is skipped.
            if self.renderer is None:
                self.fresh|=self.screen.painted==2
                # A newer picture is still being painted: come back for it soon.
                if self.screen.painted==3:self.active=max(self.active,time.monotonic()+.1);self.schedule(30)
                if present and self.fresh:
                    # A copy: the window may draw the next picture while GTK shows this one.
                    self.fresh=False
                    self.surface=cairo.ImageSurface.create_for_data(bytearray(self.screen.picture),cairo.FORMAT_RGB24,1080,740)
                    self.area.queue_draw()
                return
            if atlas:self.waiting_atlas=atlas
            if not present:return
            raw=self.screen.state[0]
            signature=(data,light,px,py,eco,raw[14:84])
            still=eco or raw[14] or raw[22]!=0 or self.background_idle()
            if still and self.waiting_atlas is None and signature==self.frame_key:return
            self.frame_key=signature
            # Input events always reach Rust. If the GPU is behind, keep just the
            # newest complete scene and the last outstanding glyph atlas.
            self.pending_frame=(data,t,light,px,py,eco,raw)
            if not self.painting:self.submit_frame()
        except Exception as exc:
            self.fail('Ошибка ядра Axel Keys: '+type(exc).__name__)

    def submit_frame(self):
        data,t,light,px,py,eco,raw=self.pending_frame
        self.pending_frame=None;self.painting=True
        task=self.paint_pool.submit(self.renderer.draw,data,self.waiting_atlas,t,light,px,py,eco,raw)
        self.waiting_atlas=None
        task.add_done_callback(lambda job:GLib.idle_add(self.painted,job,priority=GLib.PRIORITY_HIGH_IDLE))

    def painted(self,job):
        self.painting=False
        if self.dead:return False
        try:
            self.surface=job.result()
            self.area.queue_draw()
            if self.pending_frame is not None:self.submit_frame()
        except Exception as exc:self.fail('Ошибка отрисовки: '+type(exc).__name__)
        return False

    def background_idle(self):
        return not (self.held or self.is_active() or time.monotonic()<self.active)

    def animating(self):
        raw=self.audio.raw
        moving_bg=not raw[407] and not self.lightened and not raw[14] and raw[22]==0
        return self.held or time.monotonic()<self.active or self.is_active() and (self.training or moving_bg)

    def focus_changed(self,*args):
        if not self.dead and not getattr(self,'pasting',False):
            try:self.screen.notify(-1004,self.is_maximized(),self.lightened,self.is_active())
            except OSError:self.fail('Ошибка связи с окном Axel Keys.')
        if self.is_active():self.schedule(1)

    def schedule(self,ms):
        if self.dead:return
        if self.clock_id:return
        if ms<=30 and self.get_mapped():
            if self.timer:GLib.source_remove(self.timer);self.timer=0
            self.clock_id=self.area.add_tick_callback(self.vsync)
            return
        due=time.monotonic()+ms/1000
        if self.timer:
            if self.next_tick<=due:return
            GLib.source_remove(self.timer)
        self.next_tick=due;self.timer=GLib.timeout_add(ms,self.tick)

    def vsync(self,widget,clock):
        if self.dead:return False
        if self.get_mapped() and not self.get_window().get_state() & Gdk.WindowState.ICONIFIED:
            now=clock.get_frame_time()
            # Avoid submitting at 144+ Hz on high-refresh monitors.
            if now-self.last_clock<(31000 if self.renderer else 15000):return True
            self.last_clock=now
            if not self.painting:self.refresh(self.x,self.y,self.held,0,0)
            if self.animating():return True
        self.clock_id=0;self.schedule(300)
        return False

    def tick(self):
        self.timer=0
        if self.dead:return False
        if not self.get_mapped() or self.get_window().get_state() & Gdk.WindowState.ICONIFIED:
            self.schedule(400)
        else:
            self.refresh(self.x,self.y,self.held,0,0)
            self.schedule(30 if self.animating() else 300)
        return False

    def draw(self,area,ctx):
        if self.surface:
            self.scale=min(area.get_allocated_width()/1080,area.get_allocated_height()/740)
            self.left=(area.get_allocated_width()-1080*self.scale)/2
            self.top=(area.get_allocated_height()-740*self.scale)/2
            ctx.set_source_rgb(.05,.05,.05);ctx.paint();ctx.translate(self.left,self.top);ctx.scale(self.scale,self.scale)
            ctx.set_source_surface(self.surface,0,0);ctx.paint()
        else:
            ctx.set_source_rgb(.05,.05,.05);ctx.paint()
        return True

    def position(self,event):
        self.x=int((event.x-getattr(self,'left',0))/self.scale)
        self.y=int((event.y-getattr(self,'top',0))/self.scale)
        self.active=time.monotonic()+.35
        self.schedule(30)

    def scroll(self,widget,event):
        self.position(event);self.demo=False;self.text=''
        if event.direction==Gdk.ScrollDirection.SMOOTH:self.delta-=event.delta_y
        else:self.delta+=1 if event.direction==Gdk.ScrollDirection.UP else -1
        step=int(self.delta);self.delta-=step
        if step:self.refresh(self.x,self.y,0,max(-8,min(8,step)),0)
        return True

    def motion(self,widget,event):
        self.position(event)
        return True

    def clipboard_text(self):
        self.screen.paste=None;self.pasting=True
        try:return Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).wait_for_text()
        finally:self.pasting=False

    def button(self,widget,event):
        if event.button!=1 or event.type!=Gdk.EventType.BUTTON_PRESS:return True
        self.area.grab_focus();self.position(event);x,y=self.x,self.y
        if y<42:
            if x>=1030:self.close()
            elif x>=987:
                if self.is_maximized():self.unmaximize()
                else:self.maximize()
            elif x>=942:self.iconify()
            else:self.begin_move_drag(1,int(event.x_root),int(event.y_root),event.time)
            return True
        if 24<=x<=226 and 140<=y<=492:self.training=183<=y<227
        self.demo=False;self.text='';self.label()
        self.screen.paste=None
        if self.training and self.screen.state[0][185]==8 and 281<=x<=495 and 252<=y<=288:
            self.screen.paste=self.clipboard_text
        self.refresh(x,y,0,0,0,present=False)
        self.held=1
        self.refresh(self.x,self.y,1,0,0)
        return True

    def release(self,widget,event):
        if not self.held:return True
        self.position(event);self.held=0
        self.refresh(self.x,self.y,0,0,0)
        self.demo=self.screen.practice
        self.screen.paste=None
        return True

    def release_key(self,widget,event):
        return True

    def window_key(self,widget,event):
        modifiers=event.state & Gtk.accelerator_get_default_mod_mask()
        if event.keyval==Gdk.KEY_F4 and modifiers==Gdk.ModifierType.MOD1_MASK:
            return self.close()
        return False

    def pause(self):
        if not self.dead:self.refresh(self.x,self.y,0,0,-1002)

    def key(self,widget,event):
        if event.state & Gtk.accelerator_get_default_mod_mask()==Gdk.ModifierType.CONTROL_MASK:
            if event.keyval in (Gdk.KEY_f,Gdk.KEY_Cyrillic_a):self.refresh(self.x,self.y,0,0,6);return True
            if event.keyval in (Gdk.KEY_v,Gdk.KEY_Cyrillic_em):
                self.screen.paste=self.clipboard_text;self.refresh(self.x,self.y,0,0,22);self.screen.paste=None;return True
        combo=shortcut(event.keyval,int(event.state))
        if combo:
            if self.screen.capturing:
                self.refresh(self.x,self.y,0,0,-4096-256*combo[1]-combo[0]);return True
            if self.channel.hotkey==combo:self.pause();return True
        if event.state&(Gdk.ModifierType.CONTROL_MASK|Gdk.ModifierType.MOD1_MASK|Gdk.ModifierType.SUPER_MASK):return False
        name=Gdk.keyval_name(event.keyval) or ''
        code=Gdk.keyval_to_unicode(event.keyval)
        if name in ('Tab','Return','KP_Enter','Escape','BackSpace'):key=VK[name]
        elif code and 32<=code<65536 and code!=127:
            key=code
        else:
            key=-VK.get(name,0)
            if not key and name.startswith('F') and name[1:].isdigit():
                key=-(111+int(name[1:]))
        if key:
            self.active=time.monotonic()+.4
            self.schedule(30)
            if key>0:self.play(key in (13,32))
            if self.demo and self.home:self.example(key)
            else:self.refresh(self.x,self.y,0,0,key)
        return True

    def example(self,key):
        def write(c):self.refresh(self.x,self.y,0,0,ord(c),present=False)
        o=self.channel.options;self.label()
        match=WORD.search(self.text)
        if match and (key==32 or key==9 or key==13 and o['fix_on_enter']):
            word=match[1];left=self.text[:-len(word)]
            ctx=CONTEXT.search(left);ctx=ctx[0] if ctx else ''
            edit=self.channel.ask(ctx,word,start=ctx==left,explicit=key==9) if not o['confirm'] or key==9 else None
            old,result=(edit[:2] if edit else (word,None))
            if key==9 and not result and o['suggest']:
                suffix=self.channel.ask(ctx,word,True)
                if suffix:result=word+suffix
            if result and len(result)<=80:
                for c in old:write('\b')
                for c in result:write(c)
                self.text=self.text[:-len(old)]+result
                if edit and edit[2] and self.rules.switch_layout and not self.local_only and self.is_active():
                    from layout import groups
                    try:
                        if not Axel.x11:Axel.x11=self.desk or display.Display()
                        groups.change(Axel.x11,edit[2])
                    except Exception:pass
                self.count(key==9 and result.startswith(word),len(result)-len(old))
                if key==9:key=32
        self.refresh(self.x,self.y,0,0,key)
        if key==8:self.text=self.text[:-1]
        elif key>=32:self.text=(self.text+chr(key))[-160:]
        else:self.text=''
        match=WORD.search(self.text)
        if match and o['suggest']:
            word=match[1];ctx=CONTEXT.search(self.text[:-len(word)])
            suffix=self.channel.ask(ctx[0] if ctx else '',word,True)
            if suffix:self.status.set_text('Tab → '+word+suffix)

    def fail(self,text):
        if self.dead:return
        self.dead=True;self.error=text
        GLib.idle_add(self.finish)

    def close(self,*unused):
        if not self.dead:
            self.dead=True;self.finish()
        return True

    def finish(self):
        updates.started()
        self.stop_composer()
        if self.timer:GLib.source_remove(self.timer);self.timer=0
        if self.clock_id:self.area.remove_tick_callback(self.clock_id);self.clock_id=0
        self.pending_frame=None;self.paint_pool.shutdown(wait=False,cancel_futures=True)
        self.tray_visible(False)
        try:self.flush()
        except (OSError,EOFError):pass
        self.hide();self.audio.stop();self.channel.stop();self.screen.close()
        if not self.busy:
            if self.session:self.session.disconnect(self.detached)
            else:Gtk.main_quit()
        return False

def main():
    os.umask(0o077)
    resource.setrlimit(resource.RLIMIT_CORE,(0,0))
    app=Gio.Application(application_id='local.AxelKeys.Desktop174')
    try:
        app.register(None)
        if app.get_is_remote():app.activate();return 0
    except GLib.Error:app=None
    CONFIG.parent.mkdir(mode=0o700,parents=True,exist_ok=True)
    lock=CONFIG.with_name('desktop.lock').open('a')
    try:fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
    except BlockingIOError:return 0
    try:
        win=AxelWindow()
        if '--autostart' in sys.argv[1:]:win.iconify()
        win.show_all();win.area.grab_focus()
        if app:app.connect('activate',win.restore)
        for sig in (signal.SIGTERM,signal.SIGINT):GLib.unix_signal_add(GLib.PRIORITY_DEFAULT,sig,win.close)
        Gtk.main();error=getattr(win,'error',None)
    except Exception as exc:error='Не удалось открыть Axel Keys: '+type(exc).__name__
    if error:
        dialog=Gtk.MessageDialog(message_type=Gtk.MessageType.ERROR,buttons=Gtk.ButtonsType.CLOSE,text=error)
        dialog.run();dialog.destroy();return 1
    if win.again is not None:
        if app:app.quit()
        lock.close();launcher=str(LAUNCHER)
        os.execv('/usr/bin/python3',['/usr/bin/python3','-I','-B',launcher,*win.again])
    return 0

if __name__=='__main__':raise SystemExit(main())
