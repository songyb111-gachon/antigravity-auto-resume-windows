"""No value can change what PowerShell runs.

v0.5.6 and earlier quoted each value as a PowerShell single-quoted string and doubled any
ASCII apostrophe. PowerShell also accepts U+2018, U+2019, U+201A and U+201B as single
quotes, so a conversation title or project folder containing one of them closed the
string early and the rest of the value ran as PowerShell in the watcher's context. That
was confirmed against the real interpreter before the fix: a title of
`project’; Write-Output INJECTED; ’` printed INJECTED.

The fix passes values as environment variables to a constant script. These tests hold it
to that in two ways: structurally (every script is a constant and contains no value) and
behaviourally (the real Windows PowerShell receives hostile values intact and runs none
of them).
"""
from __future__ import annotations

import ast
import os
import re
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))
_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)        # srcscan lives next to this file

import srcscan  # noqa: E402
from antigravity_auto_resume import notify, pwsh, shortcut  # noqa: E402

# Every character PowerShell treats as a quote or an interpolation start, in payloads
# that would run a command if any of them were interpreted.
HOSTILE = [
    "project\u2019; New-Item -ItemType File -Path $env:CAR_TEST_SENTINEL; \u2019",
    "project\u2018; New-Item -ItemType File -Path $env:CAR_TEST_SENTINEL; \u2018",
    "project\u201a; New-Item -ItemType File -Path $env:CAR_TEST_SENTINEL; \u201a",
    "project\u201b; New-Item -ItemType File -Path $env:CAR_TEST_SENTINEL; \u201b",
    "project'; New-Item -ItemType File -Path $env:CAR_TEST_SENTINEL; '",
    "project\"; New-Item -ItemType File -Path $env:CAR_TEST_SENTINEL; \"",
    "$(New-Item -ItemType File -Path $env:CAR_TEST_SENTINEL)",
    "@(New-Item -ItemType File -Path $env:CAR_TEST_SENTINEL)",
    "`n New-Item -ItemType File -Path $env:CAR_TEST_SENTINEL",
    "Bob\u2019s project",
    "자동 복구 \u2019 🧩",
]

# Writes the received value to a file, byte for byte, and nothing else. Constant.
ECHO = """
$ErrorActionPreference = 'Stop'
[System.IO.File]::WriteAllText($env:ANTIGRAVITY_AUTO_RESUME_ARG_OUT, $env:ANTIGRAVITY_AUTO_RESUME_ARG_VALUE, [System.Text.UTF8Encoding]::new($false))
"""


@unittest.skipUnless(pwsh.executable(), "Windows PowerShell is not available")
class RealInterpreterTests(unittest.TestCase):
    def test_hostile_values_arrive_intact_and_run_nothing(self):
        for value in HOSTILE:
            with self.subTest(value=value), tempfile.TemporaryDirectory() as folder:
                out = Path(folder) / "received.txt"
                sentinel = Path(folder) / "INJECTED"
                with patch.dict(os.environ, {"CAR_TEST_SENTINEL": str(sentinel)}):
                    code = pwsh.run(ECHO, {"OUT": out, "VALUE": value}, timeout=60)
                self.assertEqual(code, 0)
                self.assertFalse(sentinel.exists(), "a value ran as PowerShell")
                self.assertEqual(out.read_text(encoding="utf-8"), value,
                                 "the value did not survive unchanged")

    def test_the_toast_script_loads_a_hostile_title_as_text(self):
        """The real toast script, as far as parsing the document - no toast is raised."""
        probe = notify._SCRIPT.split("$toast =")[0] + (
            "\n[System.IO.File]::WriteAllText($env:ANTIGRAVITY_AUTO_RESUME_ARG_OUT, "
            "$doc.GetXml(), [System.Text.UTF8Encoding]::new($false))\n")
        title = HOSTILE[0]
        with tempfile.TemporaryDirectory() as folder:
            out = Path(folder) / "doc.xml"
            sentinel = Path(folder) / "INJECTED"
            with patch.dict(os.environ, {"CAR_TEST_SENTINEL": str(sentinel)}):
                code = pwsh.run(probe, {"OUT": out, "XML": notify._toast_xml(title, "body"),
                                        "AUMID": "x"}, timeout=60)
            self.assertEqual(code, 0)
            self.assertFalse(sentinel.exists())
            self.assertIn("project\u2019; New-Item", out.read_text(encoding="utf-8"))


class EnvironmentTests(unittest.TestCase):
    def test_values_are_namespaced(self):
        env = pwsh.environment({"XML": "<a/>"})
        self.assertEqual(env[pwsh.PREFIX + "XML"], "<a/>")

    def test_a_stale_argument_from_the_parent_is_not_inherited(self):
        with patch.dict(os.environ, {pwsh.PREFIX + "STALE": "left over"}):
            self.assertNotIn(pwsh.PREFIX + "STALE", pwsh.environment({}))

    def test_values_that_cannot_be_carried_are_refused_not_mangled(self):
        with self.assertRaises(pwsh.PowerShellError):
            pwsh.environment({"X": "a\0b"})
        with self.assertRaises(pwsh.PowerShellError):
            pwsh.environment({"X": "x" * (pwsh.MAX_VALUE + 1)})

    def test_argument_names_are_restricted(self):
        for bad in ("lower", "WITH-DASH", "", "A" * 60, "X;Y"):
            with self.subTest(bad), self.assertRaises(pwsh.PowerShellError):
                pwsh.environment({bad: "v"})


class NoValueInScriptTests(unittest.TestCase):
    """Structural: every PowerShell script this product sends is a constant."""

    def test_the_old_quoting_helpers_are_gone(self):
        for module in (notify, shortcut):
            with self.subTest(module.__name__):
                self.assertFalse(hasattr(module, "_ps_literal"),
                                 "quoting values into script text is the bug this replaced")
        # Nor anywhere else in the package, where a split module could have taken it.
        defined = [srcscan.relative(path) for path, tree in srcscan.package_asts().items()
                   for node in ast.walk(tree)
                   if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)) and node.name == "_ps_literal"]
        self.assertEqual(defined, [], "quoting values into script text is the bug this replaced")

    def test_the_scripts_have_no_format_placeholders(self):
        for name, script in (("notify._SCRIPT", notify._SCRIPT), ("shortcut._MAKER", shortcut._MAKER)):
            with self.subTest(name):
                self.assertNotIn("%(", script)
                self.assertNotIn("{0}", script)

    def test_every_pwsh_run_call_passes_a_module_constant(self):
        """Not an f-string, not a %-format, not a concatenation: a name bound once."""
        calls = []
        # Every tracked module at any depth: a module in a subpackage is still one that could
        # hand PowerShell a script built from a value.
        for path, tree in srcscan.package_asts().items():
            constants = {target.id for node in tree.body if isinstance(node, ast.Assign)
                         for target in node.targets if isinstance(target, ast.Name)}
            for node in ast.walk(tree):
                if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute) \
                        and node.func.attr == "run" and isinstance(node.func.value, ast.Name) \
                        and node.func.value.id == "pwsh":
                    calls.append(srcscan.relative(path))
                    script = node.args[0]
                    with self.subTest(srcscan.relative(path)):
                        self.assertIsInstance(script, ast.Name, "the script must be a named constant")
                        self.assertIn(script.id, constants, "the script must be defined at module level")
        self.assertEqual(sorted(set(calls)), ["antigravity_auto_resume/notify.py", "antigravity_auto_resume/shortcut.py"])

    def test_every_advanced_pwsh_run_call_passes_a_module_constant(self):
        """The advanced edition runs its own WMI creates through `pwsh.run` (start-with-Codex and
        the app-server escape). `srcscan` reads only `src/`, so those callers are not held to the
        same rule there; this holds them here - every `pwsh.run` script in the advanced package is
        a module-level constant, and the callers are exactly the two that make a WMI create."""
        advanced_src = ROOT / "advanced" / "src"
        if not advanced_src.is_dir():
            self.skipTest("the advanced package is not present")
        callers = []
        for path in sorted(advanced_src.rglob("*.py")):
            tree = ast.parse(path.read_text(encoding="utf-8"))
            constants = {target.id for node in tree.body if isinstance(node, ast.Assign)
                         for target in node.targets if isinstance(target, ast.Name)}
            relative = path.relative_to(advanced_src).as_posix()
            for node in ast.walk(tree):
                if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute) \
                        and node.func.attr == "run" and isinstance(node.func.value, ast.Name) \
                        and node.func.value.id == "pwsh":
                    callers.append(relative)
                    with self.subTest(relative):
                        self.assertIsInstance(node.args[0], ast.Name, "the script must be a named constant")
                        self.assertIn(node.args[0].id, constants, "the script must be a module-level constant")
        self.assertEqual(sorted(set(callers)),
                         ["antigravity_auto_resume_advanced/codex/wmi_escape.py",
                          "antigravity_auto_resume_advanced/control/codexstart.py"])

    def test_nothing_builds_an_encoded_powershell_command(self):
        """Issue #65: no script goes to PowerShell as base64 after the encoded-command switch, the shape Avast's
        Behavior Shield blocked (IDP.HELU.PSE96) - not even from pwsh.py, which used to be the one place that did."""
        self.assertEqual(srcscan.holders(re.compile(r"(?i)-EncodedCommand")), set())

    def test_nothing_else_hands_powershell_a_script_for_values(self):
        """One place hands PowerShell a constant script with values beside it; a second would be a second place to
        get it wrong. codex/pairing.py's process inventory was the one other -Command until v0.6.24 final, which reads
        it through one Toolhelp snapshot (win/kernel.py processes_named) and starts no PowerShell for it."""
        self.assertEqual(srcscan.holders('"-Command"'), {"antigravity_auto_resume/pwsh.py"})
        self.assertEqual(pwsh.script_argv("powershell.exe", ECHO),
                         ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", ECHO])

    def test_the_shortcut_values_travel_out_of_band(self):
        with patch.object(pwsh, "executable", return_value="powershell.exe"), \
             patch("subprocess.run", return_value=MagicMock(returncode=0)) as run, \
             patch.object(shortcut, "shortcut_path", return_value=Path(tempfile.gettempdir()) / "car-test.lnk"), \
             patch.object(Path, "is_file", return_value=True):
            shortcut.install("C:\\Users\\O\u2019Brien\\app\\AntigravityAutoResumeSettings.exe", description="d")
        env = run.call_args.kwargs["env"]
        self.assertIn("O\u2019Brien", env[pwsh.PREFIX + "TARGET"])
        argv = run.call_args.args[0]
        self.assertEqual(argv[1:], ["-NoProfile", "-NonInteractive", "-Command", shortcut._MAKER])


if __name__ == "__main__":
    unittest.main()
