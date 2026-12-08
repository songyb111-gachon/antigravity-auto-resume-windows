"""Antigravity 2.0 desktop binary discovery and Authenticode verification (measured A-M8 desktop)."""
from __future__ import annotations

import os
from pathlib import Path
from typing import Callable

from ..domain.errors import AdapterError
from ..win import authenticode

EXPECTED_SIGNER = "Google LLC"


def desktop_binary_paths(local_appdata: Path | None = None) -> dict[str, Path]:
    """Return expected desktop executable and language server paths without executing either."""
    if local_appdata is None:
        raw = os.environ.get("LOCALAPPDATA")
        base = Path(raw) if raw else Path.home() / "AppData" / "Local"
    else:
        base = Path(local_appdata)
    install_dir = base / "Programs" / "Antigravity"
    return {
        "desktop": install_dir / "Antigravity.exe",
        "language_server": install_dir / "resources" / "bin" / "language_server.exe",
    }


def verify_desktop_binary(path: Path, verifier: Callable[[Path], str] | None = None) -> tuple[bool, str]:
    """Verify Authenticode signature against EXPECTED_SIGNER without running the binary."""
    target = Path(path)
    if not target.is_file():
        return (False, "missing_binary")
    check = authenticode.signer if verifier is None else verifier
    try:
        actual = check(target)
    except AdapterError as exc:
        return (False, str(exc))
    if actual != EXPECTED_SIGNER:
        return (False, "unexpected_signer")
    return (True, "verified")
