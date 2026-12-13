# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The Codex half of the standard edition's `windows` front, as v0.6.26 had it, for the advanced edition.

The Win32 half stayed in the standard edition (`antigravity_auto_resume.win`), and is re-exported here under the
names the Codex code has always looked it up by.
"""
from __future__ import annotations

from antigravity_auto_resume.domain.errors import AdapterError
from antigravity_auto_resume.win.homelock import HomeLock, INSTALL_LOCK, install_in_progress
from antigravity_auto_resume.win.inventory import resource_users, restart_manager_available
from antigravity_auto_resume.win.kernel import (APPMODEL_ERROR_NO_PACKAGE, CREATE_BREAKAWAY_FROM_JOB,
                                                JOB_BREAKAWAY_OK, JOB_KILL_ON_CLOSE, JOB_SILENT_BREAKAWAY_OK,
                                                NO_WINDOW, process_context, process_identity, running_images)
from antigravity_auto_resume.win.sync import Mutex, StopEvent, WakeEvent, wait_any
from .appserver import PROTOCOL_METHODS, Protocol
from .pairing import app_engines, desktop_pair, inventory, official_engine, package_engines
from .transport import (Backend, FAIL, PASS, REQUIRED_QUEUE_FLAGS, UNAVAILABLE,
                        canonical_uuid, verified_versions)
from .usage import parse_usage

__all__ = ["APPMODEL_ERROR_NO_PACKAGE", "AdapterError", "Backend", "CREATE_BREAKAWAY_FROM_JOB",
           "FAIL", "HomeLock", "INSTALL_LOCK", "JOB_BREAKAWAY_OK", "JOB_KILL_ON_CLOSE",
           "JOB_SILENT_BREAKAWAY_OK", "Mutex", "NO_WINDOW", "PASS", "PROTOCOL_METHODS",
           "Protocol", "REQUIRED_QUEUE_FLAGS", "StopEvent", "UNAVAILABLE", "WakeEvent",
           "app_engines", "canonical_uuid", "desktop_pair",
           "install_in_progress", "inventory", "official_engine", "package_engines", "parse_usage", "process_context",
           "process_identity", "resource_users", "restart_manager_available", "running_images",
           "verified_versions", "wait_any"]
