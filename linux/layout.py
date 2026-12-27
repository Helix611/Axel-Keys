"""Select an existing XKB group. Do not install a map or change XKB options."""
import ctypes as c
from ctypes.util import find_library
from functools import lru_cache

@lru_cache(maxsize=1)
def _xlib():
    lib=c.CDLL(find_library('X11') or 'libX11.so.6')
    for name,restype,args in (
        ('XOpenDisplay',c.c_void_p,[c.c_char_p]), ('XCloseDisplay',c.c_int,[c.c_void_p]),
        ('XkbGetState',c.c_int,[c.c_void_p,c.c_uint,c.c_void_p]),
        ('XkbLockGroup',c.c_int,[c.c_void_p,c.c_uint,c.c_uint])):
        fn=getattr(lib,name);fn.restype=restype;fn.argtypes=args
    return lib

def choose(names,active,lang,preferred):
    if not 0<=active<len(names) or names[active] not in ('us','gb','ru'):return None
    codes=('ru',) if lang=='ru' else ('us','gb')
    if names[active] in codes:return None
    if preferred in range(len(names)) and names[preferred] in codes:return preferred
    return next((i for i,name in enumerate(names) if name in codes),None)

class Groups:
    def __init__(self):
        self.last={}

    def change(self,x,lang=None,*,restore=None):
        if x is None or lang not in (None,'us','ru'):return None
        if hasattr(x,'names'):return x.change(lang,restore=restore)  # wayland.Desk
        try:
            from Xlib import Xatom
            atom=x.intern_atom('_XKB_RULES_NAMES',only_if_exists=True)
            if not atom:return None
            key=x.screen().root.get_property(atom,Xatom.STRING,0,512).value
            parts=key.split(b'\0')
            names=parts[2].decode('ascii').split(',')
            variants=parts[3].decode('ascii').split(',')
            for i,v in enumerate(variants[:len(names)]):
                if any(k in v for k in ('dvorak','colemak','phonetic','workman','dvp','macphonetic','azerty','programmer')):
                    names[i]='unsupported'
            if not 2<=len(names)<=4 or 'ru' not in names or not {'us','gb'}.intersection(names):return None
            lib=_xlib();conn=lib.XOpenDisplay(None)
            if not conn:return None
            try:
                state=(c.c_ubyte*64)()
                if lib.XkbGetState(conn,256,state) or state[0]>=len(names):return None
                src=state[0];current='ru' if names[src]=='ru' else 'us'
                if restore:
                    # Undo must never override an intervening change of keyboard map/group.
                    old,goal,expected=restore
                    if key!=old or src!=expected:return None
                else:
                    lang=lang or ('us' if current=='ru' else 'ru')
                    goal=choose(names,src,lang,self.last.get((key,lang)))
                if goal is None or not lib.XkbLockGroup(conn,256,goal):return None
                if lib.XkbGetState(conn,256,state) or state[0]!=goal:return None
                self.last[(key,current)]=src
                return key,src,goal
            finally:lib.XCloseDisplay(conn)
        except Exception:
            # XKB extension unavailable or X server disappeared: retain text edits.
            return None

groups=Groups()
