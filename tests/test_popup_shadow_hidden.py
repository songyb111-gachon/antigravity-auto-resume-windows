"""The tray popup's shadow window stays hidden while the popup is, whatever shows or minimizes it (taken from Codex
Auto Resume's v0.6.27 line, 2026-12-11).

The shadow window once stood at the bottom-left above the taskbar as a 237 x 39 strip - a minimized window's size -
after the popup lost the foreground to the Dashboard and the Dashboard closed: the popup had hidden it, and Windows
showed it minimized. The shadow's own window procedure (ui/popup/layers.py PopupCard._shadow_proc) now takes
SWP_SHOWWINDOW off any move while the popup is hidden, and puts right one that showed or minimized it anyway
(restored, hidden unless the popup is shown).

Window tests: real popups far off every screen, never activated, nothing captured. The windows' visibility and
minimized state are read; no pixel of the screen is.
"""
from __future__ import annotations

import ctypes
import os
from pathlib import Path
import sys
import time
import unittest
from unittest import mock

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

if os.name == "nt":
    from antigravity_auto_resume.ui import popup as tray_popup  # noqa: E402
    import test_tray_popup  # noqa: E402,F401  (loaded before any frame is waited on)

OFFSCREEN = (-32000, -32000)
SW_SHOWNOACTIVATE, SW_SHOWMINNOACTIVE = 4, 7


def _user32():
    user32 = ctypes.WinDLL("user32")
    for name in ("IsWindowVisible", "IsIconic"):
        function = getattr(user32, name)
        function.argtypes, function.restype = [ctypes.c_void_p], ctypes.c_int
    user32.ShowWindow.argtypes, user32.ShowWindow.restype = [ctypes.c_void_p, ctypes.c_int], ctypes.c_int
    return user32


@unittest.skipUnless(os.name == "nt", "a Windows window")
class ShadowStaysHiddenTests(unittest.TestCase):
    def setUp(self):
        patcher = mock.patch.object(tray_popup.theme, "reduced_motion", lambda: True)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.user32 = _user32()

    def pump(self, seconds=0.1):
        from test_tray_popup import WindowsTests
        WindowsTests.pump(self, seconds)

    def make(self):
        from test_tray_popup import EN, FakeControl, WindowsTests
        window = tray_popup.Popup(control=FakeControl(WindowsTests.ROWS), strings=EN)
        window.create()
        self.addCleanup(window.destroy)
        window.model.apply_outcome(("read",), tray_popup.perform(("read",), window.control), time.time())
        return window

    def shown_then_hidden(self):
        window = self.make()
        self.assertTrue(window._card, "the card, with its shadow window")
        window.show(activate=False, origin=OFFSCREEN)
        shadow = window._layers.shadow_hwnd
        self.assertTrue(self.user32.IsWindowVisible(shadow))
        window.hide()
        self.pump()
        self.assertFalse(self.user32.IsWindowVisible(shadow))
        return window, shadow

    def test_a_show_of_the_hidden_shadow_leaves_it_hidden(self):
        window, shadow = self.shown_then_hidden()
        self.user32.ShowWindow(shadow, SW_SHOWNOACTIVATE)
        self.pump()
        self.assertFalse(self.user32.IsWindowVisible(shadow), "shown by someone else while the popup is hidden")

    def test_a_minimize_of_the_hidden_shadow_is_put_right(self):
        window, shadow = self.shown_then_hidden()
        self.user32.ShowWindow(shadow, SW_SHOWMINNOACTIVE)
        self.pump()
        self.assertFalse(self.user32.IsIconic(shadow), "no minimized strip above the taskbar")
        self.assertFalse(self.user32.IsWindowVisible(shadow))

    def test_a_minimized_shadow_of_a_shown_popup_comes_back_where_it_belongs(self):
        window = self.make()
        window.show(activate=False, origin=OFFSCREEN)
        shadow = window._layers.shadow_hwnd
        self.user32.ShowWindow(shadow, SW_SHOWMINNOACTIVE)
        self.pump()
        self.assertFalse(self.user32.IsIconic(shadow))
        self.assertTrue(self.user32.IsWindowVisible(shadow), "the popup is shown, so its shadow is too")

    def test_the_popup_still_shows_and_hides_its_shadow_as_before(self):
        window, shadow = self.shown_then_hidden()
        window.show(activate=False, origin=OFFSCREEN)
        self.pump()
        self.assertTrue(self.user32.IsWindowVisible(shadow))
        window.hide()
        self.pump()
        self.assertFalse(self.user32.IsWindowVisible(shadow))


if __name__ == "__main__":
    unittest.main()
