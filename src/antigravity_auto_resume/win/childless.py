"""A program that can start no other program.

`agy` looks for an update of itself when it starts, at most once per 15 minutes: it starts itself again without a
console, and that one starts `agy` once more, to which Windows gives a console of its own - a Windows Terminal window
for about three seconds (measured 2026-12-15). A hidden start (CREATE_NO_WINDOW) covers the program started
and not what it starts in turn, and `agy`'s own AGY_CLI_DISABLE_AUTO_UPDATE did not stop it. A quota reading must open
nothing and change nothing, so `agy` is started suspended, put in a job object that holds one process, and let run: its
attempt to start a child is refused (ERROR_NOT_ENOUGH_QUOTA) and the reading goes on (measured the same day, agy 1.5.31). The console
host Windows makes for it is not counted.
"""
from __future__ import annotations

import ctypes as C
from ctypes import wintypes as W
import os

from ..domain.errors import AdapterError
from .kernel import _ExtendedLimits, _kernel

# CREATE_SUSPENDED: the program's first thread waits until `let_run`.
SUSPENDED = 0x00000004 if os.name == "nt" else 0
JOB_ACTIVE_PROCESS = 0x8
_EXTENDED_LIMITS = 9


def _hold(k, handle) -> bool:
    k.CreateJobObjectW.argtypes = [C.c_void_p, W.LPCWSTR]
    k.CreateJobObjectW.restype = W.HANDLE
    k.SetInformationJobObject.argtypes = [W.HANDLE, C.c_int, C.c_void_p, W.DWORD]
    k.SetInformationJobObject.restype = W.BOOL
    k.AssignProcessToJobObject.argtypes = [W.HANDLE, W.HANDLE]
    k.AssignProcessToJobObject.restype = W.BOOL
    job = k.CreateJobObjectW(None, None)
    if not job:
        return False
    try:
        limits = _ExtendedLimits()
        limits.basic.flags, limits.basic.active_process_limit = JOB_ACTIVE_PROCESS, 1
        return bool(k.SetInformationJobObject(job, _EXTENDED_LIMITS, C.byref(limits), C.sizeof(limits))
                    and k.AssignProcessToJobObject(job, handle))
    finally:
        k.CloseHandle(job)      # the job lives, and limits, as long as the process in it


def let_run(child) -> bool:
    """Let `child`, a Popen started with SUSPENDED, run where it can start no other program; whether it is held so.
    Where Windows refuses the job it runs as any program does: what it was started for matters more than a window.
    Raises AdapterError where it could not be let run at all; the caller ends it."""
    if os.name != "nt":
        return False
    handle = int(child._handle)
    held = _hold(_kernel(), handle)
    resume = C.WinDLL("ntdll").NtResumeProcess
    resume.argtypes, resume.restype = [W.HANDLE], C.c_long
    if resume(handle) != 0:
        raise AdapterError("process_not_resumed")
    return held
