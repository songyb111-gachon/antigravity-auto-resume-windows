r"""The version's pill shows the version without its pre-release part.

Taken from Codex Auto Resume's v0.6.27 line (the maintainer, 2026-12-05: leave the pre-release part out of the version
shown in the app, out of the pill alone). The sibling of the 2026-11-19 decision (test_gui_pill_version_only: "v" out of
the pill).

- The pill's label shows "0.1.1" where the product is 0.1.1-alpha, 0.1.1-alpha.2, 0.1.1-rc.1 or 0.1.1-preview (the whole
  SemVer pre-release part), from both routes: the status (ShowVersion) and the window's own plugin.json before the first
  state (ShowLocalVersion). A version with none stays as it is, and so does an empty or a malformed one.
- The pill's screen-reader name follows what it shows (VersionPill.Tell): "0.1.1", with the edition's word after it for the
  advanced edition.
- Only the pill: Diagnostics' Version row keeps the full version, "v0.1.1-alpha".

A probe compiled with the window builds it never shown (TopLevel = false, as LayoutAudit does); nothing is drawn or
captured.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
for _path in (str(ROOT / "src"), str(ROOT / "tests")):
    if _path not in sys.path:
        sys.path.insert(0, _path)

import guiscan  # noqa: E402
from antigravity_auto_resume import l10n  # noqa: E402

CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)

VERSIONS = ("0.1.1-alpha", "0.1.1-alpha.2", "0.1.1-rc.1", "0.1.1-preview", "0.1.1")

PROBE = r"""
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Text;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    internal static class NoPreReleaseProbe
    {
        [STAThread]
        internal static int Main(string[] argv)
        {
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
            var said = new Dictionary<string, object>();
            int code = 0;
            try { SettingsForm.NoPreReleaseRun(argv[1], said); }
            catch (Exception e) { said["error"] = e.ToString(); code = 3; }
            File.WriteAllText(argv[0], Json.Write(said), new UTF8Encoding(false));
            return code;
        }
    }

    internal sealed partial class SettingsForm
    {
        private Dictionary<string, object> NoPreReleaseRead(string edition)
        {
            Materialise(this);
            PerformLayout();
            var at = new Dictionary<string, object>();
            at["fit"] = PillFit;
            at["text"] = versionText.Text ?? "";
            at["version"] = versionText.Version ?? "";
            at["name"] = versionPill.AccessibleName ?? "";
            at["edition"] = S("edition." + edition, edition);
            return at;
        }

        internal static void NoPreReleaseRun(string dir, Dictionary<string, object> said)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Palette.AdoptDesign(null);
            Palette.Adopt("light");
            AdoptDisplayScale(1.0);
            AdoptTextSize(1.0, 1.0);
            var strings = Json.Parse(File.ReadAllText(Path.Combine(dir, "strings.json"), Encoding.UTF8)) as Dictionary<string, object>;
            var versions = Json.Parse(File.ReadAllText(Path.Combine(dir, "versions.json"), Encoding.UTF8)) as List<object>;
            float factor = (float)(1.0 / SystemScale);
            Font box = SystemFonts.MessageBoxFont;
            var windowFont = new Font(box.FontFamily, box.SizeInPoints * factor, box.Style, GraphicsUnit.Point);
            string nowhere = Path.Combine(dir, "nowhere");
            foreach (object item in versions)
                foreach (string edition in new[] { "advanced", "standard" })
                {
                    string number = (string)item;
                    var at = new Dictionary<string, object>();
                    var status = new Dictionary<string, object> { { "version", number }, { "edition", edition } };
                    // The status's route.
                    using (var form = new SettingsForm(new PersistentBridge(nowhere, new Bridge(nowhere)), strings, windowFont))
                    {
                        form.auditing = true;
                        form.TopLevel = false;
                        form.MinimumSize = Size.Empty;
                        form.ClientSize = form.OpeningClient;
                        form.ShowPage("overview");
                        form.ShowVersion(form.versionText, status);
                        at["status"] = form.NoPreReleaseRead(edition);
                        // Diagnostics' Version row, written by the same call: the full version.
                        form.PageFor("diagnostics");
                        var row = new Dictionary<string, object>();
                        row["built"] = form.diagVersion != null;
                        if (form.diagVersion != null)
                        {
                            form.ShowVersion(form.diagVersion, status);
                            row["text"] = form.diagVersion.Version ?? "";
                        }
                        at["diagnostics"] = row;
                    }
                    // The window's own plugin.json, before any state (ShowLocalVersion): an installation's root, its app folder.
                    string root = Path.Combine(dir, "install-" + number + "-" + edition);
                    Directory.CreateDirectory(Path.Combine(Path.Combine(root, "app"), "plugin"));
                    Directory.CreateDirectory(Path.Combine(Path.Combine(Path.Combine(root, "app"), "src"), "antigravity_auto_resume"));
                    File.WriteAllText(Path.Combine(Path.Combine(Path.Combine(root, "app"), "plugin"), "plugin.json"),
                        "{\"name\": \"antigravity-auto-resume\", \"version\": \"" + number + "\"}", new UTF8Encoding(false));
                    using (var form = new SettingsForm(new PersistentBridge(nowhere, new Bridge(nowhere)), strings, windowFont))
                    {
                        form.auditing = true;
                        form.TopLevel = false;
                        form.MinimumSize = Size.Empty;
                        form.ClientSize = form.OpeningClient;
                        form.ShowPage("overview");
                        form.ShowLocalVersion(root);
                        at["local"] = form.NoPreReleaseRead("standard");
                    }
                    said[number + " " + edition] = at;
                }
            // The cut itself, on what is not a version too.
            var cuts = new Dictionary<string, object>();
            foreach (string raw in new[] { "", "-alpha", "abc-alpha", "0.1.1", "0.1.1-alpha", "0.1.1-alpha.2+build.5", "0.1.1+build.5", "1.2-x-y" })
                cuts[raw] = WithoutPreRelease(raw);
            said["cuts"] = cuts;
        }
    }
}
"""


@unittest.skipUnless(CSC.is_file(), "needs the in-box C# compiler")
class NoPreReleaseTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        work = Path(cls.folder.name)
        reply = {"ok": True, "language": "en", "strings": l10n.catalog("en"), "endonyms": dict(l10n.ENDONYMS),
                 "preference": "en", "system_language": "en"}
        (work / "strings.json").write_text(json.dumps(reply, ensure_ascii=False), encoding="utf-8")
        (work / "versions.json").write_text(json.dumps(list(VERSIONS)), encoding="utf-8")
        probe = work / "NoPreReleaseProbe.cs"
        probe.write_text(PROBE, encoding="utf-8")
        exe = work / "NoPreRelease.exe"
        built = subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(exe),
                                "/main:AntigravityAutoResume.NoPreReleaseProbe", "/win32manifest:" + str(ROOT / "gui" / "app.manifest"),
                                "/reference:System.dll", "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll",
                                *[str(path) for path in guiscan.sources()], str(probe)],
                               capture_output=True, timeout=600, creationflags=NO_WINDOW)
        cls.failure = None if built.returncode == 0 else built.stdout.decode("mbcs", "replace")[-3000:]
        cls.answer = {}
        if cls.failure is None:
            out = work / "out.json"
            environment = dict(os.environ, CODEX_HOME=str(work / "no-codex"), LOCALAPPDATA=str(work / "no-local"))
            done = subprocess.run([str(exe), str(out), str(work)], capture_output=True, timeout=600, creationflags=NO_WINDOW,
                                  env=environment)
            cls.answer = json.loads(out.read_text(encoding="utf-8")) if out.is_file() else {}
            if done.returncode != 0 or "error" in cls.answer or not cls.answer:
                cls.failure = "the probe failed (exit %d): %s" % (done.returncode, cls.answer.get("error"))

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def setUp(self):
        if self.failure:
            self.fail(self.failure)

    def test_the_pill_shows_the_version_without_its_pre_release_from_both_routes(self):
        """The maintainer, 2026-12-05: "0.1.1" for 0.1.1-alpha, -alpha.2, -rc.1 and -preview, from the status and from
        plugin.json."""
        for number in VERSIONS:
            for edition in ("advanced", "standard"):
                for route in ("status", "local"):
                    with self.subTest(version=number, edition=edition, route=route):
                        at = self.answer["%s %s" % (number, edition)][route]
                        self.assertEqual(at["text"], "0.1.1", "no pre-release part in the pill")
                        self.assertEqual(at["version"], "0.1.1")
                        self.assertIn(at["fit"], ("whole", "version"))

    def test_a_version_with_none_is_unchanged(self):
        for edition in ("advanced", "standard"):
            self.assertEqual(self.answer["0.1.1 " + edition]["status"]["text"], "0.1.1")
        cuts = self.answer["cuts"]
        for raw, shown in (("", ""), ("-alpha", "-alpha"), ("abc-alpha", "abc-alpha"), ("0.1.1", "0.1.1"),
                           ("0.1.1-alpha", "0.1.1"), ("0.1.1-alpha.2+build.5", "0.1.1"), ("0.1.1+build.5", "0.1.1+build.5"),
                           ("1.2-x-y", "1.2")):
            with self.subTest(raw=raw):
                self.assertEqual(cuts[raw], shown)

    def test_a_screen_reader_is_told_what_the_pill_shows(self):
        for number in VERSIONS:
            at = self.answer["%s advanced" % number]["status"]
            with self.subTest(version=number, edition="advanced"):
                self.assertEqual(at["name"], "0.1.1 " + at["edition"], "the number and the edition's word, no pre-release")
            with self.subTest(version=number, edition="standard"):
                self.assertEqual(self.answer["%s standard" % number]["status"]["name"], "0.1.1")

    def test_diagnostics_version_row_keeps_the_full_version(self):
        for number in VERSIONS:
            for edition in ("advanced", "standard"):
                row = self.answer["%s %s" % (number, edition)]["diagnostics"]
                with self.subTest(version=number, edition=edition):
                    self.assertTrue(row["built"], "the Diagnostics page's Version row")
                    self.assertEqual(row["text"], "v" + number, "only the pill drops the pre-release part")


class NoPreReleaseSourceTests(unittest.TestCase):
    def test_only_the_pill_is_cut_and_both_routes_go_through_show_version(self):
        shown = guiscan.member_body("SettingsForm", "ShowVersion")
        self.assertIn('label == versionText ? WithoutPreRelease(number) : "v" + number', shown)
        self.assertIn("2026-12-05", guiscan.read("gui/SettingsPage.cs"))
        local = guiscan.member_body("SettingsForm", "ShowLocalVersion")
        self.assertIn("ShowVersion(versionText,", local)
        self.assertNotIn("WithoutPreRelease", local, "one place: ShowVersion")
        # Nothing else strips it: the tray, the setup window, the picker and the answers keep the full version.
        for name in ("Dashboard.cs", "DashboardData.cs", "DashboardVersions.cs", "SettingsApp.cs"):
            self.assertNotIn("WithoutPreRelease", guiscan.read("gui/" + name), name)


if __name__ == "__main__":
    unittest.main()
