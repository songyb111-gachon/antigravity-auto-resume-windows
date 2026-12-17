"""A Pause, Cancel or Postpone saved while a continuation is being sent is saved at once.

The send holds the state's write lock only over its last look at the consent and the one file it writes for Antigravity's
relay; it waits for the relay's answer with the state free. A choice made meanwhile would otherwise wait for the answer, and
fail with "State transaction failed" after the ten seconds a connection waits for the lock.
"""
from __future__ import annotations

from contextlib import contextmanager
import threading
import time
import unittest
from unittest.mock import patch

from antigravity_auto_resume.antigravity import relay
from antigravity_auto_resume.store import Store
import test_antigravity_backend as backend_tests
from test_antigravity_engine import CONV_GEMINI


class ChoiceDuringASendTests(unittest.TestCase):
    setUp, beat = backend_tests.BackendTests.setUp, backend_tests.BackendTests.beat

    def test_the_state_is_free_while_the_relay_is_waited_for(self):
        identity = self.beat()
        state = self.product / "state"
        Store(state).close()
        inside, done, answers = [], threading.Event(), []

        def send():
            with Store(state) as store:
                @contextmanager
                def guard():
                    # The write lock a send's final consent is asked under (Store.submission_guard), timed.
                    with store._transaction():
                        began = time.monotonic()
                        yield True
                        inside.append(time.monotonic() - began)
                answers.append(self.backend.send(CONV_GEMINI, backend_tests.PROMPT, launch_guard=guard(), app_identity=identity))
            done.set()

        with patch.object(relay, "SEND_TIMEOUT", 1), patch.object(relay, "MAX_REQUEST_AGE", 3):
            worker = threading.Thread(target=send, daemon=True)
            worker.start()
            self.addCleanup(worker.join, 20)
            requests, until = self.root / "requests", time.monotonic() + 20
            while not (requests.is_dir() and any(requests.glob("*.json"))) and time.monotonic() < until:
                time.sleep(0.01)
            self.assertTrue(any(requests.glob("*.json")), "the request went out")
            # The relay never answers: the send still waits, and a Pause is saved now, on a connection that waits for nothing.
            with Store(state) as other:
                other._connection.execute("PRAGMA busy_timeout=1500")
                other.set_enabled(False, time.time())
            self.assertFalse(done.is_set(), "saved while the send still waited for its answer")
            worker.join(20)
        self.assertEqual(answers[0]["outcome"], "not_started", "never claimed, so it was taken back")
        self.assertLess(inside[0], 1.5, "nothing slow is done while the state is held")


if __name__ == "__main__":
    unittest.main()
