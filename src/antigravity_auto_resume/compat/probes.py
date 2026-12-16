"""The Desktop's executable and its version, found and read without starting it.

Until the Antigravity port this module held the Codex Compatibility Registry's local checks - Codex's schema, its
App Server's methods and which `codex.exe` was in force. They left the standard edition with Codex (the advanced
edition keeps its own copy); what is left is the one fact the Desktop view reports of the app, which the Desktop
compatibility verdict reads too (compat/desktopdata.py).

**Which executable** (find_desktop; the maintainer, 2026-12-14, as v0.6.26 found the Codex engine the app ran
wherever it was installed, and the one the app ran where several passed): the Antigravity.exe the running Desktop app runs,
where exactly one signed by Google is running; otherwise the one in the default folder
(%LOCALAPPDATA%\\Programs\\Antigravity), where it is there and signed; otherwise none, and the version is unknown - so
the verdict is UNKNOWN and nothing is sent (engine_unknown). Ambiguity fails closed, as v0.6.26's did: two different
signed executables running is not a choice this makes. The running processes are only asked their image path
(win/kernel.images_named); nothing is started, and nothing is done to them.
"""
from __future__ import annotations

import ctypes
from ctypes import wintypes
import os
from pathlib import Path
from typing import NamedTuple

# Where the executable a reading names came from: the running Desktop app, the default folder, or nowhere.
RUNNING, DEFAULT_FOLDER, NONE = "running", "default_folder", "none"
SOURCES = (RUNNING, DEFAULT_FOLDER, NONE)
DESKTOP_IMAGE = "Antigravity.exe"
# The signature checks remembered for the files as they are now (path, size, time); a few, as few files are seen.
_SIGNED_KEPT = 8
_signed_seen: dict = {}


class DesktopFound(NamedTuple):
    """The Desktop executable chosen, or None, and where it came from (one of SOURCES)."""
    path: Path | None
    source: str


def default_executable() -> Path | None:
    """Where the Desktop's installer puts its executable (Check 3), or None with no absolute LOCALAPPDATA. Not looked
    at here."""
    local = os.environ.get("LOCALAPPDATA")
    if not local or not Path(local).is_absolute():
        return None
    return Path(local) / "Programs" / "Antigravity" / DESKTOP_IMAGE


def running_desktops() -> list:
    """The image path of every Antigravity.exe process this account may open for limited query (one per process)."""
    from ..win import kernel
    return kernel.images_named(DESKTOP_IMAGE)


def signed_desktop(path) -> bool:
    """Whether the file at `path` is the Desktop's, signed by Google (antigravity/binary.py), remembered while the file
    stays as it is - the gate asks every tick, and Windows' signature check reads the whole file."""
    from ..antigravity.binary import verify_desktop_binary
    target = Path(path)
    try:
        status = target.stat()
    except (OSError, ValueError):
        return False
    key = (os.path.normcase(str(target)), status.st_size, status.st_mtime_ns)
    if key not in _signed_seen:
        if len(_signed_seen) >= _SIGNED_KEPT:
            _signed_seen.clear()
        _signed_seen[key] = bool(verify_desktop_binary(target)[0])
    return _signed_seen[key]


def _passes(signed, path) -> bool:
    try:
        return bool(signed(path))
    except Exception:
        return False


def find_desktop(*, running=None, signed=None, default=None) -> DesktopFound:
    """The Desktop executable whose version the verdict reads (see the module's note). `running`, `signed` and
    `default` stand in for the process list, the signature check and the default folder's path."""
    running = running_desktops if running is None else running
    signed = signed_desktop if signed is None else signed
    try:
        images = list(running() or ())
    except Exception:
        images = []
    distinct = {}
    for image in images:
        if image:
            distinct.setdefault(os.path.normcase(str(image)), Path(image))
    chosen = [path for path in distinct.values() if _passes(signed, path)]
    if len(chosen) == 1:
        return DesktopFound(chosen[0], RUNNING)
    folder = default_executable() if default is None else default()
    if folder is not None and _passes(signed, folder):
        return DesktopFound(Path(folder), DEFAULT_FOLDER)
    return DesktopFound(None, NONE)


def desktop_executable() -> Path | None:
    """The Desktop executable chosen now (find_desktop), or None."""
    return find_desktop().path


def desktop_version(found: DesktopFound | None = None) -> str | None:
    """The chosen Desktop executable's Windows file version, read without launching it; None where there is none or it
    cannot be read. `found` is a choice already made (find_desktop); None makes it here."""
    path = (find_desktop() if found is None else found).path
    if path is None:
        return None
    try:
        if not path.is_file():
            return None
        return _file_version(path)
    except (AttributeError, OSError, ValueError):
        return None


def agy_version(*, locate=None) -> str | None:
    """`agy.exe`'s Windows file version, read without launching it; None where absent or unreadable."""
    if locate is None:
        from ..antigravity import quota
        locate = quota.agy_path
    path = locate()
    if path is None:
        return None
    try:
        target = Path(path)
        if not target.is_file():
            return None
        return _file_version(target)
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
