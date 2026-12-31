"""Run with python -B run.py [module[.Class[.test]] ...] from this worktree."""
import importlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[4]
PRODUCT = HERE.parents[1] / "assets/panel"
PUBLISHED = ROOT / "src/antigravity_auto_resume/mcp/assets"
NODE = "C:/Program Files/nodejs/node.exe"
HOME = ROOT / "scratch/panel-home"
ORIGINAL_READ = Path.read_text
ORIGINAL_POPEN = subprocess.Popen


def asset_text(path, *args, **kwargs):
    # Redirect both panel._asset at import and tests reading a file directly.
    if path.parent != PUBLISHED or path.name not in ("panel.js", "panel.css"):
        return ORIGINAL_READ(path, *args, **kwargs)
    text = ORIGINAL_READ(PRODUCT / path.name, *args, **kwargs)
    # panel_names::own, with PANEL_GLOBAL from rust/product/names.rs.
    return text.replace("__CODEX_AUTO_RESUME", "__ANTIGRAVITY_AUTO_RESUME")


def child(command, *args, **kwargs):
    if command == ["git", "-C", str(ROOT), "ls-files", "-z", "--", "src"]:
        command = ["git", "--no-optional-locks", *command[1:]]
    elif command[0] != NODE or command[1] not in ("-", "-e"):
        raise AssertionError("unexpected subprocess")
    kwargs["creationflags"] = subprocess.CREATE_NO_WINDOW
    return ORIGINAL_POPEN(command, *args, **kwargs)


# This page also says why its own question was refused (v0.6.29's rule), which the published page does not. test_join
# holds the same three cases with that answer.
REPLACED = ("test_mcp_app_host.HandshakeTests."
            "test_an_app_that_never_answers_or_refuses_leaves_a_page_that_says_so")


def without(suite):
    kept = [without(each) if isinstance(each, unittest.TestSuite) else each for each in suite
            if isinstance(each, unittest.TestSuite) or each.id() != REPLACED]
    return unittest.TestSuite(kept)


def main():
    os.chdir(ROOT)
    HOME.mkdir(parents=True, exist_ok=True)
    for key in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "CODEX_HOME",
                "ProgramFiles", "ProgramFiles(x86)"):
        os.environ[key] = str(HOME)
    sys.path[:0] = [str(ROOT / name) for name in ("src", "advanced/src", "tests")]
    modules = ["test_mcp_app_host", "test_mcp_sidepanel"]
    for pattern in ("test_mcpui_*.py", "test_panel_*.py"):
        modules.extend(sorted(path.stem for path in (ROOT / "tests").glob(pattern)))
    modules.append("test_join")
    # No Edge discovery, no PATH search for Node, no children except Node and srcscan's source listing.
    with patch.object(Path, "read_text", asset_text), patch.object(subprocess, "Popen", child), \
            patch.object(shutil, "which", lambda name: NODE if name == "node" else None):
        panel = importlib.import_module("antigravity_auto_resume.mcp.panel")
        if panel._SCRIPT != asset_text(PUBLISHED / "panel.js", encoding="utf8"):
            raise RuntimeError("panel imported before redirection")
        suite = without(unittest.defaultTestLoader.loadTestsFromNames(sys.argv[1:] or modules))
        result = unittest.TextTestRunner().run(suite)
        return int(not result.wasSuccessful())


if __name__ == "__main__":
    sys.exit(main())
