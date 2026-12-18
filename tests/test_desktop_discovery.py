"""Which Antigravity Desktop executable the compatibility verdict reads (compat/probes.py find_desktop).

The maintainer, 2026-12-14 ("코덱스는 다른 폴더에 있어도 알아서 위치 찾지 않나?"): as v0.6.26 found the Codex engine
the app ran wherever it was installed (and the one the app ran where several passed), the Desktop's version is read from the
Antigravity.exe the running app runs, where exactly one signed by Google runs; otherwise from the default folder's,
where it is there and signed; otherwise from none, and the verdict is UNKNOWN (the gate's side: an unknown version
holds the send with engine_unknown, tests/test_desktop_runtime.py).

Fakes only: no test here lists this PC's processes or reads the signature of a real Antigravity executable. The
process list, the signature check and the default folder are handed in; win/kernel.images_named is driven through a
stand-in kernel; and the run's guard (tests/no_real_codex.py) answers that no Antigravity.exe runs at all.
"""
from __future__ import annotations

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from antigravity_auto_resume.compat import desktopdata, probes
from antigravity_auto_resume.compat.probes import DEFAULT_FOLDER, NONE, RUNNING, DesktopFound
from antigravity_auto_resume.domain.errors import AdapterError
from antigravity_auto_resume.win import kernel

ELSEWHERE = Path(r"C:\Users\Example User\Apps\Antigravity\Antigravity.exe")
OTHER = Path(r"C:\Users\Example User\Other\Antigravity\Antigravity.exe")
FOLDER = Path(r"C:\Users\Example User\AppData\Local\Programs\Antigravity\Antigravity.exe")


def signed_only(*paths):
    names = {os.path.normcase(str(path)) for path in paths}
    asked = []

    def signed(path):
        asked.append(Path(path))
        return os.path.normcase(str(path)) in names
    signed.asked = asked
    return signed


def find(running, signed, default=FOLDER):
    return probes.find_desktop(running=lambda: list(running), signed=signed, default=lambda: default)


class FindTests(unittest.TestCase):
    def test_the_running_apps_signed_executable_wins_over_the_default_folder(self):
        found = find([str(ELSEWHERE)], signed_only(ELSEWHERE, FOLDER))
        self.assertEqual(found, DesktopFound(ELSEWHERE, RUNNING))

    def test_an_unsigned_running_executable_is_ignored(self):
        self.assertEqual(find([str(ELSEWHERE)], signed_only(FOLDER)), DesktopFound(FOLDER, DEFAULT_FOLDER))
        self.assertEqual(find([str(ELSEWHERE)], signed_only()), DesktopFound(None, NONE))
        # Beside a signed one it is not a second choice: the signed one is the answer.
        self.assertEqual(find([str(OTHER), str(ELSEWHERE)], signed_only(ELSEWHERE)),
                         DesktopFound(ELSEWHERE, RUNNING))

    def test_two_signed_running_executables_are_ambiguous_and_the_default_folder_is_read(self):
        signed = signed_only(ELSEWHERE, OTHER, FOLDER)
        self.assertEqual(find([str(ELSEWHERE), str(OTHER)], signed), DesktopFound(FOLDER, DEFAULT_FOLDER))
        # And with no signed default folder, none: ambiguity is never settled by a guess.
        self.assertEqual(find([str(ELSEWHERE), str(OTHER)], signed_only(ELSEWHERE, OTHER)), DesktopFound(None, NONE))
        self.assertEqual(find([str(ELSEWHERE), str(OTHER)], signed, default=None), DesktopFound(None, NONE))

    def test_neither_a_running_nor_a_default_executable_is_none(self):
        self.assertEqual(find([], signed_only(ELSEWHERE)), DesktopFound(None, NONE))
        self.assertEqual(find([], signed_only(FOLDER), default=None), DesktopFound(None, NONE))

    def test_one_file_many_processes_is_one_executable(self):
        """The Electron app runs many Antigravity.exe processes from one file; spelled with any case, it is one."""
        spellings = [str(ELSEWHERE), str(ELSEWHERE).upper(), str(ELSEWHERE).lower(), str(ELSEWHERE)]
        signed = signed_only(ELSEWHERE)
        self.assertEqual(find(spellings, signed), DesktopFound(ELSEWHERE, RUNNING))
        self.assertEqual(len(signed.asked), 1, "each file is checked once")

    def test_a_process_list_or_a_signature_check_that_fails_is_no_answer(self):
        def broken():
            raise AdapterError("process_inventory_unavailable")
        self.assertEqual(probes.find_desktop(running=broken, signed=signed_only(FOLDER), default=lambda: FOLDER),
                         DesktopFound(FOLDER, DEFAULT_FOLDER))

        def refuses(path):
            raise AdapterError("signature_unreadable")
        self.assertEqual(find([str(ELSEWHERE)], refuses), DesktopFound(None, NONE))

    def test_the_default_folder_is_the_installers_under_an_absolute_local_appdata(self):
        local = r"C:\Users\Example User\AppData\Local"
        with patch.dict(os.environ, {"LOCALAPPDATA": local}):
            self.assertEqual(probes.default_executable(), FOLDER)
        for value in ("", r"relative\AppData"):
            with self.subTest(value=value), patch.dict(os.environ, {"LOCALAPPDATA": value}):
                self.assertIsNone(probes.default_executable())

    def test_the_running_list_is_the_kernels_list_of_antigravity_exe(self):
        with patch.object(kernel, "images_named", return_value=[str(ELSEWHERE)]) as named:
            self.assertEqual(probes.running_desktops(), [str(ELSEWHERE)])
        named.assert_called_once_with("Antigravity.exe")


class VersionTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()

    def test_the_version_is_read_from_the_executable_chosen(self):
        exe = self.root / "Antigravity.exe"
        exe.write_bytes(b"MZ")
        read = []
        with patch.object(probes, "_file_version", side_effect=lambda path: read.append(path) or "2.38.0"):
            self.assertEqual(probes.desktop_version(DesktopFound(exe, RUNNING)), "2.38.0")
            self.assertIsNone(probes.desktop_version(DesktopFound(None, NONE)))
            self.assertIsNone(probes.desktop_version(DesktopFound(self.root / "gone.exe", RUNNING)))
        self.assertEqual(read, [exe])

    def test_a_signature_is_checked_again_only_when_the_file_changes(self):
        from antigravity_auto_resume.antigravity import binary

        exe = self.root / "Antigravity.exe"
        exe.write_bytes(b"MZ")
        with patch.object(binary, "verify_desktop_binary", return_value=(True, "verified")) as verify, \
                patch.dict(probes._signed_seen, clear=True):
            self.assertTrue(probes.signed_desktop(exe))
            self.assertTrue(probes.signed_desktop(exe))
            self.assertEqual(verify.call_count, 1)
            exe.write_bytes(b"MZ, replaced by an update")
            verify.return_value = (False, "unexpected_signer")
            self.assertFalse(probes.signed_desktop(exe))
            self.assertEqual(verify.call_count, 2)
            self.assertFalse(probes.signed_desktop(self.root / "missing.exe"))
            self.assertEqual(verify.call_count, 2, "a file that is not there is not checked")


class VerdictTests(unittest.TestCase):
    def setUp(self):
        from antigravity_auto_resume import config

        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.paths = config.Paths(self.root / "product")
        self.paths.ensure()
        self.enterContext(patch.object(desktopdata, "BUNDLED_DESKTOP_DATA",
                                       Path(__file__).resolve().parent / "fixtures" / "antigravity_compat_frozen.json"))

    def test_the_verdict_reads_again_when_another_executable_is_chosen(self):
        """Two files alike in size and time: the change of path alone is a change."""
        first, second = self.root / "a" / "Antigravity.exe", self.root / "b" / "Antigravity.exe"
        for exe in (first, second):
            exe.parent.mkdir()
            exe.write_bytes(b"MZ")
            os.utime(exe, ns=(1_700_000_000_000_000_000, 1_700_000_000_000_000_000))
        chosen = {"now": DesktopFound(first, DEFAULT_FOLDER)}
        versions = {first: "2.38.0", second: "2.39.0"}
        said = []
        verdict = desktopdata.DesktopVerdict(self.paths, log=said.append, executable=lambda: chosen["now"])
        with patch.object(probes, "_file_version", side_effect=lambda path: versions[path]) as read:
            self.assertEqual(verdict.word(), "COMPATIBLE")
            verdict.word()
            self.assertEqual(read.call_count, 1)
            chosen["now"] = DesktopFound(second, RUNNING)
            verdict.word()
            self.assertEqual(read.call_count, 2)
        self.assertEqual(said[-2:], ["compatibility: COMPATIBLE for Desktop 2.38.0 (default folder; data bundled #1)",
                                     "compatibility: COMPATIBLE for Desktop 2.39.0 (running app; data bundled #1)"])

    def test_with_no_executable_the_verdict_is_unknown(self):
        verdict = desktopdata.DesktopVerdict(self.paths, executable=lambda: DesktopFound(None, NONE))
        self.assertEqual(verdict.gate_word(), "unknown")

    def test_by_default_the_verdict_asks_the_discovery(self):
        with patch.object(probes, "find_desktop", return_value=DesktopFound(None, NONE)) as asked:
            self.assertEqual(desktopdata.DesktopVerdict(self.paths).gate_word(), "unknown")
        asked.assert_called_once_with()


class StillTests(unittest.TestCase):
    """A picture's capture pins the Desktop the view reports (compat/views.py STILL_DESKTOP) - the running app's, at
    the version it names - so no capture looks at the Desktop of the PC it runs on; and the view alone reads it."""

    setUp = VerdictTests.setUp

    def view(self, value):
        from antigravity_auto_resume.compat import views

        with patch.dict(os.environ, {views.STILL_DESKTOP: value}):
            return views.desktop_view(self.paths, None, private=False, relay_state=("off", None))

    def test_a_capture_pins_the_running_app_at_its_version(self):
        with patch.object(probes, "find_desktop", side_effect=AssertionError("the live choice was made")):
            view = self.view("2.38.0")
        self.assertEqual((view["app"], view["version"], view["version_source"], view["compatibility"]),
                         ("Antigravity", "2.38.0", RUNNING, "COMPATIBLE"))

    def test_anything_but_a_version_is_the_live_choice(self):
        for value in ("", "2.38", "02.38.0", "2.38.0 ", "2.38.0.0", "latest"):
            with self.subTest(value=value), \
                    patch.object(probes, "find_desktop", return_value=DesktopFound(None, NONE)) as asked:
                view = self.view(value)
                asked.assert_called_once_with()
                self.assertEqual((view["version"], view["version_source"], view["compatibility"]),
                                 (None, NONE, "UNKNOWN"))

    def test_a_capture_pins_the_relay_on_and_never_reads_this_pcs(self):
        """No relay runs where a picture is made, and the running app with none is a plugin to check."""
        from antigravity_auto_resume.antigravity import relay
        from antigravity_auto_resume.compat import views

        with patch.dict(os.environ, {views.STILL_DESKTOP: "2.38.0", views.STILL_RELAY: "on"}):
            with patch.object(relay, "relay_status", side_effect=AssertionError("the live relay was read")):
                view = views.desktop_view(self.paths, None, private=False)
            self.assertEqual((view["relay"], view["relay_reachable"], views.relay_word(view)), ("on", True, "on"))
            self.assertEqual(self.view("2.38.0")["relay"], "off", "a state the caller read is the caller's")
        for value in ("", "off", "ON", "1"):
            with self.subTest(value=value), patch.dict(os.environ, {views.STILL_DESKTOP: "2.38.0", views.STILL_RELAY: value}), \
                    patch.object(relay, "relay_status", return_value=("stale", None)) as asked:
                self.assertEqual(views.relay_word(views.desktop_view(self.paths, None, private=False)), "no_answer")
                asked.assert_called_once_with(home=self.paths.home)

    def test_the_watchers_verdict_never_reads_it(self):
        from antigravity_auto_resume.compat import views

        with patch.dict(os.environ, {views.STILL_DESKTOP: "2.38.0"}), \
                patch.object(probes, "find_desktop", return_value=DesktopFound(None, NONE)):
            self.assertEqual(desktopdata.DesktopVerdict(self.paths).gate_word(), "unknown")

    def test_every_capture_gives_it_to_what_it_photographs(self):
        """The live window and the bridge it starts, the envelope's installation and the panel's sample - and of the
        product's own files, the view alone reads it."""
        root = Path(__file__).resolve().parent.parent
        capture = (root / "build" / "make_screenshots.py").read_text(encoding="utf-8")
        self.assertIn("ANTIGRAVITY_AR_STILL_DESKTOP=STILL_DESKTOP,", capture)
        self.assertLess(capture.index("ANTIGRAVITY_AR_STILL_DESKTOP=STILL_DESKTOP"), capture.index("env=environment"))
        self.assertEqual(capture.count('"ANTIGRAVITY_AR_STILL_DESKTOP": STILL_DESKTOP,'), 2)
        pinned = __import__("re").search(r'\nSTILL_DESKTOP = "([^"]*)"\n', capture)
        self.assertTrue(pinned and desktopdata.VERSION_KEY.fullmatch(pinned.group(1)), "a version the view takes")
        readers = sorted(path.relative_to(root).as_posix() for folder in ("src", "advanced/src", "gui")
                         for path in (root / folder).rglob("*") if path.suffix in (".py", ".cs", ".js")
                         and "ANTIGRAVITY_AR_STILL_DESKTOP" in path.read_text(encoding="utf-8", errors="replace"))
        self.assertEqual(readers, ["src/antigravity_auto_resume/compat/views.py"])
        # Its relay goes with it, everywhere.
        self.assertIn('ANTIGRAVITY_AR_STILL_RELAY="on",', capture)
        self.assertEqual(capture.count('"ANTIGRAVITY_AR_STILL_RELAY": "on",'), 2)
        self.assertEqual([path.relative_to(root).as_posix() for folder in ("src", "advanced/src", "gui")
                          for path in (root / folder).rglob("*") if path.suffix in (".py", ".cs", ".js")
                          and "ANTIGRAVITY_AR_STILL_RELAY" in path.read_text(encoding="utf-8", errors="replace")],
                         ["src/antigravity_auto_resume/compat/views.py"])


class PictureInstallationTests(unittest.TestCase):
    """The Desktop card in a picture says what an installed copy says of its Antigravity plugin: present, this
    installation's, this edition's. Until the pictures seeded it, every Diagnostics picture said the copy was missing."""

    def setUp(self):
        import sys
        build = str(Path(__file__).resolve().parent.parent / "build")
        if build not in sys.path:
            sys.path.insert(0, build)
        import make_screenshots
        self.shots = make_screenshots

    def copy_seen(self):
        with tempfile.TemporaryDirectory() as name, self.shots.edition_notice_kinds("standard"):
            with self.shots.pinned_installation(Path(name), watching=False) as surface:
                return surface.plugin_copy()

    def test_the_pictures_installation_has_its_plugin_copy(self):
        seen = self.copy_seen()
        self.assertEqual((seen["state"], seen["matches"], seen["copy"]), ("present", True, seen["installed"]))

    def test_without_the_seed_the_copy_is_missing(self):
        with patch.object(self.shots, "seed_plugin_copy", lambda workspace, home: None):
            self.assertEqual(self.copy_seen()["state"], "missing")

    def test_every_installation_a_picture_reads_is_seeded(self):
        capture = (Path(__file__).resolve().parent.parent / "build" / "make_screenshots.py").read_text(encoding="utf-8")
        self.assertEqual(capture.count("seed_plugin_copy(workspace, home)"), 3,
                         "the panel sample, the live window and the envelope's installation")


class FakeKernel:
    """kernel32 as images_named and _image use it, over a made-up process table."""

    def __init__(self, images):
        self.images, self.opened, self.closed = images, [], []

    def OpenProcess(self, access, inherit, pid):
        self.opened.append((access, inherit, pid))
        return 1000 + pid if self.images.get(pid) else 0

    def QueryFullProcessImageNameW(self, handle, flags, buffer, size):
        buffer.value = self.images[handle - 1000]
        return 1

    def CloseHandle(self, handle):
        self.closed.append(handle)
        return 1


class ImagesNamedTests(unittest.TestCase):
    def test_each_process_of_that_name_is_asked_its_image_with_limited_query_alone(self):
        table = [(0, 0, "[System Process]"), (4, 0, "System"), (10, 1, "Antigravity.exe"),
                 (11, 10, "ANTIGRAVITY.EXE"), (12, 10, "antigravity.exe"), (13, 1, "explorer.exe")]
        fake = FakeKernel({10: str(ELSEWHERE), 11: str(ELSEWHERE), 13: r"C:\Windows\explorer.exe"})
        with patch.object(kernel, "_kernel", return_value=fake), patch.object(kernel, "_toolhelp", return_value=table):
            found = kernel.images_named.__wrapped__("Antigravity.exe") if hasattr(kernel.images_named, "__wrapped__") \
                else kernel.images_named("Antigravity.exe")
        self.assertEqual(found, [str(ELSEWHERE), str(ELSEWHERE)], "one per process; one that cannot be opened is out")
        self.assertEqual(fake.opened, [(kernel.PROCESS_QUERY_LIMITED_INFORMATION, False, pid) for pid in (10, 11, 12)])
        self.assertEqual(fake.closed, [1010, 1011], "every handle opened is closed")

    def test_no_snapshot_is_an_adapter_error(self):
        with patch.object(kernel, "_kernel", return_value=FakeKernel({})), patch.object(kernel, "_toolhelp",
                                                                                      return_value=[]):
            target = getattr(kernel.images_named, "__wrapped__", kernel.images_named)
            with self.assertRaises(AdapterError):
                target("Antigravity.exe")

    def test_the_runs_guard_lists_no_antigravity_process(self):
        import no_real_codex

        if not no_real_codex.active():
            self.skipTest("the run's guard is not installed in this interpreter")
        with patch.object(kernel, "_toolhelp", side_effect=AssertionError("a snapshot was taken")):
            self.assertEqual(kernel.images_named("Antigravity.exe"), [])
            self.assertEqual(probes.find_desktop(default=lambda: None), DesktopFound(None, NONE))


if __name__ == "__main__":
    unittest.main()
