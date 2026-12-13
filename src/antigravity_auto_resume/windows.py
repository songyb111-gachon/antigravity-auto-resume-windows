"""Windows adapter: only documented Win32 APIs.

Since v0.6.10-alpha this is a front for the platform under the product (`win/`), and everything it re-exports
reads as it did. Until the Antigravity port it also re-exported the Codex adapters - the Backend, the App Server's
Protocol, the engine pairing and the usage reading - that `codex queue` and Codex's app server needed; those
left the standard edition with Codex, and the advanced edition keeps its own copy (its codex/legacy/windows.py).
"""
from __future__ import annotations

from .domain.errors import AdapterError
from .win.homelock import HomeLock, INSTALL_LOCK, install_in_progress
from .win.inventory import resource_users, restart_manager_available
from .win.kernel import (APPMODEL_ERROR_NO_PACKAGE, CREATE_BREAKAWAY_FROM_JOB,
                         JOB_BREAKAWAY_OK, JOB_KILL_ON_CLOSE, JOB_SILENT_BREAKAWAY_OK,
                         NO_WINDOW, process_context, process_identity, running_images)
from .win.sync import Mutex, StopEvent, WakeEvent, wait_any

__all__ = ["APPMODEL_ERROR_NO_PACKAGE", "AdapterError", "CREATE_BREAKAWAY_FROM_JOB",
           "HomeLock", "INSTALL_LOCK", "JOB_BREAKAWAY_OK", "JOB_KILL_ON_CLOSE",
           "JOB_SILENT_BREAKAWAY_OK", "Mutex", "NO_WINDOW", "StopEvent", "WakeEvent",
           "install_in_progress", "process_context", "process_identity", "resource_users",
           "restart_manager_available", "running_images", "wait_any"]
