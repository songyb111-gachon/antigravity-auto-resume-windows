"""One save of the settings at a time, over every process of this product.

The Dashboard, the tray, the panel in the chat and the command line each read the settings file, change it and write it
back whole. Two of them at the same moment both read the old file, and the later one wrote the earlier one's change away.
While a save runs, `<settings file>.lock` stands beside the file, opened for nobody else, and Windows deletes it when the
handle closes - also when the process that held it ends. Nothing is written into it.
"""
from __future__ import annotations

from contextlib import contextmanager
import ctypes
from ctypes import wintypes
import os
import stat
import threading
import time

from .domain.longpath import extended

# How long a save waits for another one, in seconds, and for a lock file Windows refuses to open at all.
WAIT, DENIED_WAIT = 5.0, 0.5
_IN_USE, _DENIED = 32, 5
_GENERIC_WRITE, _DELETE, _OPEN_ALWAYS, _DELETE_ON_CLOSE = 0x4000_0000, 0x0001_0000, 4, 0x0400_0000
_INVALID_HANDLE = wintypes.HANDLE(-1).value
_mine = threading.local()


def _kernel32():
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD,
                              wintypes.DWORD, wintypes.HANDLE]
    k.CreateFileW.restype = wintypes.HANDLE
    k.CloseHandle.argtypes, k.CloseHandle.restype = [wintypes.HANDLE], wintypes.BOOL
    return k


def _writable(lock) -> None:
    """A read-only mark that something put on a lock file left behind is taken off: it would refuse every save."""
    try:
        mode = os.lstat(lock).st_mode
        if stat.S_ISREG(mode) and not mode & stat.S_IWRITE:
            os.chmod(lock, mode | stat.S_IWRITE)
    except OSError:
        pass


@contextmanager
def held(path, *, wait=None):
    """The save lock of the settings file `path`: True while it is held, False where another save kept it for `wait` (WAIT).
    Taken again by the thread that has it, it is had already. Where no lock file can be made at all - no such folder
    yet, a folder this account may not write to - there is nothing to wait for: the save itself says what is wrong."""
    wait = WAIT if wait is None else wait
    key = os.path.normcase(os.path.abspath(os.fspath(path)))
    mine = _mine.__dict__.setdefault("paths", set())
    if key in mine or os.name != "nt":
        yield True
        return
    k, lock, since = _kernel32(), extended(key + ".lock"), time.monotonic()
    while True:
        handle = k.CreateFileW(lock, _GENERIC_WRITE | _DELETE, 0, None, _OPEN_ALWAYS, _DELETE_ON_CLOSE, None)
        if handle and handle != _INVALID_HANDLE:
            break
        code, waited = ctypes.get_last_error(), time.monotonic() - since
        if waited >= {_IN_USE: wait, _DENIED: min(wait, DENIED_WAIT)}.get(code, 0.0):
            yield not os.path.lexists(lock)
            return
        _writable(lock)
        time.sleep(0.005)
    mine.add(key)
    try:
        yield True
    finally:
        mine.discard(key)
        k.CloseHandle(handle)
