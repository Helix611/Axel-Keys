import ctypes
import time
from ctypes import wintypes

U, K = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")
U.GetForegroundWindow.restype = wintypes.HWND
K.GetCurrentProcess.restype = wintypes.HANDLE
U.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
K.SetPriorityClass.argtypes = [wintypes.HANDLE, wintypes.DWORD]
D = ctypes.WinDLL("gdi32").D3DKMTSetProcessSchedulingPriorityClass
D.argtypes = [wintypes.HANDLE, ctypes.c_int]


class Last(ctypes.Structure):
    _fields_ = [("size", wintypes.UINT), ("at", wintypes.DWORD)]


class Polite:
    """Someone is at the computer (keys or mouse in the last 5 minutes, or a full-screen program):
    work in small pieces with pauses. Nobody is there: full speed."""

    def __init__(self, loud):
        self.loud = loud
        self.on = None
        self.at = 0

    def __call__(self):
        if self.loud:
            if self.on is None:
                self.on = False
                K.SetPriorityClass(K.GetCurrentProcess(), 0x4000)
                print("full speed (asked for)", flush=True)
            return False
        if time.time() - self.at > 2:
            self.at = time.time()
            l = Last(8, 0)
            U.GetLastInputInfo(ctypes.byref(l))
            idle = ((K.GetTickCount() & 0xFFFFFFFF) - l.at & 0xFFFFFFFF) / 1000
            w = U.GetForegroundWindow()
            q = wintypes.RECT()
            U.GetWindowRect(w, ctypes.byref(q))
            name = ctypes.create_unicode_buffer(64)
            U.GetClassNameW(wintypes.HWND(w), name, 64)
            full = (
                q.right - q.left >= U.GetSystemMetrics(0)
                and q.bottom - q.top >= U.GetSystemMetrics(1)
                and name.value not in ("Progman", "WorkerW", "")
            )
            now = idle < 300 or full
            if now != self.on:
                self.on = now
                me = K.GetCurrentProcess()
                K.SetPriorityClass(me, 0x40 if now else 0x4000)
                print(
                    "quiet" if now else "full speed",
                    "gpu priority",
                    D(me, 0 if now else 1),
                    flush=True,
                )
        return self.on


def prevent_sleep():
    K.SetThreadExecutionState(0x80000001)  # no sleep while this runs
