"""Run the generated -Repair entry with only scratch executables and homes."""
import ctypes
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import stage

HERE = Path(__file__).resolve().parent
SCRATCH = stage.RUST / "target/scratch"
NAMES = stage.names()

STUBS = """
function Resolve-OutsideRun { return $null }
function Forbidden { throw 'Unexpected network or update call' }
function Invoke-WebRequest { Forbidden }
function Invoke-BoundedWebRequest { Forbidden }
function Get-Remote { Forbidden }
function Resume-InterruptedPick { Forbidden }
"""


class InstalledRepair(unittest.TestCase):
    def test_repair_entry(self):
        SCRATCH.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=SCRATCH) as folder:
            work = Path(folder)
            env = os.environ.copy()
            for key in ("USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP",
                        "CODEX_HOME", "GEMINI_HOME", "ANTIGRAVITY_HOME", "ANTIGRAVITY_AUTO_RESUME_HOME"):
                env[key] = str(work)
            home = work / "installed"
            env[NAMES["env_plugin_home"]] = str(home)
            env[NAMES["env_setup_repair"]] = "1"
            env["TEST_HOLDER"] = "running"
            exe = work / "standin.exe"
            subprocess.run(["rustc", "--edition", "2024", HERE / "tests/repair_entry.rs", "-o", exe],
                           cwd=work, env=env, creationflags=subprocess.CREATE_NO_WINDOW,
                           check=True, timeout=90)
            for value in stage.PROGRAMS.values():
                (work / value).write_bytes(b"fixture")
            stage.stage(work, work / "stage")
            app = home / "app"
            shutil.copytree(work / "stage/archive/payload/app", app)
            manifest = app / NAMES["manifest"]
            manifest.parent.mkdir(exist_ok=True)
            manifest.write_text('{"version":"0.1.4"}', encoding="utf8")
            (app / "src").mkdir(exist_ok=True)
            core = home / NAMES["exe_path"]
            core.parent.mkdir(exist_ok=True)
            shutil.copyfile(exe, core)
            for name in ("host", "library"):
                (core.parent / NAMES[name]).write_bytes(b"fixture")
            runtime = home / "runtime"
            runtime.mkdir()
            shutil.copyfile(exe, runtime / "python.exe")
            (home / NAMES["owner_marker"]).touch()
            config = home / "config"
            config.mkdir()
            settings = config / "settings.json"
            settings.write_bytes(b'{"enabled":false}')
            boot = app / "scripts/bootstrap.ps1"
            text = boot.read_text("utf8")
            # Only the outside-process boundary is replaced. No registry or
            # network work can be delegated to this fixture.
            text = stage.setup_parts.once(text, "function Invoke-InstalledRepair {",
                                          STUBS + "\nfunction Invoke-InstalledRepair {")
            text = text.replace(NAMES["install_mutex"], "Local\\repair-" + work.name)
            boot.write_bytes(text.replace("\n", "\r\n").encode())
            events = home / "events"
            plugin = home / "plugin.txt"
            prior = home / "prior.txt"
            journal = home / NAMES["journal"]

            def attempt(code, expected, message="", script=boot, outcome=0, extra=()):
                def unchanged_files():
                    return {p.relative_to(home): p.read_bytes() for p in home.rglob("*")
                            if p.is_file() and p != events and not (p == plugin and expected == "check")}

                snapshot = unchanged_files() if code == 1 and "setup" not in expected else None
                events.write_bytes(b"")
                result = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive",
                                         "-ExecutionPolicy", "Bypass", "-File", script, "-Repair", *extra],
                                        cwd=work, env=dict(env, TEST_OUTCOME=str(outcome)),
                                        creationflags=subprocess.CREATE_NO_WINDOW, capture_output=True, timeout=60)
                output = result.stdout.decode("utf8", "replace") + result.stderr.decode("utf8", "replace")
                self.assertEqual(result.returncode, code, output)
                self.assertEqual(events.read_text().split(), expected.split(), output)
                self.assertIn(message, output)
                self.assertEqual(settings.read_bytes(), b'{"enabled":false}')
                self.assertFalse(journal.exists())
                if snapshot is not None:
                    self.assertEqual(unchanged_files(), snapshot)
                return output

            attempt(0, "check publish setup", "state: kept")
            self.assertEqual(plugin.read_text(), "published")
            plugin.write_text("original")
            kernel = ctypes.WinDLL("kernel32", use_last_error=True)
            kernel.CreateFileW.restype = ctypes.c_void_p
            handle = kernel.CreateFileW(str(plugin), 0x80000000, 0, None, 3, 0, None)
            self.assertNotEqual(handle, ctypes.c_void_p(-1).value)
            try:
                held = attempt(1, "check", "[!] Antigravity is holding the plugin files")
                env["TEST_HOLDER"] = "held"
                other_held = attempt(1, "check", "[!] Close the program using the plugin files")
                env.pop("TEST_HOLDER")
            finally:
                kernel.CloseHandle(ctypes.c_void_p(handle))
            self.assertEqual(plugin.read_text(), "original")
            # The separate parser probe reads the exact captured output.
            (work / "held.txt").write_text(held, encoding="utf8")
            (work / "other-held.txt").write_text(other_held, encoding="utf8")
            attempt(1, "check publish setup restore", outcome=1)
            self.assertEqual(plugin.read_text(), "original")
            for code in (2, 4, 5):
                plugin.unlink()
                if prior.exists():
                    prior.unlink()
                attempt(code, "check publish setup" + (" watcher" if code == 2 else ""), outcome=code)
                self.assertEqual(plugin.read_text(), "published")
            tag = home / NAMES["installing"]
            copy = app / tag.name
            tag.write_text("standard running on 0.1.4")
            copy.touch()
            attempt(1, "", "An installation did not finish")
            tag.unlink()
            copy.unlink()
            pick = home / NAMES["pick_record"]
            pick.write_text("{}")
            attempt(1, "", "A version change did not finish")
            pick.unlink()
            watcher = core.parent / NAMES["host"]
            watcher.unlink()
            attempt(1, "", "A watcher file is missing")
            watcher.write_bytes(b"fixture")
            other = work / "other"
            shutil.copytree(app, other)
            other_boot = other / "scripts/bootstrap.ps1"
            for version in ("0.1.3", "0.1.5"):
                (other / NAMES["manifest"]).write_text(json.dumps({"version": version}))
                attempt(1, "", "same version and edition", script=other_boot)
            (other / NAMES["manifest"]).write_bytes(manifest.read_bytes())
            advanced = other / "src" / NAMES["advanced_package"]
            advanced.mkdir()
            (advanced / "__init__.py").touch()
            attempt(1, "", "same version and edition", script=other_boot)
            self.assertEqual(plugin.read_text(), "published")
            attempt(1, "", "Repair cannot be combined", extra=("-Force",))
            from harness import probe
            parser = probe(work, "answers", "car_brand", "car_installer", "car_surface", "car_window",
                           "car_tray", "car_machine", "car_words")
            subprocess.run([parser, work / "held.txt", work / "other-held.txt"], cwd=work, env=env,
                           creationflags=subprocess.CREATE_NO_WINDOW, check=True, timeout=60)


if __name__ == "__main__":
    unittest.main()
