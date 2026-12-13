"""The Desktop's version, read from its executable without starting it.

Until the Antigravity port this module held the Codex Compatibility Registry's local checks - Codex's schema, its
App Server's methods and which `codex.exe` was in force. They left the standard edition with Codex (the advanced
edition keeps its own copy); what is left is the one fact the Desktop view reports of the app.
"""
from __future__ import annotations

import ctypes
from ctypes import wintypes
import os
from pathlib import Path


def desktop_version() -> str | None:
    """Read the measured Desktop executable's Windows file version without launching it."""
    local = os.environ.get("LOCALAPPDATA")
    if not local or not Path(local).is_absolute():
        return None
    path = Path(local) / "Programs" / "Antigravity" / "Antigravity.exe"
    try:
        if not path.is_file():
            return None
        return _file_version(path)
    except (AttributeError, OSError, ValueError):
        return None


def _file_version(path: Path) -> str | None:
    # The adjacent 'version' file names a different component (Check 3). Windows reports
    # the Desktop's own FileVersion from the executable's fixed version resource.
    version = ctypes.WinDLL("version")
    size_of = version.GetFileVersionInfoSizeW
    size_of.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.DWORD)]
    size_of.restype = wintypes.DWORD
    size = size_of(str(path), None)
    if not 0 < size <= 1024 * 1024:
        return None
    read = version.GetFileVersionInfoW
    read.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p]
    read.restype = wintypes.BOOL
    buffer = ctypes.create_string_buffer(size)
    if not read(str(path), 0, size, buffer):
        return None
    query = version.VerQueryValueW
    query.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR, ctypes.POINTER(ctypes.c_void_p),
                      ctypes.POINTER(wintypes.UINT)]
    query.restype = wintypes.BOOL
    fixed, length = ctypes.c_void_p(), wintypes.UINT()
    if not query(buffer, "\\", ctypes.byref(fixed), ctypes.byref(length)) or not fixed or length.value < 52:
        return None
    signature, _, high, low = (wintypes.DWORD * 4).from_address(fixed.value)
    if signature != 0xFEEF04BD or not (high or low):
        return None
    numbers = (high >> 16, high & 0xffff, low >> 16, low & 0xffff)
    return ".".join(map(str, numbers if numbers[-1] else numbers[:3]))
