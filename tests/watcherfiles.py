"""The files an installation's watcher needs (install.ps1 Get-MissingWatcherFile), as small stand-ins.

A test that lifts a part of the installer or the bootstrap gives its folder these, so the check for a missing one passes.
"""
from __future__ import annotations

from pathlib import Path

RUNTIME = {"python.exe": b"not a real interpreter", "pythonw.exe": b"watcher", "python3.dll": b"dll",
           "python314._pth": b"python314.zip\n.\n", "python314.dll": b"dll", "python314.zip": b"zip",
           "vcruntime140.dll": b"dll", "vcruntime140_1.dll": b"dll", "sqlite3.dll": b"dll"}
SCRIPTS = {"watcher_launcher.py": b"# synthetic\n", "plugin_setup.py": b"# synthetic\n"}


def put(root: Path) -> None:
    """Each of them under `root`, where the test has not put its own."""
    for folder, files in ((root / "runtime", RUNTIME), (root / "app" / "scripts", SCRIPTS)):
        folder.mkdir(parents=True, exist_ok=True)
        for name, content in files.items():
            if not (folder / name).exists():
                (folder / name).write_bytes(content)
