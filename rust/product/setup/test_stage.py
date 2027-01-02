"""Exercise generated setup functions with isolated files, a test program and the page model."""
from contextlib import closing
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import tempfile
import unittest

import stage

HERE = Path(__file__).resolve().parent
SCRATCH = stage.RUST / "target/scratch"


def run(work, *command):
    env = os.environ.copy()
    for name in ("USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP",
                 "CODEX_HOME", "GEMINI_HOME", "ANTIGRAVITY_HOME",
                 "ANTIGRAVITY_AUTO_RESUME_HOME", "ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME"):
        env[name] = str(work)
    result = subprocess.run(command, capture_output=True, env=env, cwd=stage.RUST,
                            creationflags=subprocess.CREATE_NO_WINDOW, timeout=60)
    if result.returncode:
        raise AssertionError(result.stderr.decode(errors="replace") + result.stdout.decode(errors="replace"))


class Profile(unittest.TestCase):
    def setUp(self):
        SCRATCH.mkdir(parents=True, exist_ok=True)
        self.work = Path(tempfile.mkdtemp(dir=SCRATCH))
        for program in stage.PROGRAMS.values():
            (self.work / program).write_bytes(program.encode())

    def test_archive_inputs(self):
        directory, profile = stage.setup_parts.profile(stage.names())
        self.assertEqual(directory, stage.PRODUCT)
        self.assertNotIn("dry_only", profile)
        self.assertEqual(profile["history"], dict(floor="0.1.0", keep_state="0.1.0",
                         watcher_stopped="0.1.0", keep_chosen_python=True, schema=6, advanced_since="0.1.2", advanced_form=10))
        self.assertTrue((directory / profile["adapter"]).read_bytes().isascii())
        self.assertEqual(stage.names()["handover_alias"], "-Force")
        for edition in ("standard", "advanced"):
            advanced = edition == "advanced"
            folder = self.work / edition
            stage.stage(self.work, folder, advanced)
            tree = folder / "archive/payload/app"
            for name, built in {"antigravity-plugin/scripts/on_stop.exe": "on_stop.exe",
                                "antigravity-plugin/sidecars/relay/relay.exe": "relay.exe",
                                "antigravity-plugin/mcp/run_mcp.exe": "mcp.exe"}.items():
                self.assertEqual((tree / name).read_bytes(), built.encode())
            for name in ("hooks.json", "mcp_config.json", "sidecars/relay/sidecar.json"):
                rel = "antigravity-plugin/" + name
                self.assertEqual((tree / rel).read_bytes(), (stage.RUST.parent / rel).read_bytes())
            for name in ("scripts/on_stop.py", "sidecars/relay/run_relay.py"):
                self.assertTrue((tree / "antigravity-plugin" / name).read_bytes().startswith(b"# Compatibility"))
            self.assertEqual((tree / "skills/antigravity-auto-resume-advanced/SKILL.md").exists(), advanced)
            self.assertTrue((tree / "skills/antigravity-auto-resume/SKILL.md").is_file())
            row = json.loads((tree / "antigravity-plugin/plugin.json").read_bytes())
            self.assertEqual(row["displayName"].endswith(" Advanced"), advanced)
            script = (folder / "archive/install/install.ps1").read_text(encoding="utf-8")
            self.assertEqual(script.count("Invoke-ProductAction 'check'"), 2)
            self.assertLess(script.index("    Start-ProductPublication\n"), script.index("    Step 'Setting up the watcher'"))
            self.assertLess(script.index("    Step 'Setting up the watcher'"), script.index("    if ($canRestore) { Complete-Migration"))
            self.assertLess(script.index("Move-Item -LiteralPath $undo.from -Destination $undo.to"),
                            script.index("    Undo-ProductPublication\n"))
            self.assertNotIn("NewGuid", (directory / profile["adapter"]).read_text("utf8"))
            self.assertNotIn("no-codex", script)
            self.assertIn("    Invoke-ProductAction 'remove'\n    Step 'Removing program files'", script)
            self.assertIn("    $null = Invoke-Setup @('doctor')", script)
            self.assertIn("    try { $claim = & $PayloadCore 'setup-answers'", script)
            self.assertIn("app\\bin\\antigravity-auto-resume.exe", script)
            self.assertIn("@($claim)[0] -ceq 'no-antigravity'", script)
            self.assertIn("Fail 'The Antigravity desktop app was not found.'", script)
            self.assertIn("Quota CLI (agy)  : not found*", script)
            self.assertLess(script.index("$agyMissing ="), script.index("if ($agyMissing)"))
            self.assertIn("Without agy, tasks stopped", script)
            self.assertNotIn("Get-CodexCli", script)

    def test_missing_program(self):
        (self.work / "relay.exe").write_bytes(b"")
        with self.assertRaises(ValueError):
            stage.stage(self.work, self.work / "bad")

    def scripts(self, test):
        folder = self.work / test
        stage.stage(self.work, folder)
        exe = self.work / "stand in.exe"
        run(self.work, "rustc", "--edition", "2024", HERE / "tests/core.rs", "-o", exe)
        run(self.work, "powershell.exe", "-NoProfile", "-NonInteractive", "-ExecutionPolicy",
            "Bypass", "-File", HERE / f"tests/{test}.ps1", exe, folder / "archive/install/install.ps1",
            folder / "archive/payload/app/scripts/bootstrap.ps1")

    def test_state_and_repair(self):
        for name, version, mark in (("base", 6, 0), ("marked", 7, 0x43410706),
                                    ("future", 8, 0x43410806), ("unmarked", 7, 0),
                                    ("wrong", 7, 0x43410705), ("damaged", 6, 0)):
            path = self.work / name / "config/state.sqlite"
            path.parent.mkdir(parents=True)
            with closing(sqlite3.connect(path)) as db:
                db.execute("CREATE TABLE sample(id INTEGER)")
                db.execute(f"PRAGMA user_version={version}")
                db.execute(f"PRAGMA application_id={mark}")
            if name == "damaged":
                path.write_bytes(b"?" + path.read_bytes()[1:])
        empty = self.work / "empty/config/state.sqlite"
        empty.parent.mkdir(parents=True)
        empty.touch()
        self.scripts("repair")

    def test_installed_repair(self):
        from test_repair_entry import InstalledRepair
        InstalledRepair('test_repair_entry').test_repair_entry()

    def test_window(self):
        from harness import probe
        self.scripts("lines")
        window = (stage.RUST.parent / "gui/InstallerWindow.cs").read_text("utf8")
        english = json.loads((stage.PRODUCT / "words/en.json").read_bytes())
        for key in ("installer.options.plugin", "installer.options.plugin_name",
                    "installer.options.plugin_help", "installer.uninstall.what"):
            self.assertIn(f'"{key}", "{english[key]}"', window)
        # Compare all three milestone tables, including the overlapping
        # "Installing" prefixes whose order matters to both readers.
        flow = (stage.RUST.parent / "gui/InstallerFlow.cs").read_text("utf8")
        rows = []
        for name in ("Installing", "Updating", "Removing"):
            body = flow.split(f"Milestone[] {name} =", 1)[1].split("};", 1)[0]
            for line, share, step in re.findall(r'new Milestone\("([^"]+)", ([.0-9]+), "(\w+)"\)', body):
                rows.append(f"{line}|{share}|{step}")
        (self.work / "steps.txt").write_text("\n".join(rows), encoding="utf8")
        exe = probe(self.work, "model", "car_brand", "car_machine", "car_ui", "car_words")
        run(self.work, exe)

    def test_adapter(self):
        self.scripts("adapter")


if __name__ == "__main__":
    unittest.main()
