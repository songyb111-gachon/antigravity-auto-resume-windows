"""The executables are reproducible: the same source always compiles to the same bytes.

The in-box C# compiler has no /deterministic switch. Two builds of the same source were
diffed byte for byte and differed in exactly two fields - the COFF header's TimeDateStamp
and the module's MVID in the #GUID metadata heap - and nothing else: not the IL, not the
resources, not the manifest. build/normalize_pe.py sets the first to a constant and the
second to a GUID derived from the module's own content, which is what Roslyn's
/deterministic does. These tests compile real executables with the real compiler, twice,
and hold the normaliser to that.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import struct
import re
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[1]
_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)        # guiscan lives next to this file
sys.path.insert(0, str(ROOT / "build"))

import guiscan  # noqa: E402
import gui_stamp  # noqa: E402
import normalize_pe  # noqa: E402

CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")
READ_VERSION = r"""
$ErrorActionPreference = 'Stop'
$out = @{}
foreach ($name in @('AntigravityAutoResumeSettings.exe', 'antigravity-auto-resume-mcp.exe')) {
    $path = Join-Path $env:CAR_BUILD $name
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($path)
    $out[$name] = @{
        FileVersion      = $info.FileVersion
        ProductVersion   = $info.ProductVersion
        ProductName      = $info.ProductName
        CompanyName      = $info.CompanyName
        LegalCopyright   = $info.LegalCopyright
        FileDescription  = $info.FileDescription
    }
}
$out | ConvertTo-Json -Depth 4 -Compress
"""

SOURCE = """
using System;
static class Program {
    static int Main(string[] args) { Console.WriteLine("reproducible " + args.Length); return 0; }
}
"""


def compile_once(folder: Path) -> Path:
    """Same source, same output name - the assembly name comes from the file name, so two
    builds under different names are genuinely different programs."""
    folder.mkdir(parents=True, exist_ok=True)
    source = folder / "Program.cs"
    source.write_text(SOURCE, encoding="utf-8")
    exe = folder / "program.exe"
    subprocess.run([str(CSC), "/nologo", "/target:exe", "/platform:x64", "/optimize+",
                    "/out:" + str(exe), str(source)], check=True, capture_output=True, timeout=120)
    return exe


@unittest.skipUnless(CSC.is_file(), "the in-box C# compiler is not available")
class RealCompilerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = Path(tempfile.mkdtemp())
        cls.first = compile_once(cls.folder / "a").read_bytes()
        # The timestamp has one-second resolution; make sure the two builds straddle one.
        time.sleep(1.2)
        cls.second = compile_once(cls.folder / "b").read_bytes()

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.folder, ignore_errors=True)

    def test_two_raw_builds_differ(self):
        """If this ever fails the compiler became deterministic and the normaliser is moot."""
        self.assertNotEqual(self.first, self.second)

    def test_they_differ_only_in_the_two_known_fields(self):
        offsets = normalize_pe.locate(self.first)
        self.assertEqual(offsets, normalize_pe.locate(self.second))
        allowed = set(range(offsets["timestamp"], offsets["timestamp"] + 4)) | \
            set(range(offsets["mvid"], offsets["mvid"] + 16))
        differing = {i for i, (a, b) in enumerate(zip(self.first, self.second)) if a != b}
        self.assertEqual(len(self.first), len(self.second))
        self.assertTrue(differing, "the builds should differ somewhere")
        self.assertLessEqual(differing, allowed, "a byte outside the known fields varies")

    def test_normalised_builds_are_identical(self):
        self.assertEqual(normalize_pe.normalise(self.first), normalize_pe.normalise(self.second))

    def test_normalising_is_idempotent(self):
        once = normalize_pe.normalise(self.first)
        self.assertEqual(normalize_pe.normalise(once), once)

    def test_the_normalised_program_still_runs(self):
        exe = self.folder / "normalised.exe"
        exe.write_bytes(normalize_pe.normalise(self.first))
        result = subprocess.run([str(exe), "a", "b"], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=60)
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stdout.strip(), "reproducible 2")

    def test_the_mvid_depends_on_the_content(self):
        """Different programs must not share an MVID just because both were normalised."""
        other = bytearray(normalize_pe.normalise(self.first))
        mvid = normalize_pe.locate(bytes(other))["mvid"]
        # Change one byte of IL-bearing content well away from both fields.
        target = len(other) // 2
        while mvid <= target < mvid + 16:
            target += 32
        other[target] ^= 0xFF
        renormalised = normalize_pe.normalise(bytes(other))
        self.assertNotEqual(renormalised[mvid:mvid + 16],
                            normalize_pe.normalise(self.first)[mvid:mvid + 16])

    def test_the_timestamp_is_the_fixed_value(self):
        data = normalize_pe.normalise(self.first)
        offset = normalize_pe.locate(data)["timestamp"]
        self.assertEqual(struct.unpack_from("<I", data, offset)[0], normalize_pe.FIXED_TIMESTAMP)


RANDOMLY_NAMED = """
using System;
static class Program {
    static int Code(string s) {
        switch (s) {
            case "a": return 1; case "b": return 2; case "c": return 3; case "d": return 4;
            case "e": return 5; case "f": return 6; case "g": return 7; case "h": return 8;
            case "i": return 9; case "j": return 10;
            default: return 0;
        }
    }
    static int Main(string[] args) { return Code(args.Length > 0 ? args[0] : ""); }
}
"""


@unittest.skipUnless(CSC.is_file(), "the in-box C# compiler is not available")
class RandomlyNamedClassTests(unittest.TestCase):
    """The third varying field, which stopped the first v0.6.3 release run.

    A long string switch makes the in-box compiler emit a class named with a fresh random
    GUID. The normaliser cannot make that name a function of the source, so it refuses the
    image, and `make_gui.ps1` fails on the machine that built it."""

    def test_an_image_with_a_randomly_named_class_is_refused(self):
        folder = Path(tempfile.mkdtemp())
        try:
            source = folder / "Program.cs"
            source.write_text(RANDOMLY_NAMED, encoding="utf-8")
            exe = folder / "program.exe"
            subprocess.run([str(CSC), "/nologo", "/target:exe", "/platform:x64", "/optimize+",
                            "/out:" + str(exe), str(source)], check=True, capture_output=True, timeout=120)
            data = exe.read_bytes()
            self.assertIn(b"<PrivateImplementationDetails>{", data,
                          "the compiler no longer emits the class; this test proves nothing")
            with self.assertRaises(normalize_pe.NotNormalisable) as caught:
                normalize_pe.normalise(data)
            self.assertIn("PrivateImplementationDetails", str(caught.exception))
        finally:
            shutil.rmtree(folder, ignore_errors=True)

    def test_the_shipped_window_source_has_no_long_string_switch(self):
        # The same rule, read from the source, so it fails without a compiler too.
        for name in guiscan.manifest():
            text = guiscan.read(name)
            for match in re.finditer(r"\bswitch\s*\(", text):
                start = text.find("{", match.end())
                depth, end = 0, start
                while end < len(text):
                    depth += {"{": 1, "}": -1}.get(text[end], 0)
                    if depth == 0:
                        break
                    end += 1
                cases = len(re.findall(r'\bcase\s+"', text[start:end]))
                with self.subTest(file=name, line=text.count("\n", 0, match.start()) + 1):
                    # Measured on this compiler: six string cases produced the class, four did not.
                    self.assertLess(cases, 5, "a string switch this long makes the build unreproducible")


class RefusalTests(unittest.TestCase):
    """A file it does not fully understand is refused, never edited."""

    def test_non_pe_input_is_refused(self):
        for junk in (b"", b"not an executable", b"MZ" + b"\0" * 100):
            with self.subTest(junk[:10]), self.assertRaises((normalize_pe.NotNormalisable, struct.error)):
                normalize_pe.normalise(junk)


class BuildScriptTests(unittest.TestCase):
    def test_make_gui_normalises_every_executable(self):
        script = (ROOT / "build" / "make_gui.ps1").read_text(encoding="utf-8")
        body = script[script.index("function Build"):]
        self.assertIn("$normalizer $exe", body[:body.index("\n}")])

    def test_the_executables_carry_a_version_resource_from_the_manifest(self):
        """Without one they said 0.0.0.0 with no product or publisher - in Explorer, and
        in the SmartScreen and Smart App Control prompts where people decide to trust a file."""
        script = (ROOT / "build" / "make_gui.ps1").read_text(encoding="utf-8")
        for attribute in ("AssemblyProduct", "AssemblyCompany", "AssemblyFileVersion",
                          "AssemblyInformationalVersion", "AssemblyCopyright"):
            self.assertIn(attribute, script)
        self.assertIn(r"plugin\plugin.json", script)
        # Both executables are described; the window by edition, since each edition has its own.
        self.assertEqual(script.count("-Description "), 2, "both executables are described")
        self.assertIn("-Description ('Antigravity Auto Resume settings (' + $EditionWord + ' edition)')", script)

    def test_the_release_build_proves_it_twice(self):
        workflow = (ROOT / ".github" / "workflows" / "release.yml").read_text(encoding="utf-8")
        self.assertIn("Check the executables are reproducible", workflow)
        build = workflow.index("Build the standard edition's settings window and the MCP launcher")
        check = workflow.index("Check the executables are reproducible")
        archive = workflow.index("Build the release archive")
        self.assertLess(build, check)
        self.assertLess(check, archive)

    def test_the_release_build_proves_the_published_editions_executables_twice(self):
        """Each edition builds its own window, so each published edition's is built twice and compared,
        known by folder as well as name, since the two windows share one. The first release carries the
        standard edition alone (the maintainer, 2026-12-13): two executables, the standard window and the
        launcher, and the advanced window's lines stay as comments - three executables when they come back."""
        workflow = (ROOT / ".github" / "workflows" / "release.yml").read_text(encoding="utf-8")
        start = workflow.index("- name: Build the standard edition's settings window and the MCP launcher")
        steps = workflow[start:workflow.index("- name: Build the release archive")]
        running = "\n".join(line for line in steps.splitlines() if not line.lstrip().startswith("#"))
        self.assertNotIn("-Edition advanced", running)
        self.assertEqual(len(re.findall(r"\./build/make_gui\.ps1(?! -Edition)", running)), 2, "built once, then again")
        self.assertNotIn("build/advanced", running)
        self.assertIn("if ($first.Count -ne 2)", running)
        self.assertIn('"$($exe.Directory.Name)/$($exe.Name)"', running)
        # Easy to put back: the advanced edition's lines, commented out in their places.
        self.assertEqual(steps.count("# ./build/make_gui.ps1 -Edition advanced"), 2)
        self.assertIn("# @(Get-ChildItem build -Filter *.exe) + @(Get-ChildItem build/advanced -Filter *.exe)", steps)
        self.assertIn("# if ($first.Count -ne 3) {", steps)


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(),
                     "needs the in-box compiler and PowerShell")
class VersionResourceTests(unittest.TestCase):
    """Build both executables the way the release does, then read the resource back.

    Asserting that `build/make_gui.ps1` contains the word `AssemblyFileVersion` proves the
    script mentions it, not that a built file carries it: the attribute could be written
    into a source the compiler never sees, or the resource could be dropped by a later
    argument, and the source assertion would still pass. So this runs the real script and
    then asks Windows - the same `GetFileVersionInfo` that fills in Explorer's Properties,
    Details tab, which is where a person actually looks before trusting an unsigned file.
    """

    @classmethod
    def setUpClass(cls):
        manifest = json.loads((ROOT / "plugin" / "plugin.json").read_text(encoding="utf-8"))
        cls.version = manifest["version"]
        cls.publisher = manifest["author"]["name"]
        cls.product = manifest["interface"]["displayName"]
        cls.folder = Path(tempfile.mkdtemp())
        build = subprocess.run(
            [str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
             "-File", str(ROOT / "build" / "make_gui.ps1"),
             "-Root", str(ROOT), "-Out", str(cls.folder)],
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=900)
        cls.build = build
        if build.returncode != 0:
            cls.fields = {}
            return
        # One PowerShell call reads both files: starting the host twice costs more than the
        # compile did. FileVersionInfo is the managed face of the Win32 version resource.
        read = subprocess.run(
            [str(POWERSHELL), "-NoProfile", "-NonInteractive", "-Command", READ_VERSION],
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300,
            env=dict(os.environ, CAR_BUILD=str(cls.folder)))
        cls.read = read
        cls.fields = json.loads(read.stdout) if read.returncode == 0 and read.stdout.strip() else {}

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.folder, ignore_errors=True)

    def setUp(self):
        if self.build.returncode != 0:
            self.fail("build/make_gui.ps1 failed:\n" + (self.build.stderr or self.build.stdout)[-2000:])
        if not self.fields:
            self.fail("the version resource could not be read: " + getattr(self, "read", self.build).stderr[-2000:])

    def test_both_executables_were_built(self):
        self.assertEqual(sorted(self.fields), ["AntigravityAutoResumeSettings.exe", "antigravity-auto-resume-mcp.exe"])

    def test_every_field_a_person_reads_comes_from_the_manifest(self):
        for name, found in sorted(self.fields.items()):
            with self.subTest(name):
                # Explorer shows the file version; the informational version is what the
                # product calls itself, and it is the manifest's version with nothing added. A
                # version resource holds numbers only, so a pre-release's file version is its
                # release's (0.6.9-alpha -> 0.6.9.0, 0.6.11-beta.2 -> 0.6.11.0).
                self.assertEqual(found["FileVersion"], self.version.split("-")[0] + ".0")
                self.assertEqual(found["ProductVersion"], self.version)
                self.assertEqual(found["ProductName"], self.product)
                self.assertEqual(found["CompanyName"], self.publisher)
                self.assertIn(self.publisher, found["LegalCopyright"])
                self.assertIn("MIT", found["LegalCopyright"])

    def test_each_executable_describes_itself(self):
        """Two files with one description is how a launcher ends up labelled as the window.

        The window names its edition, as the Dashboard does beside the version (v0.6.11); the
        launcher is one file in both editions and names none. tests/test_edition_window.py
        reads the advanced window's."""
        descriptions = {name: found["FileDescription"] for name, found in self.fields.items()}
        self.assertEqual(descriptions, {
            "AntigravityAutoResumeSettings.exe": "Antigravity Auto Resume settings (Standard edition)",
            "antigravity-auto-resume-mcp.exe": "Antigravity Auto Resume MCP launcher",
        })

    def test_each_executable_is_stamped_for_this_tree(self):
        """What make_release.collect_gui asks of every executable it packs: a stamp beside it that
        build/gui_stamp.py gives this tree. Read from the real script's own output."""
        for name, kind in (("AntigravityAutoResumeSettings.exe", "window"), ("antigravity-auto-resume-mcp.exe", "launcher")):
            with self.subTest(name):
                self.assertTrue(gui_stamp.stamp_path(self.folder / name).is_file(), name + " has no stamp")
                gui_stamp.check(self.folder / name, ROOT, "standard", kind)
                self.assertEqual(json.loads(gui_stamp.stamp_path(self.folder / name).read_text(encoding="utf-8")),
                                 gui_stamp.describe(ROOT, "standard", kind))

    def test_nothing_reports_the_zero_version_that_made_this_worth_doing(self):
        for name, found in sorted(self.fields.items()):
            with self.subTest(name):
                self.assertNotEqual(found["FileVersion"], "0.0.0.0")
                self.assertTrue(found["CompanyName"].strip(), "no publisher is what SmartScreen shows")


if __name__ == "__main__":
    unittest.main()
