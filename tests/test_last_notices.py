"""A notice raised just as the watcher ends is shown instead of going with the watcher.

Notices are shown by threads of their own, which end with the process: one still queued, or one a card hands back as the
icon goes - to be raised as Windows' toast instead - was lost when the watcher ended. The ending watcher waits for them now,
for a few seconds at most, after the icon is gone.
"""
from __future__ import annotations

import logging
import threading
import time
import types
import unittest
from unittest.mock import patch

from antigravity_auto_resume import notice_window, notifier
from antigravity_auto_resume.runtime import app as runtime_app
from antigravity_auto_resume.runtime.toasts import Toasts
from antigravity_auto_resume.ui.card import stack, win32


class Lines(logging.Logger):
    def __init__(self):
        super().__init__("last-notices")
        self.lines = []

    def info(self, message, *args, **_kwargs):
        self.lines.append(message % args)


class LastNoticesTests(unittest.TestCase):
    def watcher(self, show):
        watcher = types.SimpleNamespace(logger=Lines())
        watcher._toast_queues = []
        watcher.toasts = runtime_app.App._toasts(watcher, show)
        return watcher

    def test_what_is_still_queued_is_shown_before_the_watcher_ends(self):
        shown = []

        def slow(event, _detail):
            time.sleep(0.2)
            shown.append(event)
        watcher = self.watcher(slow)
        for event in ("one", "two"):
            watcher.toasts(event, {})
        runtime_app.App._finish_notices(watcher)
        self.assertEqual(shown, ["one", "two"])
        self.assertEqual(watcher.logger.lines, [])

    def test_a_notice_the_card_hands_back_is_raised_before_the_watcher_ends(self):
        # The stack as the icon's thread takes it down: a notice it had accepted and never taken from the inbox.
        raised, inbox = [], notifier.Inbox()
        inbox.attach(lambda: True)
        self.assertTrue(inbox.post("the last notice"))
        cards = stack.CardStack.__new__(stack.CardStack)
        cards.inbox, cards.cards, cards.hwnd, cards.class_name = inbox, [], None, None
        cards.worker, cards.log = win32._on_a_worker_thread, lambda *_words: None
        cards._release_gdiplus = lambda: None

        def complete(notice, seen):
            time.sleep(0.3)
            raised.append((notice, seen))
        cards.on_complete = complete
        cards.destroy()
        watcher = self.watcher(lambda *_: True)
        runtime_app.App._finish_notices(watcher)
        self.assertEqual(raised, [("the last notice", False)])
        self.assertFalse(win32._WORKERS)

    def test_the_wait_has_an_end_and_says_what_was_left(self):
        release = threading.Event()
        self.addCleanup(release.set)
        watcher = self.watcher(lambda *_: release.wait(20))
        watcher.toasts("held", {})
        with patch.object(runtime_app, "LAST_NOTICES_SECONDS", 0.3):
            began = time.monotonic()
            runtime_app.App._finish_notices(watcher)
        self.assertLess(time.monotonic() - began, 5)
        self.assertEqual(watcher.logger.lines, ["the watcher ended before 1 notification(s) could be shown"])

    def test_with_none_waiting_the_watcher_ends_at_once(self):
        watcher = self.watcher(lambda *_: True)
        began = time.monotonic()
        runtime_app.App._finish_notices(watcher)
        self.assertLess(time.monotonic() - began, 0.2)

    def test_a_notification_that_failed_is_not_waited_for_again(self):
        logger = Lines()

        def broken(*_):
            raise OSError("no toast")
        toasts = Toasts(broken, logger)
        toasts("one", {})
        self.assertTrue(toasts.finish(5))
        self.assertEqual(logger.lines, ["notification failed (one)"])

    def test_the_watcher_waits_after_the_icon_is_gone(self):
        import inspect
        from antigravity_auto_resume.runtime.loop import WatchLoop
        loop = inspect.getsource(WatchLoop._loop)
        self.assertLess(loop.index("icon.stop()"), loop.index("self._finish_notices()"))
        self.assertLess(loop.index("self._finish_notices()"), loop.index('"watcher stopped"'))
        self.assertIs(notice_window.finish_workers, win32.finish_workers)


if __name__ == "__main__":
    unittest.main()
