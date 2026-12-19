"""The installer publishes the rendered relay in a scratch Antigravity profile."""
from __future__ import annotations

from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

from antigravity_auto_resume.antigravity import paths, relay
from test_installer import BOOTSTRAP, PS1, ROOT, VOICE, block, ps_literal


class AntigravityPluginTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix="relay install ")
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        self.gemini = self.root / ".gemini"
        self.home = self.root / "installed product"
        self.plugins = self.gemini / "config" / "plugins"
        self.target = self.plugins / "antigravity-auto-resume"
        self.environment = {"ANTIGRAVITY_HOME": str(self.gemini / "antigravity"),
                            "ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME": str(self.home)}
        self.enterContext(mock.patch.dict(os.environ, self.environment))
        self.app = self.root / "payload" / "app"
        shutil.copytree(ROOT / "antigravity-plugin", self.app / "antigravity-plugin")
        shutil.copytree(ROOT / "skills", self.app / "skills")
        self.enterContext(mock.patch.object(self.setup_module(), "PLUGIN_ROOT", self.app))

    @staticmethod
    def setup_module():
        sys.path.insert(0, str(ROOT / "scripts"))
        try:
            import plugin_setup
            return plugin_setup
        finally:
            sys.path.pop(0)

    def run_plugin(self, *arguments):
        output = io.StringIO()
        args = self.setup_module().build_parser().parse_args(["antigravity-plugin", *arguments])
        with redirect_stdout(output):
            code = self.setup_module().cmd_antigravity_plugin(args)
        return code, output.getvalue()

    def make_plugin(self, name="antigravity-auto-resume", version="0.0.9"):
        # An older copy than any this app ships (0.1.0-alpha is its first): installing over it is an upgrade.
        self.target.mkdir(parents=True)
        (self.target / "plugin.json").write_text(json.dumps({"name": name, "version": version}), encoding="utf-8")
        (self.target / "old.txt").write_text("previous copy", encoding="utf-8")

    def test_fresh_install_renders_and_publishes_only_the_plugin(self):
        code, output = self.run_plugin("install")
        self.assertEqual(code, 0, output)
        paths_written = {file.relative_to(self.gemini).as_posix() for file in self.gemini.rglob("*") if file.is_file()}
        self.assertEqual(paths_written, {"config/plugins/antigravity-auto-resume/" + name
                                         for name in self.setup_module().PLUGIN_FILES})
        self.assertEqual(list(self.plugins.iterdir()), [self.target])
        sidecar = json.loads((self.target / "sidecars/relay/sidecar.json").read_text(encoding="utf-8"))
        python = self.home / "runtime" / "pythonw.exe"
        src = self.home / "app" / "src"
        self.assertEqual(sidecar["command"], str(python))
        self.assertEqual(sidecar["env"][relay.ENV_RELAY_HOME], str(self.home))
        self.assertEqual(sidecar["args"][-1], str(src))
        hooks = json.loads((self.target / "hooks.json").read_text(encoding="utf-8"))
        self.assertEqual(next(iter(hooks.values()))["Stop"][0]["command"],
                         '"%s" -I -B "%s" "%s" "%s"' % (python, self.target / "scripts/on_stop.py", src, self.home))

        server, = json.loads((self.target / "mcp_config.json").read_text(encoding="utf-8"))["mcpServers"].values()
        self.assertEqual(server, {"command": str(python), "cwd": str(self.home), "args": [
            "-I", "-B", "-X", "disable-remote-debug", str(self.target / "mcp" / "run_mcp.py"), str(src),
            "--home", str(self.home)]})
        self.assertEqual((self.target / "skills/antigravity-auto-resume/SKILL.md").read_bytes(),
                         (ROOT / "skills/antigravity-auto-resume/SKILL.md").read_bytes())
        for name in self.setup_module().PLUGIN_FILES:
            self.assertNotRegex((self.target / name).read_text(encoding="utf-8"), "@[A-Z_]{3,}@", name)

    def test_every_file_of_the_plugin_is_one_the_installer_publishes(self):
        module = self.setup_module()
        kept = {path.relative_to(ROOT / "antigravity-plugin").as_posix()
                for path in (ROOT / "antigravity-plugin").rglob("*") if path.is_file() and "__pycache__" not in path.parts}
        self.assertEqual(kept | {module.PLUGIN_SKILL}, set(module.PLUGIN_FILES))

    def test_a_payload_without_the_skill_changes_nothing(self):
        self.make_plugin()
        (self.app / "skills/antigravity-auto-resume/SKILL.md").unlink()
        code, output = self.run_plugin("install")
        self.assertEqual(code, 1, output)
        self.assertIn("SKILL.md", output)
        self.assertTrue((self.target / "old.txt").exists())

    def test_the_published_server_answers_as_antigravity_would_start_it(self):
        """The rendered command, but for the interpreter, started as a stdio server from its own folder."""
        code, output = self.run_plugin("install")
        self.assertEqual(code, 0, output)
        self.home.mkdir()
        server, = json.loads((self.target / "mcp_config.json").read_text(encoding="utf-8"))["mcpServers"].values()
        arguments = [str(ROOT / "src") if word == str(self.home / "app" / "src") else word for word in server["args"]]
        asked = "".join(json.dumps(row) + "\n" for row in (
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
        done = subprocess.run([sys.executable, *arguments], input=asked, capture_output=True, text=True, encoding="utf-8",
                              cwd=server["cwd"], timeout=60, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        replies = [json.loads(line) for line in done.stdout.splitlines()]
        self.assertEqual([reply["id"] for reply in replies], [1, 2], done.stderr)
        self.assertIn("open_settings", [tool["name"] for tool in replies[1]["result"]["tools"]])

    def test_upgrade_and_repair_replace_the_whole_folder(self):
        self.make_plugin(version="0.0.9-beta.2")
        for _ in range(2):
            (self.target / "old.txt").write_text("old", encoding="utf-8")
            code, output = self.run_plugin("install")
            self.assertEqual(code, 0, output)
            self.assertFalse((self.target / "old.txt").exists())
            self.assertEqual(list(self.plugins.iterdir()), [self.target])
            self.assertEqual((self.target / "plugin.json").read_bytes(),
                             (self.app / "antigravity-plugin" / "plugin.json").read_bytes())

    def test_switching_the_edition_publishes_and_removes_the_advanced_skill(self):
        code, output = self.run_plugin("install")
        self.assertEqual(code, 0, output)
        module = self.setup_module()
        skill = self.target / "skills/antigravity-auto-resume-advanced/SKILL.md"
        self.assertFalse(skill.exists())
        package = self.app / "src/antigravity_auto_resume_advanced"
        package.mkdir(parents=True)
        (package / "__init__.py").touch()
        source = self.app / skill.relative_to(self.target)
        source.parent.mkdir(parents=True)
        source.write_text("advanced skill", encoding="utf-8")
        code, output = self.run_plugin("install")
        self.assertEqual(code, 0, output)
        self.assertEqual(skill.read_text(encoding="utf-8"), "advanced skill")
        (package / "__init__.py").unlink()
        code, output = self.run_plugin("install")
        self.assertEqual(code, 0, output)
        self.assertFalse(skill.exists())
        self.assertTrue((self.target / module.PLUGIN_SKILL).is_file())

    def test_a_foreign_folder_is_refused_even_with_force_and_left_by_uninstall(self):
        self.make_plugin(name="foreign")
        for arguments in (("check",), ("install", "--force"), ("remove",)):
            code, output = self.run_plugin(*arguments)
            self.assertEqual(code, 0 if arguments[0] == "remove" else 1, output)
            self.assertIn("does not own", output)
            self.assertEqual((self.target / "old.txt").read_text(encoding="utf-8"), "previous copy")

    def test_a_newer_plugin_is_kept_without_force(self):
        self.make_plugin(version="0.10.0-alpha")
        code, output = self.run_plugin("install")
        self.assertEqual(code, 1, output)
        self.assertIn("newer Antigravity plugin", output)
        self.assertTrue((self.target / "old.txt").exists())
        code, output = self.run_plugin("install", "--force")
        self.assertEqual(code, 0, output)
        self.assertFalse((self.target / "old.txt").exists())

    def test_a_failed_publication_restores_the_previous_copy(self):
        self.make_plugin()
        rename = Path.rename

        def refuse_publish(path, destination):
            if path.name == "new":
                self.assertTrue((path / "hooks.json").is_file(), "the whole copy is staged before publication")
                self.assertFalse(destination.exists())
                raise PermissionError("fixture publication failure")
            return rename(path, destination)

        with mock.patch.object(Path, "rename", refuse_publish):
            code, output = self.run_plugin("install")
        self.assertEqual(code, 1, output)
        self.assertEqual(list(self.plugins.iterdir()), [self.target])
        self.assertTrue((self.target / "old.txt").exists())

    def test_a_held_plugin_folder_can_be_retried_after_antigravity_quits(self):
        for action in ("install", "remove"):
            with self.subTest(action=action):
                if not self.target.exists():
                    self.make_plugin()
                rename = Path.rename

                def held(path, destination):
                    if path == self.target:
                        error = PermissionError("fixture sharing violation")
                        error.winerror = 32
                        raise error
                    return rename(path, destination)

                original = (self.target / "plugin.json").read_bytes()
                with mock.patch.object(Path, "rename", held):
                    code, output = self.run_plugin(action)
                self.assertEqual(code, 1, output)
                self.assertIn("Close Antigravity to release the plugin files", output)
                self.assertEqual((self.target / "plugin.json").read_bytes(), original)
                self.assertEqual(list(self.plugins.iterdir()), [self.target])
                self.assertEqual(self.run_plugin(action)[0], 0)
        self.assertFalse(self.target.exists())

    def test_uninstall_only_removes_the_owned_plugin_and_empty_sidecar_data(self):
        self.make_plugin()
        config_file = self.plugins.parent / "config.json"
        project = self.plugins.parent / "projects" / "fixture.json"
        other = self.plugins / "another-plugin" / "plugin.json"
        data = self.gemini / "antigravity" / "sidecar_data" / self.target.name
        for file in (config_file, project, other, data / "keep.txt"):
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(b"keep these bytes")
        code, output = self.run_plugin("remove")
        self.assertEqual(code, 0, output)
        self.assertFalse(self.target.exists())
        for file in (config_file, project, other, data / "keep.txt"):
            self.assertEqual(file.read_bytes(), b"keep these bytes")
        (data / "keep.txt").unlink()
        self.assertEqual(self.run_plugin("remove")[0], 0)
        self.assertFalse(data.exists())

    def test_the_plugins_path_derives_from_the_same_home_override(self):
        self.assertEqual(paths.plugins_root(), self.plugins)
        self.assertEqual(paths.plugins_root({"USERPROFILE": str(self.root)}), self.plugins)

    @unittest.skipUnless(sys.platform == "win32", "the installer is PowerShell on Windows")
    def test_powershell_runs_the_product_helper_and_reports_real_copy_progress(self):
        scripts = self.app / "scripts"
        scripts.mkdir()
        shutil.copyfile(ROOT / "scripts" / "plugin_setup.py", scripts / "plugin_setup.py")
        shutil.copytree(ROOT / "src", self.app / "src", ignore=shutil.ignore_patterns("__pycache__"))
        source = PS1.read_text(encoding="utf-8")
        helpers = (block(source, "function Quote-Argument", "function Resolve-Canonical")
                   + block(source, "function Invoke-AntigravityPlugin", "function Remove-OwnedItem"))
        call = ("Invoke-AntigravityPlugin -Interpreter %s -SetupScript %s"
                % (ps_literal(sys.executable), ps_literal(scripts / "plugin_setup.py")))
        probe = self.root / "probe.ps1"
        probe.write_text(VOICE + helpers + "$script:ProgressLines = $true\n"
                         + "$code = " + call + " -Action install\nif ($code) { exit $code }\n",
                         encoding="utf-8-sig")
        done = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                               "-File", str(probe)], capture_output=True, text=True, encoding="utf-8", timeout=120,
                              creationflags=subprocess.CREATE_NO_WINDOW)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertEqual([line.strip() for line in done.stdout.splitlines() if "progress:" in line],
                         ["progress: plugin 1/3", "progress: plugin 2/3", "progress: plugin 3/3"])
        self.assertTrue((self.target / "hooks.json").is_file())


class PluginEntryPointTests(unittest.TestCase):
    def test_no_setup_entry_point_invokes_codex_or_names_its_home_or_plugin(self):
        sources = (PS1, BOOTSTRAP, ROOT / "scripts/plugin_setup.py",
                   *sorted((ROOT / "gui").glob("Installer*.cs")), ROOT / "build/setup/SetupWindow.cs",
                   ROOT / "build/setup/Setup.cs")
        for path in sources:
            with self.subTest(path=path.name):
                text = path.read_text(encoding="utf-8").lower()
                self.assertNotRegex(text, re.compile(
                    r'\bcodex\.exe\b|\bcodex_home\b|(?<![\w.])\.codex(?![\w-])|\bcodex\s+plugin\b|'
                    r'\b(?:invoke-codex|get-codexcli|plugincacheroot)\b|\bmarketplace\w*\b|'
                    r'\.codex-plugin\b|\bplugin\s+from\s+codex\b'))

    def test_bootstrap_repair_reinstalls_the_plugin_before_keep_state_setup(self):
        text = BOOTSTRAP.read_text(encoding="utf-8")
        self.assertIn("'setup', '--keep-state', '--repair-antigravity-plugin'", text)
        setup = (ROOT / "scripts" / "plugin_setup.py").read_text(encoding="utf-8")
        self.assertLess(setup.index("if getattr(args, \"repair_antigravity_plugin\", False):"),
                        setup.index("install_launcher(home, \"plugin\""))


if __name__ == "__main__":
    unittest.main()
