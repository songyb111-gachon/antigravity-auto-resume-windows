"""Keep local development environment metadata out of the repository.

Fixtures and documentation examples are written from a developer's machine, and a
machine's own paths and identifiers leak into them very easily: an absolute home
directory pasted into a doc, a conversation UUID copied out of real Codex state, a
process id from a real run. None of that is a credential, and none of it is dangerous
on its own - it is simply someone's environment, published by accident, and it is far
easier to keep out than to remove later.

The rules here are deliberately shape-based rather than a list of known values. A
denylist of real identifiers would have to contain those identifiers, which is exactly
what should not be in the repository; a convention for what a fixture may look like
costs nothing and cannot go stale.

The conventions:

* A home directory in an example is a placeholder - `ExampleUser`, `someone`, `<user>`
  or an environment variable - never a real account name.
* A UUID in a tracked file is obviously synthetic: the project's own fixture family, or
  a repeated-nibble pattern. Real Codex thread ids are UUIDv7 values with a timestamp
  prefix and look nothing like either.
"""
from __future__ import annotations

from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]

# Placeholders an example may use for a home directory.
PLACEHOLDER_HOME = re.compile(
    r"(?:ExampleUser|someone|<user>|<name>|USERNAME|%USERPROFILE%|\$HOME|\$\{HOME\}|example)",
    re.IGNORECASE)
HOME_PATH = re.compile(r"(?:[A-Za-z]:[\\/])?Users[\\/]([^\\/\s\"'`,;:*?<>|)\]]+)")
POSIX_HOME = re.compile(r"/home/([a-z0-9._-]+)/")

# A UUID is acceptable in a tracked file only if it is obviously made up.
UUID = re.compile(r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b")
SYNTHETIC_UUID = re.compile(
    r"^(?:0a1b2c3d-|(?:([0-9a-f])\1{7})-|deadbeef-|12345678-)", re.IGNORECASE)

# Windows' own published constants. These are real GUIDs that identify operating-system
# concepts - the compatibility and DPI-awareness manifest ids, and the property key for
# System.AppUserModel.ID - so they have to appear exactly as Microsoft documents them; and the shell's
# ShellWindows, IServiceProvider, IShellBrowser, IShellView and IDispatch ids the way out of another app's private
# view goes through (gui/HostApp.cs, v0.6.17); and the power plan's sleep subgroup and Allow wake timers setting, as
# powercfg names them, which MWAKE reads (advanced measure.py, v0.6.19).
# Listed by file rather than by value, so a new GUID in one of these still gets a look.
GUID_ALLOWLIST = {"gui/app.manifest",
                  "gui/HostApp.cs",
                  "build/setup/setup.manifest",
                  "src/antigravity_auto_resume/shortcut.py",
                  "build/smoke_archive.py",
                  "src/antigravity_auto_resume/notify.py",
                  "advanced/src/antigravity_auto_resume_advanced/measure.py",
                  # Windows' published power-setting GUIDs (the sleep subgroup and Allow wake timers), read by
                  # wake_for_reset, as measure.py's MWAKE probe reads them.
                  "advanced/src/antigravity_auto_resume_advanced/win/waketimer.py"}

# `.css` and `.js` since v0.6.10-alpha: the settings panel's stylesheet and script were
# 2,173 lines inside `mcpui.py` and are files of their own now. They are still shipped code
# a browser runs, so they are read here like any other - without these two the scans below
# would quietly stop seeing them.
TEXT_SUFFIXES = {".py", ".md", ".txt", ".json", ".ps1", ".cmd", ".cs", ".css", ".js",
                 ".yml", ".yaml", ".toml", ".cfg", ".ini", ".manifest", ".gitattributes",
                 ".gitignore"}


# Answers recorded from the Python program over cases a script makes up (rust/crates/*/golden/*.py). A step's id there is
# worked out from a conversation's made-up id (uuid5), so it cannot look made up itself; the conversation's own ids do.
RECORDED_ANSWERS = re.compile(r"rust/crates/[a-z-]+/tests/golden/[a-z0-9_]+\.json")


def tracked_text_files():
    listing = subprocess.run(["git", "-C", str(ROOT), "ls-files"],
                             capture_output=True, text=True, encoding="utf-8").stdout
    for name in listing.splitlines():
        path = ROOT / name
        if not path.is_file():
            continue
        if path.suffix.lower() in TEXT_SUFFIXES or not path.suffix:
            yield name, path


class RepositoryHygieneTests(unittest.TestCase):
    def setUp(self):
        self.files = list(tracked_text_files())
        self.assertGreater(len(self.files), 20, "the file listing itself looks wrong")

    def read(self, path):
        try:
            return path.read_text(encoding="utf-8")
        except (UnicodeDecodeError, OSError):
            return ""

    def test_no_real_windows_home_directory(self):
        offenders = []
        for name, path in self.files:
            for line_number, line in enumerate(self.read(path).splitlines(), 1):
                for account in HOME_PATH.findall(line):
                    if not PLACEHOLDER_HOME.fullmatch(account):
                        offenders.append("%s:%d names a home directory: %s"
                                         % (name, line_number, account))
        self.assertEqual(offenders, [], "\n".join(offenders))

    def test_no_real_posix_home_directory(self):
        offenders = []
        for name, path in self.files:
            for line_number, line in enumerate(self.read(path).splitlines(), 1):
                for account in POSIX_HOME.findall(line):
                    if not PLACEHOLDER_HOME.fullmatch(account) and account != "secret":
                        offenders.append("%s:%d names a home directory: %s"
                                         % (name, line_number, account))
        self.assertEqual(offenders, [], "\n".join(offenders))

    def test_every_uuid_is_obviously_synthetic(self):
        offenders = []
        for name, path in self.files:
            if name in GUID_ALLOWLIST or RECORDED_ANSWERS.fullmatch(name):
                continue
            for line_number, line in enumerate(self.read(path).splitlines(), 1):
                for value in UUID.findall(line):
                    if not SYNTHETIC_UUID.match(value):
                        offenders.append("%s:%d has a UUID that is not a fixture pattern: %s"
                                         % (name, line_number, value))
        self.assertEqual(offenders, [], "\n".join(offenders))

    def test_no_copied_runtime_state_is_tracked(self):
        listing = subprocess.run(["git", "-C", str(ROOT), "ls-files"],
                                 capture_output=True, text=True, encoding="utf-8").stdout
        for name in listing.splitlines():
            lowered = name.lower()
            self.assertFalse(lowered.endswith((".sqlite", ".sqlite-wal", ".sqlite-shm", ".log")),
                             "runtime state must not be tracked: " + name)
            self.assertNotIn("/config/", "/" + lowered)
            self.assertFalse(lowered.startswith("logs/") and not lowered.endswith(".gitkeep"), name)

    def test_the_fixture_conventions_are_documented(self):
        # A rule nobody can find is a rule that gets broken. CONTRIBUTING has to say it.
        contributing = ROOT / "docs" / "CONTRIBUTING.md"
        self.assertTrue(contributing.is_file(), "docs/CONTRIBUTING.md should document the conventions")
        text = contributing.read_text(encoding="utf-8")
        self.assertIn("ExampleUser", text)
        self.assertIn("0a1b2c3d", text)


class NamedTestFileTests(unittest.TestCase):
    """A comment that sends the reader to a test file that is not there sends them nowhere.

    v0.6.11's demo said "tests/test_demo.py holds all three" of what it promises; the tests were written
    into tests/test_diagnostics_tools.py and the sentence was left pointing at nothing. The product's code
    and its build scripts name their tests often, so every name is held to a file: from the repository's
    root, or - for the advanced package, whose tests live beside it - from advanced/.
    """

    NAMED = re.compile(r"(?<![\w/.])((?:advanced/)?tests/[\w/]+\.py)")
    SOURCES = ("src", "gui", "advanced/src", "advanced/gui", "scripts", "build")
    SUFFIXES = {".py", ".cs", ".js", ".ps1"}

    def test_every_test_file_the_code_names_is_there(self):
        missing, named = [], 0
        for base in self.SOURCES:
            for path in sorted((ROOT / base).rglob("*")):
                if path.suffix not in self.SUFFIXES or "__pycache__" in path.parts or not path.is_file():
                    continue
                for found in self.NAMED.finditer(path.read_text(encoding="utf-8", errors="replace")):
                    named += 1
                    name = found.group(1)
                    if not ((ROOT / name).is_file() or (ROOT / "advanced" / name).is_file()):
                        missing.append("%s names %s" % (path.relative_to(ROOT).as_posix(), name))
        self.assertGreater(named, 50, "the scan found almost no names, so an empty list proves nothing")
        self.assertEqual(missing, [])


class TestFileShapeTests(unittest.TestCase):
    """A test that never runs guards nothing.

    Six files here kept their `unittest.main()` guard in the middle, where an append had
    left it. `unittest discover` imports the module and runs everything regardless, but a
    developer running one file directly got only the classes defined above the guard -
    83 of 592 tests silently absent, including every version-consistency check and every
    test of starting the watcher.
    """

    def test_the_main_guard_is_the_last_thing_in_every_test_file(self):
        # Anchored to the start of a line: the same text appears inside this very test
        # as data, and matching that instead would make the check report itself.
        guard = re.compile(r'^if __name__ == .__main__.:', re.M)
        offenders = []
        for path in sorted(Path(__file__).resolve().parent.glob("test_*.py")):
            text = path.read_text(encoding="utf-8")
            found = guard.search(text)
            if not found:
                continue
            after = text[found.end():].strip()
            if after != "unittest.main()":
                offenders.append("%s: %d more lines follow the guard"
                                 % (path.name, len(after.splitlines()) - 1))
        self.assertEqual(offenders, [],
                         "tests defined below the guard are skipped when the file is run "
                         "directly, and nothing says so")


if __name__ == "__main__":
    unittest.main()
