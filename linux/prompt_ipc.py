"""Single-word spelling for the opt-in OpenCode composer. No terminal input."""
import os, re, socket, struct, stat
from pathlib import Path
from gi.repository import GLib
from layout import groups

WORD=re.compile(r"[A-Za-zА-Яа-яЁёІіЇїЄєҐґ]{2,32}[.,!?…]?")
REPLY=re.compile(r"[A-Za-zА-Яа-яЁёІіЇїЄєҐґ]+(?:[ '’\-][A-Za-zА-Яа-яЁёІіЇїЄєҐґ]+){0,2}[.,!?…]?")

class Composer:
    def __init__(self,window,x11):
        self.window=window;self.x11=x11;self.clients={};self.listener=None
        runtime=Path(os.getenv('XDG_RUNTIME_DIR',''))
        if not runtime.is_absolute():return
        st=runtime.lstat()
        if not stat.S_ISDIR(st.st_mode) or st.st_uid!=os.getuid() or st.st_mode&0o077:return
        path=runtime/'axel-keys-prompt.sock'
        if path.exists():
            st=path.lstat()
            if not stat.S_ISSOCK(st.st_mode) or st.st_uid!=os.getuid():return
            with socket.socket(socket.AF_UNIX) as test:
                test.settimeout(.03)
                try:test.connect(str(path));return
                except ConnectionRefusedError:path.unlink()
        sock=socket.socket(socket.AF_UNIX);sock.setblocking(False)
        try:
            sock.bind(str(path));os.chmod(path,0o600);sock.listen(4)
            self.node=path,path.lstat().st_ino
            self.source=GLib.io_add_watch(sock.fileno(),GLib.PRIORITY_DEFAULT,GLib.IO_IN,self.accept)
            self.listener=sock
        except OSError:sock.close();raise

    def active(self):
        w=self.window
        return (not w.dead and not w.busy and w.session and w.rules.opencode and w.channel.ready
                and w.channel.options.get('auto') and not w.channel.options.get('paused')
                and not w.channel.options.get('confirm'))

    def accept(self,*args):
        try:c,_=self.listener.accept()
        except OSError:return True
        try:
            c.setblocking(False)
            pid,uid,_=struct.unpack('3i',c.getsockopt(socket.SOL_SOCKET,socket.SO_PEERCRED,12))
            if (uid!=os.getuid() or len(self.clients)>=6 or not self.active() or
                Path(os.readlink(f'/proc/{pid}/exe')).name not in ('opencode','opencode-linux-x64','opencode-linux-arm64')):
                c.close();return True
            watch=GLib.io_add_watch(c.fileno(),GLib.PRIORITY_DEFAULT,GLib.IO_IN|GLib.IO_HUP|GLib.IO_ERR,self.read,c)
            timer=GLib.timeout_add(300,self.drop,c,True)
            self.clients[c]=[watch,timer,b'',None]
        except OSError:c.close()
        return True

    def read(self,fd,condition,c):
        state=self.clients[c]
        try:
            data=c.recv(100)
            if data and self.active():
                state[2]+=data
                if len(state[2])<=90:
                    if b'\n' not in state[2]:return True
                    word=state[2].decode('utf-8').removesuffix('\n');state[2]=b''
                    if state[3]:
                        if word=='ok' and self.window.rules.switch_layout:groups.change(self.x11,state[3])
                    elif WORD.fullmatch(word):
                        channel=self.window.channel
                        if word.casefold() not in channel.short:
                            result=channel.ask('',word)
                            if result and result[0]==word and REPLY.fullmatch(result[1]) and len(result[1])<=48:
                                reply=(result[1]+'\n').encode()
                                if c.send(reply)==len(reply) and result[2] in ('us','ru'):
                                    state[3]=result[2];return True
        except (OSError,ValueError):pass
        return self.drop(c,False)

    def drop(self,c,expired):
        state=self.clients.pop(c,None)
        if state:
            GLib.source_remove(state[0 if expired else 1]);c.close()
        return False

    def close(self):
        if not self.listener:return
        GLib.source_remove(self.source);self.listener.close();self.listener=None
        for c in list(self.clients):
            GLib.source_remove(self.clients[c][0]);self.drop(c,False)
        path,ino=self.node
        try:
            if path.lstat().st_ino==ino:path.unlink()
        except OSError:pass
