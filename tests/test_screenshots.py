"""The screenshots are generated, and stale ones fail the build.

For four releases the committed screenshots showed v0.5.2 while the manifest said
something newer. Nothing was wrong with the images; there was simply no script that made
them and no test that noticed, so "regenerate the screenshots" was a step in somebody's
head. The repository already guards every other generated artwork this way - `gui/Brand.cs`,
`icon.svg`, the `.ico`, the two logo sizes - and the screenshots were the gap.

What is checked is the *render input*, not the picture. Comparing pixels would fail on a
different display, a font update or a Windows theme, none of which mean the screenshot is
wrong. Reading the version out of a PNG is the other tempting approach and is worse: OCR
turns a hard question into a flaky one, and it would still miss a layout change that moved
a control.

Three kinds of input, and the difference matters:

* The **panel** is hashed by the markup it renders. That cannot fall behind - the version,
  the settings schema, the fields a pending row carries and the palette all reach the HTML
  wherever in the package they live - and editing a comment cannot fire it.
* The **window** is a compiled application, so the files it is compiled from are a list,
  and a list is exactly what went wrong the first time: seven files named, five that change
  the picture missed. It is as short as it can be, and a comment in `SettingsApp.cs` will
  fire this check unnecessarily. That cost is real and it is the smaller one. Everything
  the window shows arrives over the bridge, though, and that half is hashed the way the
  panel is: by what the bridge answers the window (`<bridge envelope:*>`), not by the
  fifteen package files it was until v0.6.5 - so moving code inside the package cannot fire
  it, and a changed word, row, figure, name or status cannot slip past it.
* The **popup** is hashed by the view it draws and by the definitions that draw it, pooled
  by name across its modules and the palette's - and across the definitions they import by
  name from anywhere else, wherever those live - so moving one between modules cannot fire
  it and changing one does.
* The **notification card** is hashed the same way: by what it says, built by the watcher's
  own builder, and by the definitions that draw it - its own modules, wherever v0.6.10-alpha moves
  them, pooled with the popup's renderer and palette, which paint it.

So this fires whenever something the picture is drawn from changed - not, as an earlier
version of this paragraph claimed, exactly when the picture stopped being true.
"""
from __future__ import annotations

import ast
from contextlib import ExitStack
import hashlib
import inspect
import json
import os
from pathlib import Path
import re
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)        # srcscan lives next to this file

import guiscan
import srcscan  # noqa: E402
from antigravity_auto_resume.domain import public as domain_public  # noqa: E402
from antigravity_auto_resume.compat import desktopdata as compat_desktopdata  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "assets" / "screenshots.json"

# The canonical asset on the left, the documentation copy on the right, per locale. One
# render, two files, copied by the generator - not two captures kept in step by hand.
#
# English keeps the plain names because the plugin card ships that pair: a catalogue entry
# has one set of screenshots and the product's own interface language there is English.
COPIES = {
    "en": {
        "assets/screenshot-panel.png": "docs/images/settings-panel.png",
        "assets/screenshot-dashboard.png": "docs/images/dashboard-overview.png",
        "assets/screenshot-pending.png": "docs/images/dashboard-pending.png",
        "assets/screenshot-settings.png": "docs/images/settings-window.png",
    },
    "ko": {
        "assets/screenshot-panel-ko.png": "docs/images/settings-panel-ko.png",
        "assets/screenshot-dashboard-ko.png": "docs/images/dashboard-overview-ko.png",
        "assets/screenshot-pending-ko.png": "docs/images/dashboard-pending-ko.png",
        "assets/screenshot-settings-ko.png": "docs/images/settings-window-ko.png",
    },
}
# The notification card (v0.6.5), drawn off-screen by the card's own code. Kept apart from COPIES,
# whose window pictures the pixel checks below read for the window's cards and its state dot. Since
# v0.6.6 the documentation is the light theme's only ("대부분의 이미지는 화이트모드만 해"), so the
# dark twin of each card is described in the text rather than pictured.
CARD_COPIES = {
    "en": {"assets/screenshot-notification.png": "docs/images/notification-card.png"},
    "ko": {"assets/screenshot-notification-ko.png": "docs/images/notification-card-ko.png"},
}
ALL_COPIES = {canonical: copy for mapping in (COPIES, CARD_COPIES)
              for pairs in mapping.values() for canonical, copy in pairs.items()}

# What the plugin card ships: the panel Codex shows and the settings window. The card
# describes the version an install fetches, and that version has no Dashboard, so the
# Dashboard picture joins the card in the commit that bumps the version and not before.
# The Pending page is documentation only - a catalogue entry is not the place for a table.
CARD = ("assets/screenshot-panel.png", "assets/screenshot-settings.png")
WINDOW_SHOTS = tuple(name for pairs in COPIES.values() for name in pairs
                     if "screenshot-panel" not in name)

# Which README shows which locale's pictures. A Korean page above English screenshots is
# the documentation equivalent of the settings window that would not translate.
READMES = {"README.md": "en", "README.ko.md": "ko"}

REGENERATE = ("the screenshots no longer match the source they were rendered from; "
              "run `python build/make_screenshots.py`")


def real_modules(*names) -> dict:
    """The named modules of the package as {path: text}, with the popup's own files listed
    rather than named, and any other package among `names` listed the same way.

    Until v0.6.10-alpha the popup was one file and these tests named it; the icon was another.
    They are packages now, so a file added to either joins the digest - and these tests -
    without one of them being edited. Naming a file would mean a new module silently left out
    of what a picture is hashed from, which is the one mistake these tests cannot make.
    """
    package = ROOT / "src" / "antigravity_auto_resume"

    def listed(where: Path) -> dict:
        return {path.relative_to(package).as_posix(): path.read_text(encoding="utf-8")
                for path in sorted(where.rglob("*.py"))}

    files = listed(package / "ui" / "popup")
    for name in names:
        files.update(listed(package / name) if (package / name).is_dir()
                     else {name: (package / name).read_text(encoding="utf-8")})
    return files


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


class ManifestTests(unittest.TestCase):
    def setUp(self):
        if not MANIFEST.is_file():
            self.fail("assets/screenshots.json is missing; run build/make_screenshots.py")
        self.manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))

    def test_the_recorded_version_is_the_current_version(self):
        from antigravity_auto_resume import config
        self.assertEqual(self.manifest["version"], config.version(), REGENERATE)

    def test_the_envelope_is_the_standard_editions_whatever_this_process_registered(self):
        """An edition's kinds of notice stay registered for the life of a process (notice_kinds), so an advanced test
        run before this one put them in the standard edition's `describe` answer, and the pictures' inputs read as
        moved in the advanced lanes only (the v0.6.16 final's dev CI). The generator reads the standard edition's
        answers with core's kinds alone, and puts back whatever was registered."""
        from antigravity_auto_resume import l10n, notice_kinds
        shots = generator()
        before = shots.bridge_envelope("en")
        made = notice_kinds.register("picture_probe", ("picture_probe",), {locale: "Probe" for locale in l10n.LOCALES})
        try:
            self.assertEqual(shots.bridge_envelope("en"), before)
            self.assertIn(made, notice_kinds.kinds(), "what was registered is put back")
        finally:
            with notice_kinds._lock:
                notice_kinds._registered.pop("picture_probe", None)

    def generator(self):
        import sys
        sys.path.insert(0, str(ROOT / "build"))
        try:
            import make_screenshots
            return make_screenshots
        finally:
            sys.path.pop(0)

    def inputs_of_a_fresh_process(self) -> dict:
        """render_inputs() asked in a process of its own, of the standard edition, as the generator is run. In the
        advanced lanes an earlier test in this process can leave the advanced edition's state behind - its kinds of
        notice, a loaded edition - and the panel's markup then read as moved there and nowhere else (the v0.6.16
        final's dev CI, advanced lane part 4)."""
        import subprocess
        environment = {key: value for key, value in os.environ.items() if key != "ANTIGRAVITY_AR_EDITION"}
        environment["PYTHONPATH"] = os.pathsep.join((str(ROOT / "src"), str(ROOT / "tests")))
        code = ("import json, sys; sys.path.insert(0, %r); import make_screenshots as m; "
                "inputs = m.render_inputs(); print(); print(json.dumps(inputs))" % str(ROOT / "build"))
        done = subprocess.run([sys.executable, "-X", "utf8", "-c", code], capture_output=True, cwd=str(ROOT),
                              env=environment, timeout=1800, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.assertEqual(done.returncode, 0, done.stderr.decode("utf-8", "replace")[-3000:])
        return json.loads(done.stdout.decode("utf-8").strip().splitlines()[-1])

    def test_every_render_input_is_unchanged_since_the_images_were_made(self):
        """Asked of the generator, so the two can never disagree about what an input is.

        The panel's input is the markup it renders rather than the files that produce it,
        so this recomputes it rather than hashing a path.
        """
        current = self.inputs_of_a_fresh_process()
        stale = []
        for name, recorded in self.manifest["inputs"].items():
            if name not in current:
                stale.append("%s is no longer an input" % name)
            elif current[name] != recorded:
                stale.append(name)
        stale.extend("%s is a new input" % name
                     for name in current if name not in self.manifest["inputs"])
        self.assertEqual(sorted(stale), [], REGENERATE)

    def test_the_panel_input_does_not_depend_on_windows_ui_font(self):
        """The panel is served with a rule for the languages Windows' UI font cannot set whole
        (v0.6.11, win/typeface.py). A Korean Windows's Malgun Gothic and the English CI runner's
        Segoe UI made two different pages from the same source, and CI called every panel picture
        stale; the generator pins the face as it pins the text size."""
        from antigravity_auto_resume.win import typeface
        generator = self.generator()
        pages = set()
        for face in ("Segoe UI", "Malgun Gothic", "Microsoft JhengHei UI"):
            with patch.object(typeface, "ui_face", return_value=face):
                pages.add(generator.panel_html(theme=generator.THEME))
        self.assertEqual(len(pages), 1, "the panel's picture input moves with the machine's UI font")

    def test_the_panel_input_is_the_rendered_markup_not_a_file_list(self):
        """The property that stops the list going stale again.

        Listing files missed five that visibly change the picture. Hashing what the panel
        actually renders cannot: the version, the schema, the fields a row carries and the
        palette all reach the markup, wherever in the package they live.
        """
        for locale in ("en", "ko"):
            self.assertIn("<panel render:%s>" % locale, self.manifest["inputs"],
                          "each locale's render is its own input, pinned rather than "
                          "observed - an unpinned one takes the machine's language")
        html = self.generator().panel_html()
        # The seed data the panel is rendered from. The visible strings are assembled by
        # the panel's own script in the browser, so what the markup carries is the JSON.
        for expected in ('"version": "%s"' % self.manifest["version"],
                         '"state": "waiting_reset"',
                         '"retry_timing"'):
            self.assertTrue(expected in html, "the rendered panel does not carry " + expected)

    def test_the_window_inputs_include_what_the_dashboard_is_computed_by(self):
        """The window's list went stale once already, by missing files like these.

        Its compiled half is still a list, so every C# file `make_gui.ps1` compiles into the
        window is on it, beside what the compiler is handed and the scripts that capture it.

        Its Python half is the bridge envelope. A missing file cannot happen there, but a
        missing question can - so each thing the Dashboard's figures, rows, names, headline and
        footer are computed from is changed here, one at a time, and must move the envelope.
        Each change is named for the file this list used to name for it, so nothing that list
        guarded is guarded less: it is guarded by what it computes, wherever that code lives.
        """
        generator = self.generator()
        inputs = set(generator.WINDOW_INPUTS)
        # `gui/window.sources`, not a regex over the build script. That regex read
        # `gui\\([A-Za-z]+\.cs)` out of the `-Sources` line, and its character class holds no
        # digit and no dot: a source named `Controls2.cs` or `Dashboard.Pages.cs` was missed
        # silently, and this test then said the window's inputs were complete. Since
        # v0.6.10-alpha the build reads the same file, so there is one answer to compare with.
        compiled = set(guiscan.manifest())
        self.assertIn("gui/Dashboard.cs", compiled)
        self.assertIn("gui/SettingsApp.cs", compiled)
        # The sources are one input, `<window sources>`, whose value is every compiled file
        # in compile order - so a file added to the window is an input without this list, or
        # any other, being edited.
        self.assertIn("<window sources>", inputs)
        expected = {"<window sources>", "gui/app.manifest", "assets/antigravity-auto-resume.ico",
                    "plugin/plugin.json", "build/capture_window.ps1",
                    "build/make_gui.ps1", "build/make_screenshots.py",
                    # v0.6.20: the stills are drawn offscreen by the render job. v0.6.24: the window draws its
                    # own caption, so no title bar kept from a capture frames them any more (test_pinned_stills
                    # holds that build/window_frame.py and build/frame/ are gone).
                    "build/motion_window.py"}
        self.assertEqual(sorted(expected - inputs), [],
                         "the window is compiled from these, so a change to one of them "
                         "must mark the screenshots stale")
        self.assertEqual(sorted(name for name in inputs if name.startswith(("src/", "tests/"))), [],
                         "what the package computes reaches the window through the bridge, and is "
                         "hashed there; a file listed here would fire on every move")
        for locale in generator.LOCALES + generator.EXTRA_LOCALES:
            self.assertIn("<bridge envelope:%s>" % locale, self.manifest["inputs"])

        from antigravity_auto_resume.control import records as control_records
        from antigravity_auto_resume import (config, continuation, control, controlcli, l10n,
                                       machine, settings, startup, windows)
        from antigravity_auto_resume.antigravity import AntigravitySource
        from antigravity_auto_resume.store import Store

        def changed(owner, name, change):
            real = getattr(owner, name)
            return patch.object(owner, name, lambda *args, **kwargs: change(real(*args, **kwargs)))

        def several(*patches):
            def enter():
                stack = ExitStack()
                for each in patches:
                    stack.enter_context(each())
                return stack
            return enter

        seed_names = generator.seed_desktop_names
        nowhere = Path(tempfile.gettempdir()) / "no-desktop-home-for-the-envelope"
        perturbations = {
            "store.py - the Statistics figures":
                lambda: changed(Store, "statistics", lambda figures: dict(
                    figures, interruptions_detected=figures["interruptions_detected"] + 1)),
            "store.py - the pending rows":
                lambda: changed(Store, "pending", lambda rows: rows[:-1]),
            "store.py - the order of the history":
                lambda: changed(Store, "history", lambda rows: list(reversed(rows))),
            "store.py - the heartbeat behind 'checking'":
                lambda: changed(Store, "watcher_status", lambda status: dict(
                    status, last_tick_at=status["last_tick_at"] - 3600)),
            "antigravity/source.py - the conversation names":
                lambda: changed(AntigravitySource, "identities", lambda found: {
                    key: dict(labels, name="renamed") for key, labels in found.items()}),
            "config.py - the version it reads":
                lambda: patch.object(config, "version", return_value="9.9.9"),
            "runtime/homes.py - the Desktop home the names are read from":
                lambda: patch("antigravity_auto_resume.runtime.homes.desktop_home", return_value=nowhere),
            "locales/*.json, l10n.py, interface.py - a word of the window":
                lambda: changed(l10n, "catalog", lambda words: dict(
                    words, **{"nav.pending": words["nav.pending"] + "!"})),
            "l10n.py - which language the window is resolved to":
                lambda: patch.object(l10n, "resolve", return_value="ko"),
            "startup.py - the start-at-sign-in value":
                several(lambda: patch.object(startup, "current_value", return_value="registered"),
                        lambda: patch.object(startup, "belongs_to", return_value=True)),
            # `control/records.py`, not the front: `_described` calls `describe_record` from
            # its own module, so a change made on the front would reach nothing.
            "control/records.py - what a row carries":
                lambda: changed(control_records, "describe_record",
                                lambda row: dict(row, budget_resets_left=0)),
            # describe calls public_code in domain/public.py, its own module; the counts
            # still read it through the machine front. Both, so the change reaches every row.
            "domain/public.py - which public status a row shows": several(
                lambda: changed(machine, "public_code", lambda code: "failed_retryable"),
                lambda: changed(domain_public, "public_code", lambda code: "failed_retryable")),
            "controlcli.py - the envelope the window unpacks":
                lambda: changed(controlcli, "dispatch", lambda reply: dict(reply, extra=True)),
            "settings.py - the schema that decides which rows exist":
                lambda: changed(settings, "describe", lambda fields: fields[:-1]),
            "continuation.py, reasons.py - the Settings page's Preview":
                lambda: changed(continuation, "for_settings", lambda text: text + " Thanks."),
            "build/make_screenshots.py - the synthetic Desktop summary titles":
                lambda: patch.object(generator, "seed_desktop_names", lambda home, names: seed_names(
                    home, ((thread, name.upper()) for thread, name in names))),
            # The Desktop's version is no longer read on the machine a picture is made on: every capture pins it
            # (STILL_DESKTOP, compat/views.py), so the pin is what moves it - and the data's word for it does too.
            "compat/probes.py - the version on the Desktop card":
                lambda: patch.object(generator, "STILL_DESKTOP", "9.8.7"),
            "compat/desktopdata.py - the compatibility word on the Desktop card":
                lambda: patch.object(compat_desktopdata, "verdict_for", return_value="INCOMPATIBLE"),
            "control/watcher.py - the plugin copy shown in Diagnostics":
                lambda: changed(control.Control, "plugin_copy", lambda view: dict(view, state="unreadable")),
        }
        if os.name == "nt":
            # Not acquired, so nothing holds it and the probe finds it free.
            perturbations["windows.py - the mutex that decides 'watching'"] = several(
                lambda: patch.object(windows.Mutex, "__enter__", lambda mutex: mutex),
                lambda: patch.object(windows.Mutex, "__exit__", lambda mutex, *unused: None))
        before = generator.bridge_envelope("en")
        for what, change in perturbations.items():
            with self.subTest(what), change():
                self.assertNotEqual(generator.bridge_envelope("en"), before,
                                    "%s changes the window without moving its manifest entry" % what)
        self.assertEqual(generator.bridge_envelope("en"), before)

    def test_the_committed_images_are_the_ones_the_manifest_describes(self):
        wrong = [name for name, recorded in self.manifest["images"].items()
                 if digest(ROOT / name) != recorded["sha256"]]
        self.assertEqual(wrong, [],
                         "an image was replaced without regenerating the manifest")


class CopyTests(unittest.TestCase):
    """Four files, two pictures. They are copies, so they are byte-identical."""

    def test_each_documentation_image_is_a_copy_of_its_canonical_asset(self):
        for canonical, copy in ALL_COPIES.items():
            with self.subTest(copy):
                self.assertEqual(digest(ROOT / canonical), digest(ROOT / copy),
                                 "%s is not a copy of %s; the generator makes both"
                                 % (copy, canonical))

    def test_the_plugin_card_ships_the_canonical_assets(self):
        manifest = json.loads((ROOT / "plugin" / "plugin.json").read_text(encoding="utf-8"))
        declared = [name.lstrip("./") for name in manifest["interface"]["screenshots"]]
        self.assertEqual(declared, list(CARD),
                         "the plugin card and this test disagree about which images ship")

    def test_each_readme_shows_its_own_locale(self):
        # On the generated ko branch README.md holds the Korean text and shows the Korean
        # pictures, so the name-to-locale map below describes dev, not that branch.
        import languages
        if languages.generated_ko_branch():
            self.skipTest("the generated ko branch renames the READMEs")
        # main is English only: its README is held to the English pictures, and the Korean
        # one is dev's to answer. Anywhere else a missing README fails, rather than skipping.
        english_only = languages.english_only()
        """Korean prose over English screenshots is the defect this release removed.

        On the generated `ko` branch README.ko.md *is* README.md, so only one of these
        names resolves there and opening the other would raise rather than fail.
        """
        for name, locale in READMES.items():
            if english_only and name.endswith(".ko.md"):
                continue
            body = (ROOT / name).read_text(encoding="utf-8")
            for copy in list(COPIES[locale].values()) + list(CARD_COPIES[locale].values()):
                with self.subTest(name + " -> " + copy):
                    self.assertIn(copy, body, "%s does not show %s" % (name, copy))
            for other in COPIES:
                if other == locale:
                    continue
                for wrong in list(COPIES[other].values()) + list(CARD_COPIES[other].values()):
                    with self.subTest(name + " must not show " + wrong):
                        self.assertNotIn(wrong, body,
                                         "%s shows the %s screenshots" % (name, other))


def read_png(path):
    """Width, height, rows of RGB tuples and rows of alpha (None where the picture has none).

    Standard library only: the tests run where Pillow is not installed. Handles exactly
    what the screenshot generator writes and refuses anything else.
    """
    import zlib
    raw = Path(path).read_bytes()
    if raw[:8] != bytes([0x89]) + b"PNG" + bytes([13, 10, 26, 10]):
        raise ValueError("not a PNG")
    pos, data, width = 8, b"", None
    while pos < len(raw):
        length, kind = struct.unpack(">I4s", raw[pos:pos + 8])
        chunk = raw[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", chunk)
            if depth != 8 or colour not in (2, 6) or interlace:
                raise ValueError("unsupported PNG layout")
            channels = 3 if colour == 2 else 4
        elif kind == b"IDAT":
            data += chunk
        pos += 12 + length
    pixels = zlib.decompress(data)
    stride = width * channels
    rows, previous = [], bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        mode, line = pixels[start], bytearray(pixels[start + 1:start + 1 + stride])
        for i in range(stride):
            left = line[i - channels] if i >= channels else 0
            up = previous[i]
            corner = previous[i - channels] if i >= channels else 0
            if mode == 1:
                line[i] = (line[i] + left) & 0xFF
            elif mode == 2:
                line[i] = (line[i] + up) & 0xFF
            elif mode == 3:
                line[i] = (line[i] + (left + up) // 2) & 0xFF
            elif mode == 4:
                p_ = left + up - corner
                pa, pb, pc = abs(p_ - left), abs(p_ - up), abs(p_ - corner)
                line[i] = (line[i] + (left if pa <= pb and pa <= pc else up if pb <= pc else corner)) & 0xFF
        rows.append([tuple(line[x * channels:x * channels + channels]) for x in range(width)])
        previous = line
    return width, height, [[pixel[:3] for pixel in row] for row in rows], (
        [[pixel[3] for pixel in row] for row in rows] if channels == 4 else None)


class PixelTests(unittest.TestCase):
    """A few things that must be visible, checked on the pixels themselves.

    The v0.5.7 Korean window screenshot was published with a white square where the
    status dot belongs: the capture landed after the dot's panel was erased and before it
    was painted. Every input the freshness digest tracks was unchanged, so nothing else
    noticed. The capture now forces a synchronous repaint and the dot is double-buffered;
    this checks the result.
    """

    ACTIVE = (0x06, 0xB6, 0xD4)   # Brand.Active - the state light whenever the watcher is running
    SURFACE = (0xF6, 0xF8, 0xFB)  # Brand.Surface - the cards: the header, the pages and the footer

    def test_every_window_screenshot_shows_its_cards(self):
        """The pages are cards on the window's ground. A capture that lost them - erased and
        not yet repainted - is mostly ground, which is what this catches."""
        for name in WINDOW_SHOTS:
            width, height, rows, _clear = read_png(ROOT / name)
            surface = sum(1 for row in rows for pixel in row if pixel == self.SURFACE)
            with self.subTest(name):
                self.assertGreater(surface, width * height * 0.15,
                                   "%s shows almost no card surface" % name)

    def test_every_window_screenshot_has_its_header_and_footer_cards(self):
        """Since v0.6.4 the header and the footer are cards floating on the canvas; until then they
        were bands ruled off with a hairline, and one capture in four lost the header's rule the
        same way the dot was lost. A capture that loses a card shows canvas where it belongs."""
        for name in WINDOW_SHOTS:
            width, height, rows, _clear = read_png(ROOT / name)
            carded = [y for y, row in enumerate(rows)
                      if sum(1 for pixel in row if pixel == self.SURFACE) > width * 0.8]
            with self.subTest(name):
                self.assertTrue(any(y < height // 6 for y in carded), "no header card")
                self.assertTrue(any(y > height * 5 // 6 for y in carded), "no footer card")

    def test_every_window_screenshot_shows_the_state_dot(self):
        for name in WINDOW_SHOTS:
            width, height, rows, _clear = read_png(ROOT / name)
            header = rows[:height * 15 // 100]
            left = width // 8
            near = sum(1 for row in header for pixel in row[:left]
                       if all(abs(a - b) <= 24 for a, b in zip(pixel, self.ACTIVE)))
            with self.subTest(name):
                self.assertGreater(near, 40, "the header's state dot is missing from %s" % name)

    def test_no_window_screenshot_carries_the_frame_windows_draws(self):
        """Until v0.6.6 every one of them had a black band down each side and along the bottom - 11 px
        at 100%, 16 at 150% - and nobody had looked at the edge of a 1522-pixel picture. PrintWindow
        returns the window without its frame, because the frame is Windows' to draw, and the bitmap it
        is drawn into starts black. The picture is cut to the window's own client rectangle now."""
        for name in WINDOW_SHOTS:
            width, height, rows, _clear = read_png(ROOT / name)
            with self.subTest(name):
                middle = height // 2
                self.assertNotEqual(rows[middle][0], (0, 0, 0), "a black band down the left")
                self.assertNotEqual(rows[middle][width - 1], (0, 0, 0), "and down the right")
                self.assertNotEqual(rows[height - 1][width // 2], (0, 0, 0), "and along the bottom")

    def test_every_window_screenshot_has_the_corners_windows_rounds(self):
        """A screenshot of a Windows 11 window with square corners is a screenshot of a window nobody
        has. The capture cuts them to the system's radius and leaves them clear, so the page behind the
        picture shows through - which only holds while every encoding after it keeps the alpha."""
        for name in WINDOW_SHOTS:
            width, height, _rows, clear = read_png(ROOT / name)
            with self.subTest(name):
                self.assertIsNotNone(clear, "%s has no transparency at all" % name)
                for x, y, where in ((0, 0, "top left"), (width - 1, 0, "top right"),
                                    (0, height - 1, "bottom left"), (width - 1, height - 1, "bottom right")):
                    self.assertEqual(clear[y][x], 0, "%s: the %s corner is not clear" % (name, where))
                self.assertEqual(clear[height // 2][width // 2], 255, "and the window itself is opaque")

    def test_the_capture_pins_what_the_window_would_take_from_the_moment(self):
        """Three things a window draws depend on the machine at the moment it is photographed, not
        on the source: the caption (light while active), the light's breath, and the keyboard cues -
        the focus ring and the access-key underlines, whose state a new window takes from how the
        last input reached the machine. The last is why v0.6.9-alpha's Settings picture had a ring
        round the Overview tab and v0.6.9's had none. Each is set before PrintWindow runs."""
        script = (ROOT / "build" / "capture_window.ps1").read_text(encoding="utf-8")
        printed = script.index("::PrintWindow($handle")
        for needle, what in (("$env:ANTIGRAVITY_AR_STILL_LIGHT = '0'", "the light held at one moment"),
                             ("SendMessage($handle, 0x0086, [IntPtr]::Zero", "WM_NCACTIVATE(FALSE)"),
                             # MAKEWPARAM(UIS_SET = 1, UISF_HIDEFOCUS | UISF_HIDEACCEL = 3)
                             ("SendMessage($handle, 0x0127, [IntPtr](0x00030001)",
                              "WM_CHANGEUISTATE: the keyboard cues hidden")):
            with self.subTest(what):
                self.assertIn(needle, script)
                self.assertLess(script.index(needle), printed, "%s is set after the capture" % what)


def apng_controls(data: bytes) -> list:
    """(x, y, width, height, delay as a Fraction of a second) of each APNG frame, in order."""
    from fractions import Fraction
    found, at = [], 8
    while at + 8 <= len(data):
        length, kind = struct.unpack(">I4s", data[at:at + 8])
        if kind == b"fcTL":
            width, height, x, y, numerator, denominator = struct.unpack(">IIIIHH", data[at + 12:at + 32])
            found.append((x, y, width, height, Fraction(numerator, denominator or 100)))
        at += 12 + length
    return found


def apng_frames(path) -> tuple:
    """(width, height, [whole picture after each frame]) of an RGB or - the card's and the popup's, on a clear ground -
    RGBA APNG this generator writes: its first picture, then each later frame's rectangle drawn over the picture
    before it. In an RGBA one a frame's rectangle must hold only covered or clear pixels (a half-covered one would
    not be what the picture before it shows through), as only the card's own light moves."""
    import zlib
    raw = Path(path).read_bytes()
    at, chunks = 8, []
    while at < len(raw):
        length, kind = struct.unpack(">I4s", raw[at:at + 8])
        chunks.append((kind, raw[at + 8:at + 8 + length]))
        at += 12 + length
    width, height, _depth, colour = struct.unpack(">IIBB", next(body for kind, body in chunks if kind == b"IHDR")[:10])
    if colour not in (2, 6):
        raise ValueError("only an RGB or RGBA APNG is read here")
    step = 3 if colour == 2 else 4

    def rows(data, wide, tall):
        stride, out, previous = wide * step, bytearray(), bytearray(wide * step)
        for y in range(tall):
            start = y * (stride + 1)
            mode, line = data[start], bytearray(data[start + 1:start + 1 + stride])
            if mode:
                for i in range(stride):
                    left = line[i - step] if i >= step else 0
                    up, corner = previous[i], (previous[i - step] if i >= step else 0)
                    if mode == 1:
                        line[i] = (line[i] + left) & 0xFF
                    elif mode == 2:
                        line[i] = (line[i] + up) & 0xFF
                    elif mode == 3:
                        line[i] = (line[i] + (left + up) // 2) & 0xFF
                    else:
                        guess = left + up - corner
                        pa, pb, pc = abs(guess - left), abs(guess - up), abs(guess - corner)
                        line[i] = (line[i] + (left if pa <= pb and pa <= pc else up if pb <= pc else corner)) & 0xFF
            out += line
            previous = line
        return out

    pictures, canvas, control, data = [], None, None, bytearray()

    def flush():
        nonlocal canvas
        if control is None:
            return
        wide, tall, x, y = control
        pixels = rows(zlib.decompress(bytes(data)), wide, tall)
        if canvas is None:
            canvas = bytearray(pixels)
        else:
            for row in range(tall):
                start = ((y + row) * width + x) * step
                line = pixels[row * wide * step:(row + 1) * wide * step]
                if step == 4:
                    for column in range(wide):
                        cover = line[column * 4 + 3]
                        if 0 < cover < 255:
                            raise ValueError("a half-covered pixel in a frame's rectangle")
                        if cover == 0:
                            line[column * 4:column * 4 + 4] = canvas[start + column * 4:start + column * 4 + 4]
                canvas[start:start + wide * step] = line
        pictures.append(bytes(canvas))

    for kind, body in chunks:
        if kind == b"fcTL":
            flush()
            data = bytearray()
            control = struct.unpack(">IIII", body[4:20])
        elif kind == b"IDAT":
            data += body
        elif kind == b"fdAT":
            data += body[4:]
    flush()
    return width, height, pictures


class BreathingPictureTests(unittest.TestCase):
    """Every light a surface moves, moving in its picture, on its own ground, for exactly one cycle (F15, v0.6.10).

    Until v0.6.10 every animated picture was its capture with one disc painted again: the topmost disc of the
    monitoring colour, on the light theme's `surface`, in 132 frames of 33 ms. Which disc that was had gone wrong
    once - the panel's pictures breathed the dot in the Automatic recovery tile, which then never moved in the
    product, while the status light above it held still ("상태등이 맨위에 있는건 안 깜빡이네?") - and once the tile's
    light moved in the product (F1) the picture held it still instead; a light on a tile or in the dark theme would
    have been painted in a box of the wrong ground; and the loop took 4356 ms where the product takes 4400.

    Now each picture's surface declares its lights, and the manifest keeps them ("lights"): the popup and the card
    from their own layout, the panel from the page, the window from its capture. These hold every committed picture
    to its record, and the generator's frames to the product's own drawing.
    """

    @classmethod
    def setUpClass(cls):
        cls.generator = generator()
        cls.manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
        cls.records = cls.manifest.get("lights", {})

    def moving(self):
        """(name, record, timeline) of every committed picture whose lights move."""
        found = []
        for name, record in sorted(self.records.items()):
            timeline = self.generator.light_timeline(record)
            if timeline is not None:
                found.append((name, record, timeline))
        return found

    def test_every_picture_of_a_surface_says_what_it_holds_of_the_light(self):
        """The icon's and the light's own pictures are drawn from their frames; every other picture is of a surface
        with a status light, and says where each of its lights is, in which state and on which ground."""
        g = self.generator
        pictured = set(self.manifest["images"]) - {"docs/images/icon-motion.png", "docs/images/status-light.png"}
        self.assertEqual(sorted(pictured - set(self.records)), [], "a picture of a surface with no record")
        self.assertEqual(sorted(set(self.records) - set(self.manifest["images"])), [], "a record of no picture")
        for name, record in self.records.items():
            with self.subTest(name):
                self.assertIn(record["surface"], ("window", "panel", "popup", "card"))
                self.assertEqual(record["theme"], g.THEME)
                self.assertIn(record["design"], g.DESIGNS_PICTURED)
                self.assertTrue(record["lights"], "every surface pictured has its status light")
                for light in record["lights"]:
                    self.assertRegex(light["ground"], r"^#[0-9A-F]{6}$")
                    self.assertGreater(light["radius"], 0)
                    self.assertIn(light["state"], ("monitoring", "waiting", "checking", "recovering", "attention",
                                                   "failed", "paused", "idle"))

    def test_every_light_that_moves_moves_in_its_picture_and_nothing_else_does(self):
        """For every committed picture: animated exactly when a light in it moves; its frames' union
        covers every light that moves; every frame draws within one of those lights and nowhere else; and the frames
        take exactly one cycle of their rhythm, one frame per light per moment."""
        from fractions import Fraction
        g = self.generator
        still = []
        for name, record in sorted(self.records.items()):
            raw = (ROOT / name).read_bytes()
            timeline = g.light_timeline(record)
            if timeline is None:
                still.append(name)
                with self.subTest(name):
                    self.assertNotIn(b"acTL", raw, "%s moves, and nothing in it does in the product" % name)
                continue
            with self.subTest(name):
                self.assertIn(b"acTL", raw, "%s holds still, and its light moves in the product" % name)
                controls = apng_controls(raw)
                self.assertEqual(controls[0][:4], (0, 0) + tuple(int(v) for v in record_size(self.manifest, name)))
                self.assertEqual(sum(control[4] for control in controls), Fraction(timeline.cycle, 1000),
                                 "one cycle of the rhythm, exactly")
                self.assertEqual(len(controls), timeline.steps * len(timeline.moving))
                self.assertEqual({control[4] for control in controls}, {timeline.delay})
                drawn = [control for control in controls[1:] if control[2:4] != (1, 1)]
                lights = [record["lights"][index] for index in timeline.moving]
                for light in lights:
                    self.assertTrue(any(x <= light["x"] <= x + w and y <= light["y"] <= y + h
                                        for x, y, w, h, _delay in drawn),
                                    "%s never draws its light at (%g, %g)" % (name, light["x"], light["y"]))
                for x, y, w, h, _delay in drawn:
                    self.assertTrue(any(self.within(light, (x, y, w, h)) for light in lights),
                                    "%s draws (%d, %d, %d, %d), which is no light of it" % (name, x, y, w, h))
        # No picture is still today: every design moves its light (v0.6.10's Still, whose pictures were, is Reduce
        # motion since v0.6.11 and not pictured). A picture whose lights are all off would be, and is checked above.
        self.assertEqual(still, [])
        self.assertTrue(self.moving(), "no picture breathes any more; run build/make_screenshots.py --breathe")

    def within(self, light, box) -> bool:
        """Whether a frame's rectangle lies inside what a light owns: its reach and the margin drawn with it."""
        g = self.generator
        reach = g.light_reach(light) + g.LIGHT_MARGIN + 1
        x, y, w, h = box
        return (light["x"] - reach <= x and x + w <= light["x"] + reach
                and light["y"] - reach <= y and y + h <= light["y"] + reach)

    def test_the_panel_moves_both_its_lights_and_every_other_surface_its_one(self):
        """Since v0.6.10 the panel has two lights that breathe together - the state's, and the Automatic recovery
        tile's mini one (F1) - on two grounds; the window, the popup and the card have one each."""
        counts = {}
        for name, record, timeline in self.moving():
            counts.setdefault(record["surface"], set()).add(len(timeline.moving))
            if record["surface"] == "panel":
                grounds = [record["lights"][index]["ground"] for index in timeline.moving]
                with self.subTest(name):
                    self.assertLess(record["lights"][0]["radius"], 13)
                    self.assertGreater(record["lights"][0]["radius"], record["lights"][1]["radius"],
                                       "the state's light, then the tile's smaller one")
                    if record["design"] == "soft":
                        self.assertNotEqual(grounds[0], grounds[1], "the card's ground, then the tile's")
        self.assertEqual(counts, {"panel": {2}, "window": {1}, "popup": {1}, "card": {1}})

    def test_the_card_breathes_with_the_rest(self):
        """Until v0.6.9 an interruption card held still, so its picture did too. Waiting breathes now."""
        self.assertIn(b"acTL", (ROOT / "docs/images/notification-card.png").read_bytes())
        self.assertEqual(self.records["docs/images/notification-card.png"]["lights"][0]["state"], "waiting")

    def test_the_window_has_as_many_lights_as_its_pictures_declare(self):
        """The window is the one surface that cannot say where its lights are, so its captures are searched for them
        and must hold as many as the window draws: HaloDot instances in its compiled source."""
        self.assertEqual(len(re.findall(r"\bnew HaloDot\(", guiscan.window())), self.generator.WINDOW_LIGHTS)
        for name, record in self.records.items():
            if record["surface"] == "window":
                with self.subTest(name):
                    self.assertEqual(len(record["lights"]), self.generator.WINDOW_LIGHTS)

    def test_one_picture_loops_on_one_rhythm_exactly(self):
        from fractions import Fraction
        g = self.generator

        def record(*states, design="soft"):
            return g.picture_record("panel", "light", design, [
                {"x": 10.0, "y": 10.0 + 40 * index, "radius": 6.0, "scale": 1.0, "state": state, "ground": "#F6F8FB"}
                for index, state in enumerate(states)])

        one = g.light_timeline(record("waiting"))
        self.assertEqual((one.cycle, one.steps, one.delay), (4400, 132, Fraction(1, 30)))
        self.assertEqual(one.steps * one.delay, Fraction(22, 5), "132 frames take 4400 ms, not 4356")
        self.assertAlmostEqual(one.moments[1], 4400 / 132.0)
        two = g.light_timeline(record("waiting", "waiting"))
        self.assertEqual((two.delay, two.moving), (Fraction(1, 60), (0, 1)))
        self.assertEqual(two.steps * len(two.moving) * two.delay, Fraction(22, 5))
        self.assertEqual(g.light_timeline(record("checking")).cycle, g.brand.GLOW["arc_ms"])
        self.assertEqual(g.light_timeline(record("recovering")).steps, 84)
        self.assertEqual(g.light_timeline(record("waiting", "idle")).moving, (0,), "a light that is off is not drawn")
        for off in (record("idle"), record("paused")):
            self.assertIsNone(g.light_timeline(off))
        for design in g.DESIGNS_PICTURED:                   # no design holds a light still
            self.assertEqual(g.light_timeline(record("waiting", design=design)).cycle, 4400, design)
        with self.assertRaises(SystemExit):
            g.light_timeline(record("waiting", "recovering"))

    def synthetic(self, dark_ground, tile_ground):
        """A dark card with a tile on its right half, a light standing on each - the card's and the tile's - drawn at
        the first moment of the breath, as a capture holds them: (width, height, RGB, record)."""
        g = self.generator
        width, height = 90, 50
        card, tile = g.brand.rgb(dark_ground), g.brand.rgb(tile_ground)
        rgb = bytearray()
        for y in range(height):
            for x in range(width):
                rgb += bytes(tile if x >= 45 else card)
        lights = [{"x": 20.0, "y": 25.0, "radius": 6.0, "scale": 1.0, "state": "waiting", "ground": dark_ground},
                  {"x": 68.5, "y": 25.5, "radius": 4.0, "scale": 1.0, "state": "waiting", "ground": tile_ground}]
        record = g.picture_record("panel", "dark", "soft", lights)
        colour = g.brand.rgb(g.brand.palette("dark")["active"])
        for light in record["lights"]:
            g.paint_light(rgb, width, light, g.brand.glow("waiting", 0, 0), colour)
        return width, height, bytes(rgb), record

    def test_each_light_is_drawn_on_its_own_ground_and_never_a_box_of_another(self):
        """A synthetic dark picture with a light on the card and one on a tile of another ground: in every frame the
        ring just outside each light's reach is exactly its own ground, and nothing outside what the lights own
        changes. And a light declared on a ground it does not stand on is refused before anything is drawn."""
        g = self.generator
        dark, tile = g.brand.card_ground("dark"), g.brand.palette("dark")["raised"]
        self.assertNotEqual(dark, tile)
        width, height, rgb, record = self.synthetic(dark, tile)
        delay, first, later = g.breathe_frames(rgb, width, height, record)
        self.assertEqual(len(later) + 1, 264)
        owned = {(x, y) for light in record["lights"] for x, y, _samples in g.light_pixels(light)}
        picture = bytearray(first)
        pictures = [bytes(picture)]
        for _delay, (left, top, wide, tall), patch in later:
            for row in range(tall):
                start = ((top + row) * width + left) * 3
                picture[start:start + wide * 3] = patch[row * wide * 3:(row + 1) * wide * 3]
            pictures.append(bytes(picture))
        dimmest = pictures[132]                         # both lights near the bottom of the breath
        for index, frame in enumerate((pictures[0], dimmest, pictures[-1])):
            for x in range(width):
                for y in range(height):
                    at = (y * width + x) * 3
                    if (x, y) not in owned:
                        self.assertEqual(frame[at:at + 3], rgb[at:at + 3], "(%d, %d) is no light's" % (x, y))
            for light in record["lights"]:
                ground = bytes(g.brand.rgb(light["ground"]))
                for x, y, samples in g.light_pixels(light):
                    if min(sample[2] for sample in samples) > g.light_reach(light) + 0.5:
                        at = (y * width + x) * 3
                        self.assertEqual(frame[at:at + 3], ground, "frame %d: (%d, %d) round the light at "
                                                                   "(%g, %g)" % (index, x, y, light["x"], light["y"]))
        # Dimmed, each dot is drawn toward its own ground: the tile's light is not the card's colour mixed in.
        for light in record["lights"]:
            at = (int(light["y"]) * width + int(light["x"])) * 3
            ground, colour = g.brand.rgb(light["ground"]), g.brand.rgb(g.brand.palette("dark")["active"])
            frame = g.brand.glow("waiting", 2200, 2200)
            expected = [one + (two - one) * (1.0 - frame["dim"]) for one, two in zip(ground, colour)]
            for channel in range(3):
                self.assertLessEqual(abs(dimmest[at + channel] - expected[channel]), 12)
        # Declared on the card's ground, the tile's light is refused: a frame would draw a box of the card on the tile.
        wrong = json.loads(json.dumps(record))
        wrong["lights"][1]["ground"] = dark
        with self.assertRaises(SystemExit):
            g.breathe_frames(rgb, width, height, wrong)
        # And one declared where it is not.
        moved = json.loads(json.dumps(record))
        moved["lights"][0]["x"] += 9
        with self.assertRaises(SystemExit):
            g.breathe_frames(rgb, width, height, moved)

    def test_checking_turns_its_arc_in_the_picture(self):
        """A light that is checking holds lit and turns its arc (brand.GLOW arc_*): its frames draw the arc going
        round, once a cycle of arc_ms."""
        g = self.generator
        width = height = 40
        rgb = bytearray(bytes(g.brand.rgb("#F6F8FB")) * (width * height))
        light = {"x": 20.0, "y": 20.0, "radius": 5.0, "scale": 1.5, "state": "checking", "ground": "#F6F8FB"}
        colour = g.brand.rgb(g.brand.palette("light")["active"])
        g.paint_light(rgb, width, light, g.brand.glow("checking", 0, 0), colour)
        record = g.picture_record("window", "light", "soft", [light])
        delay, first, later = g.breathe_frames(bytes(rgb), width, height, record)
        self.assertEqual(len(later) + 1, g.brand.GLOW["arc_ms"] * g.BREATHE_FPS // 1000)
        middle = 5.0 + g.brand.GLOW["arc_gap"] * 1.5
        right = (20 * width + int(20 + middle)) * 3            # three o'clock, where the arc starts at 0
        left = (20 * width + int(20 - middle)) * 3             # nine o'clock, half a turn on
        self.assertNotEqual(first[right:right + 3], bytes(g.brand.rgb("#F6F8FB")))
        self.assertEqual(first[left:left + 3], bytes(g.brand.rgb("#F6F8FB")))

    @unittest.skipUnless(os.name == "nt", "the popup is drawn by GDI+")
    def test_the_popup_s_frames_are_the_popup_s_own_drawing(self):
        """Frame k of the popup's picture is the popup drawn whole with its light at moment k - byte for byte - so
        the picture moves exactly as the popup's own renderer moves it: `draw_halo`, the popup's call for a frame of
        its light, over the band it keeps, is what the generator writes. Since v0.6.24 the popup is its card alone, so
        a frame is that card and its float shadow on a clear ground (`popup_picture`), RGBA with straight alpha."""
        from antigravity_auto_resume.ui import popup as tray_popup
        g = self.generator
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / "popup.png"
            with patch.dict(os.environ, {"ANTIGRAVITY_AUTO_RESUME_LANG": "en"}):
                record = g.render_popup(target, "en")
                width, height, pictures = apng_frames(target)
                timeline = g.light_timeline(record)
                strings, view = g.popup_view("en")
                renderer = tray_popup.Renderer()
                renderer.theme, renderer.design = g.THEME, "soft"
                renderer.lone = True
                # v0.6.26 (audit4 F1): drawn in the face the picture is made in (`pinned_face`), not this machine's
                # UI font - on a Korean Windows the popup's own fonts would otherwise be Malgun Gothic's Latin.
                try:
                    with g.pinned_face():
                        plan = renderer.layout(view, g.POPUP_SCALE, tray_popup.locale_of(strings))
                        pad = tray_popup.layers.still_pad(g.POPUP_SCALE)
                        self.assertEqual(len(pictures), timeline.steps)
                        for step in (0, 1, 33, 66, 99, timeline.steps - 1):
                            moment = timeline.moments[step]
                            renderer.draw(view, plan, frame=tray_popup.halo(view["light"], moment, moment))
                            whole = g.popup_picture(renderer, plan, pad, g.THEME, "soft")[2]
                            with self.subTest(step=step):
                                self.assertEqual(pictures[step], g.clear_rgba(whole))
                finally:
                    renderer.close()
        self.assertEqual(record["lights"][0]["state"], view["light"])


class ClearGroundTests(unittest.TestCase):
    """The notification card's and the tray popup's pictures are on a clear ground (the owner, 2026-11-16: on the
    desktop they float with only their own shadow, and the pictures laid them on the window's grey canvas colour in a
    rectangle): RGBA, the card opaque, its float shadow with its own alpha, every other pixel alpha 0. Drawn here from
    a stand-in layer, so no machine's fonts or GDI+ come into it."""

    SIDE = 6
    CARD, SHADOW = (30, 20, 10, 255), (4, 6, 8, 128)      # premultiplied BGRA

    @classmethod
    def setUpClass(cls):
        cls.generator = generator()

    def still(self) -> bytes:
        """A 6 x 6 premultiplied picture: the corner clear, a ring of half-covered shadow, a 2 x 2 opaque card."""
        out = bytearray()
        for y in range(self.SIDE):
            for x in range(self.SIDE):
                edge = min(x, y, self.SIDE - 1 - x, self.SIDE - 1 - y)
                out += bytes(self.CARD if edge >= 2 else self.SHADOW if edge == 1 else (0, 0, 0, 0))
        return bytes(out)

    def alpha_at(self, picture: bytes, x: int, y: int) -> int:
        return picture[(y * self.SIDE + x) * 4 + 3]

    @unittest.skipUnless(os.name == "nt", "the popup's layers are Windows' GDI+")
    def test_the_popup_s_picture_is_its_card_and_shadow_over_nothing_not_over_the_canvas_colour(self):
        from antigravity_auto_resume.ui import popup as tray_popup
        g, still = self.generator, self.still()
        with patch.object(tray_popup, "card_still", return_value=(self.SIDE, self.SIDE, still)):
            width, height, picture = g.popup_picture(object(), {}, 2, g.THEME, "soft")
        self.assertEqual((width, height, picture), (self.SIDE, self.SIDE, still))
        self.assertEqual(self.alpha_at(picture, 0, 0), 0, "the corner is clear, not the canvas colour")
        self.assertEqual(self.alpha_at(picture, 1, 1), 128, "the shadow keeps its own alpha")
        self.assertEqual(self.alpha_at(picture, 3, 3), 255, "the card is opaque")

    def test_a_layer_laid_over_a_clear_ground_is_what_is_left_and_over_an_opaque_one_stays_opaque(self):
        g, layer = self.generator, self.still()
        clear = bytearray(self.SIDE * self.SIDE * 4)
        g._over(clear, self.SIDE, layer, self.SIDE, self.SIDE, 0, 0)
        self.assertEqual(bytes(clear), layer)
        opaque = bytearray(bytes((200, 150, 100, 255)) * (self.SIDE * self.SIDE))
        g._over(opaque, self.SIDE, layer, self.SIDE, self.SIDE, 0, 0)
        self.assertEqual(set(opaque[3::4]), {255})
        self.assertEqual(bytes(opaque[:4]), bytes((200, 150, 100, 255)), "a clear pixel leaves the ground")

    def test_unpremultiply_gives_the_straight_colour_and_the_coverage(self):
        g = self.generator
        rgb, alpha = g.unpremultiply(self.still())
        self.assertEqual(alpha[0], 0)
        self.assertEqual(rgb[:3], bytes(3), "a clear pixel is black")
        shadow = (1 * self.SIDE + 1)
        self.assertEqual(alpha[shadow], 128)
        self.assertEqual(tuple(rgb[shadow * 3:shadow * 3 + 3]), (16, 12, 8), "(8, 6, 4) at half cover, as RGB")
        card = 3 * self.SIDE + 3
        self.assertEqual((tuple(rgb[card * 3:card * 3 + 3]), alpha[card]), ((10, 20, 30), 255))
        rgba = g.clear_rgba(self.still())
        self.assertEqual((rgba[:4], rgba[shadow * 4:shadow * 4 + 4]), (bytes(4), bytes((16, 12, 8, 128))))

    def test_a_picture_on_a_clear_ground_is_written_as_rgba_with_straight_alpha(self):
        g = self.generator
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / "clear.png"
            g.write_png(target, self.SIDE, self.SIDE, self.still(), clear=True)
            width, height, rgb, alpha = g.read_png(target)
            opaque = Path(folder) / "opaque.png"
            g.write_png(opaque, 2, 1, bytes((3, 2, 1, 255, 6, 5, 4, 255)))
            _w, _h, plain, plain_alpha = g.read_png(opaque)
        self.assertEqual((width, height), (self.SIDE, self.SIDE))
        self.assertIsNotNone(alpha, "a picture with a clear ground has an alpha")
        self.assertEqual((alpha[0], alpha[self.SIDE + 1], alpha[3 * self.SIDE + 3]), (0, 128, 255))
        self.assertEqual(tuple(rgb[(self.SIDE + 1) * 3:(self.SIDE + 1) * 3 + 3]), (16, 12, 8))
        self.assertEqual((plain, plain_alpha), (bytes((1, 2, 3, 4, 5, 6)), None), "an opaque picture is as it was")


def record_size(manifest, name) -> tuple:
    """(width, height) a manifest records for a picture."""
    return tuple(int(value) for value in manifest["images"][name]["size"].split("x"))


class DesignPictureTests(unittest.TestCase):
    """The four designs pictured (D16, v0.6.10): the Dashboard's Overview, the panel, the popup and the card, in
    each - Soft's the pictures the set always had, every other design's `docs/images/design-<design>-<surface>.png` -
    in English and the light theme only, each keyed by what it is drawn from in its design."""

    @classmethod
    def setUpClass(cls):
        cls.generator = generator()
        cls.manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))

    def test_every_design_is_pictured_on_its_four_surfaces(self):
        g = self.generator
        from antigravity_auto_resume import brand
        self.assertEqual(list(g.DESIGNS_PICTURED), list(brand.DESIGNS))
        self.assertEqual(g.DESIGNS_PICTURED[0], brand.DEFAULT_DESIGN)
        self.assertEqual(self.manifest["designs"], list(g.DESIGNS_PICTURED))
        records = self.manifest["lights"]
        for design in g.DESIGNS_PICTURED:
            for surface in g.DESIGN_SURFACES:
                name = g.design_picture(design, surface).relative_to(ROOT).as_posix()
                with self.subTest(design=design, surface=surface):
                    self.assertIn(name, self.manifest["images"])
                    self.assertEqual(records[name]["design"], design)
                    self.assertEqual(records[name]["surface"], "window" if surface == "dashboard" else surface)
                    if design != brand.DEFAULT_DESIGN:
                        self.assertEqual(name, "docs/images/design-%s-%s.png" % (design, surface))
        # Soft's are the pictures the set always had, under the names they always had.
        self.assertEqual(g.design_picture("soft", "popup").name, "tray-popup.png")
        self.assertEqual(g.design_picture("soft", "panel").name, "settings-panel.png")
        # Documentation only: nothing of another design is shipped in assets/.
        self.assertEqual(sorted(path.name for path in (ROOT / "assets").glob("*design*")), [])

    def test_each_design_is_keyed_under_its_own_name_and_soft_under_the_old_ones(self):
        g = self.generator
        inputs = self.manifest["inputs"]
        for design in g.DESIGNS_PICTURED[1:]:
            for kind in ("bridge envelope", "panel render", "popup render", "card render"):
                with self.subTest(design=design, kind=kind):
                    self.assertIn("<%s:en:%s>" % (kind, design), inputs)
        self.assertEqual([name for name in inputs if name.endswith(":soft>")], [])
        for kind in ("bridge envelope", "panel render", "popup render", "card render"):
            self.assertIn("<%s:en>" % kind, inputs)

    def test_a_design_s_entries_move_with_the_design_and_soft_s_are_what_they_were(self):
        """Soft's popup and card entries are what they were before designs were pictured - Soft is named in
        nothing hashed - and each other design's differs from Soft's and from every other's."""
        g = self.generator
        popup, card = g.popup_drawing(), g.card_drawing()
        self.assertEqual(g.popup_render_input("en", popup), g.popup_render_input("en", popup, "soft"))
        self.assertEqual(g.card_render_input("en", card), g.card_render_input("en", card, "soft"))
        entries = {design: (g.popup_render_input("en", popup, design), g.card_render_input("en", card, design))
                   for design in g.DESIGNS_PICTURED}
        self.assertEqual(len({popup_entry for popup_entry, _card in entries.values()}), len(g.DESIGNS_PICTURED))
        self.assertEqual(len({card_entry for _popup, card_entry in entries.values()}), len(g.DESIGNS_PICTURED))

    def test_a_design_s_tokens_move_its_popup_and_card(self):
        """Every design's colours are among the definitions both digests pool (brand/tokens.py), so a change to one
        of Classic's or Plain's tokens moves the pictures drawn in it."""
        g = self.generator
        files = real_modules("notice_card.py", "notice_window.py", "brand", "ui/tray", "ui/card", "ui/words.py",
                             "win/dll.py")

        def digests(files):
            with tempfile.TemporaryDirectory() as root:
                for name, text in files.items():
                    path = Path(root) / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text(text, encoding="utf-8")
                return g.popup_drawing(root), g.card_drawing(root)

        before = digests(files)
        tokens = files["brand/tokens.py"]
        for design, (old, new) in {"classic": ('"canvas": "#F2F5F9"', '"canvas": "#F2F5FA"'),
                                   "plain": ('"ink": "#1B1B1B"', '"ink": "#1B1B1C"')}.items():
            self.assertIn(old, tokens, design)
            changed = digests(dict(files, **{"brand/tokens.py": tokens.replace(old, new, 1)}))
            with self.subTest(design):
                self.assertNotEqual(changed[0], before[0], "the popup's")
                self.assertNotEqual(changed[1], before[1], "the card's")

    def test_the_panel_is_pinned_to_its_design(self):
        from antigravity_auto_resume import brand
        g = self.generator
        soft = g.panel_html()
        # Soft is no stamp, as the script stamps a stored Soft, and the page is told to keep it.
        self.assertEqual(re.search(r"<html[^>]*>", soft).group(0), '<html data-design-pinned="">')
        for design in g.DESIGNS_PICTURED[1:]:
            page = g.panel_html(design=design)
            with self.subTest(design):
                self.assertEqual(re.search(r"<html[^>]*>", page).group(0),
                                 '<html data-design="%s" data-design-pinned="">' % design)
                self.assertEqual(g.sample_panel_data(design)["settings"]["design"], design)
        self.assertIn(brand.CLASSIC_LIGHT["canvas"], g.panel_html(design="classic"))
        # Every light the page draws is held at the first moment of its breath, which the picture is of.
        self.assertIn(g.held_lights(), soft)
        self.assertLess(soft.index(g.held_lights()), soft.rindex("<script>"))

    def test_a_design_s_window_is_what_the_bridge_answers_an_installation_storing_it(self):
        """The window's picture in a design is keyed by the bridge's answers to an installation that stores the
        design, and they differ from Soft's in the stored design and nothing else."""
        g = self.generator
        soft = g.bridge_envelope("en")
        classic = g.window_envelopes(("en",), "classic")["en"]
        self.assertNotEqual(classic, soft)
        self.assertIn('"design":"classic"', classic)
        self.assertEqual(classic.replace('"design":"classic"', '"design":"soft"'), soft)


class ContentTests(unittest.TestCase):
    """Two properties of the pictures themselves, checked without reading pixels."""

    def setUp(self):
        self.manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))

    def test_the_images_are_the_size_they_were_recorded_at(self):
        for name, recorded in self.manifest["images"].items():
            raw = (ROOT / name).read_bytes()
            width, height = struct.unpack("<HH", raw[6:10]) if raw[:6] == b"GIF89a" else struct.unpack(">II", raw[16:24])
            with self.subTest(name):
                self.assertEqual("%dx%d" % (width, height), recorded["size"])

    def test_the_sample_data_carries_no_real_identifier(self):
        """The panel image is published on a plugin card, so its contents are public.

        `tests/test_repo_hygiene.py` enforces the fixture family across tracked text;
        this checks the same rule at the point the data is built, because the generator
        composes it at run time rather than storing it in a tracked file.
        """
        import re
        import sys
        sys.path.insert(0, str(ROOT / "build"))
        sys.path.insert(0, str(ROOT / "src"))
        try:
            import make_screenshots
            data = make_screenshots.sample_panel_data()
        finally:
            sys.path.pop(0)
            sys.path.pop(0)
        blob = json.dumps(data, default=str)
        synthetic = re.compile(r"^(?:0a1b2c3d-|([0-9a-f])\1{7}-|deadbeef-|12345678-)", re.I)
        found = re.findall(r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}"
                           r"-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b", blob)
        self.assertTrue(found, "the sample should contain conversations to show")
        for value in found:
            with self.subTest(value):
                self.assertRegex(value, synthetic,
                                 "a published screenshot must not show a real conversation")
        self.assertNotIn(str(Path.home()), blob, "the sample names a real home directory")

    def test_the_window_sample_carries_no_real_identifier(self):
        """The Dashboard pictures are public too, and are rendered from records written
        at capture time. Seeded here the same way and read back whole."""
        import re
        import sqlite3
        import sys
        import tempfile
        import time
        sys.path.insert(0, str(ROOT / "build"))
        try:
            import make_screenshots
        finally:
            sys.path.pop(0)
        synthetic = re.compile(r"^(?:0a1b2c3d-|([0-9a-f])\1{7}-|deadbeef-|12345678-)", re.I)
        uuid = re.compile(r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}"
                          r"-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b")
        with tempfile.TemporaryDirectory() as scratch:
            home, codex = Path(scratch) / "home", Path(scratch) / "codex"
            make_screenshots.seed_window_state(home, codex, time.time())
            # codexsim records absolute rollout paths, so the scratch root is in the data,
            # and on some machines TEMP itself has a GUID segment. That identifier names
            # this machine's temporary directory rather than a conversation, and it is not
            # drawn, so it is set aside instead of failing a check about the sample. The
            # resolved spelling too, in case a short name in TEMP is expanded on the way in.
            own = {value.lower() for text in (scratch, str(Path(scratch).resolve()))
                   for value in uuid.findall(text)}
            # Each column value as it was stored. A repr'd row doubles every backslash in a
            # Windows path, so the text searched would not be the text that was written.
            values = []
            databases = (list(home.rglob("*.sqlite")) + list(codex.rglob("*.sqlite"))
                         + list(codex.with_name("desktop").glob("*.db")))
            for database in databases:
                with sqlite3.connect(database) as connection:
                    for (table,) in connection.execute(
                            "SELECT name FROM sqlite_master WHERE type='table'").fetchall():
                        for row in connection.execute(
                                'SELECT * FROM "%s"' % table).fetchall():
                            values.extend(str(value) for value in row)
                connection.close()
        found = [value for text in values for value in uuid.findall(text)
                 if value.lower() not in own]
        self.assertTrue(found, "the sample should contain conversations to show")
        for value in found:
            with self.subTest(value):
                self.assertRegex(value, synthetic,
                                 "a published screenshot must not show a real conversation")
        for name in make_screenshots.WINDOW_NAMES:
            self.assertTrue(name.startswith("example-"), name)

    def test_every_surface_is_drawn_in_the_pinned_theme_and_design(self):
        """The window resolves the stored Theme when it starts, and the default - Use system
        setting - follows Windows' app mode. A scratch installation that stored the defaults was
        photographed dark on a machine in dark mode, beside light panel and popup pictures, under a
        manifest that said light. Passing `--theme` is no way round it: the window's first settings
        read reopens it in the stored theme. So the theme is stored, for every surface alike.

        Since v0.6.10 the Design is pinned the same way, in the same file: every picture is drawn in
        Soft but the designs' own (DESIGNS_PICTURED), each in the design it pictures, and the stored
        settings are the defaults but for the theme and the design."""
        import inspect
        import sys
        import tempfile
        from unittest.mock import patch
        sys.path.insert(0, str(ROOT / "build"))
        sys.path.insert(0, str(ROOT / "src"))
        try:
            import make_screenshots
            from antigravity_auto_resume import settings as policy
            from antigravity_auto_resume.ui import popup as tray_popup
        finally:
            sys.path.pop(0)
            sys.path.pop(0)
        theme = make_screenshots.THEME
        self.assertEqual(theme, self.manifest["theme"])
        self.assertIn(theme, ("light", "dark"), "a picture cannot follow the machine it is made on")
        # The window: what its scratch installation stores, read back the way the product reads it.
        with tempfile.TemporaryDirectory() as scratch:
            home = Path(scratch)
            make_screenshots.write_settings(home)
            stored = policy.load(home / "config" / "settings.json")
            raw = json.loads((home / "config" / "settings.json").read_text(encoding="utf-8"))
        self.assertEqual((stored["theme"], raw["theme"]), (theme, theme))
        self.assertEqual((stored["design"], raw["design"]), ("soft", "soft"))
        self.assertEqual({k: v for k, v in stored.items() if k not in ("theme", "design")},
                         {k: v for k, v in policy.defaults().items() if k not in ("theme", "design")},
                         "otherwise the pictures show the defaults")
        # A design's own pictures store that design, and nothing else apart from the theme.
        with tempfile.TemporaryDirectory() as scratch:
            make_screenshots.write_settings(Path(scratch), design="classic")
            classic = policy.load(Path(scratch) / "config" / "settings.json")
        self.assertEqual(classic, dict(stored, design="classic"))
        # Since v0.6.10 the installation stores the theme it is given, which is THEME unless the
        # audit sheets (`--audit`, never published) ask for the other: no published picture asks.
        # And the design it is given, which is Soft unless the picture is of another design.
        self.assertIn("write_settings(home, theme, design)", inspect.getsource(make_screenshots.scratch_installation))
        self.assertNotIn("policy.defaults()", inspect.getsource(make_screenshots.scratch_installation))
        self.assertNotIn("--theme", inspect.getsource(make_screenshots.render_window))
        for published in (make_screenshots.scratch_installation, make_screenshots.render_window,
                          make_screenshots.render_window_offscreen,
                          make_screenshots.render_panel, make_screenshots.render_popup):
            self.assertIsNone(inspect.signature(published).parameters["theme"].default, published.__name__)
            self.assertIsNone(inspect.signature(published).parameters["design"].default, published.__name__)
        for whole_run in (make_screenshots.main, make_screenshots.render_inputs, make_screenshots.run_job,
                          make_screenshots.window_job, make_screenshots.draw_window, make_screenshots.job_targets):
            self.assertNotIn("theme=", inspect.getsource(whole_run).replace("theme=THEME", ""),
                             "a published picture is drawn in THEME")
            self.assertNotIn("design=\"", inspect.getsource(whole_run),
                             "a published picture is drawn in Soft or in the design it pictures")
        # The panel: served pinned, and its sample's own Theme control says the same.
        self.assertEqual(make_screenshots.sample_panel_data()["settings"]["theme"], theme)
        self.assertEqual(make_screenshots.sample_panel_data()["settings"]["design"], "soft")
        self.assertIn('data-theme="%s" data-theme-pinned=""' % theme, make_screenshots.panel_html(theme=theme))
        # The popup: its renderer is told the theme and the design, rather than trusted to default to them.
        seen = []

        class Renderer:
            theme = design = "unset"

            def layout(self, view, scale, locale):
                seen.append((self.theme, self.design))
                return {"size": (1, 1), "scale": scale, "card": (0, 0, 1, 1),
                        "items": [{"kind": "halo", "cx": 0.5, "cy": 0.5, "state": "idle"}]}

            def draw(self, view, plan, frame=None):
                return type("Canvas", (), {"pixels": lambda canvas: bytes(4)})()

            def close(self):
                pass

        # v0.6.24: the popup's picture is its card alone (card_still, still_pad) - stood in for, as the renderer is.
        with tempfile.TemporaryDirectory() as scratch, patch.object(tray_popup, "Renderer", Renderer),                 patch.object(tray_popup, "card_still", lambda renderer, plan, pad: (1, 1, bytes(4))),                 patch.object(tray_popup.layers, "still_pad", lambda scale: 0):
            make_screenshots.render_popup(Path(scratch) / "popup.png", "en")
            make_screenshots.render_popup(Path(scratch) / "popup.png", "en", design="plain")
        self.assertEqual(seen, [(theme, "soft"), (theme, "plain")])

    def test_the_sample_version_comes_from_the_manifest(self):
        """The whole point: change plugin.json and the picture's version follows."""
        import sys
        sys.path.insert(0, str(ROOT / "build"))
        sys.path.insert(0, str(ROOT / "src"))
        try:
            import make_screenshots
            from antigravity_auto_resume import config
            self.assertEqual(make_screenshots.sample_panel_data()["status"]["version"],
                             config.version())
        finally:
            sys.path.pop(0)
            sys.path.pop(0)


def generator():
    """`build/make_screenshots.py`, imported the way the manifest tests import it."""
    sys.path.insert(0, str(ROOT / "build"))
    try:
        import make_screenshots
        return make_screenshots
    finally:
        sys.path.pop(0)


def strings_in(value):
    """Every string in a parsed JSON value, keys included."""
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for key, item in value.items():
            yield key
            yield from strings_in(item)
    elif isinstance(value, list):
        for item in value:
            yield from strings_in(item)


class EnvelopeTests(unittest.TestCase):
    """What the window is shown, as a manifest input: the same tree gives the same text anywhere.

    The envelope stands in the manifest for fifteen of the package's files, so it has to be as
    reproducible as their bytes were: recorded on one machine, recomputed on a CI runner in
    another language, time zone, code page and temporary directory, on three Pythons. The
    generator pins the clock, the paths, the process id and the machine's answers; these check
    that the pins hold, and that nothing it does can reach the real registry.
    """

    @classmethod
    def setUpClass(cls):
        cls.generator = generator()
        cls.envelope = cls.generator.bridge_envelope("en")
        cls.lines = [json.loads(line) for line in cls.envelope.splitlines()]

    def reply(self, command):
        return next(line["reply"] for line in self.lines if line["command"] == command)

    def test_the_envelope_is_the_same_from_another_root_temp_profile_and_clock(self):
        """A second scratch installation, under a temporary directory whose name has a space and
        non-ASCII letters, another profile directory, the product's own overrides set to values
        that would change the answer if anything read them, and the real clock a year on."""
        import time
        with tempfile.TemporaryDirectory() as scratch:
            temp, profile = Path(scratch) / "다른 임시 é", Path(scratch) / "profile ü"
            temp.mkdir()
            profile.mkdir()
            elsewhere = {"TEMP": str(temp), "TMP": str(temp), "USERPROFILE": str(profile),
                         "ANTIGRAVITY_AUTO_RESUME_LANG": "fr",
                         "ANTIGRAVITY_AUTO_RESUME_HOME": str(Path(scratch) / "another-home"),
                         "ANTIGRAVITY_AUTO_RESUME_AGY_EXE": str(Path(scratch) / "codex.exe"),
                         "CODEX_HOME": str(Path(scratch) / "another-codex")}
            with patch.dict(os.environ, elsewhere), patch.object(tempfile, "tempdir", str(temp)), \
                    patch.object(time, "time", return_value=time.time() + 365 * 86400):
                again = self.generator.bridge_envelope("en")
        self.assertEqual(again, self.envelope)

    def test_an_agy_on_this_pc_s_path_is_never_found(self):
        """agy puts its folder on PATH when it is installed. The generator set the product's own variable to a file
        that does not exist and then unset it, so on such a PC every answer said "agy_found": true and the
        pictures' inputs were not the ones CI computes (CI 51691508307, 2026-12-25)."""
        from antigravity_auto_resume import config
        from antigravity_auto_resume.antigravity import quota
        import motion_window
        with tempfile.TemporaryDirectory() as scratch:
            installed = Path(scratch) / "agy" / "bin"
            installed.mkdir(parents=True)
            (installed / "agy.exe").write_bytes(b"")
            path = str(installed) + os.pathsep + os.environ.get("PATH", "")
            with patch.dict(os.environ, {"PATH": path}):
                os.environ.pop(config.ENV_AGY_EXE, None)
                self.assertEqual(quota.agy_path(), installed / "agy.exe", "the PC this test makes up has an agy")
                again = self.generator.bridge_envelope("en")
                panel = self.generator.fixture()["status"]["desktop"]
                handed = {}

                def started(_command, env=None, **_kwargs):
                    handed.update(env)
                    raise OSError("not started")
                with patch.object(motion_window.subprocess, "run", side_effect=started), self.assertRaises(OSError):
                    motion_window.render(Path(scratch) / "window.exe", {"out": scratch}, Path(scratch) / "job")
        self.assertEqual(again, self.envelope)
        self.assertIs(self.reply("status")["status"]["desktop"]["agy_found"], False)
        self.assertIs(panel["agy_found"], False)
        self.assertIsNone(quota.agy_path(handed), "the render mode's window is handed no agy either")
        # The photographed window's environment is made inside render_window: nothing in the generator unsets the
        # variable again, there or anywhere.
        for name in ("make_screenshots.py", "motion_window.py", "advanced_shots.py"):
            source = (ROOT / "build" / name).read_text(encoding="utf-8")
            with self.subTest(name):
                self.assertEqual(source.count("ENV_AGY_EXE"), 1 if name == "make_screenshots.py" else 0)
        self.assertEqual((ROOT / "build" / "make_screenshots.py").read_text(encoding="utf-8")
                         .count("no_agy_of_this_pc(environment, workspace)"), 1)

    def test_the_envelope_names_no_path_of_this_machine(self):
        spellings = set()
        for directory in (ROOT, Path(tempfile.gettempdir()), Path.home()):
            for path in (directory, directory.resolve()):
                spellings.update((str(path).lower(), path.as_posix().lower()))
        texts = [text.lower() for line in self.lines for text in strings_in(line)]
        for spelling in spellings:
            with self.subTest(spelling):
                self.assertEqual([text for text in texts if spelling in text], [])

    def test_a_path_in_an_answer_is_written_as_its_placeholder(self):
        """None of today's answers carries a path; the day one does, it is rewritten, not hashed."""
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            spellings = self.generator._spellings(("<scratch>", root / "work"), ("<temp>", root))
            answer = {"log": str(root / "work" / "home" / "auto-resume.log"),
                      "other": (root / "elsewhere").as_posix().upper(), "count": 3,
                      "rows": [str(root / "work")]}
            self.assertEqual(self.generator._canonical(answer, spellings),
                             {"log": "<scratch>" + os.sep + "home" + os.sep + "auto-resume.log",
                              "other": "<temp>/ELSEWHERE", "count": 3, "rows": ["<scratch>"]})

    def test_the_pinned_values_are_the_ones_the_answers_carry(self):
        status = self.reply("status")["status"]
        self.assertEqual(status["watcher"]["pid"], self.generator.ENVELOPE_PID)
        self.assertEqual(status["watcher"]["last_tick_at"], self.generator.ENVELOPE_NOW - 1)
        # What the capture shows: a watcher running and checking, recovery on, not registered.
        self.assertEqual((status["watcher_running"], status["watcher"]["ticking"], status["enabled"],
                          status["startup_enabled"]), (True, True, True, False))
        self.assertEqual(self.reply("strings")["language"], "en")
        self.assertEqual(self.reply("strings")["system_language"], "en",
                         "the language Windows asks for is the locale being rendered, not this machine's")
        names = {row["name"] for row in self.reply("dashboard")["pending"]}
        self.assertEqual(names, {"example-project", "example-service"},
                         "the names come from the synthetic Desktop home, never the user's")

    def test_the_panel_the_popup_and_the_window_show_one_fixture_at_one_moment(self):
        """Since v0.6.10 every surface is pictured from one set of records at one set of offsets: the
        panel, the popup and the card at POPUP_NOW, the window at the moment it is photographed. Until
        then the panel registered two rows of its own at times near 1970, so both read "due now" and
        its network failure waited for a usage reset, and the popup was handed a third row, a server
        error, that the window and the panel never showed - three pictures an audit cannot compare."""
        import inspect
        g = self.generator
        fields = ("interruption_id", "thread_id", "name", "category", "state", "code",
                  "eligible_at", "reset_at", "next_retry_at", "thread_enabled")

        def shown(rows):
            return sorted(tuple(row[field] for field in fields) for row in rows)

        window = shown(self.reply("dashboard")["pending"])
        self.assertEqual(len(window), 2)
        self.assertEqual(shown(g.sample_panel_data()["pending"]), window, "the panel's rows")
        self.assertEqual(g.sample_panel_data()["status"]["pending"], len(window), "the panel's count")
        self.assertEqual(shown(g.popup_rows()), window, "the popup's rows")
        # One moment: the envelope's, the popup's and the panel page's clock, and the card's reset is
        # the usage limit's. The window is seeded by the same function, with the same offsets, at the
        # moment it is photographed - the bridge behind it runs with the real clock - and is told that
        # moment, so its countdowns agree with the others; and it is told to print that moment as
        # POPUP_NOW, so its dates and times of day agree with them too, and with every other run's.
        self.assertEqual(g.ENVELOPE_NOW, g.POPUP_NOW)
        self.assertEqual(g.WINDOW_CLOCK, g.POPUP_NOW)
        self.assertEqual({row[3]: row[6] - g.POPUP_NOW for row in window},
                         {"usage_limit": g.USAGE_RESET_IN, "network_transient": g.RETRY_IN})
        self.assertEqual(g.CARD_RESET_AT - g.POPUP_NOW, g.USAGE_RESET_IN)
        self.assertIn("at=%d;" % int(g.POPUP_NOW * 1000), g.pinned_clock())
        # Read in UTC, as the card's reset time is, so a machine's zone cannot set them apart.
        self.assertIn("Real.prototype['get'+part]=Real.prototype['getUTC'+part]", g.pinned_clock())
        page = g.panel_html()
        self.assertLess(page.index(g.pinned_clock()), page.rindex("<script>"),
                        "the page's clock is pinned before the panel's own script reads it")
        capture = inspect.getsource(g.render_window)
        self.assertIn("seed_window_state(home, codex, now)", capture)
        self.assertIn("ANTIGRAVITY_AR_STILL_NOW=repr(now), ANTIGRAVITY_AR_STILL_CLOCK=repr(WINDOW_CLOCK)", capture)

    def test_the_diagnostics_card_and_the_panel_use_current_desktop_facts(self):
        view = self.reply("compatibility")["compatibility"]
        status = self.reply("status")["status"]
        # The card alone carries what recoveries on this PC came to (ownreport/worked.py): the status, which is asked for
        # again every few seconds and is what a tool answers, does not. The pictures' records have no log to place them by.
        self.assertEqual(view.pop("local")["state"], "unavailable")
        self.assertEqual(view, status["desktop"])
        self.assertTrue(view["home_found"])
        self.assertEqual((view["relay"], view["relay_reachable"]), ("on", True))     # pinned with the Desktop, as a working installation says it
        # The installation the pictures photograph has its Antigravity plugin copy, as an installed copy does
        # (seed_plugin_copy): the Diagnostics card says it is present and matches, never that it is missing.
        copy = self.reply("plugin-copy")["result"]
        self.assertEqual((copy["state"], copy["matches"]), ("present", True))
        panel = self.generator.sample_panel_data()["status"]["watcher"]
        # The panel is handed no path, and no count of anyone's reports: it points to the card for those (mcp/server.py).
        self.assertEqual(view["reported"]["state"], "reported")
        public = {key: item for key, item in view.items() if key not in ("home", "identity", "reported")}
        self.assertEqual(panel["compatibility"], public)

    def test_the_reads_are_the_ones_the_window_makes(self):
        """Only questions the window's own code asks, and each photographed page's."""
        # Both halves, every file of each: the reads moved with the pages that make them.
        window = guiscan.window()
        asked = set(re.findall(r'\b(?:Call|CallAsync|CallOnce|Send)\("([a-z-]+)"', window))
        commands = [line["command"] for line in self.lines]
        self.assertEqual(commands, ["strings", "describe", "settings", "status", "dashboard",
                                    "statistics", "compatibility", "plugin-copy", "preview-continuation"])
        self.assertEqual(sorted(set(commands) - asked), [])
        # The Statistics page opens on the first period its list offers.
        first = re.search(r'period\.Items\.Add\(new Choice\("(\d*)"', window).group(1)
        self.assertEqual(dict(self.generator.WINDOW_READS)["statistics"], {"days": int(first)})
        # The Preview is for the first reason of the schema, which is the Settings page's first.
        preview = next(line for line in self.lines if line["command"] == "preview-continuation")
        first_reason = next(field["category"] for field in self.reply("describe")["schema"]
                            if field["name"].startswith("custom_message_") and field.get("category"))
        self.assertEqual(preview["argument"]["category"], first_reason)
        self.assertEqual(preview["reply"]["result"]["category"], first_reason)

    def test_the_registry_reads_as_unregistered_and_refuses_every_write(self):
        """Checked on the stand-in itself. Nothing here calls a function that could write the real
        registry if the stand-in were not in place."""
        stand_in = self.generator._NoRegistration()
        with self.assertRaises(FileNotFoundError):
            stand_in.OpenKey(stand_in.HKEY_CURRENT_USER, "Software", 0, stand_in.KEY_READ)
        for writer in ("CreateKeyEx", "CreateKey", "SetValueEx", "SetValue", "DeleteValue", "DeleteKey"):
            with self.subTest(writer), self.assertRaises(self.generator.RegistryWriteRefused):
                getattr(stand_in, writer)(stand_in.HKEY_CURRENT_USER, "Software")
        self.assertFalse(issubclass(self.generator.RegistryWriteRefused, Exception),
                         "the bridge turns an Exception into a polite refusal, which would hide it")
        from antigravity_auto_resume import startup
        with self.generator._registry_stand_in():
            import winreg
            self.assertIs(type(winreg), self.generator._NoRegistration)
            if os.name == "nt":
                self.assertIs(type(startup._winreg()), self.generator._NoRegistration)
                self.assertIsNone(startup.current_value())
        self.assertIsNot(type(sys.modules.get("winreg")), self.generator._NoRegistration)


class PopupDrawingTests(unittest.TestCase):
    """What draws the popup, keyed so that a move is invisible and an edit is not.

    v0.6.5 moves the popup into `ui/popup/`, the palette into `ui/brand/`, and the Win32
    structures and DLL cache the popup shares with the icon into `win/dll.py`. The popup's
    manifest entry hashes the definitions of its modules pooled by name rather than their
    files, and follows what they import by name to wherever it is defined, so the moves
    leave it where it is while any real change still moves it.
    """

    POPUP = (
        '"""The popup."""\n'
        "import os\n"
        "from . import brand\n"
        "\n"
        "WIDTH = 320  # the card\n"
        "\n"
        "def layout(view):\n"
        '    """Where everything goes."""\n'
        "    from .brand import ACCENT\n"
        "    return {'size': (WIDTH, 40), 'accent': ACCENT, 'rows': len(view)}\n"
        "\n"
        "class Renderer:\n"
        "    def draw(self, plan):\n"
        "        return [brand.SURFACE] * plan['rows']\n"
        "\n"
        "if os.name == 'nt':\n"
        "    import ctypes\n"
        "    class RECT(ctypes.Structure):\n"
        "        _fields_ = [('left', ctypes.c_long)]\n"
        "    def monitor():\n"
        "        return RECT()\n")
    BRAND = ('"""The palette."""\n'
             "ACCENT = '#06B6D4'\n"
             "SURFACE = '#F6F8FB'\n")

    @classmethod
    def setUpClass(cls):
        cls.generator = generator()

    def digest(self, files):
        with tempfile.TemporaryDirectory() as root:
            for name, text in files.items():
                path = Path(root) / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            return self.generator.popup_drawing(root)

    @staticmethod
    def cut(text, *names):
        """`text` without its top-level statements that bind `names`, and those statements."""
        tree = ast.parse(text)
        lines = text.splitlines(keepends=True)
        spans = []
        for node in tree.body:
            bound = {node.name} if isinstance(node, (ast.FunctionDef, ast.ClassDef)) else {
                target.id for target in getattr(node, "targets", []) if isinstance(target, ast.Name)}
            if bound & set(names):
                start = min([node.lineno] + [item.lineno for item in getattr(node, "decorator_list", [])])
                spans.append((start - 1, node.end_lineno))
        assert len(spans) == len(names), (names, spans)
        kept = [line for number, line in enumerate(lines) if not any(a <= number < b for a, b in spans)]
        taken = ["".join(lines[a:b]) + "\n\n" for a, b in spans]
        return "".join(kept), "".join(taken)

    def test_the_patterns_cover_the_popup_the_palette_and_the_packages_they_move_into(self):
        with tempfile.TemporaryDirectory() as root:
            for name in ("tray_popup.py", "tray_popup/window.py", "brand.py", "ui/popup/layout.py",
                         "ui/popup/win/rect.py", "ui/brand/tokens.py", "ui/tray/icon.py", "tray.py",
                         "notice_card.py"):
                (Path(root) / name).parent.mkdir(parents=True, exist_ok=True)
                (Path(root) / name).write_text("X = 1\n", encoding="utf-8")
            covered = [path.relative_to(root).as_posix()
                       for path in self.generator.popup_code_files(root)]
        self.assertEqual(covered, ["brand.py", "tray_popup.py", "tray_popup/window.py",
                                   "ui/brand/tokens.py", "ui/popup/layout.py", "ui/popup/win/rect.py"])

    def test_today_the_patterns_find_every_tracked_popup_and_palette_module(self):
        package = ROOT / "src" / "antigravity_auto_resume"
        found = [path.relative_to(package).as_posix()
                 for path in self.generator.popup_code_files(package)]
        tracked = sorted(srcscan.relative(path).split("/", 1)[1] for path in srcscan.package_files()
                         if re.fullmatch(r"antigravity_auto_resume/"
                                         r"(brand|(brand|ui/popup|ui/brand)/.+)\.py",
                                         srcscan.relative(path)))
        self.assertEqual(found, tracked)
        # Every file of each, not the one file each used to be: since v0.6.10-alpha the popup
        # is thirteen - fourteen since v0.6.10, with the window's messages out of window.py, fifteen
        # since v0.6.11 told a screen reader what is in it, seventeen since v0.6.20 drew the icon's
        # right-click menu there, twenty since v0.6.24 drew the popup as its card alone (layers.py) and gave the
        # status light a module of its own (light.py) - and the palette is ten - eleven since v0.6.10, with
        # brand/design.py, which decides how every design draws the popup and the card, so it is in their key too.
        self.assertEqual(len([name for name in found if name.startswith("ui/popup/")]), 20)
        # Thirteen since v0.6.24, with brand/shape.py: the squircle every rounded thing on the popup and the card is.
        self.assertEqual(len([name for name in found if name.startswith("brand/")]), 13,
                         "thirteen since brand/shape.py")
        self.assertIn("brand/design.py", found)
        self.assertIn("ui/popup/renderer.py", found)
        self.assertIn("brand/tokens.py", found)

    def test_moving_definitions_between_modules_leaves_the_digest(self):
        before = self.digest({"tray_popup.py": self.POPUP, "brand.py": self.BRAND})
        # layout() and half of the guarded block into ui/popup/, a token into ui/brand/, each
        # with the imports that follow it, and the order of what is left changed.
        moved = {
            "tray_popup.py": (
                "import os\n"
                "from . import brand\n"
                "from .ui.popup.layout import WIDTH, layout\n"
                "class Renderer:\n"
                "    def draw(self, plan):\n"
                "        return [brand.SURFACE] * plan['rows']\n"
                "if os.name == 'nt':\n"
                "    from .ui.popup.win import RECT\n"
                "    def monitor():\n"
                "        return RECT()\n"),
            "brand.py": "from .ui.brand.tokens import ACCENT\nSURFACE = '#F6F8FB'  # moved later\n",
            "ui/brand/tokens.py": '"""Tokens."""\nACCENT = \'#06B6D4\'\n',
            "ui/popup/layout.py": (
                "WIDTH = 320\n"
                "def layout(view):\n"
                '    """Where everything goes, now in its own module."""\n'
                "    from ..brand.tokens import ACCENT\n"
                "    return {'size': (WIDTH, 40), 'accent': ACCENT, 'rows': len(view)}\n"),
            "ui/popup/win.py": (
                "import ctypes\n"
                "import os\n"
                "if os.name == 'nt':\n"
                "    class RECT(ctypes.Structure):\n"
                "        _fields_ = [('left', ctypes.c_long)]\n"),
        }
        self.assertEqual(self.digest(moved), before)

    def test_a_change_to_drawing_code_or_a_token_moves_the_digest(self):
        before = self.digest({"tray_popup.py": self.POPUP, "brand.py": self.BRAND})
        changes = {
            "a token": ("brand.py", "#06B6D4", "#0891B2"),
            "a number in the layout": ("tray_popup.py", "(WIDTH, 40)", "(WIDTH, 44)"),
            "a line of drawing code": ("tray_popup.py", "* plan['rows']", "* (plan['rows'] + 1)"),
            "a guard": ("tray_popup.py", "os.name == 'nt'", "os.name != 'nt'"),
            "a new definition": ("brand.py", "SURFACE =", "BORDER = '#E2E8F0'\nSURFACE ="),
            "a renamed definition": ("tray_popup.py", "def monitor", "def primary_monitor"),
        }
        for what, (name, old, new) in changes.items():
            files = {"tray_popup.py": self.POPUP, "brand.py": self.BRAND}
            self.assertIn(old, files[name])
            files[name] = files[name].replace(old, new, 1)
            with self.subTest(what):
                self.assertNotEqual(self.digest(files), before, what + " did not move the digest")

    def test_moving_a_real_definition_of_the_palette_leaves_the_digest(self):
        """The same on the real modules: the palette's last function moved into `ui/brand/` and
        imported back leaves it; one real colour token changed does not."""
        # Since v0.6.10-alpha the palette is a package; `tokens.py` is the file the colours
        # themselves are in, and `colour.py` the arithmetic, so one of each is exercised here.
        popup = real_modules("brand")
        arithmetic, colours = "brand/colour.py", "brand/tokens.py"
        before = self.digest(popup)
        tree = ast.parse(popup[arithmetic])
        last = [node for node in tree.body if isinstance(node, ast.FunctionDef)][-1]
        lines = popup[arithmetic].splitlines(keepends=True)
        start = min([last.lineno] + [decorator.lineno for decorator in last.decorator_list]) - 1
        cut = "".join(lines[start:last.end_lineno])
        left = "".join(lines[:start] + lines[last.end_lineno:]) + \
            "from ..ui.brand.moved import %s\n" % last.name
        moved = dict(popup, **{arithmetic: left,
                               "ui/brand/moved.py": "from ...brand import *  # noqa\n\n" + cut})
        self.assertEqual(self.digest(moved), before)
        palette = ast.parse(popup[colours])
        token = next(node for node in palette.body if isinstance(node, ast.Assign)
                     and isinstance(node.value, ast.Constant) and isinstance(node.value.value, str)
                     and re.fullmatch(r"#[0-9A-Fa-f]{6}", node.value.value))
        rows = popup[colours].splitlines(keepends=True)
        rows[token.lineno - 1] = rows[token.lineno - 1].replace(token.value.value, "#123456", 1)
        recoloured = "".join(rows)
        self.assertNotEqual(recoloured, popup[colours])
        self.assertNotEqual(self.digest(dict(popup, **{colours: recoloured})), before)

    TRAY = ('"""The icon."""\n'
            "import ctypes\n"
            "\n"
            "class GUID(ctypes.Structure):\n"
            "    _fields_ = [('Data1', ctypes.c_ulong)]\n"
            "\n"
            "def countdown(seconds):\n"
            "    return '%ds' % seconds\n"
            "\n"
            "def tooltip(snapshot):\n"
            "    return 'Codex Auto Resume'\n")
    POPUP_WITH_THE_ICON = (
        "import ctypes\n"
        "from . import brand\n"
        "from .tray import GUID, countdown\n"
        "\n"
        "_DLLS = {}\n"
        "\n"
        "def _dll(name):\n"
        "    if name not in _DLLS:\n"
        "        _DLLS[name] = ctypes.WinDLL(name)\n"
        "    return _DLLS[name]\n"
        "\n"
        "def label(seconds):\n"
        "    return countdown(seconds) + brand.SURFACE\n"
        "\n"
        "def register():\n"
        "    return _dll('user32'), GUID()\n")

    def test_what_the_popup_imports_by_name_is_followed_wherever_it_lives(self):
        """`win/dll.py` is not one of the popup's modules, and should not be: it will hold the
        icon's and the card's structures too. What the popup takes from it by name is in the
        key all the same, so moving the popup's DLL cache there, or the icon's structure,
        leaves the key; and a change to what the popup takes from the icon moves it."""
        files = {"tray_popup.py": self.POPUP_WITH_THE_ICON, "brand.py": self.BRAND, "tray.py": self.TRAY}
        before = self.digest(files)
        popup, cache = self.cut(self.POPUP_WITH_THE_ICON, "_DLLS", "_dll")
        tray, guid = self.cut(self.TRAY, "GUID")
        layouts = {}
        for importer in ("tray", "win.dll"):            # re-exported by the icon, or imported directly
            layouts[importer] = {
                "tray_popup.py": popup.replace("from .tray import GUID, countdown",
                                               "from .%s import GUID\nfrom .tray import countdown\n"
                                               "from .win.dll import _dll" % importer),
                "brand.py": self.BRAND,
                "tray.py": "from .win.dll import GUID\n" + tray,
                "win/__init__.py": "",
                "win/dll.py": "import ctypes\n\n" + guid + cache,
            }
            with self.subTest(importer):
                self.assertEqual(self.digest(layouts[importer]), before)
        moved = layouts["win.dll"]
        for what, (name, old, new) in {
                "the countdown the popup shows": ("tray.py", "'%ds' % seconds", "'%d s' % seconds"),
                "the cache the popup's DLL handle fills": ("win/dll.py", "_DLLS = {}", "_DLLS = dict()"),
                "a structure the popup registers": ("win/dll.py", "c_ulong", "c_uint")}.items():
            changed = dict(moved)
            self.assertIn(old, changed[name])
            changed[name] = changed[name].replace(old, new, 1)
            with self.subTest(what):
                self.assertNotEqual(self.digest(changed), before, what + " did not move the digest")
        changed = dict(moved, **{"tray.py": moved["tray.py"].replace("'Codex Auto Resume'", "'Codex'")})
        self.assertNotEqual(changed["tray.py"], moved["tray.py"])
        self.assertEqual(self.digest(changed), before, "the icon's own tooltip is not the popup's drawing")

    def test_what_the_popup_takes_from_win_and_ui_is_in_the_key(self):
        """Step 9, done: the popup's DLL cache and the Win32 declarations it registers its
        window with live in `win/dll.py`, and the countdown it draws in `ui/words.py`. Neither
        is one of the popup's own modules, and what it takes from each by name is in the key
        all the same - so a change to either moves the pictures, and this is where that is
        checked on the real tree rather than on a made-up one.

        The move itself left the key where it was; that was rehearsed here before it happened,
        and the rehearsal is gone because the arrangement it described is the one on disk.
        """
        package = ROOT / "src" / "antigravity_auto_resume"
        imported = [entry.split(" | ")[0] for entry in self.generator.imported_definitions(
            package, self.generator.popup_code_files(package))]
        for name in ("countdown", "GUID", "WNDCLASSW"):
            with self.subTest(name):
                self.assertIn(name, imported, "%s is drawn with, so it belongs in the key" % name)
        # `win.library()` is not, and should not be: the popup calls it through the package
        # rather than by name, and what it hands back is handles. Handles draw nothing; the
        # declarations above and the countdown below are what a picture depends on.

        real = real_modules("brand", "ui/tray", "ui/words.py", "win/dll.py")
        before = self.digest(real)
        for what, (name, old, new) in {
                "the countdown the popup shows": ("ui/words.py", '"%ds" % secs', '"%d s" % secs'),
                "a declaration it registers": ("win/dll.py", "C.c_ssize_t", "C.c_longlong")}.items():
            changed = dict(real)
            self.assertIn(old, changed[name], what)
            changed[name] = changed[name].replace(old, new, 1)
            with self.subTest(what):
                self.assertNotEqual(self.digest(changed), before, what + " did not move the digest")
        # And the icon's own tooltip is still not the popup's drawing.
        changed = dict(real, **{"ui/tray/words.py":
                                real["ui/tray/words.py"].replace('"tray.title"', '"tray.name"', 1)})
        self.assertNotEqual(changed["ui/tray/words.py"], real["ui/tray/words.py"])
        self.assertEqual(self.digest(changed), before, "the icon's own tooltip is not the popup's")

    def test_the_spelling_of_a_tree_does_not_depend_on_the_python(self):
        """3.13 changed `ast.dump`'s default to leave empty fields out; the digest leaves them out
        on every version, so a field a later Python adds with an empty default changes nothing."""
        spelled = self.generator._canonical_ast(ast.parse("def f(a, *, b=1):\n    return a\n"))
        self.assertNotIn("=[]", spelled)
        self.assertNotIn("=None", spelled)
        self.assertNotIn("lineno", spelled)


class CardPictureTests(unittest.TestCase):
    """The notification card's pictures, pinned the way the popup's are.

    Until v0.6.5 the README's notification was a capture of a Windows toast taken before Open
    Dashboard existed, and nothing pinned it, so nothing noticed that it no longer showed what
    the product does. The card's pictures are keyed by what the card says - built by the
    watcher's own builder from the catalogs - and by a digest of the definitions that draw it,
    pooled by name across its modules, the package they move into and the popup's renderer and
    palette it is painted with.
    """

    SYNTHETIC = re.compile(r"^(?:0a1b2c3d-|([0-9a-f])\1{7}-|deadbeef-|12345678-)", re.I)

    @classmethod
    def setUpClass(cls):
        cls.generator = generator()
        cls.manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))

    def locales(self):
        return self.generator.LOCALES + self.generator.EXTRA_LOCALES

    def test_every_card_picture_is_pinned_under_its_locales_entry(self):
        expected = set()
        for locale in self.locales():
            with self.subTest(locale=locale):
                self.assertIn("<card render:%s>" % locale, self.manifest["inputs"])
            for asset, copy in self.generator.card_paths(locale).values():
                expected.update(path.relative_to(ROOT).as_posix() for path in (asset, copy) if path)
        for name in sorted(expected):
            with self.subTest(name):
                self.assertIn(name, self.manifest["images"], "a card picture the manifest does not pin")
        # Both themes in both README languages, each an asset with its documentation copy.
        for locale, pairs in CARD_COPIES.items():
            made = {asset.relative_to(ROOT).as_posix(): copy.relative_to(ROOT).as_posix()
                    for asset, copy in self.generator.card_paths(locale).values()}
            self.assertEqual(made, pairs)
        # No picture of a notification is left outside the manifest, as notification.png was. The card's motion
        # pictures (v0.6.16) are pinned by their own manifest, assets/motion.json, and held there by test_motion_fidelity.
        motion_path = ROOT / "assets" / "motion.json"
        moving = set(json.loads(motion_path.read_text(encoding="utf-8"))["images"]) if motion_path.is_file() else set()
        pictured = {path.relative_to(ROOT).as_posix() for folder in ("assets", "docs/images")
                    for path in (ROOT / folder).glob("*notification*.png")}
        self.assertEqual(pictured - moving, expected)

    def test_the_card_says_what_the_watcher_would_say(self):
        """The watcher's builder, the catalogs' words, the sample's conversation - never a real one."""
        import time
        from antigravity_auto_resume import l10n, notice_card, reasons
        g = self.generator
        at = time.strftime("%H:%M", time.gmtime(g.CARD_RESET_AT))
        for locale in self.locales():
            words = l10n.catalog(locale)
            view = g.card_view(locale)
            with self.subTest(locale=locale):
                self.assertEqual(view["locale"], locale)
                self.assertEqual(view["title"], g.WINDOW_NAMES[0])
                self.assertEqual(view["line"], words["msg.toast_usage_at"].replace("{time}", at))
                self.assertEqual(view["chip"], l10n.text(reasons.label_key("usage_limit"), locale))
                self.assertEqual(view["origin"], words["msg.toast_thread"].replace("{uuid}", g.WINDOW_THREADS[0]))
                self.assertEqual([(action["label"], action["primary"]) for action in view["actions"]],
                                 [(words["msg.toast_button_cancel"], False), (words["msg.toast_button_open"], True)])
                drawn = " ".join(notice_card.texts(view))
                self.assertNotIn(g.CARD_INTERRUPTION, drawn, "the capability id stays in the button's URI")
                for value in re.findall(r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}"
                                        r"-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b", drawn):
                    self.assertRegex(value, self.SYNTHETIC, "a published picture must not show a real conversation")
        # The same conversation, resetting at the same moment, as the popup's usage-limit row.
        row = next(row for row in g.popup_rows() if row["category"] == "usage_limit")
        self.assertEqual((row["thread_id"], row["name"], row["reset_at"]),
                         (g.WINDOW_THREADS[0], g.WINDOW_NAMES[0], g.CARD_RESET_AT))

    def test_the_card_entry_is_the_same_on_any_machine(self):
        """The toast writes the reset in local time and speaks the stored language; neither the
        machine's clock, its language nor a language already chosen in the process moves it."""
        import time
        from antigravity_auto_resume import l10n, notify
        before = self.generator.card_render_input("en")
        preference, local_time = l10n.preference(), notify._local_time
        elsewhere = lambda seconds=None: time.gmtime((time.time() if seconds is None else seconds) + 9 * 3600)
        with patch.dict(os.environ, {l10n.ENV_LANG: "ja"}), patch.object(time, "localtime", elsewhere):
            l10n.set_preference("de")
            try:
                self.assertEqual(self.generator.card_render_input("en"), before)
            finally:
                l10n.set_preference(preference)
        self.assertIs(notify._local_time, local_time, "the pinned clock is put back")
        self.assertEqual(l10n.preference(), preference, "and the language")

    def test_the_card_entry_moves_when_what_it_says_moves(self):
        from antigravity_auto_resume import l10n
        g = self.generator
        drawing = g.card_drawing()
        before = g.card_render_input("en", drawing)
        l10n.catalog("en")
        changes = {
            "a catalog word": lambda: patch.dict(l10n._CACHE["en"], {"msg.toast_button_open": "Open the Dashboard"}),
            "the reset time": lambda: patch.object(g, "CARD_RESET_AT", g.CARD_RESET_AT + 60),
            "the conversation's name": lambda: patch.object(g, "WINDOW_NAMES", ("example-other",) + g.WINDOW_NAMES[1:]),
            "a theme pictured": lambda: patch.object(g, "CARD_THEMES", ("light", "dark")),
        }
        for what, change in changes.items():
            with self.subTest(what), change():
                self.assertNotEqual(g.card_render_input("en", drawing), before, what + " did not move the entry")
        self.assertEqual(g.card_render_input("en", drawing), before)

    def drawing(self, files):
        with tempfile.TemporaryDirectory() as root:
            for name, text in files.items():
                path = Path(root) / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            return self.generator.card_drawing(root)

    def real(self):
        # v0.6.10-alpha: the countdown and the Win32 declarations the card's window is
        # registered with moved into ui/ and win/, and the digest follows them; so does the
        # card's window code, which notice_window.py became ui/card/ in the same release. v0.6.11: and which face a
        # language is set in, which the popup's fonts ask win/typeface.py.
        return real_modules("notice_card.py", "notice_window.py", "brand",
                            "ui/tray", "ui/card", "ui/words.py", "win/dll.py", "win/typeface.py")

    def test_the_patterns_cover_the_card_the_package_it_moves_into_and_the_popup_it_is_painted_by(self):
        with tempfile.TemporaryDirectory() as root:
            for name in ("notice_card.py", "notice_window.py", "notice_presence.py", "notifier.py",
                         "ui/card/view.py", "ui/card/win/layer.py", "ui/popup/layout.py", "ui/brand/tokens.py",
                         "tray_popup.py", "tray_popup/window.py", "brand.py", "tray.py", "ui/tray/icon.py"):
                (Path(root) / name).parent.mkdir(parents=True, exist_ok=True)
                (Path(root) / name).write_text("X = 1\n", encoding="utf-8")
            covered = [path.relative_to(root).as_posix() for path in self.generator.card_code_files(root)]
        self.assertEqual(covered, ["brand.py", "notice_card.py", "notice_window.py", "tray_popup.py",
                                   "tray_popup/window.py", "ui/brand/tokens.py", "ui/card/view.py",
                                   "ui/card/win/layer.py", "ui/popup/layout.py"])
        today = [path.relative_to(ROOT / "src" / "antigravity_auto_resume").as_posix()
                 for path in self.generator.card_code_files()]
        for name in ("notice_card.py", "notice_window.py", "ui/popup/renderer.py",
                     "brand/tokens.py"):
            self.assertIn(name, today)

    def test_a_change_to_what_draws_the_card_moves_the_digest(self):
        real = self.real()
        before = self.drawing(real)
        self.assertEqual(before, self.generator.card_drawing(),
                         "these are everything the card's digest reads today")
        for what, (name, old, new) in {
                "the card's layout": ("notice_card.py", 'button_h = px(brand.LAYOUT["button_height"])',
                                      'button_h = px(brand.LAYOUT["button_height"] + 2)'),
                "the card's own light": ("ui/card/card.py", "brand.glow(self.vm[\"status\"], age, age,",
                                         "brand.glow(self.vm[\"status\"], age + 1, age,"),
                "its floating shadow": ("notice_card.py", "DARK_ENOUGH = 0.05", "DARK_ENOUGH = 0.06"),
                "the popup's renderer it is painted by": ("ui/popup/renderer.py", "class Renderer(StatusLight):",
                                                          "class Renderer(StatusLight):\n    painted = True\n"),
                "a colour token": ("brand/tokens.py", '"canvas":  "#E9EEF4"', '"canvas":  "#E9EEF5"')}.items():
            changed = dict(real)
            self.assertIn(old, changed[name], what)
            changed[name] = changed[name].replace(old, new, 1)
            with self.subTest(what):
                self.assertNotEqual(self.drawing(changed), before, what + " did not move the digest")

    def test_moving_the_card_into_ui_card_leaves_the_digest(self):
        """v0.6.10-alpha moves the card into `ui/card/`: its layout and its motion leave `notice_card.py`
        for their own modules, with the imports that follow them, and comments change on the way."""
        real = self.real()
        before = self.drawing(real)
        rest, moved = PopupDrawingTests.cut(real["notice_card.py"], "layout", "CardMotion")
        moved_files = dict(real, **{
            "notice_card.py": rest.replace("# ----", "# moved: ----") + "\nfrom .ui.card.layout import layout, CardMotion\n",
            "ui/__init__.py": "",
            "ui/card/__init__.py": '"""The notification card."""\n',
            "ui/card/layout.py": ("from __future__ import annotations\n"
                                  "from ... import brand, tray_popup\n"
                                  "from ...notice_card import SETTLED, HOLD_MS, EXIT_MS, ENTRANCE_MS, SWAP_MS, "
                                  "SLIDE_MS, HOVER_GRACE_MS, entrance, leaving\n\n" + moved),
        })
        self.assertEqual(self.drawing(moved_files), before)


class IconMotionPictureTests(unittest.TestCase):
    """The README's GIF of the notification-area icon's motion (v0.6.5), pinned the way the card's pictures are.

    The user asked for it ("마크다운에 아이콘 GIF 있으면 좋을 거 같아"). It is the icon's own frames at the moments its
    own timer shows them, drawn by the generator and never by hand, and its manifest entry is keyed by what it
    pictures and by a digest of the definitions the frames and their schedule are made of - so it goes stale exactly
    when the motion, its numbers, the mark or its colours change, and not when the icon's menu or the popup does.
    """

    GIF = "docs/images/icon-motion.png"

    @classmethod
    def setUpClass(cls):
        cls.generator = generator()
        cls.manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
        cls.made = cls.generator.icon_motion_frames()

    def test_the_gif_is_pinned_and_both_readmes_show_it_with_words_for_it(self):
        self.assertIn("<icon motion>", self.manifest["inputs"])
        self.assertIn(self.GIF, self.manifest["images"])
        self.assertEqual(self.manifest["images"][self.GIF]["size"], "%dx%d" % (self.made["width"], self.made["height"]))
        for name in READMES:
            if not (ROOT / name).is_file():
                continue
            body = (ROOT / name).read_text(encoding="utf-8")
            with self.subTest(name):
                found = re.search(r'<img src="%s" alt="([^"]{80,})"' % re.escape(self.GIF), body)
                self.assertIsNotNone(found, "%s shows the icon's motion, with alt text that says what it shows" % name)

    @staticmethod
    def chunks(data: bytes) -> list:
        """A PNG's chunks as (kind, payload), with every deflated one inflated.

        What is compared has to be the picture, not the deflate stream that carries it. The same
        bytes given to `zlib.compress` do not come back the same length from every Python: 3.14
        ships zlib-ng, which found this picture 3 bytes shorter than 3.13 did, and a test that
        compared the files byte for byte called that a stale commit. Inflating first compares what
        a viewer would see - the pixels, the frame rectangles, the delays and the order - and still
        fails the moment the generator would draw something else.
        """
        import zlib
        found, at = [], 8
        while at < len(data):
            length, kind = struct.unpack(">I4s", data[at:at + 8])
            body = data[at + 8:at + 8 + length]
            if kind == b"IDAT":
                body = zlib.decompress(body)
            elif kind == b"fdAT":
                body = body[:4] + zlib.decompress(body[4:])
            found.append((kind, body))
            at += 12 + length
        return found

    def test_it_is_small_and_exactly_what_the_generator_writes(self):
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / "icon-motion.png"
            self.generator.render_icon_motion(target)
            written = target.read_bytes()
        committed = (ROOT / self.GIF).read_bytes()
        kinds = [kind for kind, _ in self.chunks(committed)]
        # So that a comparison of two empty lists can never be the thing that passes.
        for required in (b"IHDR", b"acTL", b"fcTL", b"IDAT", b"fdAT", b"IEND"):
            self.assertIn(required, kinds)
        self.assertEqual([kind for kind, _ in self.chunks(written)], kinds,
                         "the committed picture is not the generator's; run build/make_screenshots.py --icon")
        for index, ((kind, mine), (_, theirs)) in enumerate(zip(self.chunks(written), self.chunks(committed))):
            with self.subTest("%s #%d" % (kind.decode("ascii"), index)):
                self.assertEqual(mine, theirs,
                                 "the committed picture is not the generator's; "
                                 "run build/make_screenshots.py --icon")
        # 768 KiB since v0.6.8, from 300: attention and a failure now move for as long as they last, where each used
        # to hold still after one pulse, and a failure blinks as it sweeps, so two more of the five columns change in
        # almost every picture. 1 MiB since 0.1.0: the head glides through the ring's seven colours as it travels (the
        # maintainer's icon of 2026-12-08), where v0.6.26's kept one accent, so its pixels change colour in every frame
        # of a sweep - 882,150 bytes for the same frames that were 683,295. A ceiling, not a target: no frame is thinned.
        self.assertLess(len(committed), 1024 * 1024)
        # An APNG since v0.6.6: a PNG whose first frame is what a viewer without animation shows, so the
        # badge's gradient and the ring's edges keep their colours instead of sharing 255 of them.
        self.assertEqual(committed[:8], b"\x89PNG\r\n\x1a\n")
        self.assertIn(b"acTL", committed, "it is animated")
        self.assertEqual(committed[committed.index(b"acTL") + 8:committed.index(b"acTL") + 12][2:], b"\x00\x00",
                         "it loops for ever")

    def test_every_picture_is_the_icon_s_frame_at_that_moment(self):
        """Two loops of watching from two breaths before a sweep, recovering's sweeps, attention's slow breath, a
        failure's quick sweeps and paused, as the icon's rules have them at each picture's moment - never breathing
        while it travels."""
        from antigravity_auto_resume import brand
        from antigravity_auto_resume.ui import tray
        g = self.generator
        start, end = g.icon_motion_stretch()
        top = tray.ICON_MOTION["levels"] - 1
        breath, motion = brand.GLOW["monitoring_ms"], tray.ICON_MOTION
        loop = breath * (motion["breaths"] + motion["sweep_breaths"])
        self.assertEqual((start, end), (breath, 2 * loop))
        self.assertEqual((start, end), (4400, 44000))
        sweeps_at = breath * motion["breaths"] - start                  # the first sweep, in the stretch's own ms
        frames = self.made["frames"]
        self.assertEqual(sum(delay for delay, _, _ in frames), end - start)      # ms, as an APNG counts
        self.assertTrue(all(delay > 0 for delay, _, _ in frames))
        self.assertEqual(len(self.made["moments"]), len(frames))
        seen = {state: set() for state, _ in g.ICON_MOTION_LIGHTS}
        for (delay, _, shown), moment in zip(frames, self.made["moments"]):
            for state, frame in shown.items():
                seen[state].add(tuple(frame))
                with self.subTest(state=state, moment=moment):
                    if frame[0] != 0 and state != "failed":
                        self.assertEqual(frame[1], top, "a head that has left its place is at full brightness")
                    if state in ("recovering", "idle"):
                        self.assertEqual(frame[1], top, "recovering never breathes, and paused is still")
                    if state == "watching" and moment < sweeps_at - 100:
                        self.assertEqual(frame[0], 0, "no sweep while it breathes")
                    if state == "attention":
                        self.assertEqual(frame[0], 0, "attention breathes at home and never sweeps")
        # The stroke's own positions in the notification area's fine steps (tray_fine times the window's, every
        # 3.75 degrees rather than fifteen): its place and each step clockwise of it, to the far end. The picture
        # drew the window's coarse steps until 2026-10-19, which stepped where the tray glides.
        positions = motion["positions"] * motion["tray_fine"]
        stroke = set(range(round(tray.ICON_SWEEP / (360.0 / positions)) + 1))
        self.assertEqual({position for position, _ in seen["watching"]}, stroke, "watching sweeps the whole stroke")
        self.assertIn((0, 0), seen["watching"], "and breathes to its low")
        self.assertEqual({position for position, _ in seen["recovering"]}, stroke)
        # A failure's sweep is twice as quick at the same frame rate: it passes some positions between frames, and
        # reaches both ends of the stroke.
        self.assertTrue({0, max(stroke)} <= {position for position, _ in seen["failed"]})
        # And it blinks as it goes (v0.6.8), far out as well as at home.
        self.assertLessEqual(min(level for _, level in seen["failed"]), top // 8)
        self.assertTrue(any(position > 0 and level < top for position, level in seen["failed"]))
        # Attention's slow breath dims most of the way down: its frames need not land on the lowest level itself.
        self.assertLessEqual(min(level for _, level in seen["attention"]), top // 8)
        self.assertEqual({position for position, _ in seen["attention"]}, {0})
        self.assertEqual(seen["idle"], {(0, top)})

    @staticmethod
    def delays(data: bytes) -> list:
        """Each picture's delay in milliseconds, read from the APNG's fcTL chunks in order.

        A GIF counted hundredths; an APNG carries a numerator and a denominator, which the writer sets
        to milliseconds over 1000 - the icon's own rates are milliseconds, so nothing is rounded away.
        """
        found, at = [], 8
        while at + 8 <= len(data):
            length, kind = struct.unpack(">I4s", data[at:at + 8])
            if kind == b"fcTL":
                numerator, denominator = struct.unpack(">HH", data[at + 28:at + 32])
                found.append(int(round(numerator * 1000.0 / (denominator or 1000))))
            at += 12 + length
        return found

    def test_no_picture_is_shorter_than_a_browser_shows_it(self):
        """Browsers - Chromium, Firefox and Safari alike - show a picture of 10 ms or less for 100 ms. The first
        GIF merged the four states' moments into hundredths of a second, and where watching's and recovering's frames
        fell 10 ms apart a picture got 10 ms: on GitHub the 9.6 s loop took about 10.95 s, with fifteen stalls, most
        of them in the turns. So moments closer than ICON_MOTION_SHORTEST are shown as one picture."""
        g = self.generator
        start, end = g.icon_motion_stretch()
        self.assertEqual(g.ICON_MOTION_SHORTEST, 2)
        made = [delay for delay, _, _ in self.made["frames"]]
        self.assertGreaterEqual(min(made), g.ICON_MOTION_SHORTEST * 10, sorted(made)[:20])
        committed = self.delays((ROOT / self.GIF).read_bytes())
        self.assertEqual(committed, made)
        self.assertEqual(sum(committed), end - start, "the loop is as long as the stretch it shows")

    def test_it_loops_without_a_jump(self):
        """The GIF starts again where its stretch ends: the same frame of every state, as watching's loop and a whole
        number of recovering's and a failure's turns have it - and attention, whose 5.6 s breath does not divide the
        stretch, within one level of 24 of the frame it began with."""
        from antigravity_auto_resume.ui import tray
        g = self.generator
        start, end = g.icon_motion_stretch()
        first = self.made["frames"][0][2]
        for state, _ in g.ICON_MOTION_LIGHTS:
            with self.subTest(state=state):
                moment = end if state == "watching" else end - start
                position, level = tray.icon_frame(state, moment, None)
                if state == "attention":
                    self.assertEqual(position, first[state][0])
                    self.assertLessEqual(abs(level - first[state][1]), 1)
                else:
                    self.assertEqual(tuple(first[state]), (position, level))

    def drawing(self, files):
        with tempfile.TemporaryDirectory() as root:
            for name, text in files.items():
                path = Path(root) / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            return self.generator.icon_drawing(root)

    def real(self):
        return real_modules("ui/tray", "brand", "notice_card.py")

    def test_the_entry_moves_when_the_motion_or_the_mark_changes_and_not_otherwise(self):
        from antigravity_auto_resume.ui import tray
        real = self.real()
        before = self.drawing(real)
        self.assertEqual(before, self.generator.icon_drawing(), "the four modules hold everything the digest reads")
        turn_ms = '"turn_frame_ms": %d,' % tray.ICON_MOTION["turn_frame_ms"]
        glow = re.search(r'"monitoring_ms": (\d+)', real["brand/light.py"])
        moves = {
            "the way it turns": ("ui/tray/motion.py", 'ICON_SHAPE["arc_end"] - 360.0 * position', 'ICON_SHAPE["arc_end"] + 360.0 * position'),
            "the breaths before a sweep": ("ui/tray/motion.py", '"breaths": 3,', '"breaths": 4,'),
            "the sweep's slot": ("ui/tray/motion.py", '"sweep_breaths": 2,', '"sweep_breaths": 3,'),
            "how much of the slot it travels": ("ui/tray/motion.py", '"sweep_out": 0.4,', '"sweep_out": 0.45,'),
            "the pause at the far end": ("ui/tray/motion.py", '"sweep_hold": 0.025,', '"sweep_hold": 0.05,'),
            "recovering's rest at home": ("ui/tray/motion.py", '"recover_rest": 0.075,', '"recover_rest": 0.1,'),
            "how far along the stroke it goes": ("brand/mark.py", '"arc_start": 125.0, "arc_end": 55.0,',
                                                 '"arc_start": 130.0, "arc_end": 55.0,'),
            "the frame rate while it travels": ("ui/tray/motion.py", turn_ms, turn_ms.replace(",", "1,")),
            "the breath's depth": ("ui/tray/motion.py", '"dim": 0.6,', '"dim": 0.5,'),
            "the breath's rhythm": ("brand/light.py", glow.group(0), '"monitoring_ms": %d' % (int(glow.group(1)) + 100)),
            # 0.1.0: the moving head takes the ring's colour where it stands (ui.tray.icon_head_colour ->
            # brand.icon_ring_colour, the maintainer's icon of 2026-12-08), so the ring's stops colour the motion where
            # v0.6.26's single ICON_ACCENT did; the accent no longer reaches the motion's drawing.
            "the ring's colours": ("brand/mark.py", '(1.00, "#2B78FF"),', '(1.00, "#2B78FE"),'),
            "attention's rhythm": ("brand/light.py", '"attention_ms": 5600,', '"attention_ms": 6600,'),
            "which states breathe in place": ("ui/tray/motion.py", '"attention": "attention_ms"}', '"attention": "recovering_ms"}'),
            "how quickly a failure sweeps": ("ui/tray/motion.py", '"failed_slot": 0.5,', '"failed_slot": 0.6,'),
            "what a failure blinks on": ("ui/tray/motion.py", 'ICON_TRAVEL_BREATHS = {"failed": "failed_ms"}',
                                         'ICON_TRAVEL_BREATHS = {"failed": "attention_ms"}'),
        }
        for what, (name, old, new) in moves.items():
            changed = dict(real)
            self.assertIn(old, changed[name], what)
            changed[name] = changed[name].replace(old, new, 1)
            with self.subTest(what):
                self.assertNotEqual(self.drawing(changed), before, what + " did not move the entry")
        stays = {
            "the icon's menu": ("ui/tray/menu.py", "MENU_OPEN, MENU_TOGGLE, MENU_STOP, MENU_PENDING = 1, 2, 3, 4",
                                "MENU_OPEN, MENU_TOGGLE, MENU_STOP, MENU_PENDING = 1, 2, 3, 5"),
            "the popup's renderer": ("ui/popup/renderer.py", "class Renderer(StatusLight):",
                                     "class Renderer(StatusLight):\n    painted = True\n"),
            "the notification card": ("notice_card.py", "DARK_ENOUGH = 0.05", "DARK_ENOUGH = 0.06"),
            "a comment on the motion": ("ui/tray/motion.py", "# The tile colour the breath dims the head toward.", "# The tile colour."),
        }
        for what, (name, old, new) in stays.items():
            changed = dict(real)
            self.assertIn(old, changed[name], what)
            changed[name] = changed[name].replace(old, new, 1)
            with self.subTest(what):
                self.assertEqual(self.drawing(changed), before, what + " moved the entry")

    def test_moving_the_motion_into_a_module_of_its_own_leaves_the_entry(self):
        """The move this was written for has happened - the motion left `tray.py` for
        `ui/tray/motion.py` in v0.6.10-alpha, and this entry did not change - so it asks the
        same question of the next move instead: the frame table leaving `motion.py` for a file
        beside it, with the import that brings it back, is the same GIF."""
        real = self.real()
        before = self.drawing(real)
        names = ("ICON_BREATHS", "ICON_SWEEPS", "ICON_TRAVEL_BREATHS", "ICON_MOTION", "ICON_SWEEP",
                 "_breath_level", "icon_turn", "icon_frame", "icon_frame_ms", "IconFrames", "_mark_cover", "_marked")
        rest, moved = PopupDrawingTests.cut(real["ui/tray/motion.py"], *names)
        moved_files = dict(real, **{
            "ui/tray/motion.py": rest + "\nfrom .frames import %s\n" % ", ".join(names),
            "ui/tray/frames.py": ("from __future__ import annotations\nimport math\n"
                                  "from ... import brand\nfrom .motion import icon_brand_state\n\n"
                                  + moved),
        })
        self.assertEqual(self.drawing(moved_files), before)

    def test_the_entry_moves_when_what_is_pictured_moves(self):
        g = self.generator
        drawing = g.icon_drawing()
        before = g.icon_render_input(drawing)
        for what, change in {
                "the size": lambda: patch.object(g, "ICON_MOTION_SIZE", 32),
                "a ground": lambda: patch.object(g, "ICON_MOTION_GROUNDS", (("light", "#F3F3F3"), ("dark", "#1F1F1F"))),
                "the states": lambda: patch.object(g, "ICON_MOTION_LIGHTS", g.ICON_MOTION_LIGHTS[:3]),
                "the shortest picture": lambda: patch.object(g, "ICON_MOTION_SHORTEST", 3)}.items():
            with self.subTest(what), change():
                self.assertNotEqual(g.icon_render_input(drawing), before, what + " did not move the entry")
        self.assertEqual(g.icon_render_input(drawing), before)


class AuditSheetTests(unittest.TestCase):
    """`make_screenshots.py --audit OUT` (v0.6.10): light and dark sheets of the four surfaces, for
    developers. Every committed picture is light, so these are the only pictures of the dark half and
    of a change before it is made - and they are written under OUT and nowhere else: never docs/,
    never assets/, never the manifest.

    Checked with the renderers stood in for, so it runs anywhere: each writes a small picture where it
    is told to, and Edge's screenshot of a sheet is a small picture too. What is checked is where
    things go, what each surface is asked for, and the sheet's own layout.
    """

    @classmethod
    def setUpClass(cls):
        cls.generator = generator()

    @staticmethod
    def published():
        """Every file under assets/ and docs/, with its size and time."""
        return {path.relative_to(ROOT).as_posix(): (path.stat().st_size, path.stat().st_mtime_ns)
                for folder in ("assets", "docs") for path in (ROOT / folder).rglob("*") if path.is_file()}

    def run_audit(self, *arguments):
        """`main(["--audit", *arguments])` with every renderer stood in for; (mocks, files written)."""
        from contextlib import redirect_stdout
        import io
        from unittest.mock import MagicMock
        g = self.generator
        written = []

        def picture(target, width=12, height=8):
            target = Path(target)
            written.append(target)
            g.write_png(target, width, height, bytes(width * height * 4))

        def window(targets, theme=None):
            for target in targets.values():
                picture(target, 30, 20)
            return {page: g.dimensions(target) for page, target in targets.items()}

        def edge(argv, **_options):
            shot = next(part.split("=", 1)[1] for part in argv if part.startswith("--screenshot="))
            size = next(part.split("=", 1)[1] for part in argv if part.startswith("--window-size="))
            picture(Path(shot), *(int(value) for value in size.split(",")))

        mocks = {"render_window": MagicMock(side_effect=window),
                 "render_panel": MagicMock(side_effect=lambda target, **_options: picture(target, 20, 30)),
                 "render_popup": MagicMock(side_effect=lambda target, _locale, **_options: picture(target, 10, 16)),
                 "render_card": MagicMock(side_effect=lambda target, _locale, _theme, **_options: picture(target, 11, 7)),
                 "system_dpi": MagicMock(return_value=144),
                 "find_edge": MagicMock(return_value=Path("msedge.exe"))}
        with ExitStack() as stack:
            for name, mock in mocks.items():
                stack.enter_context(patch.object(g, name, mock))
            stack.enter_context(patch.object(g.subprocess, "run", side_effect=edge))
            stack.enter_context(redirect_stdout(io.StringIO()))
            self.assertEqual(g.main(["--audit"] + list(arguments)), 0)
        return mocks, written

    def test_it_writes_both_themes_under_out_and_nothing_else(self):
        from antigravity_auto_resume import l10n
        g = self.generator
        manifest, published = MANIFEST.read_bytes(), self.published()
        language = os.environ.get(l10n.ENV_LANG)
        with tempfile.TemporaryDirectory() as scratch:
            out = Path(scratch) / "before"
            mocks, written = self.run_audit(str(out))
            made = sorted(path.relative_to(out).as_posix() for path in out.rglob("*") if path.is_file())
            # Every picture a renderer was told to write is under OUT; Edge's own shot of a sheet goes
            # to a temporary folder of its own and is copied in.
            for path in written:
                if path.name != "sheet.png":
                    self.assertIn(out.resolve(), path.resolve().parents, path)
            surfaces = ("card", "panel", "popup", "window-overview", "window-pending")
            self.assertEqual(made, sorted(["%s/%s.png" % (theme, stem) for theme in ("dark", "light") for stem in surfaces]
                                          + ["sheet-%s.%s" % (theme, kind) for theme in ("dark", "light")
                                             for kind in ("html", "png")]))
            # Each surface in each theme, at the window's scale, from the one fixture.
            self.assertEqual([call.kwargs["theme"] for call in mocks["render_window"].call_args_list], ["light", "dark"])
            for name in ("render_panel", "render_popup"):
                self.assertEqual([(call.kwargs["theme"], call.kwargs["scale"]) for call in mocks[name].call_args_list],
                                 [("light", 1.5), ("dark", 1.5)], name)
            self.assertEqual({call.kwargs["height"] for call in mocks["render_panel"].call_args_list},
                             {g.AUDIT_PANEL_HEIGHT})
            self.assertEqual([(call.args[2], call.kwargs["scale"], call.kwargs["themes"])
                              for call in mocks["render_card"].call_args_list],
                             [("light", 1.5, ("light", "dark")), ("dark", 1.5, ("light", "dark"))])
            # Still pictures, since the popup's and the card's move where they are made (v0.6.10): a sheet is
            # a photograph of a page, and a light moving on it would be caught wherever it happened to be.
            for name in ("render_popup", "render_card"):
                self.assertEqual([call.kwargs["moving"] for call in mocks[name].call_args_list], [False, False], name)
            # The sheet: every picture at its own size, inside the page, none over another.
            page = (out / "sheet-dark.html").read_text(encoding="utf-8")
            width, height = (int(value) for value in re.search(r"width:(\d+)px;height:(\d+)px", page).groups())
            boxes = [tuple(int(value) for value in found) for found in re.findall(
                r'<img src="[^"]+" width="(\d+)" height="(\d+)" style="left:(\d+)px;top:(\d+)px"', page)]
            self.assertEqual(len(boxes), len(surfaces))
            sources = re.findall(r'<img src="([^"]+)"', page)
            self.assertEqual(sorted(sources), sorted("dark/%s.png" % stem for stem in surfaces))
            for (w, h, left, top), source in zip(boxes, sources):
                self.assertEqual(g.png_size(out / source), (w, h), source)
                self.assertLessEqual((left + w, top + h), (width, height))
            for first, (w1, h1, x1, y1) in enumerate(boxes):
                for w2, h2, x2, y2 in boxes[first + 1:]:
                    self.assertTrue(x1 + w1 <= x2 or x2 + w2 <= x1 or y1 + h1 <= y2 or y2 + h2 <= y1)
            self.assertIn(g.config.version(), page)
            # The heading puts POPUP_NOW over the three surfaces drawn at it, not over the window,
            # which is seeded at its own capture's moment.
            from html import escape
            title = g.audit_title("dark", "en", 1.5)
            self.assertIn(escape(title), page)
            moment = g.time.strftime("%Y-%m-%d %H:%M UTC", g.time.gmtime(g.POPUP_NOW))
            self.assertIn("the panel, popup and card at %s," % moment, title)
            self.assertIn("the window at its capture's moment", title)
            # A second run beside the first: one before-and-after sheet per theme, of the same surfaces.
            after = Path(scratch) / "after"
            self.run_audit(str(after), "--before", str(out))
            pair = (after / "pair-light.html").read_text(encoding="utf-8")
            self.assertEqual(len(re.findall(r'src="\.\./before/light/', pair)), len(surfaces))
            self.assertEqual(len(re.findall(r'src="light/', pair)), len(surfaces))
            self.assertTrue((after / "pair-dark.png").is_file())
        self.assertEqual(MANIFEST.read_bytes(), manifest, "the audit never writes the manifest")
        self.assertEqual(self.published(), published, "nor anything under assets/ or docs/")
        self.assertEqual(os.environ.get(l10n.ENV_LANG), language, "and it puts the language back")

    def test_it_refuses_to_write_where_published_pictures_live(self):
        manifest, published = MANIFEST.read_bytes(), self.published()
        for inside in (ROOT / "docs" / "images" / "audit", ROOT / "assets", ROOT / "docs"):
            with self.subTest(inside.relative_to(ROOT).as_posix()), self.assertRaises(SystemExit):
                self.run_audit(str(inside))
        self.assertEqual(MANIFEST.read_bytes(), manifest)
        self.assertEqual(self.published(), published)
        self.assertFalse((ROOT / "docs" / "images" / "audit").exists())


def process_ended(pid: int, wait: float = 10) -> bool:
    """Whether the process `pid` has ended, or does within `wait` seconds."""
    import time
    if os.name != "nt":
        end = time.monotonic() + wait
        while True:
            try:
                os.kill(pid, 0)
            except ProcessLookupError:
                return True
            if time.monotonic() > end:
                return False
            time.sleep(0.1)
    import ctypes
    kernel32 = ctypes.WinDLL("kernel32")
    kernel32.OpenProcess.restype = ctypes.c_void_p
    kernel32.WaitForSingleObject.argtypes = (ctypes.c_void_p, ctypes.c_ulong)
    kernel32.CloseHandle.argtypes = (ctypes.c_void_p,)
    handle = kernel32.OpenProcess(0x00100000, False, pid)          # SYNCHRONIZE
    if not handle:
        return True
    try:
        return kernel32.WaitForSingleObject(handle, int(wait * 1000)) == 0
    finally:
        kernel32.CloseHandle(handle)


def end_process(pid: int) -> None:
    """Ends the process `pid` if it still runs: a test's own leftovers, cleared whatever it found."""
    if process_ended(pid, wait=0):
        return
    if os.name != "nt":
        import signal
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        return
    import ctypes
    kernel32 = ctypes.WinDLL("kernel32")
    kernel32.OpenProcess.restype = ctypes.c_void_p
    kernel32.TerminateProcess.argtypes = (ctypes.c_void_p, ctypes.c_uint)
    kernel32.CloseHandle.argtypes = (ctypes.c_void_p,)
    handle = kernel32.OpenProcess(0x0001 | 0x00100000, False, pid)          # PROCESS_TERMINATE | SYNCHRONIZE
    if handle:
        try:
            kernel32.TerminateProcess(handle, 1)
        finally:
            kernel32.CloseHandle(handle)
    process_ended(pid, wait=10)


class FasterRunTests(unittest.TestCase):
    """A whole run draws only what is stale, side by side, and photographs a window when it says it is ready (v0.6.11).

    Until then a run drew every picture, one after another, and waited a fixed fifteen seconds for each window - a
    quarter of an hour on a busy machine - and the watcher's mutex was held for 40 s and 20 s a page, so a late page
    of a slow run was photographed with no watcher and the run stopped. The pictures themselves are the same bytes;
    these hold the machinery that makes them sooner to what it promises.
    """

    @classmethod
    def setUpClass(cls):
        cls.generator = generator()
        cls.manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))

    def test_the_capture_waits_for_the_window_s_word_with_the_old_wait_as_its_limit(self):
        g = self.generator
        script = (ROOT / "build" / "capture_window.ps1").read_text(encoding="utf-8")
        self.assertNotIn("Start-Sleep -Seconds $Wait", script)
        for needle in ("$env:ANTIGRAVITY_AR_STILL_READY = $readyName", "EventWaitHandle", "$ready.WaitOne(",
                       "Remove-Item Env:\\ANTIGRAVITY_AR_STILL_READY"):
            self.assertIn(needle, script)
        # The moment of capture one at a time, from the inactive caption until the window is gone.
        taken = script.index("$turn.WaitOne()")
        self.assertLess(script.index("$ready.WaitOne("), taken)
        self.assertLess(taken, script.index("SendMessage($handle, 0x0086"))
        self.assertLess(script.index("Stop-Process -Id $process.Id"), script.index("$turn.ReleaseMutex()"))
        # Taken again while Windows has painted the caption active since it was told otherwise.
        printed = script.index("::PrintWindow($handle")
        self.assertLess(printed, script.index("if (-not [CaptureNative.Win]::CaptionActive($handle)) { break }"))
        self.assertLess(script.index("while ($true) {"), script.index("SendMessage($handle, 0x0086"))
        # And the window a capture starts never takes the foreground, whose caption the redraw would paint active.
        window = guiscan.whole()
        self.assertIn("return Soft.StillReady != null || base.ShowWithoutActivation;", window)
        self.assertIn("if (Soft.StillReady != null) created.ExStyle |= 0x08000000;", window)
        # A window that is busy when the wait runs out is waited for before the turn is taken, not while holding it.
        self.assertLess(script.index("SendMessage($handle, 0x0000"), taken)
        # The old wait is the limit, and the generator asks for it.
        self.assertEqual(g.CAPTURE_WAIT, 15)
        self.assertIn('"-Wait", str(CAPTURE_WAIT)', inspect.getsource(g.render_window))
        # The window reads the name once, beside the other two things only a picture asks of it, and sets the event
        # in one place; nothing the product runs names it.
        named = {path.name for path in guiscan.sources() if "ANTIGRAVITY_AR_STILL_READY" in path.read_text(encoding="utf-8")}
        self.assertEqual(named, {"SoftTheme.cs"})
        texts = {path.name: path.read_text(encoding="utf-8") for path in guiscan.sources()}
        setting = {name for name, text in texts.items() if "EventWaitHandle.OpenExisting(Soft.StillReady)" in text}
        self.assertEqual(setting, {"DashboardData.cs"})
        # One other file names a wait handle (v0.6.16): the update's close request, which the window only waits on.
        # It is never set by the window, and it is never the capture's.
        handles = {name for name, text in texts.items() if "EventWaitHandle" in text}
        self.assertEqual(handles, {"DashboardData.cs", "WindowReopen.cs"})
        self.assertNotIn("StillReady", texts["WindowReopen.cs"])
        self.assertNotIn(".Set()", texts["WindowReopen.cs"])
        self.assertEqual([path for path in srcscan.package_files()
                          if "ANTIGRAVITY_AR_STILL_READY" in srcscan.read(path)], [])

    def test_the_window_says_it_is_ready_only_once_the_requested_page_is_drawn_from_every_answer(self):
        """The word is worth only what it waits for: the page the capture asked for, showing, every read it made
        answered and applied, nothing gliding - and every read counted, so one that bypassed the count would let a
        picture be taken before its answer arrived."""
        settled = guiscan.member_body("SettingsForm", "Settled")
        self.assertIn("currentPage != firstPage", settled, "the page the command line asked for")
        self.assertIn("bridge.InFlight > 0", settled, "no read on its way")
        self.assertIn("Transition.Moving > 0", settled, "nothing gliding")
        for page, needle in (("settings", "previewToken > 0"), ("statistics", "statsToken > 0"),
                             ("diagnostics", "compatView != null || compatUnreadable")):
            self.assertIn('firstPage == "%s"' % page, settled)
            self.assertIn(needle, settled, page)
        self.assertIn("if (snapshot == null) return false;", settled, "every other page is drawn from the snapshot")
        watch = guiscan.member_body("SettingsForm", "WatchForStill")
        self.assertIn("Soft.StillReady == null", watch, "a person's window watches for nothing")
        self.assertIn("auditing", watch, "nor does an audit")
        self.assertIn("ticks == stillSince", watch, "and it waits for a tick of the window's clock")
        # Every read is counted: the one-shot bridge is called only through the two counted calls of the long-lived
        # one, and the window makes no bridge of its own but through it.
        bridge = guiscan.type_body("PersistentBridge")

        def method(name):
            # By its braces; guiscan.member_body reads a return type with no space in it, and these return a
            # Dictionary<string, object>.
            return guiscan._block(bridge, bridge.index(" Dictionary<string, object> %s(" % name))

        self.assertEqual(bridge.count("once.Call("), 2)
        for name in ("Call", "CallOnce"):
            self.assertIn("Interlocked.Increment(ref calls)", method(name), name)
        self.assertIn("CallCounted(command, argument)", method("Call"))
        self.assertIn("once.Call(", method("CallCounted"))
        self.assertIn("once.Call(", method("CallOnce"))
        window = guiscan.whole()
        self.assertEqual(window.count("CallCounted("), 2, "declared once, and called from Call alone")
        self.assertEqual(len(re.findall(r"new Bridge\(", window)),
                         len(re.findall(r"new PersistentBridge\([^;]*new Bridge\(|var bridge = new Bridge\(", window)))
        # The pages the generator asks for are the ones the window's command line names.
        for page in self.generator.WINDOW_PAGES:
            self.assertIn('"%s"' % page, window, page)

    def test_every_read_the_window_queues_is_counted_from_the_moment_it_is_queued(self):
        """Call counts a read only once a worker has started it. The Preview's - queued as its timer stopped - the
        status line's, and Diagnostics' plugin copy and state folder set nothing Settled reads before they were
        queued, so on a loaded machine whose worker started a clock tick late the window could say it held still
        without their answers. They go through PersistentBridge.Queue, counted on the window's thread before they
        are queued; every other read the window queues sets a flag Settled reads first."""
        bridge = guiscan.type_body("PersistentBridge")
        queue = guiscan._block(bridge, bridge.index("internal void Queue(Action work)"))
        self.assertLess(queue.index("Interlocked.Increment(ref calls)"), queue.index("ThreadPool.QueueUserWorkItem("),
                        "counted before a worker can take it")
        self.assertRegex(queue, r"try \{ work\(\); \}\s*finally \{ System\.Threading\.Interlocked\.Decrement\(ref calls\); \}",
                         "and until the work, which posts the answer, has returned")
        for name in ("RunPreview", "RefreshStatusAsync", "LoadPluginCopy", "LoadStateAccess"):
            body = guiscan.member_body("SettingsForm", name)
            self.assertIn("bridge.Queue(delegate", body, name)
            self.assertNotIn("QueueUserWorkItem", body, name)
        # The flags, each set on the window's thread, and each one Settled reads.
        flags = {"refreshing = true": "refreshing", "loadingCompat = true": "loadingCompat",
                 "loadingStats = true": "loadingStats", "readingFailure = true": "readingFailure",
                 "acknowledging = true": "acknowledging", "readingSettings = true": "readingSettings",
                 "reopening = true": "reopening", "SetBusy(true)": "busy > 0"}
        settled = guiscan.member_body("SettingsForm", "Settled")
        for read in flags.values():
            self.assertIn(read, settled)
        self.assertIn("busy = Math.Max(0, busy + (on ? 1 : -1));", guiscan.member_body("SettingsForm", "SetBusy"))
        # No picture reaches these: the constructor's queued work refreshes the cached words on disk, which the window
        # does not show; a click starts the watcher; the per-conversation message and the log are dialogs of their own.
        unreached = {"SettingsForm", "StartWatcher", "BuildConversationMessage", "BuildLogs", "BuildDetectionCheck"}
        signature = re.compile(r"(?m)^ {8}(?:(?:%s) )*[\w<>\[\]\.\?]+(?:, [\w<>\[\]\.\?]+)* (\w+)\("
                               % "|".join(guiscan.MODIFIERS))
        queued = {}
        for part in guiscan.parts_of("SettingsForm"):
            for found in signature.finditer(part):
                body = guiscan._block(part, found.start())
                if "ThreadPool.QueueUserWorkItem(" in body:
                    queued[found.group(1)] = body[:body.index("ThreadPool.QueueUserWorkItem(")]
        self.assertLessEqual(unreached, set(queued))
        self.assertGreaterEqual(len(set(queued) - unreached), 10, "the scan finds the window's reads")
        for name, before in sorted(queued.items()):
            if name in unreached:
                continue
            with self.subTest(name):
                self.assertTrue(any(flag in before for flag in flags),
                                name + " queues a read that nothing counts until a worker starts it")

    def test_as_many_windows_are_open_at_once_as_asked_and_one_more_waits_its_turn(self):
        """Twelve windows started together each took two minutes to answer; one alone took ten seconds. And a session
        crashed while several were captured, so one is the default and more are asked for (`--windows N`)."""
        import threading
        import uuid
        g = self.generator
        self.assertEqual(g.WINDOWS_AT_ONCE, 1)
        source = inspect.getsource(g.render_window)
        self.assertLess(source.index("with window_turn():"), source.index('"powershell.exe"'))
        if os.name != "nt":
            self.skipTest("a turn is a Windows mutex")
        for count in (1, 2, 3):
            # A name of this test's own, so a generator running on this machine is neither waited for nor held up.
            with self.subTest(windows=count), patch.object(g, "WINDOWS_AT_ONCE", count), \
                    patch.object(g, "WINDOW_TURNS", "Local\\AntigravityAutoResume.Test.%s" % uuid.uuid4().hex):
                # Each turn in a thread of its own, as each capture takes one: a turn is a mutex, which the thread
                # holding it would simply take again.
                holding = [threading.Event() for _turn in range(count)]
                give_back = [threading.Event() for _turn in range(count)]
                one_more = threading.Event()

                def hold(number):
                    with g.window_turn():
                        holding[number].set()
                        give_back[number].wait(30)

                def waiting():
                    with g.window_turn():
                        one_more.set()

                holders = [threading.Thread(target=hold, args=(number,), daemon=True) for number in range(count)]
                for holder in holders:
                    holder.start()
                self.assertTrue(all(event.wait(10) for event in holding), "%d window(s) may be open at once" % count)
                waiter = threading.Thread(target=waiting, daemon=True)
                waiter.start()
                self.assertFalse(one_more.wait(0.5), "one more window opened beside %d" % count)
                give_back[-1].set()
                self.assertTrue(one_more.wait(10), "and it opens once one of them has closed")
                for event in give_back:
                    event.set()
                for thread in holders + [waiter]:
                    thread.join(10)

    def test_the_number_of_windows_at_once_is_asked_for_on_the_command_line_and_reaches_every_job(self):
        from contextlib import redirect_stderr, redirect_stdout
        import io
        g = self.generator
        for text, count in (("1", 1), ("2", 2), (" 4 ", 4), (str(g.WINDOWS_AT_MOST), g.WINDOWS_AT_MOST)):
            self.assertEqual(g.windows_at_once(text), count)
        for text in ("0", "-1", str(g.WINDOWS_AT_MOST + 1), "two", "", "1.5"):
            with self.subTest(text=text), self.assertRaises(SystemExit):
                g.windows_at_once(text)
        # A job is a process of its own, and its windows take their turns within the run's number.
        job = {"kind": "window", "locale": "ko", "design": None}
        with patch.object(g, "WINDOWS_AT_ONCE", 3):
            self.assertEqual(g.job_command(job)[-4:], ["--job", json.dumps(job), "--windows", "3"])
        self.assertEqual(g.job_command(job)[-2:], ["--windows", "1"])
        seen = []
        with patch.object(g, "WINDOWS_AT_ONCE", 1), \
                patch.object(g, "run_job", lambda asked: seen.append((asked, g.WINDOWS_AT_ONCE)) or {}), \
                redirect_stdout(io.StringIO()):
            self.assertEqual(g.main(["--job", json.dumps(job), "--windows", "3"]), 0)
            self.assertEqual(seen, [(job, 3)])
        # A run's own option, and the turns read it as they are asked for.
        self.assertIn("count = windows_at_once(WINDOWS_AT_ONCE)", inspect.getsource(g.window_turn))
        self.assertEqual(self.run_main("--windows", "2")[2], 2)
        self.assertEqual(self.run_main()[2], 1)
        with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            g.main(["--windows", "0"])
        self.assertEqual(g.WINDOWS_AT_ONCE, 1)

    def test_a_turn_held_by_a_process_that_was_killed_is_given_back(self):
        """A job killed holding a turn - for its time, or with its run - gives it back to whoever waits for one.

        A semaphore's count is lost with a process killed holding it, for as long as anybody keeps the semaphore
        open - here the waiting run, as another generator run on the machine would: a mutex is abandoned to the
        next waiter."""
        import subprocess
        import threading
        import uuid
        g = self.generator
        if os.name != "nt":
            self.skipTest("a turn is a Windows mutex")
        name = "Local\\AntigravityAutoResume.Test.%s" % uuid.uuid4().hex
        takes = ("import sys, time; sys.path.insert(0, sys.argv[1]); import make_screenshots as g; "
                 "g.WINDOW_TURNS = sys.argv[2]; g.WINDOWS_AT_ONCE = int(sys.argv[3]); turn = g.window_turn(); "
                 "turn.__enter__(); print('held', flush=True); time.sleep(60)")
        # Two turns, so the one given back is not simply the only one there is.
        count = 2
        holders, takers = [], []
        taken = [threading.Event() for _turn in range(count)]
        done = threading.Event()

        def take(number):
            with g.window_turn():
                taken[number].set()
                done.wait(30)

        with patch.object(g, "WINDOW_TURNS", name), patch.object(g, "WINDOWS_AT_ONCE", count):
            try:
                for _turn in range(count):
                    holder = subprocess.Popen([sys.executable, "-c", takes, str(ROOT / "build"), name, str(count)],
                                              stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="utf-8", errors="replace",
                                              creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
                    holders.append(holder)
                    self.assertEqual(holder.stdout.readline().strip(), "held")
                # This run waits for every turn, each in a thread of its own, while the others hold them all.
                takers = [threading.Thread(target=take, args=(number,), daemon=True) for number in range(len(taken))]
                for taker in takers:
                    taker.start()
                self.assertFalse(taken[0].wait(0.5), "a turn was taken while every one was held")
                for holder in holders:
                    holder.kill()
                    holder.wait(10)
                self.assertTrue(all(event.wait(10) for event in taken), "a killed process kept its window's turn")
            finally:
                done.set()
                for taker in takers:
                    taker.join(10)
                for holder in holders:
                    if holder.poll() is None:
                        holder.kill()
                        holder.wait(10)
                    holder.stdout.close()

    def test_a_run_that_is_stopped_ends_every_job_it_started_and_starts_no_other(self):
        """The jobs have no console, so a Ctrl+C never reached them: they went on drawing after the run had ended."""
        from contextlib import redirect_stdout
        import io
        import time
        g = self.generator
        with tempfile.TemporaryDirectory() as scratch:
            marks = Path(scratch)
            waits = "import os, sys, time; open(sys.argv[1], 'w').write(str(os.getpid())); time.sleep(60)"
            # Once both others are running, a result the run cannot read: the run itself fails.
            breaks = ("import os, sys, time; end = time.time() + 30\n"
                      "while time.time() < end and not all(os.path.exists(p) for p in sys.argv[1:]): time.sleep(0.1)\n"
                      "print('%s{', flush=True)" % g.JOB_RESULT)

            def command(job):
                if job["locale"] == "breaks":
                    return [sys.executable, "-c", breaks, str(marks / "a"), str(marks / "b")]
                return [sys.executable, "-c", waits, str(marks / job["locale"])]

            queued = ["q1", "q2", "q3"]
            jobs = [{"kind": "panel", "locale": name, "design": None} for name in ["a", "b", "breaks"] + queued]
            begun = time.monotonic()
            with patch.object(g, "job_command", command), redirect_stdout(io.StringIO()):
                with self.assertRaises(ValueError):
                    g.run_jobs(jobs, workers=3)
            self.assertLess(time.monotonic() - begun, 40, "the run waited for its jobs instead of ending them")
            started = sorted(path.name for path in marks.iterdir())
            # The worker "breaks" leaves may take the next job before the run has read what "breaks" printed: that
            # one is ended with the rest. No other is started.
            self.assertIn("a", started)
            self.assertIn("b", started)
            self.assertLessEqual(len([name for name in started if name in queued]), 1, started)
            for name in started:
                # Empty only for a job ended between opening its mark and writing it.
                pid = (marks / name).read_text(encoding="utf-8")
                self.assertTrue(not pid or process_ended(int(pid)), "job %s is still running" % name)
            time.sleep(1.5)
            self.assertEqual(sorted(path.name for path in marks.iterdir()), started,
                             "a job was started after the run had stopped")

    def test_a_run_killed_outright_ends_every_job_it_started(self):
        """A run killed from outside - by whatever ran it, with no Ctrl+C to act on - left its jobs drawing on."""
        import subprocess
        import time
        if os.name != "nt":
            self.skipTest("a Windows job")
        # Each job writes its process id once it runs, whole (written aside and renamed), and waits.
        waits = ("import os, sys, time; p = sys.argv[1]; open(p + '.new', 'w').write(str(os.getpid())); "
                 "os.replace(p + '.new', p); time.sleep(60)")
        run = ("import os, sys; sys.path.insert(0, sys.argv[1]); import make_screenshots as g; "
               "g.job_command = lambda job: [sys.executable, '-c', %r, os.path.join(sys.argv[2], job['locale'])]; "
               "g.run_jobs([{'kind': 'panel', 'locale': name, 'design': None} for name in ('a', 'b')], workers=2)"
               % waits)
        with tempfile.TemporaryDirectory() as scratch:
            marks = Path(scratch)
            generator_run = subprocess.Popen([sys.executable, "-c", run, str(ROOT / "build"), str(marks)],
                                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                             creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            try:
                end = time.monotonic() + 60
                while time.monotonic() < end and not all((marks / name).is_file() for name in ("a", "b")):
                    time.sleep(0.1)
                self.assertTrue(all((marks / name).is_file() for name in ("a", "b")), "the jobs did not start")
            finally:
                generator_run.kill()
                generator_run.wait(10)
            for name in ("a", "b"):
                self.assertTrue(process_ended(int((marks / name).read_text(encoding="utf-8"))), "job %s outlived its run" % name)

    def test_a_slow_window_is_waited_for_rather_than_failing_the_run(self):
        """With every processor taken by other work, windows took more than the five minutes a capture was given, and
        four of seven window jobs failed a run over windows that were only slow; the last job took 45 minutes."""
        g = self.generator
        self.assertIn("timeout=CAPTURE_LIMIT", inspect.getsource(g.render_window))
        self.assertIn("timeout=JOB_LIMIT", inspect.getsource(g.run_jobs))
        self.assertGreaterEqual(g.CAPTURE_LIMIT, 30 * 60)
        self.assertGreater(g.JOB_LIMIT, 45 * 60)
        # A window is still photographed after CAPTURE_WAIT whether it said it was ready or not.
        self.assertLess(g.CAPTURE_WAIT, g.CAPTURE_LIMIT)

    def test_a_capture_leaves_nothing_it_started_running(self):
        """A capture killed for its time left its window open, which then reopened itself in the defaults."""
        g = self.generator
        self.assertIn("run_contained(", inspect.getsource(g.render_window))
        if os.name != "nt":
            self.skipTest("a Windows job")
        import ctypes
        starts = ("import subprocess, sys; child = subprocess.Popen([sys.executable, '-c', 'import time; "
                  "time.sleep(60)'], creationflags=0x08000000); print(child.pid)")
        done = g.run_contained([sys.executable, "-c", starts], timeout=60, env=dict(os.environ))
        self.assertEqual(done.returncode, 0, done.stderr)
        child = int(done.stdout.split()[-1])
        kernel32 = ctypes.WinDLL("kernel32")
        kernel32.OpenProcess.restype = ctypes.c_void_p
        kernel32.WaitForSingleObject.argtypes = (ctypes.c_void_p, ctypes.c_ulong)
        kernel32.CloseHandle.argtypes = (ctypes.c_void_p,)
        handle = kernel32.OpenProcess(0x00100000, False, child)          # SYNCHRONIZE
        if handle:
            try:
                self.assertEqual(kernel32.WaitForSingleObject(handle, 10000), 0, "what it started is still running")
            finally:
                kernel32.CloseHandle(handle)

    def test_the_mutex_holder_lives_exactly_as_long_as_its_capture(self):
        """No timer: it holds until its standard input closes, which `render_window` does, or its parent ends."""
        import subprocess
        g = self.generator
        self.assertNotIn("time.time() - started <", g.HOLD_MUTEX)
        self.assertIn("sys.stdin.buffer.read()", g.HOLD_MUTEX)
        self.assertIn("release(holder)", inspect.getsource(g.render_window))
        self.assertNotIn("holder.kill()", inspect.getsource(g.render_window))
        with tempfile.TemporaryDirectory() as scratch:
            home = Path(scratch) / "home"
            holder = subprocess.Popen([sys.executable, "-c", g.HOLD_MUTEX, str(ROOT / "src"), str(home), "unknown"],
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                      encoding="utf-8", errors="replace", creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            try:
                self.assertEqual(holder.stdout.readline().strip(), "held")
                with self.assertRaises(subprocess.TimeoutExpired):
                    holder.wait(2.5)
                g.release(holder)
                self.assertEqual(holder.returncode, 0, holder.stderr.read())
            finally:
                if holder.poll() is None:
                    holder.kill()
                    holder.wait(10)
                holder.stdout.close()
                holder.stderr.close()

    def test_the_mutex_holder_ends_with_the_capture_that_started_it_however_that_ends(self):
        """A capture killed outright - for its time, or with its run - closes nothing itself: its end of the holder's
        standard input is closed by Windows as the process goes, and the holder, reading it, ends at once. Nothing
        else holds that end open: it is not handed to any process the capture starts."""
        import subprocess
        import time
        g = self.generator
        source = inspect.getsource(g.render_window)
        self.assertIn("stdin=subprocess.PIPE", source[source.index("holder = subprocess.Popen("):])
        # The capture, as `render_window` starts its holder; and, as `render_window` does, it starts another
        # process after it, which must not keep the holder's input open either.
        capture = ("import subprocess, sys\n"
                   "holder = subprocess.Popen([sys.executable, '-c', sys.argv[1], sys.argv[2], sys.argv[3], 'unknown'],\n"
                   "                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,\n"
                   "                          text=True, creationflags=0x08000000)\n"
                   "assert holder.stdout.readline().strip() == 'held'\n"
                   "other = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'],\n"
                   "                         stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=0x08000000)\n"
                   "print(holder.pid, other.pid, flush=True)\n"
                   "import time; time.sleep(60)\n")
        with tempfile.TemporaryDirectory() as scratch:
            home = Path(scratch) / "home"
            parent = subprocess.Popen([sys.executable, "-c", capture, g.HOLD_MUTEX, str(ROOT / "src"), str(home)],
                                      stdout=subprocess.PIPE, stderr=subprocess.PIPE, encoding="utf-8", errors="replace",
                                      creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            pids = []
            try:
                line = parent.stdout.readline()
                pids = [int(word) for word in line.split()]
                self.assertEqual(len(pids), 2, line + parent.stderr.read() if parent.poll() is not None else line)
                holder = pids[0]
                self.assertFalse(process_ended(holder, wait=1), "the holder ended while its capture ran")
                parent.kill()
                parent.wait(10)
                begun = time.monotonic()
                self.assertTrue(process_ended(holder, wait=20), "the holder outlived the capture that started it")
                self.assertLess(time.monotonic() - begun, 15)
            finally:
                if parent.poll() is None:
                    parent.kill()
                    parent.wait(10)
                for pid in pids:
                    end_process(pid)
                parent.stdout.close()
                parent.stderr.close()

    def test_every_picture_is_drawn_by_one_job_or_copied_from_one(self):
        g = self.generator
        drawn = [g.manifest_key(path) for job in g.whole_run_jobs() for path in g.job_targets(job).values()]
        self.assertEqual(len(drawn), len(set(drawn)), "no picture is drawn by two jobs")
        copies, extras = g.picture_set()
        self.assertEqual([g.manifest_key(path) for path in list(copies) + list(copies.values()) + extras],
                         list(self.manifest["images"]), "the manifest lists the pictures in the order it always did")
        self.assertEqual(sorted(drawn), sorted(g.manifest_key(path) for path in list(copies) + extras))
        # Every input a job is judged by is one the manifest records.
        for job in g.whole_run_jobs():
            for name in g.job_inputs(job):
                self.assertIn(name, self.manifest["inputs"], job)

    def test_a_job_is_stale_exactly_when_what_it_is_drawn_from_moved(self):
        g = self.generator
        jobs, recorded = g.whole_run_jobs(), self.manifest
        # v0.6.20: the DPI the window's pictures are drawn at (`window_dpi`); a manifest from before names the display's.
        inputs, dpi = dict(recorded["inputs"]), recorded.get("window_dpi", recorded.get("system_dpi"))

        def stale_with(**changes):
            moved = dict(inputs)
            for name, value in changes.get("inputs", {}).items():
                moved[name] = value
            return [(job["kind"], job["locale"], job["design"]) for job in jobs
                    if g.stale(job, changes.get("recorded", recorded), moved, changes.get("dpi", dpi))]

        self.assertEqual(stale_with(), [], "the committed pictures are what the manifest records")
        self.assertEqual(stale_with(inputs={"<bridge envelope:ko>": "moved"}), [("window", "ko", None)])
        self.assertEqual(stale_with(inputs={"<card render:ja>": "moved"}), [("card", "ja", None)])
        self.assertEqual(stale_with(inputs={"<panel render:en:plain>": "moved"}), [("panel", "en", "plain")])
        self.assertEqual(stale_with(inputs={"<icon motion>": "moved"}), [("icon", None, None)])
        windows = [(job["kind"], job["locale"], job["design"]) for job in jobs if job["kind"] == "window"]
        self.assertEqual(stale_with(inputs={"<window sources>": "moved"}), windows)
        self.assertEqual(stale_with(dpi=dpi + 1), windows)
        self.assertEqual(len(stale_with(inputs={"build/make_screenshots.py": "moved"})), len(jobs),
                         "a change to the generator draws everything")
        self.assertEqual(len(stale_with(recorded=None)), len(jobs))
        # A picture that is not the bytes recorded, or has no lights recorded, is drawn again with its job.
        other = json.loads(json.dumps(recorded))
        other["images"]["docs/images/tray-popup-de.png"]["sha256"] = "0" * 64
        del other["lights"]["docs/images/design-classic-card.png"]
        self.assertEqual(stale_with(recorded=other), [("popup", "de", None), ("card", "en", "classic")])

    def run_main(self, *arguments):
        """`main(arguments)` with the inputs, the scaling and the jobs stood in for, into a copy of the manifest;
        (the jobs asked for, the manifest it wrote, how many windows its jobs were to have open at once)."""
        from contextlib import redirect_stdout
        import io
        from unittest.mock import MagicMock
        g = self.generator
        windows = []

        def drawn(_jobs, _workers=None):
            windows.append(g.WINDOWS_AT_ONCE)
            return {}, 0

        jobs = MagicMock(side_effect=drawn)
        with tempfile.TemporaryDirectory() as scratch:
            manifest = Path(scratch) / "screenshots.json"
            manifest.write_bytes(MANIFEST.read_bytes())
            with ExitStack() as stack:
                # main sets the number of windows for the run it is: given back after it.
                stack.enter_context(patch.object(g, "WINDOWS_AT_ONCE", g.WINDOWS_AT_ONCE))
                stack.enter_context(patch.object(g, "MANIFEST", manifest))
                stack.enter_context(patch.object(g, "render_inputs", MagicMock(return_value=dict(self.manifest["inputs"]))))
                stack.enter_context(patch.object(g, "system_dpi", MagicMock(
                    return_value=self.manifest.get("window_dpi", self.manifest.get("system_dpi")))))
                stack.enter_context(patch.object(g, "run_jobs", jobs))
                stack.enter_context(patch.object(g, "copy_file", MagicMock(side_effect=AssertionError("copied"))))
                stack.enter_context(redirect_stdout(io.StringIO()))
                self.assertEqual(g.main(list(arguments)), 0)
            return [call.args[0] for call in jobs.call_args_list], manifest.read_bytes(), windows[-1]

    def test_a_run_with_nothing_stale_draws_nothing_and_writes_the_manifest_it_read(self):
        asked, written, _windows = self.run_main()
        self.assertEqual(asked, [[]])
        self.assertEqual(written, MANIFEST.read_bytes())

    def test_all_draws_every_job(self):
        asked, written, windows = self.run_main("--all", "--jobs", "3", "--windows", "2")
        self.assertEqual(asked, [self.generator.whole_run_jobs()])
        self.assertEqual(written, MANIFEST.read_bytes(), "every record kept, since the stand-in drew nothing")
        self.assertEqual(windows, 2)

    def test_breathing_draws_only_the_pictures_that_do_not_move_yet(self):
        from contextlib import redirect_stdout
        import io
        from unittest.mock import MagicMock
        g = self.generator
        for everything in (False, True):
            jobs = MagicMock(return_value=({}, 0))
            with tempfile.TemporaryDirectory() as scratch, ExitStack() as stack:
                manifest = Path(scratch) / "screenshots.json"
                manifest.write_bytes(MANIFEST.read_bytes())
                stack.enter_context(patch.object(g, "MANIFEST", manifest))
                stack.enter_context(patch.object(g, "run_jobs", jobs))
                stack.enter_context(redirect_stdout(io.StringIO()))
                g.breathe_pictures(everything=everything)
                self.assertEqual(manifest.read_bytes(), MANIFEST.read_bytes())
            asked = [job["picture"] for job in jobs.call_args.args[0]]
            if not everything:
                self.assertEqual(asked, [], "every committed capture moves already")
                continue
            copies = {g.manifest_key(copy) for locale in g.LOCALES for copy in g.paths_for(locale).values()}
            self.assertEqual(asked, sorted(key for key, record in self.manifest["lights"].items()
                                           if record["surface"] in g.CAPTURED and key not in copies
                                           and g.light_timeline(record) is not None))
            self.assertTrue(asked)


CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")

# Calls the compiled window's own When and ClockTime on each of CAR_STAMPS, in a process whose environment is the
# capture's (or a person's): the variables are read once, as the window starts.
CLOCK_PROBE = r"""
$ErrorActionPreference = 'Stop'
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$form = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
$flags = [Reflection.BindingFlags]'Static,NonPublic,Public'
$when = $form.GetMethod('When', $flags)
$clock = $form.GetMethod('ClockTime', $flags)
if (-not $when -or -not $clock) { throw 'SettingsForm has no When or no ClockTime' }
$when_ = New-Object System.Collections.ArrayList
$clock_ = New-Object System.Collections.ArrayList
foreach ($stamp in ($env:CAR_STAMPS | ConvertFrom-Json)) {
    [void]$when_.Add([string]$when.Invoke($null, @([double]$stamp)))
    [void]$clock_.Add([string]$clock.Invoke($null, @([double]$stamp)))
}
@{ when = $when_; clock = $clock_ } | ConvertTo-Json -Compress
"""


@unittest.skipUnless(os.name == "nt" and CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class PinnedClockTests(unittest.TestCase):
    """History printed the day of the run - its records are seeded at the real moment of the capture, since the bridge
    behind the window runs on the real clock - so every run of the generator rewrote its pictures (and their copies),
    and no two runs could be compared byte for byte. The window, told by a variable only the generator sets, prints
    every date and time of day as if the moment it is told it is were a pinned one, in UTC; a person's window prints
    this PC's time, as it always did."""

    SEEDED = 1_759_400_000.0              # the real moment a capture seeded its records at
    PINNED = 1_800_000_000.0              # 2027-01-15 08:00 UTC

    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        work = Path(cls.folder.name)
        cls.exe = work / "AntigravityAutoResumeSettings.exe"
        import subprocess
        subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(cls.exe),
                        "/reference:System.dll", "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll",
                        *[str(path) for path in guiscan.sources()]],
                       check=True, capture_output=True, timeout=600)
        cls.probe = work / "clock.ps1"
        cls.probe.write_text(CLOCK_PROBE, encoding="utf-8")

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def printed(self, stamps, **variables) -> dict:
        import subprocess
        env = {key: value for key, value in os.environ.items() if not key.startswith("ANTIGRAVITY_AR_STILL_")}
        env.update(variables, CAR_EXE=str(self.exe), CAR_STAMPS=json.dumps(stamps))
        done = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                               "-File", str(self.probe)],
                              capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600, env=env)
        self.assertEqual(done.returncode, 0, done.stderr[-2000:])
        return json.loads(done.stdout)

    def test_a_picture_prints_its_dates_and_times_as_the_pinned_moment_in_utc(self):
        from datetime import datetime, timezone
        hour = 3600
        # The moment itself; earlier that day; the day before; a week before; later that day.
        stamps = [self.SEEDED, self.SEEDED - 3 * hour, self.SEEDED - 9 * hour, self.SEEDED - 5 * 24 * hour,
                  self.SEEDED + 620]
        printed = self.printed(stamps, ANTIGRAVITY_AR_STILL_NOW=repr(self.SEEDED), ANTIGRAVITY_AR_STILL_CLOCK=repr(self.PINNED))
        utc = [datetime.fromtimestamp(stamp - self.SEEDED + self.PINNED, timezone.utc) for stamp in stamps]
        self.assertEqual(printed["when"], [moment.strftime("%Y-%m-%d %H:%M") for moment in utc])
        self.assertEqual(printed["when"][:2], ["2027-01-15 08:00", "2027-01-15 05:00"])
        # A moment on the pinned day by its time alone, any other with its date, as ClockTime prints today's.
        self.assertEqual(printed["clock"], ["08:00", "05:00", "2027-01-14 23:00", "2027-01-10 08:00", "08:10"])

    def test_a_person_s_window_prints_this_pc_s_time_and_a_pinned_clock_needs_the_pinned_moment(self):
        from datetime import datetime
        stamps = [1_780_000_000.0, 1_780_000_000.0 - 3 * 24 * 3600]
        local = [datetime.fromtimestamp(stamp).strftime("%Y-%m-%d %H:%M") for stamp in stamps]
        for variables in ({}, {"ANTIGRAVITY_AR_STILL_CLOCK": repr(self.PINNED)}):
            with self.subTest(variables=sorted(variables)):
                printed = self.printed(stamps, **variables)
                self.assertEqual(printed["when"], local)
                # Neither is today, on this PC's clock.
                self.assertEqual(printed["clock"], local)

    def test_only_the_window_s_clock_reads_the_variable_and_the_generator_sets_it(self):
        g = generator()
        named = {path.name for path in guiscan.sources() if "ANTIGRAVITY_AR_STILL_CLOCK" in path.read_text(encoding="utf-8")}
        self.assertEqual(named, {"SoftTheme.cs"})
        self.assertEqual([path for path in srcscan.package_files() if "ANTIGRAVITY_AR_STILL_CLOCK" in srcscan.read(path)], [])
        # Every date the window prints goes through the one place that knows the pinned clock.
        window = guiscan.whole()
        self.assertEqual(window.count(".ToLocalTime()"), 1)
        self.assertIn(".ToLocalTime()", guiscan.member_body("SettingsForm", "OnTheClock"))
        self.assertNotIn("DateTime.Now.Date", window)
        self.assertIn("ANTIGRAVITY_AR_STILL_CLOCK=repr(WINDOW_CLOCK)", inspect.getsource(g.render_window))


# PersistentBridge.Queue in the compiled window, on a bridge rooted where nothing is - no call is made on it. The pool is
# filled first, as a loaded machine fills it, so the read waits for a worker: it is counted all the same.
QUEUE_PROBE = r"""
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Reflection;
using System.Threading;
public static class Held {
    public static readonly ManualResetEvent Pool = new ManualResetEvent(false);
    public static readonly ManualResetEvent Release = new ManualResetEvent(false);
    public static int Started;
    public static int Last = -1;
    // Every worker the pool may run, busy until Pool is set: nothing queued meanwhile can start.
    public static bool Fill() {
        int workers, ports;
        ThreadPool.GetMaxThreads(out workers, out ports);
        if (!ThreadPool.SetMaxThreads(Environment.ProcessorCount, ports)) return false;
        for (int i = 0; i < Environment.ProcessorCount; i++) ThreadPool.QueueUserWorkItem(delegate { Pool.WaitOne(); });
        DateTime deadline = DateTime.UtcNow.AddSeconds(60);
        while (DateTime.UtcNow < deadline) {
            int available, unused;
            ThreadPool.GetAvailableThreads(out available, out unused);
            if (available == 0) return true;
            Thread.Sleep(20);
        }
        return false;
    }
    // A read's stand-in: starts, holds until Release, and reads the count as its last act - where a read posts its answer.
    public static Action Work(object bridge) {
        PropertyInfo inFlight = bridge.GetType().GetProperty("InFlight", BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public);
        return delegate {
            Interlocked.Increment(ref Started);
            Release.WaitOne();
            Last = (int)inFlight.GetValue(bridge, null);
        };
    }
    public static bool Until(Func<bool> done) {
        DateTime deadline = DateTime.UtcNow.AddSeconds(60);
        while (!done()) { if (DateTime.UtcNow > deadline) return false; Thread.Sleep(10); }
        return true;
    }
}
'@
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$instance = [Reflection.BindingFlags]'Instance,NonPublic,Public'
$bridgeType = $assembly.GetType('AntigravityAutoResume.Bridge', $true)
$persistentType = $assembly.GetType('AntigravityAutoResume.PersistentBridge', $true)
$nowhere = [string](Join-Path $env:CAR_WORK 'nowhere')
$once = $bridgeType.GetConstructors($instance)[0].Invoke([object[]]@($nowhere))
$bridge = $persistentType.GetConstructors($instance)[0].Invoke([object[]]@($nowhere, $once))
$queue = $persistentType.GetMethod('Queue', $instance)
if (-not $queue) { throw 'PersistentBridge has no Queue' }
$inFlight = $persistentType.GetProperty('InFlight', $instance)
$out = @{}
$out.before = [int]$inFlight.GetValue($bridge, $null)
$out.full = [Held]::Fill()
$null = $queue.Invoke($bridge, [object[]]@([Held]::Work($bridge)))
$out.queued = [int]$inFlight.GetValue($bridge, $null)
$out.startedWhileFull = [Held]::Started
[void][Held]::Pool.Set()
$out.started = [Held]::Until([Func[bool]]{ [Held]::Started -eq 1 })
$out.running = [int]$inFlight.GetValue($bridge, $null)
[void][Held]::Release.Set()
$out.returned = [Held]::Until([Func[bool]]{ [int]$inFlight.GetValue($bridge, $null) -eq 0 })
$out.after = [int]$inFlight.GetValue($bridge, $null)
$out.last = [Held]::Last
$out | ConvertTo-Json -Compress
"""


@unittest.skipUnless(os.name == "nt" and CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class QueuedReadTests(unittest.TestCase):
    """A read handed to PersistentBridge.Queue is on its way - InFlight says so - from the moment it is queued, on the
    window's thread, even while every worker is busy and none has started it, and until its work, which posts the
    answer, has returned. Counted only inside Call, a queued Preview was not yet on its way a clock tick later on a
    loaded machine, and the window could say it held still without it (SettingsForm.WatchForStill)."""

    @classmethod
    def setUpClass(cls):
        import subprocess
        cls.folder = tempfile.TemporaryDirectory()
        work = Path(cls.folder.name)
        exe = work / "AntigravityAutoResumeSettings.exe"
        subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(exe),
                        "/reference:System.dll", "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll",
                        *[str(path) for path in guiscan.sources()]],
                       check=True, capture_output=True, timeout=600)
        probe = work / "queue.ps1"
        probe.write_text(QUEUE_PROBE, encoding="utf-8")
        cls.result = subprocess.run(
            [str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", str(probe)],
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600,
            env=dict(os.environ, CAR_EXE=str(exe), CAR_WORK=str(work)))
        cls.answer = (json.loads(cls.result.stdout)
                      if cls.result.returncode == 0 and cls.result.stdout.strip() else {})

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def setUp(self):
        if not self.answer:
            self.fail("the probe did not run: " + (self.result.stderr or self.result.stdout)[-4000:])

    def test_a_queued_read_is_counted_before_a_worker_takes_it(self):
        self.assertEqual(self.answer["before"], 0)
        self.assertTrue(self.answer["full"], "every worker of the pool is busy")
        self.assertEqual(self.answer["startedWhileFull"], 0, "so no worker has started the read")
        self.assertEqual(self.answer["queued"], 1, "and it is counted all the same")

    def test_it_is_counted_until_its_work_has_posted_the_answer_and_returned(self):
        self.assertTrue(self.answer["started"])
        self.assertEqual(self.answer["running"], 1)
        self.assertEqual(self.answer["last"], 1, "still counted at the work's last act, where a read posts its answer")
        self.assertTrue(self.answer["returned"])
        self.assertEqual(self.answer["after"], 0)


# The compiled window's own message cards and page in a window of the probe's own, far off the screen and shown without
# taking activation, as a capture's window is: a Custom message card, and a page with more on it than fits, so its soft
# bar shows. The pointer's messages are posted, so they come through the thread's message loop as Windows' own do - a
# move over the card and over the bar's thumb, and a turn of the wheel over the page - and what each control made of
# them is read the moment it was handed one. Run once as a person's window and once as a capture's (ANTIGRAVITY_AR_STILL_READY,
# which the window reads once, at start); both make the call Program.Main makes.
POINTER_PROBE = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Windows.Forms;
public class QuietForm : Form {
    protected override bool ShowWithoutActivation { get { return true; } }
    protected override CreateParams CreateParams { get { CreateParams cp = base.CreateParams; cp.ExStyle |= 0x08000000 | 0x80; return cp; } }
}
public static class Pointer {
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);
    public static IntPtr At(int x, int y) { return new IntPtr(((y & 0xFFFF) << 16) | (x & 0xFFFF)); }
    public static IntPtr Turn(int delta) { return new IntPtr((delta & 0xFFFF) << 16); }
}
'@
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$static = [Reflection.BindingFlags]'Static,NonPublic,Public'
$instance = [Reflection.BindingFlags]'Instance,NonPublic,Public'
$t = @{}
foreach ($n in 'Palette','Soft','SettingsForm','ChoiceCard','SoftPage','SoftBar') { $t[$n] = $assembly.GetType('AntigravityAutoResume.' + $n, $true) }
function P($target, [string]$name) { return $target.GetType().GetProperty($name, $instance).GetValue($target, $null) }
function F($target, [string]$name) { return $target.GetType().GetField($name, $instance).GetValue($target) }
function Hex([Drawing.Color]$c) { return ('#{0:X2}{1:X2}{2:X2}' -f $c.R, $c.G, $c.B) }
function Pump([int]$ms) { $sw = [Diagnostics.Stopwatch]::StartNew(); do { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 3 } while ($sw.ElapsedMilliseconds -lt $ms) }
$out = @{}
$out.capture = [bool]($t.Soft.GetField('StillReady', $static).GetValue($null) -ne $null)
# What Program.Main does before anything else is made (a window from before v0.6.11's has nothing to call).
$shut = $t.SettingsForm.GetMethod('ShutOutPointer', $static)
if ($shut) { $null = $shut.Invoke($null, @()) }
$null = $t.Palette.GetMethod('Adopt', $static).Invoke($null, [object[]]@('light'))
$t.Soft.GetField('ReduceMotionSetting', $static).SetValue($null, $true)
$out.surface = Hex ($t.Palette.GetField('Surface', $static).GetValue($null))
$out.raised = Hex ($t.Palette.GetField('Raised', $static).GetValue($null))
$edge = $t.SoftBar.GetMethod('ThumbEdge', $static)
$out.edgeResting = Hex ($edge.Invoke($null, [object[]]@(0, $false)))
$out.edgeUnderPointer = Hex ($edge.Invoke($null, [object[]]@(1, $false)))

$form = New-Object QuietForm
$form.FormBorderStyle = 'None'
$form.ShowInTaskbar = $false
$form.StartPosition = 'Manual'
$form.Location = New-Object Drawing.Point -30000, -30000
$form.Size = New-Object Drawing.Size 760, 420
$form.BackColor = $t.Palette.GetField('Canvas', $static).GetValue($null)
$card = $t.ChoiceCard.GetConstructors($instance)[0].Invoke([object[]]@('custom', 'Custom', 'Your own words'))
$card.Location = New-Object Drawing.Point 20, 20
$card.Size = New-Object Drawing.Size 320, 80
$page = [Activator]::CreateInstance($t.SoftPage, $true)
$page.Location = New-Object Drawing.Point 380, 20
$page.Size = New-Object Drawing.Size 320, 300
$tall = New-Object Windows.Forms.Panel
$tall.Location = New-Object Drawing.Point 0, 0
$tall.Size = New-Object Drawing.Size 200, 2000
$page.Controls.Add($tall)
$page.GetType().GetProperty('Scrolls', $instance).SetValue($page, $true, $null)
$form.Controls.Add($card)
$form.Controls.Add($page)
$script:entered = 0; $script:cardHover = $false; $script:moved = 0; $script:barState = 0
$card.add_MouseEnter({ $script:entered++; $script:cardHover = [bool](F $card 'hover') })
# After the bar's own handler, which was added with Scrolls: what it made of the move.
$page.add_MouseMove({ $script:moved++; $script:barState = [int](P (P $page 'Bar') 'State') })
$form.Show()
$page.PerformLayout()
Pump 100
$out.overflowing = [bool](P $page 'Overflowing')
$thumb = P (P $page 'Bar') 'Thumb'
$null = [Pointer]::PostMessage($card.Handle, 0x0200, [IntPtr]::Zero, [Pointer]::At(40, 40))
$null = [Pointer]::PostMessage($page.Handle, 0x0200, [IntPtr]::Zero, [Pointer]::At($thumb.X + [int]($thumb.Width / 2), $thumb.Y + 10))
$centre = $page.PointToScreen((New-Object Drawing.Point 100, 100))
$null = [Pointer]::PostMessage($page.Handle, 0x020A, [Pointer]::Turn(-120), [Pointer]::At($centre.X, $centre.Y))
Pump 400
$out.cardEntered = $script:entered
$out.cardHover = $script:cardHover
$out.barMoves = $script:moved
$out.barState = $script:barState
$out.offset = [int](P $page 'Offset')
$form.Close()
$out | ConvertTo-Json -Compress
"""


@unittest.skipUnless(os.name == "nt" and CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class PointerShutOutTests(unittest.TestCase):
    """A window a capture started answers no pointer (v0.6.11, SettingsForm.ShutOutPointer).

    Windows hands a window that appears under a pointer standing still a move of its own, and the control under it
    takes its hover: the Settings pictures made for v0.6.11-beta.3 show the Custom message card filled with the
    Surface colour (#F6F8FB) where Minimal and Detailed are Raised (#FBFCFE), and the proof that compared the two
    generators found four pictures whose soft scroll bar's thumb had the edge it has under the pointer (#A6B2C0, not
    #D3DCE7) - pictures of the same page, settled, differing by where somebody had left the mouse. The person's half
    of this probe makes the same two states with nothing but the pointer's messages; the capture's half makes none."""

    @classmethod
    def setUpClass(cls):
        import subprocess
        cls.folder = tempfile.TemporaryDirectory()
        work = Path(cls.folder.name)
        exe = work / "AntigravityAutoResumeSettings.exe"
        subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(exe),
                        "/reference:System.dll", "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll",
                        *[str(path) for path in guiscan.sources()]],
                       check=True, capture_output=True, timeout=600)
        probe = work / "pointer.ps1"
        probe.write_text(POINTER_PROBE, encoding="utf-8")
        cls.results, cls.answers = {}, {}
        for who, ready in (("person", None), ("capture", "Local\\AntigravityAutoResume.Still.pointer-probe")):
            env = {key: value for key, value in os.environ.items() if key.upper() != "ANTIGRAVITY_AR_STILL_READY"}
            if ready:
                env["ANTIGRAVITY_AR_STILL_READY"] = ready
            env["CAR_EXE"] = str(exe)
            result = subprocess.run(
                [str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", str(probe)],
                capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600, env=env)
            cls.results[who] = result
            cls.answers[who] = (json.loads(result.stdout)
                                if result.returncode == 0 and result.stdout.strip() else {})

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def answer(self, who):
        if not self.answers[who]:
            result = self.results[who]
            self.fail("the %s probe did not run: %s" % (who, (result.stderr or result.stdout)[-4000:]))
        return self.answers[who]

    def test_the_states_the_pictures_differed_by_are_the_pointer_s(self):
        person = self.answer("person")
        self.assertFalse(person["capture"])
        self.assertEqual((person["surface"], person["raised"]), ("#F6F8FB", "#FBFCFE"),
                         "a card under the pointer is filled Surface, one resting Raised")
        self.assertEqual((person["edgeUnderPointer"], person["edgeResting"]), ("#A6B2C0", "#D3DCE7"),
                         "the thumb's edge under the pointer, and resting")

    def test_a_person_s_window_answers_the_pointer_as_always(self):
        person = self.answer("person")
        self.assertTrue(person["overflowing"], "the page shows its bar")
        self.assertEqual(person["cardEntered"], 1)
        self.assertTrue(person["cardHover"], "the card under the pointer is drawn hovered")
        self.assertGreaterEqual(person["barMoves"], 1)
        self.assertEqual(person["barState"], 1, "the thumb under the pointer is drawn with its darker edge")
        self.assertGreater(person["offset"], 0, "and the wheel scrolls the page")

    def test_a_capture_s_window_answers_no_pointer(self):
        capture = self.answer("capture")
        self.assertTrue(capture["capture"])
        self.assertTrue(capture["overflowing"], "the page shows its bar")
        self.assertEqual(capture["cardEntered"], 0, "no move reaches the card")
        self.assertFalse(capture["cardHover"])
        self.assertEqual(capture["barMoves"], 0, "nor the page")
        self.assertEqual(capture["barState"], 0)
        self.assertEqual(capture["offset"], 0, "and the wheel scrolls nothing")

    def test_main_shuts_the_pointer_out_before_the_window_is_made_and_only_for_a_capture(self):
        main = guiscan.member_body("Program", "Main")
        self.assertIn("SettingsForm.ShutOutPointer();", main)
        self.assertLess(main.index("SettingsForm.ShutOutPointer();"), main.index("new SettingsForm("))
        shut = guiscan.member_body("SettingsForm", "ShutOutPointer")
        self.assertIn("Soft.StillReady == null", shut, "a person's window answers the mouse as always")
        self.assertIn("Application.AddMessageFilter(", shut)


if __name__ == "__main__":
    unittest.main()
