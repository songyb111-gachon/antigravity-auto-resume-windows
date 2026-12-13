"""build/edition_audit.py: the proof that the standard archive holds nothing of the advanced edition.

An audit that has never been seen to fail proves nothing, so each of its six checks is held to
small archives made here for the purpose: a clean pair it must pass, and beside it the same pair
with one fault put in, which it must catch and name. Then what it reads from this repository - the
advanced tree, and the core it tells that tree apart from - and its allowances, held to the files
the standard build really ships, so none of them can go stale or grow unnoticed.

(e) builds the standard archive again from a commit. It is held here on a small repository of its
own, with a stand-in build, because what matters is what it builds from: the commit and not the
working tree, and never with advanced/ in it. tests/test_edition_build.py makes the same proof on
the real build, and the release job runs the real one.
"""
from __future__ import annotations

import ast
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
import zipfile

ROOT = Path(__file__).resolve().parents[1]
_BUILD = str(ROOT / "build")
if _BUILD not in sys.path:
    sys.path.insert(0, _BUILD)

import edition_audit as audit  # noqa: E402
import make_release  # noqa: E402
import make_setup  # noqa: E402

PACKAGE, SKILL, SENTINEL = audit.PACKAGE, audit.SKILL, audit.SENTINEL
CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")
LAUNCHER = "payload/app/mcp/" + make_release.MCP_EXE

# A small advanced tree: a package, a window source and a skill, each carrying the sentinel.
PLUG = ("# %s: in the advanced edition's archive, never the standard one's.\n"
        "class AdvancedPlug:\n"
        "    ARMING_LIMIT = 12\n"
        "    edition = 'advanced'\n"
        "\n"
        "    def create(self, paths):\n"
        "        return paths\n" % SENTINEL).encode("utf-8")
PAGE = ("// %s: in the advanced edition's window, never the standard one's.\n"
        "namespace AntigravityAutoResume\n"
        "{\n"
        "    internal sealed partial class SettingsForm\n"
        "    {\n"
        "        partial void DashboardBuilt() { ArmingPage.Show(\"Watch first, then turn on\"); }\n"
        "    }\n"
        "    // A comment's words are not names: WordsInAComment\n"
        "    internal static class ArmingPage { internal static void Show(string title) { } }\n"
        "}\n" % SENTINEL).encode("utf-8")
REGISTRY = b'{\n  "_comment": "a registry baseline",\n  "format": "codex-auto-resume-compat/1"\n}\n'
ADVANCED_FILES = {
    "advanced/src/%s/__init__.py" % PACKAGE: ("# %s\n\"\"\"The advanced edition.\"\"\"\n" % SENTINEL).encode(),
    "advanced/src/%s/plug.py" % PACKAGE: PLUG,
    "advanced/gui/ArmingPage.cs": PAGE,
    "advanced/skills/%s/SKILL.md" % SKILL: ("<!-- %s -->\n# The advanced skill\n" % SENTINEL).encode(),
    "advanced/src/%s/empty.py" % PACKAGE: b"",
    "advanced/src/%s/codex/legacy/data/codex_compat.json" % PACKAGE: REGISTRY,
}
CORE_PYTHON = ["class Plug:\n    edition = 'standard'\n    PLUG_API = 1\n\n    def create(self): return 1\n",
               "def tick(view):\n    return view\n"]
CORE_CSHARP = ["namespace AntigravityAutoResume { internal sealed partial class SettingsForm {"
               " partial void DashboardBuilt(); string page = \"Overview\"; } }"]
MANIFEST = {"name": "antigravity-auto-resume", "version": "0.6.11",
            "interface": {"displayName": "Antigravity Auto Resume", "shortDescription": "Auto-resume"}}


def manifest(display: str) -> bytes:
    document = json.loads(json.dumps(MANIFEST))
    document["interface"]["displayName"] = display
    return (json.dumps(document, indent=2, ensure_ascii=False) + "\n").encode("utf-8")


def inventory() -> audit.Inventory:
    return audit.Inventory.build(ADVANCED_FILES, CORE_PYTHON, CORE_CSHARP)


def pair() -> tuple[dict, dict]:
    """A clean standard archive and the advanced one beside it, as entry -> bytes."""
    standard = {
        "Install.cmd": b"@echo off\r\n",
        "install/install.ps1": ("$package = Join-Path $Src '%s'\r\n" % PACKAGE).encode(),
        audit.WINDOW: b"MZ\x00\x00the standard window\x00Overview",
        "payload/antigravity-auto-resume.ico": b"\x00\x00\x01\x00an icon",
        "payload/app/plugin/plugin.json": manifest("Antigravity Auto Resume"),
        "payload/app/src/antigravity_auto_resume/edition.py": ('ADVANCED_PACKAGE = "%s"\n' % PACKAGE).encode(),
        "payload/app/src/antigravity_auto_resume/engine.py": b"def tick(view):\n    return view\n",
        "payload/app/src/antigravity_auto_resume/__init__.py": b"",
        LAUNCHER: b"MZ\x00\x00the launcher",
        "payload/runtime/python.exe": b"MZ\x00\x00python",
    }
    advanced = dict(standard)
    advanced[audit.WINDOW] = b"MZ\x00\x00the advanced window\x00ArmingPage"
    advanced["payload/app/plugin/plugin.json"] = manifest("Antigravity Auto Resume Advanced")
    advanced["payload/app/src/%s/__init__.py" % PACKAGE] = ADVANCED_FILES["advanced/src/%s/__init__.py" % PACKAGE]
    advanced["payload/app/src/%s/plug.py" % PACKAGE] = PLUG
    # The Codex Compatibility Registry's baseline, the advanced edition's own since step 7 (REQUIRED_ADVANCED_FILES).
    advanced["payload/app/src/%s/codex/legacy/data/codex_compat.json" % PACKAGE] = REGISTRY
    advanced["payload/app/skills/%s/SKILL.md" % SKILL] = ADVANCED_FILES["advanced/skills/%s/SKILL.md" % SKILL]
    return standard, advanced


def write_zip(path: Path, entries: dict) -> Path:
    # A fixed time per entry: writestr with a bare name stamps the clock, so two archives of the same
    # entries differed whenever writing them crossed an even second (a slow CI lane, 2026-09-28).
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as bundle:
        for name, data in entries.items():
            bundle.writestr(zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0)), data,
                            compress_type=zipfile.ZIP_DEFLATED)
    return path


class InventoryTests(unittest.TestCase):
    """What the audit looks for, from what the advanced tree declares and the core does not."""

    def setUp(self):
        self.tree = inventory()

    def test_the_names_are_the_ones_only_the_advanced_tree_has(self):
        self.assertEqual(self.tree.names, {PACKAGE, SKILL, SENTINEL, "AdvancedPlug", "ARMING_LIMIT"})

    def test_the_cores_words_and_plain_words_are_not_its(self):
        """`create` and `edition` are English as often as code; PLUG_API and DashboardBuilt are
        the core's own, declared where the advanced edition plugs in."""
        for name in ("create", "edition", "paths", "PLUG_API", "tick", "empty"):
            self.assertNotIn(name, self.tree.names)
        for name in ("SettingsForm", "DashboardBuilt", "partial", "WordsInAComment"):
            self.assertNotIn(name, self.tree.window)

    def test_an_english_word_in_a_capital_or_in_capitals_is_not_a_name(self):
        """`Registry`, `Runtime`, `Verdict` and SQL's `VALUES` are words a standard file says
        in a sentence or a statement; a name the advanced tree alone can have is joined -
        CamelCase, an underscore, a digit - and still found."""
        declared = ("# %s\nclass Registry:\n    pass\n\nclass Runtime:\n    pass\n\n"
                    "VALUES = CATALOGS = Unreadable = 1\n\nclass CapabilityRegistry:\n"
                    "    VALUE_WORDS = 2\n    Stage2 = 3\n" % SENTINEL).encode("utf-8")
        tree = audit.Inventory.build({"advanced/src/%s/registry.py" % PACKAGE: declared}, CORE_PYTHON)
        for word in ("Registry", "Runtime", "VALUES", "CATALOGS", "Unreadable"):
            self.assertNotIn(word, tree.names)
        for name in ("CapabilityRegistry", "VALUE_WORDS", "Stage2"):
            self.assertIn(name, tree.names)

    def test_a_name_the_standard_library_gives_a_module_is_not_an_advanced_name(self):
        """The bundled runtime spells its own module names (python313.zip's _pyrepl/mypy.ini says
        `_overlapped`), so an advanced helper named like one must not make the standard archive a leak."""
        declared = ("# %s\ndef _overlapped():\n    pass\n\ndef _pipe_frame():\n    pass\n" % SENTINEL).encode("utf-8")
        tree = audit.Inventory.build({"advanced/src/%s/codex/ipc.py" % PACKAGE: declared}, CORE_PYTHON)
        self.assertNotIn("_overlapped", tree.names)
        self.assertIn("_pipe_frame", tree.names)

    def test_a_capitalised_word_is_looked_for_among_codes_identifiers_and_nowhere_else(self):
        """Such a word is English as often as a name, so no text is searched for it - but the
        advanced tree's vocabulary enums and its tables are declared by such words, and one of
        them copied alone into core source had no joined name to be found by. It is found where
        code uses it as an identifier, in Python or PowerShell, and not in their comments,
        strings or docstrings, nor in a document."""
        declared = ("# %s\nclass Verdict:\n    VERIFIED = 'verified'\n\nFAMILIES = (1, 2)\n"
                    "create = records = 1\n" % SENTINEL).encode("utf-8")
        tree = audit.Inventory.build({"advanced/src/%s/vocabulary.py" % PACKAGE: declared},
                                     CORE_PYTHON, CORE_CSHARP)
        self.assertEqual({name for _, name in tree.words}, {"Verdict", "VERIFIED", "FAMILIES"})
        copied = {"payload/app/src/antigravity_auto_resume/verdicts.py":
                  b"class Verdict:\n    VERIFIED = 'verified'\n",
                  "payload/app/src/antigravity_auto_resume/families.py": b"FAMILIES = (1, 2)\n",
                  "payload/app/scripts/families.ps1": b"$FAMILIES = @(1, 2)\r\n"}
        found, _ = audit.check_names(copied, tree)
        self.assertEqual(sorted(found), [
            "(c) payload/app/scripts/families.ps1 spells FAMILIES",
            "(c) payload/app/src/antigravity_auto_resume/families.py spells FAMILIES",
            "(c) payload/app/src/antigravity_auto_resume/verdicts.py spells VERIFIED",
            "(c) payload/app/src/antigravity_auto_resume/verdicts.py spells Verdict"])
        said = {"payload/app/src/antigravity_auto_resume/said.py":
                b'"""The Verdict of a probe."""\n# FAMILIES of standards\nword = "VERIFIED"\n',
                "payload/app/scripts/said.ps1": b"<# The Verdict #>\r\n# FAMILIES\r\n$x = 'VERIFIED'\r\n",
                "payload/app/README.md": b"The Verdict is VERIFIED for these FAMILIES.\n",
                "payload/app/.mcp.json": b'{"Verdict": "VERIFIED"}\n'}
        self.assertEqual(audit.check_names(said, tree)[0], [])

    def test_the_window_is_read_for_its_own_names_and_strings(self):
        self.assertEqual(self.tree.window, {PACKAGE, SKILL, SENTINEL, "ArmingPage"})
        self.assertEqual(self.tree.literals, {"Watch first, then turn on"})

    def test_every_non_empty_file_is_known_by_its_bytes_in_either_line_ending(self):
        import hashlib
        for name, data in ADVANCED_FILES.items():
            with self.subTest(name):
                crlf = data.replace(b"\n", b"\r\n")
                known = hashlib.sha256(data).hexdigest() in self.tree.digests
                self.assertEqual(known, bool(data.strip()), "an empty file is every empty file")
                if data.strip():
                    self.assertIn(hashlib.sha256(crlf).hexdigest(), self.tree.digests)

    def test_the_repositorys_own_tree_is_read_and_loudly(self):
        import hashlib
        tree = audit.inventory()
        self.assertTrue({PACKAGE, SKILL, SENTINEL, "AdvancedPlug"} <= tree.names)
        shipped = audit.tracked(ROOT, *("advanced/" + name for name in audit.SHIPPED))
        self.assertIn("advanced/src/%s/plug.py" % PACKAGE, shipped)
        for name in shipped:
            with self.subTest(name):
                lf = (ROOT / name).read_bytes().replace(b"\r\n", b"\n")
                self.assertIn(hashlib.sha256(lf).hexdigest(), tree.digests)
                self.assertIn(hashlib.sha256(lf.replace(b"\n", b"\r\n")).hexdigest(), tree.digests)
        with tempfile.TemporaryDirectory() as empty, self.assertRaises(SystemExit):
            subprocess.run(["git", "init", "-q", empty], check=True, capture_output=True)
            audit.inventory(Path(empty))


class CleanPairTests(unittest.TestCase):
    def test_a_clean_pair_has_no_finding(self):
        standard, advanced = pair()
        tree = inventory()
        self.assertEqual(audit.check_paths(standard), [])
        self.assertEqual(audit.check_digests(standard, tree), [])
        found, used = audit.check_names(standard, tree)
        self.assertEqual(found, [])
        self.assertEqual(used, {("payload/app/src/antigravity_auto_resume/edition.py", PACKAGE),
                                ("install/install.ps1", PACKAGE)})
        self.assertEqual(audit.check_executables(standard, tree), [])
        self.assertEqual(audit.check_binaries(audit.expand(standard)), [])
        self.assertEqual(audit.check_superset(standard, advanced), [])

    def test_the_whole_audit_reads_the_two_files(self):
        standard, advanced = pair()
        with tempfile.TemporaryDirectory() as work:
            ours = write_zip(Path(work) / "standard.zip", standard)
            theirs = write_zip(Path(work) / "advanced.zip", advanced)
            self.assertEqual(audit.audit(ours, theirs, rebuild=lambda root, where: ours), [])
            # The repository's own plug, which is what audit() reads the advanced tree from.
            real = (ROOT / "advanced" / "src" / PACKAGE / "plug.py").read_bytes()
            broken = write_zip(Path(work) / "broken.zip", dict(standard, **{"payload/app/x.py": real}))
            found = audit.audit(broken, theirs, rebuild=lambda root, where: ours)
            self.assertTrue(any(line.startswith("(b)") for line in found), found)
            self.assertTrue(any(line.startswith("(e)") for line in found), found)

    def test_the_standard_archive_alone_is_held_to_every_check_but_the_comparison(self):
        """A release of the standard edition alone (the maintainer, 2026-12-13) has no advanced archive: the
        standard one is still read against the advanced tree in the repository, and rebuilt without it -
        only (f), which compares the two archives, has nothing to compare."""
        standard, _advanced = pair()
        with tempfile.TemporaryDirectory() as work:
            ours = write_zip(Path(work) / "standard.zip", standard)
            self.assertEqual(audit.audit(ours, None, rebuild=lambda root, where: ours), [])
            real = (ROOT / "advanced" / "src" / PACKAGE / "plug.py").read_bytes()
            broken = write_zip(Path(work) / "broken.zip", dict(standard, **{
                "payload/app/x.py": real, "payload/app/src/%s/y.py" % PACKAGE: b"y = 1\n"}))
            found = audit.audit(broken, None, rebuild=lambda root, where: ours)
            for finding in ("(a)", "(b)", "(e)"):
                with self.subTest(finding):
                    self.assertTrue(any(line.startswith(finding) for line in found), found)
            self.assertFalse(any(line.startswith("(f)") for line in found), found)
            with self.assertRaises(ValueError):
                audit.audit(ours, None, rebuild=lambda root, where: ours, setups=(ours, ours))


class FaultTests(unittest.TestCase):
    """One fault at a time, each caught by its own check and named."""

    def setUp(self):
        self.standard, self.advanced = pair()
        self.tree = inventory()

    def test_a_an_entry_where_the_advanced_files_go(self):
        for name in ("payload/app/src/%s/__init__.py" % PACKAGE,
                     "payload/app/skills/%s/SKILL.md" % SKILL,
                     "Payload/App/Src/%s/plug.py" % PACKAGE.upper(),
                     "payload/app/advanced/src/anything.py",
                     "payload/app/src/elsewhere/%s/x.py" % PACKAGE):
            with self.subTest(name):
                found = audit.check_paths(dict(self.standard, **{name: b"x = 1\n"}))
                self.assertEqual(found, ["(a) %s lies where the advanced edition's files go" % name])

    def test_b_a_file_of_the_advanced_tree_under_another_name(self):
        for data in (PLUG, PLUG.replace(b"\n", b"\r\n")):
            found = audit.check_digests(dict(self.standard, **{"payload/app/src/renamed.txt": data}), self.tree)
            self.assertEqual(found, ["(b) payload/app/src/renamed.txt has the bytes of a file of the advanced tree"])

    def test_c_a_text_entry_that_spells_an_advanced_name(self):
        for name in ("AdvancedPlug", "ARMING_LIMIT", SENTINEL, PACKAGE, SKILL):
            with self.subTest(name):
                entry = "payload/app/src/antigravity_auto_resume/leak.py"
                found, _ = audit.check_names(dict(self.standard, **{entry: ("# %s\n" % name).encode()}), self.tree)
                self.assertEqual(found, ["(c) %s spells %s" % (entry, name)])

    def test_c_an_allowance_is_for_one_name_in_one_entry(self):
        entry = "payload/app/src/antigravity_auto_resume/edition.py"
        spoiled = self.standard[entry] + b"from x import AdvancedPlug\n"
        found, _ = audit.check_names(dict(self.standard, **{entry: spoiled}), self.tree)
        self.assertEqual(found, ["(c) %s spells AdvancedPlug" % entry])

    def test_c_a_name_inside_a_longer_one_is_another_name(self):
        entry = "payload/app/src/antigravity_auto_resume/engine.py"
        found, _ = audit.check_names(dict(self.standard, **{entry: b"AdvancedPlugin = MyAdvancedPlug = 1\n"}),
                                     self.tree)
        self.assertEqual(found, [])

    def test_c_reads_text_and_leaves_binaries_to_d(self):
        found, _ = audit.check_names(dict(self.standard, **{"payload/runtime/x.dll": b"\x00AdvancedPlug"}),
                                     self.tree)
        self.assertEqual(found, [])

    def test_d_an_executable_that_holds_an_advanced_name_or_string(self):
        cases = {
            "ArmingPage": (audit.WINDOW, b"MZ\x00ArmingPage\x00"),
            # As the #US heap holds a literal: a length byte, the UTF-16 text, a flag byte.
            "ArmingPage as UTF-16": (audit.WINDOW, b"MZ\x00\x00\x15" + "ArmingPage".encode("utf-16-le") + b"\x00"),
            "the literal": (audit.WINDOW, b"MZ" + "Watch first, then turn on".encode("utf-16-le")),
            "the sentinel in the launcher": (LAUNCHER, b"MZ" + SENTINEL.encode("utf-16-le")),
        }
        for label, (entry, data) in cases.items():
            with self.subTest(label):
                found = audit.check_executables(dict(self.standard, **{entry: data}), self.tree)
                self.assertEqual(len(found), 1, found)
                self.assertTrue(found[0].startswith("(d) %s holds" % entry), found)

    def test_d_a_longer_name_is_not_the_advanced_one_and_a_missing_window_is_a_finding(self):
        longer = dict(self.standard, **{audit.WINDOW: b"MZ\x00ArmingPageHelper\x00" +
                                        "SmallArmingPage".encode("utf-16-le")})
        self.assertEqual(audit.check_executables(longer, self.tree), [])
        missing = dict(self.standard)
        del missing[audit.WINDOW]
        self.assertEqual(audit.check_executables(missing, self.tree),
                         ["(d) the standard archive has no %s to read" % audit.WINDOW])

    def test_d_reads_only_our_executables(self):
        runtime = dict(self.standard, **{"payload/runtime/python.exe": b"MZ\x00ArmingPage\x00"})
        self.assertEqual(audit.check_executables(runtime, self.tree), [])

    def zipped(self, members, method=zipfile.ZIP_DEFLATED) -> bytes:
        data = io.BytesIO()
        with zipfile.ZipFile(data, "w", method) as bundle:
            for name, content in members.items():
                bundle.writestr(name, content)
        return data.getvalue()

    def test_g_a_zipped_copy_of_the_package_is_opened_and_read_as_entries_are(self):
        """Stored or deflated, and under a name of any kind: its files are there as they are,
        and (a), (b) and (g) find them where they would find the files."""
        entry = "payload/app/assets/data.zip"
        for method in (zipfile.ZIP_DEFLATED, zipfile.ZIP_STORED):
            with self.subTest(method=method):
                data = self.zipped({"%s/plug.py" % PACKAGE: PLUG, "renamed/data.txt": PLUG}, method)
                opened = audit.expand(dict(self.standard, **{entry: data}))
                self.assertEqual(audit.check_paths(opened),
                                 ["(a) %s/%s/plug.py lies where the advanced edition's files go"
                                  % (entry, PACKAGE)])
                self.assertEqual(len(audit.check_digests(opened, self.tree)), 2)
                self.assertIn("(g) %s holds %s" % (entry, PACKAGE), audit.check_binaries(opened))
                inside = audit.expand({"outer.zip": self.zipped({"inner.pyz": data})})
                self.assertEqual(len(audit.check_digests(inside, self.tree)), 2, "an archive in an archive")

    def test_g_compiled_python_outside_the_runtime_and_a_name_in_a_binary(self):
        """A module compiled under a neutral name keeps no name of the package, so bytecode is
        refused outside the runtime, whose standard library is the only compiled Python shipped."""
        import importlib.util
        import marshal
        pyc = importlib.util.MAGIC_NUMBER + b"\x00" * 12 + marshal.dumps(compile(PLUG, "extra.py", "exec"))
        runtime = self.zipped({"encodings/__init__.pyc": pyc})
        found = audit.check_binaries(audit.expand(dict(self.standard, **{
            "payload/app/src/antigravity_auto_resume/_x.pyc": pyc,
            "payload/app/assets/renamed.bin": pyc,
            "payload/app/assets/strings.dat": b"\x00\x01" + SKILL.encode("utf-16-le"),
            "payload/runtime/python313.zip": runtime})))
        self.assertEqual(sorted(found), [
            "(g) payload/app/assets/renamed.bin is compiled Python outside the runtime",
            "(g) payload/app/assets/strings.dat holds %s" % SKILL,
            "(g) payload/app/src/antigravity_auto_resume/_x.pyc is compiled Python outside the runtime"])

    def test_g_an_archive_the_audit_cannot_open_proves_nothing(self):
        data = bytearray(self.zipped({"a.txt": b"x" * 4096}))
        data[40] ^= 0xFF                                   # inside the member's compressed bytes
        found = audit.check_binaries(audit.expand(dict(self.standard, **{"payload/app/x.zip": bytes(data)})))
        self.assertEqual(found, ["(g) payload/app/x.zip is an archive the audit cannot open"])

    def test_e_the_same_file_or_a_list_of_what_differs(self):
        with tempfile.TemporaryDirectory() as work:
            ours = write_zip(Path(work) / "a.zip", self.standard)
            again = write_zip(Path(work) / "b.zip", self.standard)
            self.assertEqual(audit.check_rebuild(ours, again), [])
            other = dict(self.standard, **{"payload/app/src/antigravity_auto_resume/engine.py": b"changed\n",
                                           "payload/app/extra.txt": b"x"})
            changed = write_zip(Path(work) / "c.zip", other)
            found = audit.check_rebuild(ours, changed)
            self.assertTrue(found[0].startswith("(e) the standard archive is not the one built"), found)
            self.assertEqual(found[1:], ["(e)   payload/app/extra.txt: only in the rebuild",
                                         "(e)   payload/app/src/antigravity_auto_resume/engine.py: differs"])

    def test_f_every_way_the_advanced_archive_can_be_more_than_the_standard_one_plus_its_own(self):
        manifest_entry = "payload/app/plugin/plugin.json"
        engine = "payload/app/src/antigravity_auto_resume/engine.py"
        wrong_name = json.loads(self.advanced[manifest_entry])
        wrong_name["interface"]["displayName"] = "Antigravity Auto Resume Pro"
        more = json.loads(self.advanced[manifest_entry])
        more["version"] = "0.6.12"
        cases = {
            "missing": ({engine: None}, "(f) %s is missing from the advanced archive" % engine),
            "differs": ({engine: b"def tick(view):\n    return None\n"},
                        "(f) %s differs in the advanced archive" % engine),
            "display name": ({manifest_entry: json.dumps(wrong_name, indent=2).encode() + b"\n"},
                             "(f) the advanced manifest's display name is not 'Antigravity Auto Resume Advanced'"),
            "more than the name": ({manifest_entry: json.dumps(more, indent=2).encode() + b"\n"},
                                   "(f) the manifests differ in more than the display name"),
            "added elsewhere": ({"payload/app/src/antigravity_auto_resume/armed.py": b"x = 1\n"},
                                "(f) the advanced archive adds payload/app/src/antigravity_auto_resume/armed.py "
                                "outside its own places"),
            "no plug": ({"payload/app/src/%s/plug.py" % PACKAGE: None},
                        "(f) the advanced archive has no payload/app/src/%s/plug.py" % PACKAGE),
        }
        for label, (change, expected) in cases.items():
            with self.subTest(label):
                advanced = dict(self.advanced)
                for name, data in change.items():
                    if data is None:
                        del advanced[name]
                    else:
                        advanced[name] = data
                self.assertEqual(audit.check_superset(self.standard, advanced), [expected])

    def test_f_the_window_is_each_editions_own(self):
        self.assertNotEqual(self.standard[audit.WINDOW], self.advanced[audit.WINDOW])
        self.assertEqual(audit.check_superset(self.standard, self.advanced), [])


class Repository:
    """A small repository to rebuild from, with a stand-in build: make_gui.ps1 does nothing, and
    make_release.py zips every file of the tree it is in but build/, advanced/ included if it is
    there - so the rebuild's archive shows exactly what the tree held."""

    FAKE_RELEASE = (
        "import argparse, json, pathlib, zipfile\n"
        "root = pathlib.Path(__file__).resolve().parents[1]\n"
        "parser = argparse.ArgumentParser()\n"
        "parser.add_argument('--edition')\n"
        "parser.add_argument('--output')\n"
        "args = parser.parse_args()\n"
        "version = json.loads((root / 'plugin' / 'plugin.json').read_text())['version']\n"
        "out = pathlib.Path(args.output)\n"
        "out.mkdir(parents=True, exist_ok=True)\n"
        "with zipfile.ZipFile(out / ('AntigravityAutoResume-v%s-win-x64.zip' % version), 'w') as bundle:\n"
        "    for path in sorted(root.rglob('*')):\n"
        "        if path.is_file() and path.relative_to(root).parts[0] != 'build':\n"
        "            bundle.writestr(path.relative_to(root).as_posix(), path.read_bytes())\n"
    )

    def __init__(self, root: Path):
        self.root = root
        root.mkdir()
        hooks = root.parent / "nohooks"
        hooks.mkdir()
        self.git("init", "-q", "-b", "main")
        for key, value in (("user.name", "t"), ("user.email", "t@example.invalid"), ("core.autocrlf", "false"),
                           ("commit.gpgsign", "false"), ("core.hooksPath", str(hooks))):
            self.git("config", key, value)
        self.write({"plugin/plugin.json": b'{"version": "9.9.9"}',
                    "src/antigravity_auto_resume/engine.py": b"committed = True\n",
                    "advanced/src/%s/plug.py" % PACKAGE: PLUG,
                    "build/make_gui.ps1": b"param([string]$Root)\r\n",
                    "build/make_release.py": self.FAKE_RELEASE.encode()})
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "a commit to rebuild")

    def write(self, files: dict) -> None:
        for name, data in files.items():
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_bytes(data)

    def git(self, *args: str) -> None:
        done = subprocess.run(["git", "-C", str(self.root), *args], capture_output=True,
                              env=dict(os.environ, GIT_CONFIG_NOSYSTEM="1"))
        if done.returncode != 0:
            raise AssertionError("git %s: %s" % (" ".join(args), done.stderr.decode("utf-8", "replace")))


@unittest.skipUnless(POWERSHELL.is_file(), "the rebuild runs make_gui.ps1, which needs PowerShell")
class RebuildTests(unittest.TestCase):
    """(e) builds from the commit, never the working tree, and never with advanced/ in it."""

    def test_the_rebuild_is_of_the_commit_with_advanced_deleted(self):
        with tempfile.TemporaryDirectory() as work:
            repository = Repository(Path(work) / "repository")
            # Neither an edit nor an untracked file is what the commit holds.
            repository.write({"src/antigravity_auto_resume/engine.py": b"committed = False\n",
                              "src/antigravity_auto_resume/untracked.py": b"stray = 1\n"})
            (Path(work) / "rebuild").mkdir()
            archive = audit.rebuild_standard(repository.root, Path(work) / "rebuild")
            self.assertEqual(archive.name, make_release.archive_name("standard", "9.9.9"))
            built = audit.entries(archive)
            self.assertEqual(sorted(built), ["plugin/plugin.json", "src/antigravity_auto_resume/engine.py"])
            self.assertEqual(built["src/antigravity_auto_resume/engine.py"], b"committed = True\n")


class AllowanceTests(unittest.TestCase):
    """The allowances, held to the files the standard build ships: each is needed, and nothing
    else the build copies spells an advanced name or holds an advanced file."""

    @classmethod
    def setUpClass(cls):
        cls.work = Path(tempfile.mkdtemp(prefix="edition-allowances-"))
        make_release.collect_app(cls.work)
        make_release.collect_launchers(cls.work)
        make_release.declare_mcp_server(cls.work)
        cls.shipped = {path.relative_to(cls.work).as_posix(): path.read_bytes()
                       for path in sorted(cls.work.rglob("*")) if path.is_file()}
        cls.tree = audit.inventory()

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.work, ignore_errors=True)

    def test_what_the_standard_build_copies_is_read(self):
        self.assertIn("payload/app/src/antigravity_auto_resume/edition.py", self.shipped)
        self.assertIn("install/install.ps1", self.shipped)
        self.assertGreater(len(self.shipped), 150, "the copy itself looks wrong")

    def test_every_allowance_is_needed_and_nothing_else_is_named(self):
        found, used = audit.check_names(self.shipped, self.tree)
        self.assertEqual(found, [])
        self.assertEqual(used, set(audit.ALLOWED))
        for (entry, name), reason in audit.ALLOWED.items():
            with self.subTest(entry):
                self.assertTrue(reason.strip())
                if name == SKILL:
                    # One more name, in one file: what the bootstrap refuses to find in a
                    # standard archive. Nothing reads it to decide which edition anything is.
                    self.assertEqual(entry, "payload/app/scripts/bootstrap.ps1")
                    continue
                self.assertEqual(name, PACKAGE, "only the package's name tells one edition from the other")

    def test_nothing_shipped_lies_where_the_advanced_files_go_or_is_one_of_them(self):
        self.assertEqual(audit.check_paths(self.shipped), [])
        self.assertEqual(audit.check_digests(self.shipped, self.tree), [])


@unittest.skipUnless(CSC.is_file(), "the in-box C# compiler is not available")
class SetupProgramTests(unittest.TestCase):
    """(h), on setup programs built by build/make_setup.py around the small archives above: each carries
    its own edition's archive, and the standard one holds nothing of the advanced edition outside it."""

    @classmethod
    def setUpClass(cls):
        cls.work = Path(tempfile.mkdtemp(prefix="edition-setups-"))
        standard, advanced = pair()
        cls.standard_zip = write_zip(cls.work / "standard.zip", standard)
        cls.advanced_zip = write_zip(cls.work / "advanced.zip", advanced)
        cls.standard = make_setup.build(cls.standard_zip, cls.work, "standard", "0.6.11")
        cls.advanced = make_setup.build(cls.advanced_zip, cls.work, "advanced", "0.6.11")
        cls.tree = inventory()

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.work, ignore_errors=True)

    def check(self, standard_setup: bytes, advanced_setup: bytes | None = None) -> list:
        return audit.check_setups(self.standard_zip.read_bytes(), self.advanced_zip.read_bytes(), standard_setup,
                                  advanced_setup or self.advanced.read_bytes(), self.tree)

    def test_h_a_clean_pair_has_no_finding(self):
        self.assertEqual(self.check(self.standard.read_bytes()), [])

    def test_h_a_setup_program_around_the_other_editions_archive(self):
        swapped = make_setup.build(self.advanced_zip, self.work / "swapped", "standard", "0.6.11").read_bytes()
        self.assertEqual(self.check(swapped), [
            "(h) the standard setup program does not carry the standard archive byte for byte",
            "(h) the standard setup program does not hold the standard archive's SHA-256",
            "(h) the standard setup program holds the advanced archive's SHA-256"])
        self.assertEqual(self.check(self.standard.read_bytes(), self.standard.read_bytes()), [
            "(h) the advanced setup program does not carry the advanced archive byte for byte",
            "(h) the advanced setup program does not hold the advanced archive's SHA-256"])

    def test_h_a_name_or_a_literal_of_the_advanced_edition_outside_the_archive(self):
        image = self.standard.read_bytes()
        # The package's name is the edition machinery's (audit.SETUP_ALLOWED, the installer window); the skill's is
        # the strong name nothing of the standard edition holds.
        self.assertEqual(audit.SETUP_ALLOWED, {PACKAGE: audit.INSTALLER_WINDOW})
        self.assertEqual(audit.EXECUTABLE_ALLOWED, {(audit.WINDOW, PACKAGE): audit.INSTALLER_WINDOW})
        self.assertTrue(audit.INSTALLER_WINDOW.strip())
        for added, finding in ((SKILL.encode("utf-8"), "(h) the standard setup program holds %s" % SKILL),
                               ("ArmingPage".encode("utf-16-le"), "(h) the standard setup program holds ArmingPage"),
                               ("Watch first, then turn on".encode("utf-16-le"),
                                "(h) the standard setup program holds the literal 'Watch first, then turn on'")):
            with self.subTest(finding):
                self.assertEqual(self.check(image + added), [finding])

    def test_h_what_is_no_setup_program_proves_nothing(self):
        found = self.check(b"MZ" + bytes(100))
        self.assertEqual(len(found), 1)
        self.assertTrue(found[0].startswith("(h) the standard setup program: not a setup program"), found)

    def test_h_the_rebuild_is_the_same_file_or_a_finding(self):
        self.assertEqual(audit.check_setup_rebuild(self.standard, self.standard), [])
        self.assertEqual(audit.check_setup_rebuild(self.standard, self.advanced),
                         ["(h) %s is not the one built again from `git archive HEAD` without advanced/"
                          % self.standard.name])
        self.assertEqual(audit.check_setup_rebuild(self.standard, self.work / "nothing.exe"),
                         ["(h) the rebuild made no nothing.exe"])

    def test_h_the_standard_setup_program_alone(self):
        """With no advanced archive and setup program (a release of the standard edition alone), the
        standard setup program is held to everything it was, bar the advanced archive's digest."""
        alone = lambda image: audit.check_setups(  # noqa: E731
            self.standard_zip.read_bytes(), None, image, None, self.tree)
        self.assertEqual(alone(self.standard.read_bytes()), [])
        swapped = make_setup.build(self.advanced_zip, self.work / "swapped-alone", "standard", "0.6.11").read_bytes()
        self.assertEqual(alone(swapped), [
            "(h) the standard setup program does not carry the standard archive byte for byte",
            "(h) the standard setup program does not hold the standard archive's SHA-256"])
        self.assertEqual(alone(self.standard.read_bytes() + SKILL.encode("utf-8")),
                         ["(h) the standard setup program holds %s" % SKILL])
        with self.assertRaises(ValueError):
            audit.check_setups(self.standard_zip.read_bytes(), self.advanced_zip.read_bytes(),
                               self.standard.read_bytes(), None, self.tree)
        rebuild = lambda root, where: self.standard_zip  # noqa: E731 - its folder holds the standard setup
        self.assertEqual(audit.audit(self.standard_zip, None, rebuild=rebuild, setups=(self.standard,)), [])
        found = audit.audit(self.standard_zip, None, rebuild=rebuild, setups=(self.advanced,))
        self.assertTrue(found and all(line.startswith("(h)") for line in found), found)

    def test_h_the_whole_audit_reads_the_setup_programs(self):
        setups = (self.standard, self.advanced)
        rebuild = lambda root, where: self.standard_zip  # noqa: E731 - its folder holds the standard setup
        self.assertEqual(audit.audit(self.standard_zip, self.advanced_zip, rebuild=rebuild, setups=setups), [])
        found = audit.audit(self.standard_zip, self.advanced_zip, rebuild=rebuild, setups=setups[::-1])
        self.assertTrue(found and all(line.startswith("(h)") for line in found), found)


class CommandLineTests(unittest.TestCase):
    def test_it_wants_both_archives(self):
        with tempfile.TemporaryDirectory() as empty, self.assertRaises(SystemExit) as refused:
            audit.main(["--dist", empty])
        self.assertIn("build both editions first", str(refused.exception))

    def test_it_wants_both_setup_programs(self):
        release = make_release.version()
        with tempfile.TemporaryDirectory() as dist:
            for edition in make_release.EDITIONS:
                write_zip(Path(dist) / make_release.archive_name(edition, release), {"x": b""})
            with self.assertRaises(SystemExit) as refused:
                audit.main(["--dist", dist])
        self.assertIn(make_setup.setup_name("standard", release), str(refused.exception))
        self.assertIn("builds it beside its archive", str(refused.exception))

    def test_standard_only_wants_the_standard_archive_and_setup_program_and_nothing_advanced(self):
        """--standard-only, for a release of the standard edition alone (the maintainer, 2026-12-13): it
        asks for the standard archive, then the standard setup program beside it, and never for an
        advanced file - where the two-edition audit stops at the missing advanced archive."""
        release = make_release.version()
        with tempfile.TemporaryDirectory() as empty, self.assertRaises(SystemExit) as refused:
            audit.main(["--standard-only", "--dist", empty])
        self.assertIn("build the standard edition first", str(refused.exception))
        with tempfile.TemporaryDirectory() as dist:
            write_zip(Path(dist) / make_release.archive_name("standard", release), {"x": b""})
            with self.assertRaises(SystemExit) as refused:
                audit.main(["--dist", dist])
            self.assertIn(make_release.archive_name("advanced", release), str(refused.exception))
            with self.assertRaises(SystemExit) as refused:
                audit.main(["--standard-only", "--dist", dist])
            self.assertIn(make_setup.setup_name("standard", release), str(refused.exception))
            self.assertNotIn("dvanced", str(refused.exception))


class AdvancedStandsAloneTests(unittest.TestCase):
    """Step 7 of the runtime switch: the advanced edition no longer imports the standard edition's Codex code. Its
    Codex adapters and registry are its own (antigravity_auto_resume_advanced/codex/legacy/), so the standard
    edition can drop Codex without taking an advanced feature with it."""
    ADVANCED = ROOT / "advanced" / "src"
    FORBIDDEN = re.compile(r"^antigravity_auto_resume\.(codex|codex_link|compatio)(\.|$)")

    @classmethod
    def targets(cls, text):
        found = set()
        for node in ast.walk(ast.parse(text)):
            if isinstance(node, ast.Import):
                found.update(alias.name for alias in node.names)
            elif isinstance(node, ast.ImportFrom) and not node.level and node.module:
                found.add(node.module)
                found.update(node.module + "." + alias.name for alias in node.names)
        return found

    def test_nothing_under_advanced_src_imports_the_standard_codex_code(self):
        files = sorted(self.ADVANCED.rglob("*.py"))
        self.assertGreater(len(files), 50, "the scan found too few files to mean anything")
        found = sorted((path.relative_to(ROOT).as_posix(), target) for path in files
                       for target in self.targets(path.read_text(encoding="utf-8"))
                       if self.FORBIDDEN.match(target))
        self.assertEqual(found, [], "an advanced module imports the standard edition's Codex code")

    def test_the_rule_sees_each_form_of_import(self):
        for text in ("import antigravity_auto_resume.codex\n", "from antigravity_auto_resume.codex import pairing\n",
                     "from antigravity_auto_resume import codex\n", "def f():\n    from antigravity_auto_resume import compatio\n",
                     "from antigravity_auto_resume.codex_link import open_in_codex\n"):
            with self.subTest(text):
                self.assertTrue([t for t in self.targets(text) if self.FORBIDDEN.match(t)])
        self.assertFalse([t for t in self.targets("from antigravity_auto_resume_advanced.codex.legacy import pairing\n"
                                                  "from antigravity_auto_resume import config\n")
                          if self.FORBIDDEN.match(t)])


if __name__ == "__main__":
    unittest.main()
