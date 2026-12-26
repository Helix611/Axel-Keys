"""Can a library planted next to a program get into it? The program is copied into an empty folder
and every library it takes from System32 (but the ones Windows never looks for elsewhere) is put
next to it: harmless copies of Windows' own files under their own names. Nothing may be loaded from
that folder. The loads are read as a debugger sees them; nothing else is done to the process.
Usage: python train/check_dlls.py program.exe [--window] [-- arguments of the program]
With --window the program is left to open its window on a desktop nobody sees, and ended after a
few seconds. LOCALAPPDATA, APPDATA and AXELKEYS_DATA of the child are a scratch folder of its own.
"""
import ctypes as C
from ctypes import wintypes as W
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import winreg

kernel32 = C.WinDLL("kernel32", use_last_error=True)
user32 = C.WinDLL("user32", use_last_error=True)


class StartupInfo(C.Structure):
    _fields_ = [("cb", W.DWORD), ("reserved", W.LPWSTR), ("desktop", W.LPWSTR), ("title", W.LPWSTR),
                ("rest", W.DWORD * 8), ("show", W.WORD), ("cbReserved2", W.WORD), ("lpReserved2", C.c_void_p),
                ("std", W.HANDLE * 3)]


class ProcessInfo(C.Structure):
    _fields_ = [("process", W.HANDLE), ("thread", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]


class DebugEvent(C.Structure):
    _fields_ = [("code", W.DWORD), ("pid", W.DWORD), ("tid", W.DWORD), ("info", C.c_uint64 * 22)]


kernel32.WaitForDebugEventEx.argtypes = [C.POINTER(DebugEvent), W.DWORD]
kernel32.GetFinalPathNameByHandleW.argtypes = [W.HANDLE, W.LPWSTR, W.DWORD, W.DWORD]
kernel32.CloseHandle.argtypes = [W.HANDLE]
kernel32.TerminateProcess.argtypes = [W.HANDLE, W.UINT]


def known():
    """Names Windows takes from System32 whatever lies next to a program."""
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\KnownDLLs") as k:
        names = {str(winreg.EnumValue(k, i)[1]).lower() for i in range(winreg.QueryInfoKey(k)[1])}
    return names | {"ntdll.dll", "kernelbase.dll"}


def loaded(exe, args, env, window):
    """The libraries one run loads, and its exit code (None when it had to be ended)."""
    start = StartupInfo(cb=C.sizeof(StartupInfo))
    desktop = None
    if window:
        name = f"axelkeys-check-{os.getpid()}"
        user32.CreateDesktopW.restype = W.HANDLE
        desktop = user32.CreateDesktopW(name, None, None, 0, 0x10000000, None)
        assert desktop, C.WinError(C.get_last_error())
        start.desktop = name
    info = ProcessInfo()
    line = C.create_unicode_buffer(subprocess.list2cmdline([str(exe), *args]))
    block = C.create_unicode_buffer("".join(f"{k}={v}\0" for k, v in sorted(env.items())) + "\0")
    # DEBUG_ONLY_THIS_PROCESS and a Unicode environment.
    made = kernel32.CreateProcessW(str(exe), line, None, None, False, 0x2 | 0x400, block, str(exe.parent),
                                   C.byref(start), C.byref(info))
    assert made, C.WinError(C.get_last_error())
    files, code, ended, first = [], None, False, True
    until = time.monotonic() + (8 if window else 90)
    event = DebugEvent()
    while True:
        if not ended and time.monotonic() > until:
            kernel32.TerminateProcess(info.process, 1)
            ended = True
        if not kernel32.WaitForDebugEventEx(C.byref(event), 200):
            continue
        how = 0x00010002  # DBG_CONTINUE
        if event.code in (3, 6) and event.info[0]:  # process or library loaded: a handle of its file
            if event.code == 6:
                path = C.create_unicode_buffer(1024)
                kernel32.GetFinalPathNameByHandleW(event.info[0], path, 1024, 0)
                files.append(Path(path.value.removeprefix("\\\\?\\")))
            kernel32.CloseHandle(event.info[0])
        elif event.code == 1:  # an exception: only the loader's first breakpoint is ours
            if not (first and event.info[0] & 0xffffffff == 0x80000003):
                how = 0x80010001  # DBG_EXCEPTION_NOT_HANDLED
            first = False
        elif event.code == 5:
            code = None if ended else event.info[0] & 0xffffffff
        kernel32.ContinueDebugEvent(event.pid, event.tid, how)
        if event.code == 5:
            break
    kernel32.CloseHandle(info.thread)
    kernel32.CloseHandle(info.process)
    if desktop:
        user32.CloseDesktop(W.HANDLE(desktop))
    return files, code


def check(program, args=(), window=False):
    """The names that can be planted next to `program`; empty when none can."""
    # No message boxes of Windows about a program that does not start: the children inherit this.
    kernel32.SetErrorMode(0x8003)
    system = Path(os.environ["SystemRoot"]) / "System32"
    root = Path(tempfile.mkdtemp(prefix="dlls ", dir=Path("target").resolve()))
    try:
        home = root / "home"
        env = dict(os.environ, LOCALAPPDATA=str(home / "Local"), APPDATA=str(home / "Roaming"),
                   AXELKEYS_DATA=str(home / "Roaming" / "Axel Keys"))
        def fresh(name):
            folder = root / name
            folder.mkdir()
            return Path(shutil.copy(program, folder))
        clean, code = loaded(fresh("alone"), list(args), env, window)
        # Every library of System32 the program or Windows took by name, and the usual suspects.
        names = {f.name.lower() for f in clean if f.parent.name.lower() == "system32"}
        names |= {"version.dll", "vcruntime140.dll", "dwmapi.dll", "bcrypt.dll", "uxtheme.dll", "cryptbase.dll",
                  "propsys.dll", "profapi.dll", "textshaping.dll", "dxgi.dll", "d3d12.dll", "d3dcompiler_47.dll",
                  "winhttp.dll", "cabinet.dll"}
        planted = fresh("planted")
        for name in names - known():
            if (system / name).is_file():
                shutil.copy(system / name, planted.parent / name)
        files, after = loaded(planted, list(args), env, window)
        taken = sorted({f.name.lower() for f in files if f.parent.name.lower() == "planted"})
        print(f"{Path(program).name}{' (window)' if window else ''}: {len(clean)} libraries, "
              f"{len(list(planted.parent.glob('*.dll')))} planted, exit {code}/{after}, loaded from beside: {taken or 'none'}")
        return taken
    finally:
        # Windows lets go of the files of an ended process a moment later.
        for _ in range(50):
            shutil.rmtree(root, ignore_errors=True)
            if not root.exists():
                break
            time.sleep(0.1)


if __name__ == "__main__":
    args = sys.argv[1:]
    own = args[args.index("--") + 1:] if "--" in args else []
    args = args[:args.index("--")] if "--" in args else args
    window = "--window" in args
    program = Path(next(a for a in args if a != "--window")).resolve(strict=True)
    sys.exit(bool(check(program, own, window)))
