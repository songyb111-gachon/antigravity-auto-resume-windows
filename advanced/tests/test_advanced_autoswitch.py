"""account_auto_switch (v0.6.22): hidden until MPROFILE and MSWAP pass; when it acts at a usage limit; its P7 release;
its probes' verdicts; and account_switch's hold, which a switch of its own does not trigger and a person's still does.

Every home is a temporary folder, every sign-in file a fixture of no one's, and Codex, its app and the clock are fakes:
nothing real is read, closed, started or switched.

    ANTIGRAVITY_AR_EDITION=advanced PYTHONPATH="src;advanced/src" python -m unittest discover -s advanced/tests
"""
from __future__ import annotations

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_advanced_account import OTHER, AccountCase  # noqa: E402
from test_advanced_autoswitch_swap import NOW, ONE, TWO, THREE, Fake, SwapCase, usage  # noqa: E402
from antigravity_auto_resume.domain.plug import DEFER, Alternative  # noqa: E402
from antigravity_auto_resume_advanced import measure, profiles
from advanced.tests import legacyregistry as registry
from antigravity_auto_resume_advanced.engine import autoswitch  # noqa: E402
from antigravity_auto_resume_advanced.registry import ACCOUNT_AUTO_SWITCH, offered  # noqa: E402
from antigravity_auto_resume_advanced.vocabulary import Measurement, OptionKey, Verdict  # noqa: E402

ENGINE = "codex-cli 0.166.0-alpha.5.1"


class HiddenTests(unittest.TestCase):
    def test_hidden_until_both_measurements_pass_on_the_codex_in_force(self):
        """Fails with the WAITING row taken out: a switch no Codex was measured to take would be offered. MPROFILE and
        MSWAP passed on codex-cli 0.166.0-alpha.6 (2026-11-06), so this build's table lets it out."""
        self.assertIs(registry.REGISTRY.get("account_auto_switch"), ACCOUNT_AUTO_SWITCH)
        self.assertNotIn(ACCOUNT_AUTO_SWITCH, registry.DEFINITIONS)
        passed, failed = (Verdict.PASS, ENGINE), (Verdict.FAIL, ENGINE)
        self.assertNotIn(ACCOUNT_AUTO_SWITCH, offered({}))
        self.assertNotIn(ACCOUNT_AUTO_SWITCH, offered({Measurement.MPROFILE: passed}))
        self.assertNotIn(ACCOUNT_AUTO_SWITCH, offered({Measurement.MPROFILE: passed, Measurement.MSWAP: failed}))
        self.assertIn(ACCOUNT_AUTO_SWITCH, offered({Measurement.MPROFILE: passed, Measurement.MSWAP: passed}))

    def test_its_definition(self):
        self.assertEqual(registry.problems(ACCOUNT_AUTO_SWITCH), [])
        self.assertEqual(ACCOUNT_AUTO_SWITCH.requires, ("account_switch",))
        self.assertIn("B11", ACCOUNT_AUTO_SWITCH.departs_from)
        self.assertEqual(registry.SHOWN_ORDER.index("account_auto_switch"), registry.SHOWN_ORDER.index("pool_switch") + 1)
        self.assertEqual(registry.SHOWN_ORDER.index("pool_switch"), registry.SHOWN_ORDER.index("early_reset") + 1)


class Scoped:
    def __init__(self, now=NOW):
        self.clock, self.stamps, self.counted = now, {}, []

    def now(self):
        return self.clock

    def stamped(self, key):
        return self.stamps.get(str(key))

    def stamp(self, key, value):
        self.stamps[str(key)] = value
        return True

    def count(self, code):
        self.counted.append(code)


class View:
    def __init__(self, rows, settings=None):
        self.rows = rows
        self._settings = settings if settings is not None else {"enabled": True, "observe_only": False}

    def settings(self):
        return self._settings

    def records_in(self, states):
        return [row for row in self.rows if row["state"] in states]


def waiting(key="a", detected=NOW - autoswitch.SETTLE, category="usage_limit"):
    return {"interruption_id": key * 64, "state": "waiting_reset", "category": category, "detected_at": detected,
            "hold": None, "cancel_requested": 0}


class EngineCase(SwapCase):
    def setUp(self):
        super().setUp()
        self.fake = Fake(self, usages={"two@example.com": usage(30.0), "three@example.com": usage(60.0)})
        self.idle, self.busy = autoswitch.IDLE, ()
        self.code = autoswitch.AutoSwitch(None, store=self.store, session_for=self.fake.session_for,
                                          restart=self.fake.restart, read_real=self.fake.read_real,
                                          idle=lambda: self.idle, busy=lambda: self.busy, home=self.codex)
        self.scoped = Scoped()
        self.code.bind(self.scoped)
        self.two = self.store.save(TWO, "two@example.com", "plus")
        self.three = self.store.save(THREE, "three@example.com", "plus")

    def look(self, rows=None, settings=None):
        self.code.look(View([waiting()] if rows is None else rows, settings), self.scoped.clock)


class WhenTests(EngineCase):
    def test_at_a_usage_limit_with_nothing_running_it_switches_to_the_most_room(self):
        self.look()
        self.assertEqual(self.scoped.counted, ["switched"])
        self.assertEqual((self.codex / "auth.json").read_bytes(), TWO, "30 % used beats 60 %")
        self.assertEqual(self.scoped.stamps[str(OptionKey.AUTO_SWITCHED_AT)], NOW)

    def test_it_waits_while_anything_holds_it(self):
        """Fails if any one of the conditions were dropped: each would switch under it."""
        cases = {"paused": dict(settings={"enabled": False}), "observed": dict(settings={"enabled": True,
                                                                                          "observe_only": True}),
                 "too soon": dict(rows=[waiting(detected=NOW - autoswitch.SETTLE + 1)]),
                 "not a usage limit": dict(rows=[waiting(category="network_transient")]), "nothing": dict(rows=[])}
        for name, kwargs in cases.items():
            with self.subTest(name):
                self.look(**kwargs)
        self.busy = ("turn_running",)
        self.look()
        self.busy, self.idle = (), autoswitch.IDLE - 1
        self.look()
        self.assertEqual(self.scoped.counted, [])
        self.assertEqual((self.codex / "auth.json").read_bytes(), ONE)

    def test_one_attempt_for_each_set_of_waiting_records(self):
        self.code._read_real = lambda: {"present": True, "plan_word": "plus", "email": "one@example.com"}
        self.look()                                       # the app came back as the old account: put back
        self.look()
        self.assertEqual(self.scoped.counted, ["not_signed_in"])
        self.assertEqual(self.store.view()[[v["id"] for v in self.store.view()].index(self.two)]["state"],
                         profiles.NEEDS_SIGN_IN)

    def test_at_most_ten_a_day(self):
        """The owner, 2026-11-05: ten switches in 24 hours."""
        self.assertEqual(autoswitch.PER_DAY, 10)
        self.scoped.stamps.update({str(OptionKey.AUTO_SWITCH_DAY): int(NOW // autoswitch.DAY) + 1,
                                   str(OptionKey.AUTO_SWITCH_COUNT): autoswitch.PER_DAY})
        self.look()
        self.assertEqual(self.scoped.counted, ["ceiling"])
        self.scoped.clock += autoswitch.DAY
        self.look([waiting("b", detected=self.scoped.clock - autoswitch.SETTLE)])
        self.assertEqual(self.scoped.counted, ["ceiling", "switched"])
        self.assertEqual(self.store.attempts(), [self.scoped.clock], "the day's stamps read once, then the times kept")

    def test_all_exhausted_waits_and_says_so_once(self):
        """Fails without the notice: the person would learn of it only from the journal."""
        self.assertIsNone(self.code.notice())
        self.fake.usages = {"two@example.com": usage(100.0, reached=True), "three@example.com": usage(97.0)}
        self.look()
        notice = self.code.notice()
        self.look()
        self.assertEqual(self.scoped.counted, ["all_exhausted"])
        self.assertEqual((self.codex / "auth.json").read_bytes(), ONE)
        self.assertEqual(notice, {"key": "autoswitch:%d" % (NOW - autoswitch.SETTLE)}, "one key for the set")
        self.assertEqual(self.code.notice(), notice, "the same set asks for no second notice")

    def test_the_notice_is_core_s_kind_with_its_words(self):
        from antigravity_auto_resume import notifier
        from antigravity_auto_resume_advanced import plug
        self.assertIn(("accounts_exhausted", ("accounts_exhausted",), "msg.toast_accounts_exhausted"), plug.NOTICE_KINDS)
        self.assertEqual(notifier.STATUS["accounts_exhausted"], "paused")
        made = notifier.build("accounts_exhausted", {})
        self.assertIsNotNone(made, "core builds the notice the plug asks for")

    def test_never_back_to_an_account_exhausted_until_a_reset_ahead(self):
        """No ping-pong: an account found full is not read again before its reset."""
        self.fake.usages = {"two@example.com": usage(100.0, reached=True), "three@example.com": usage(100.0, reached=True)}
        self.look()
        homes = len(self.fake.homes)
        self.look([waiting("b")])
        self.assertEqual(len(self.fake.homes), homes, "neither was read again")

    def test_the_account_in_use_is_never_read_on_a_scratch_home(self):
        """Its refresh token would rotate under the running app."""
        self.store.save(ONE, "one@example.com", "plus")
        self.look()
        read = [path.name for path in self.fake.homes]
        self.assertEqual(len(read), 2, "two and three, never one")

    def test_a_keyring_store_is_never_switched(self):
        (self.codex / "config.toml").write_text('cli_auth_credentials_store = "auto"\n', encoding="utf-8")
        self.look()
        self.assertEqual((self.scoped.counted, self.fake.homes), ([], []))


class ScheduleTests(EngineCase):
    def test_after_its_own_switch_waiting_usage_limits_are_looked_at_early_for_a_while(self):
        record = dict(waiting(), state="waiting_reset")
        self.assertIs(self.code.schedule(record, NOW + 3600), DEFER, "no switch yet")
        self.look()
        self.assertIs(self.code.schedule(record, NOW + 3600), Alternative.EARLY)
        self.assertIs(self.code.schedule(dict(record, category="network_transient"), NOW + 3600), DEFER)
        self.assertIs(self.code.schedule(record, NOW - 1), DEFER, "already due")
        self.scoped.clock += autoswitch.EARLY_FOR
        self.assertIs(self.code.schedule(record, self.scoped.clock + 3600), DEFER)


class HoldTests(AccountCase):
    def test_its_own_switch_holds_no_recovery_and_a_persons_change_still_does(self):
        """Fails with the switched_to check removed from engine/account.py: the recoveries it switched for would be held."""
        self.on()
        self.look()
        self.code._ours = lambda paths, text, after: True
        self.answer = OTHER
        self.look()
        self.assertEqual(self.holds, [])
        self.assertIsNotNone(self.rt.state.stamped("account_switch", OptionKey.ACCOUNT_CHANGED_AT),
                             "window_anchor still follows the change of account")
        self.code._ours = lambda paths, text, after: False
        from test_advanced_account import ONE as FIRST
        self.answer = FIRST
        self.look()
        self.assertEqual(self.holds, [["a" * 64]])


class ProbeTests(unittest.TestCase):
    def run_probe(self, probe, answered):
        ctx = measure.Context(Measurement.MPROFILE, hands={"profile_read": lambda home: answered,
                                                           "account_swap": lambda home: answered})
        return probe(ctx)

    def test_mprofile(self):
        good = {"store_word": "usable", "profile_given": True, "account_read": True, "own_account": True,
                "usage_read": True, "real_file_unchanged": True, "app_unchanged": True, "real_still_signed_in": True,
                "email": "someone@example.com"}
        verdict, observed, _ = self.run_probe(measure._mprofile, good)
        self.assertEqual(verdict, Verdict.PASS)
        self.assertNotIn("email", observed, "only the closed fields reach the record")
        self.assertEqual(self.run_probe(measure._mprofile, dict(good, real_file_unchanged=False))[0], Verdict.FAIL)
        self.assertEqual(self.run_probe(measure._mprofile, dict(good, own_account=False))[0], Verdict.FAIL)
        self.assertEqual(self.run_probe(measure._mprofile, dict(good, profile_given=False))[0], Verdict.BLOCKED)
        self.assertEqual(self.run_probe(measure._mprofile, {"store_word": "not_file"})[0], Verdict.BLOCKED)
        self.assertEqual(self.run_probe(measure._mprofile, None)[0], Verdict.BLOCKED)
        unseen = self.run_probe(measure._mprofile, dict(good, app_unchanged=None))
        self.assertEqual(unseen[0], Verdict.BLOCKED, "no app seen, no pass (A-M4)")
        self.assertEqual(self.run_probe(measure._mprofile, dict(good, app_unchanged=None, real_file_unchanged=False))[0],
                         Verdict.FAIL, "a changed real file still fails")

    def test_mprofile_pictures_the_real_home_right_around_the_saved_read(self):
        """A-R3: fails with `before` taken ahead of the probe's own read on the real home or the sign-in."""
        import inspect
        source = inspect.getsource(measure._profile_read)
        last = source.rindex("read = swap.read_profile(")
        self.assertLess(source.index("current = signed_in()"), source.index("before, app = stat(), main()"))
        self.assertLess(source.index("swap.add_by_login("), source.index("before, app = stat(), main()"))
        self.assertLess(source.index("before, app = stat(), main()"), last)
        self.assertLess(last, source.index("after, app_after = stat(), main()"))

    def test_mswap(self):
        good = {"store_word": "usable", "profiles_given": True, "swapped": True, "signed_in_as_target": True,
                "swapped_back": True, "signed_in_as_first": True, "first_usage_read": True, "target_usage_read": True,
                "other_engine_alive": False, "other_engine_alive_open": False, "looked": True}
        self.assertEqual(self.run_probe(measure._mswap, good)[0], Verdict.BLOCKED, "the person confirms what the app showed")
        unseen = self.run_probe(measure._mswap, dict(good, looked=False))
        self.assertEqual(unseen[0], Verdict.BLOCKED)
        self.assertIs(unseen[1].get("looked"), False, "a sitting shows that no one looked before the switch back")
        self.assertIn("no one said they had looked", unseen[2])
        recorded = self.run_probe(measure._mswap, dict(good, other_engine_alive_open=True))[1]
        self.assertIs(recorded.get("other_engine_alive_open"), True, "a sitting shows the look's own view")
        self.assertIs(recorded.get("other_engine_alive"), False)
        self.assertEqual(self.run_probe(measure._mswap, dict(good, signed_in_as_target=False))[0], Verdict.FAIL)
        self.assertEqual(self.run_probe(measure._mswap, dict(good, signed_in_as_first=False))[0], Verdict.FAIL)
        self.assertEqual(self.run_probe(measure._mswap, dict(good, first_usage_read=False))[0], Verdict.FAIL)
        self.assertEqual(self.run_probe(measure._mswap, dict(good, swapped=False))[0], Verdict.BLOCKED)
        stuck = self.run_probe(measure._mswap, dict(good, swapped_back=False, signed_in_as_first=None,
                                                    first_usage_read=None))
        self.assertEqual(stuck[0], Verdict.BLOCKED)
        self.assertIn("still signed in as the other account", stuck[2], "A-M5: the person is told where Codex is")


class RecordTests(unittest.TestCase):
    """Both probes' records can be written with every word their hands answer (2026-11-06: MPROFILE passed on the
    owner's PC and its record was refused, since evidence did not know authfile's "usable")."""

    def setUp(self):
        import shutil
        import tempfile
        self.directory = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.directory, True)

    def record(self, measurement, hand, answered):
        import json
        versions = {"product_version": "0.6.22", "codex_version": ENGINE, "windows_build": "10.0.26300"}
        measure.run(measurement, versions=versions, directory=self.directory, hands={hand: lambda home: answered})
        written = list(self.directory.glob("measurement-%s.json" % measurement.value))
        self.assertEqual(len(written), 1, "the record is written")
        return json.loads(written[0].read_text(encoding="utf-8"))

    def test_every_store_word_can_be_recorded(self):
        """Fails with authfile's words taken out of evidence.CLOSED_WORDS."""
        from antigravity_auto_resume_advanced.codex import authfile
        good = {"profile_given": True, "added_by_login": True, "account_read": True, "own_account": True,
                "usage_read": True, "real_file_unchanged": True, "app_unchanged": True, "real_still_signed_in": True}
        for word in (authfile.USABLE, authfile.NOT_FILE, authfile.NO_FILE, authfile.UNREADABLE):
            with self.subTest(word=word):
                written = self.record(Measurement.MPROFILE, "profile_read", dict(good, store_word=word))
                self.assertEqual(written["observed"]["store_word"], word)

    def test_mswap_s_record_is_written(self):
        answered = {"store_word": "usable", "profiles_given": True, "app_was_running": True, "swapped": True,
                    "signed_in_as_target": True, "swapped_back": True, "signed_in_as_first": True,
                    "first_usage_read": True, "target_usage_read": True, "other_engine_alive": False,
                    "other_engine_alive_open": False, "looked": True}
        written = self.record(Measurement.MSWAP, "account_swap", answered)
        self.assertEqual(written["observed"]["store_word"], "usable")
        self.assertIs(written["observed"]["looked"], True)


class LookTests(unittest.TestCase):
    """MSWAP waits between its two switches for the person to look (2026-11-06: with no wait, the app was closed again
    seconds after it came up as the other account, so no one could see Settings > Account)."""

    def setUp(self):
        import shutil
        import tempfile
        self.home = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.home, True)
        self.now = [0.0]

    def wait(self, appear_at=None):
        def sleep(seconds):
            self.now[0] += seconds
            if appear_at is not None and self.now[0] >= appear_at:
                (self.home / measure.MSWAP_LOOK_FILE).write_text("", encoding="utf-8")
        return measure._wait_for_look(self.home, seconds=120, clock=lambda: self.now[0], sleep=sleep)

    def test_it_goes_on_once_the_person_says_they_looked(self):
        """Fails with the wait taken out of the hand: the switch back would start at once."""
        self.assertIs(self.wait(appear_at=30), True)
        self.assertGreaterEqual(self.now[0], 30, "it waited for the file")
        self.assertLess(self.now[0], 120)
        self.assertFalse((self.home / measure.MSWAP_LOOK_FILE).exists(), "the file is taken away for the next run")

    def test_it_gives_up_after_its_time_and_says_so(self):
        self.assertIs(self.wait(), False)
        self.assertGreaterEqual(self.now[0], 120)

    def test_the_hand_waits_between_the_two_switches(self):
        import inspect
        source = inspect.getsource(measure._account_swap)
        self.assertLess(source.index("target_usage_read"), source.index("_wait_for_look"))
        self.assertLess(source.index("_wait_for_look"), source.index("first_id, restart="))


if __name__ == "__main__":
    unittest.main()
