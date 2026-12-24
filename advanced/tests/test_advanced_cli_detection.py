"""The offered CLI capability supplies one distinct home to the real watcher engine."""
from __future__ import annotations

from contextlib import closing
from pathlib import Path
import re
import sqlite3
import json
import subprocess
import sys
import time
import tempfile
from unittest import TestCase
from unittest.mock import MagicMock, patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

from antigravity_auto_resume import config, machine, managed
from antigravity_auto_resume.antigravity import paths, quota
from antigravity_auto_resume.domain import pools
from antigravity_auto_resume.domain.plug import guard, NULL
from antigravity_auto_resume.runtime.app import App
from antigravity_auto_resume_advanced import policy, runtime
from antigravity_auto_resume_advanced.engine.cli_sessions import CliSource, home_key
from antigravity_auto_resume_advanced.engine.cli_process import Child
from antigravity_auto_resume_advanced.plug import AdvancedPlug
from antigravity_auto_resume_advanced.registry import offered_registry
from tests.test_antigravity_adapter import UUID_TOP_A, UUID_TOP_B
from tests import test_antigravity_quota as fixture
from tests.test_antigravity_quota import USER_EPOCH, RESET_EPOCH, _stop


class CliDetectionTests(TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.desktop = self.root / "antigravity"
        self.home = self.root / "antigravity-cli"
        self.enterContext(patch.dict("os.environ", {paths.ENV_ANTIGRAVITY_HOME: str(self.desktop)}))
        self.summaries = []
        self.product = config.Paths(self.root / "product")
        self.product.ensure()
        self.now = USER_EPOCH + 60
        self.seed(UUID_TOP_A)
        with patch.object(App, "_read_managed", return_value=managed.NONE):
            self.app = App(self.product, desktop_home=self.desktop, enable_logging=False)
        self.app._notifier = lambda source: lambda *_: False
        self.addCleanup(self.app._finish_notices)
        self.app._home_lock = MagicMock(identity="desktop", held=True)
        self.store = self.app.open_store()
        self.addCleanup(self.store.close)
        self.store.set_enabled(True, self.now)
        self.rt_patch = patch.object(runtime, "REGISTRY", offered_registry(self.product.home))
        self.rt_patch.start()
        self.addCleanup(self.rt_patch.stop)
        self.policy_patch = patch.object(policy, "read", return_value=policy.NONE)
        self.policy_patch.start()
        self.addCleanup(self.policy_patch.stop)
        self.plug = AdvancedPlug(self.product, desktop=True, clock=lambda: self.now)
        self.addCleanup(self.plug.runtime.state.close)
        self.app._plug = guard(self.plug)
        self.primary = self.app.engine(self.store)
        self.primary.clock = lambda: self.now
        bound = self.app._bound_engine

        def clocked(*args, **kwargs):
            engine = bound(*args, **kwargs)
            engine.clock = lambda: self.now
            return engine

        self.app._bound_engine = clocked
        self.homes = self.app.extra_homes()
        self.addCleanup(self.homes.close)
        lock = MagicMock(identity="cli", held=True)
        lock.__enter__.return_value = lock
        self.enterContext(patch("antigravity_auto_resume.runtime.homes.HomeLock", return_value=lock))
        self.enterContext(patch("antigravity_auto_resume.win.folderid.identity", return_value="cli"))
        self.real_popen = subprocess.Popen
        self.enterContext(patch("subprocess.Popen", side_effect=AssertionError("real process")))

    def seed(self, conversation, *, ownership="antigravity-cli", stop=None, parent=None):
        fixture.QuotaHistoryTests._seed(self, conversation, stop=_stop() if stop is None else stop)
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            columns = {row[1] for row in db.execute("PRAGMA table_info(conversation_summaries)")}
            if "app_data_dir" not in columns:
                db.execute("ALTER TABLE conversation_summaries ADD COLUMN app_data_dir TEXT")
            db.execute("UPDATE conversation_summaries SET app_data_dir=?, parent_conversation_id=? "
                       "WHERE conversation_id=?", (ownership, parent, conversation))
            db.commit()

    def arm(self, capability="other_sessions"):
        rt = self.plug.runtime
        definition = rt.registry.get(capability)
        result = rt.arming.arm(definition.id, state="armed", revision=definition.revision,
                               generation=rt.state.meta()["generation"], acknowledged_version=None,
                               warnings=[str(w) for w in rt.arming.warnings(definition)], actor="dashboard")
        self.assertTrue(result["done"], result)
        rt.states(fresh=True)

    def cycle(self):
        self.homes.sync(self.store, self.primary)
        self.primary.tick()
        self.homes.tick()

    def test_off_and_standard_read_no_cli_home(self):
        self.cycle()
        self.assertEqual(self.homes.runs, {})
        self.assertEqual(self.store.all_records(), [])
        self.app._plug = guard(NULL)
        self.assertIsNone(self.app.extra_homes())

    def test_armed_registers_one_home_keyed_stop(self):
        self.arm()
        self.cycle()
        self.cycle()
        row, = self.store.all_records()
        self.assertEqual(row["home_key"], home_key(self.home))
        self.assertNotEqual(row["home_key"], paths.record_home_key(self.home))
        self.assertEqual(row["thread_id"], UUID_TOP_A)
        self.assertEqual(row["reset_at"], RESET_EPOCH)
        self.assertEqual(row["state"], "waiting_reset")
        run = self.homes.runs[row["home_key"]]
        self.assertIs(run.engine.store, self.primary.store)
        self.assertIs(run.engine.dispatch_lock(), self.primary.dispatch_lock())
        self.assertFalse(run.engine.primary_home)

    def test_a_cli_recovery_is_listed_and_cancelled_from_outside_by_its_place_alone(self):
        from antigravity_auto_resume.control import Control
        from antigravity_auto_resume_advanced.control import remote
        from antigravity_auto_resume_advanced.courier import telegram
        from test_advanced_telegram import Bot, Secrets, BOT_INK, CHAT
        for capability in ("other_sessions", "push_notices", "local_api", "local_api_actions",
                           "telegram_remote", "telegram_continue", "fleet_view"):
            self.arm(capability)
        rt = self.plug.runtime
        for name in ("local_api", "telegram_remote"):
            rt._code_of(rt.registry.get(name))._running = lambda paths: True
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("ALTER TABLE conversation_summaries ADD COLUMN title TEXT")
            db.execute("UPDATE conversation_summaries SET title=? WHERE conversation_id=?", ("CLI sample", UUID_TOP_A))
            db.commit()
        self.cycle()
        row, = self.store.pending()
        layer = Control(self.product, plug=self.plug)
        listed = remote.pending(layer)
        self.assertEqual(set(listed["pending"][0]), {"task", "state", "next_check_at"})
        self.assertNotIn("CLI sample", json.dumps(listed))
        with self.store._transaction() as db:
            db.execute("UPDATE interruptions SET hold='ask' WHERE interruption_id=?", (row["interruption_id"],))
        bot = Bot([{"update_id": 1, "message": {"chat": {"id": CHAT}, "date": int(self.now), "text": "/continue task 1"}}])
        poller = telegram.Poller(rt, secrets=Secrets(telegram_token=BOT_INK, telegram_chat=str(CHAT)), opener=bot,
                                  layer=layer, clock=lambda: self.now, locale="en")
        poller.identity = ((BOT_INK, CHAT), None)
        poller.listed = listed["snapshot"]
        poller.once()
        self.assertIn("goes on", bot.answers[0]["text"])
        self.assertEqual(self.store.get(row["interruption_id"])["reset_at"], RESET_EPOCH)
        self.assertIsNone(self.store.get(row["interruption_id"])["hold"])
        remote.cancel(layer, "task 1", listed["snapshot"])
        self.assertEqual(self.store.pending(), [])

    def test_measured_first_message_is_detected(self):
        with closing(sqlite3.connect(paths.conversation_db(self.home, UUID_TOP_A))) as db:
            db.execute("UPDATE steps SET idx=idx-34")
            db.execute("UPDATE steps SET step_payload=? WHERE idx=1", (_stop(step=1),))
            db.commit()
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("UPDATE conversation_summaries SET last_user_input_step_index=-1, step_count=2")
            db.commit()
        transcript = paths.transcript_full_path(self.home, UUID_TOP_A)
        transcript.write_text(transcript.read_text(encoding="utf-8").replace('"step_index": 34', '"step_index": 0'),
                              encoding="utf-8")
        self.arm()
        self.cycle()
        row, = self.store.all_records()
        self.assertEqual(row["ordinal"], 1)

    def test_duplicate_history_is_held(self):
        database = paths.conversation_db(self.desktop, UUID_TOP_A)
        database.parent.mkdir(parents=True)
        database.touch()
        self.assertEqual(CliSource(self.home, self.desktop).latest_failures(), [])

    def in_desktop(self, *, user_time=None):
        """The conversation's history in the desktop's own store as well, its newest message written at `user_time`."""
        cli, self.home = self.home, self.desktop
        kept, self.summaries = self.summaries, []
        more = [] if user_time is None else [{"type": "USER_INPUT", "step_index": 35, "status": "DONE", "created_at": user_time}]
        fixture.QuotaHistoryTests._seed(self, UUID_TOP_A, stop=_stop(step=36) if more else _stop(), extra_transcript=more)
        if more:
            with closing(sqlite3.connect(paths.conversation_db(self.desktop, UUID_TOP_A))) as db:
                db.execute("UPDATE steps SET idx=36 WHERE idx=35")
                db.execute("INSERT INTO steps(idx, step_type, status) VALUES(35, 14, 3)")
                db.commit()
            with closing(sqlite3.connect(paths.summaries_db(self.desktop))) as db:
                db.execute("UPDATE conversation_summaries SET last_user_input_step_index=35, step_count=37")
                db.commit()
        self.home, self.summaries = cli, kept

    def test_one_the_person_went_on_with_in_the_desktop_app_is_the_desktop_s(self):
        self.arm()
        self.in_desktop()
        self.cycle()
        self.assertEqual(self.store.all_records(), [], "only opened there: whose it is cannot be told")
        self.now += 120
        self.in_desktop(user_time=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(self.now - 30)))
        self.cycle()
        self.cycle()
        row, = self.store.all_records()
        self.assertEqual((row["thread_id"], row["home_key"], row["ordinal"]),
                         (UUID_TOP_A, self.primary.home_key, 36))
        with patch.object(CliSource, "_whole", return_value=True):
            self.assertEqual(CliSource(self.home, self.desktop).latest_failures(), [], "one engine answers for it")

    def away_and_back(self, file):
        """The recovery waits while `file` of agy's store is not there, and goes once it is back."""
        self.ready()
        row, = self.store.all_records()
        away = file.with_name(file.name + ".away")
        file.rename(away)
        self.cycle()
        self.assertIn(self.store.get(row["interruption_id"])["state"], machine.WAITING)
        self.assertEqual(self.launches, [])
        away.rename(file)
        self.now += 900
        self.primary.backend.quota.read()
        self.cycle()
        self.assertEqual(self.store.get(row["interruption_id"])["state"], "queued")

    def test_a_recovery_waits_while_its_transcript_is_not_there(self):
        self.away_and_back(paths.transcript_full_path(self.home, UUID_TOP_A))

    def test_a_recovery_waits_while_its_database_is_not_there(self):
        self.away_and_back(paths.conversation_db(self.home, UUID_TOP_A))

    def test_a_recovery_waits_while_the_summaries_are_not_there(self):
        self.away_and_back(paths.summaries_db(self.home))

    def test_a_recovery_ends_with_its_conversation(self):
        self.ready()
        row, = self.store.all_records()
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("DELETE FROM conversation_summaries")
            db.commit()
        self.cycle()
        self.assertEqual(self.store.get(row["interruption_id"])["state"], "superseded")
        self.assertEqual(self.launches, [])

    def test_copied_desktop_row_is_excluded_even_with_history(self):
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("UPDATE conversation_summaries SET app_data_dir='antigravity'")
            db.commit()
        self.arm()
        self.cycle()
        self.assertEqual(self.store.all_records(), [])

    def test_subagent_and_non_quota_stop_are_excluded(self):
        self.seed(UUID_TOP_B, stop=_stop(reason="MODEL_CAPACITY_EXHAUSTED"))
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("UPDATE conversation_summaries SET app_data_dir='antigravity-cli'")
            db.commit()
        source = CliSource(self.home, self.desktop)
        self.assertEqual([row["thread_id"] for row in source.latest_failures()], [UUID_TOP_A])
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("UPDATE conversation_summaries SET parent_conversation_id=? WHERE conversation_id=?",
                       (UUID_TOP_B, UUID_TOP_A))
            db.commit()
        self.assertEqual(source.latest_failures(), [])

    def ready(self, mode="correct", holders=None, *, after_reset=True, remaining=0.6):
        """A synthetic stop after reset, with a fake stream-json child and one shared live reading."""
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("ALTER TABLE conversation_summaries ADD COLUMN workspace_uris TEXT")
            db.execute("UPDATE conversation_summaries SET workspace_uris=?", (json.dumps([self.root.as_uri()]),))
            db.commit()
        lock = paths.presence_lock(self.home, UUID_TOP_A)
        lock.parent.mkdir()
        lock.touch()
        agy = self.root / "fake-agy.exe"
        agy.touch()
        reading = {"command": {"data": {"groups": [{"buckets": [
            {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": remaining,
             "reset_time": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(RESET_EPOCH + 86400))},
            {"id": "gemini-5h", "window": "5h", "remaining_fraction": 0.8},
        ]}]}}}
        reader = quota.QuotaReader(cwd=self.root, locate=lambda: agy, clock=lambda: self.now,
                                   runner=lambda *_: json.dumps(reading).encode(), spawn=lambda fn: fn())
        self.primary.backend.quota = reader
        self.arm()
        self.cycle()
        run = self.homes.runs[home_key(self.home)]
        backend = run.backend
        backend._credit_verified = True
        backend._version = lambda *_: (1, 6, 1)
        backend._inventory = lambda *_: [] if holders is None else holders()
        script = self.root / "fake.py"
        receipt = self.root / "receipt.json"
        script.write_text("\n".join([
            "import json, os, sys",
            "args = sys.argv[1:]",
            "mode = args.pop(0)",
            "receipt = args.pop(0)",
            "conversation = args[args.index('--conversation') + 1]",
            "model = args[args.index('--model') + 1]",
            "if mode == 'wrong_conversation': conversation = 'wrong'",
            "if mode == 'wrong_model': model = 'wrong'",
            "if mode == 'exit': sys.exit(3)",
            "if mode == 'no_init': sys.stdin.read(); sys.exit(0)",
            "print(json.dumps({'event':'init','conversation_id':conversation,'init':"
            "{'cwd':os.getcwd(),'model':model,'permission_mode':'request-review'}}), flush=True)",
            "line = sys.stdin.readline()",
            "if line:",
            "    with open(receipt, 'w', encoding='utf-8') as out: out.write(line)",
            "    if mode == 'exit_after': sys.exit(3)",
            "    if mode == 'hang': __import__('time').sleep(60)",
        ]), encoding="utf-8")
        self.launches = []
        def launch(argv, cwd):
            self.launches.append(argv)
            with patch("subprocess.Popen", self.real_popen):
                child = Child([sys.executable, "-u", str(script), mode, str(receipt), *argv[1:]], cwd)
            self.addCleanup(child.child.wait, timeout=10)       # its folder goes after it
            self.addCleanup(child.stop)
            return child
        backend._launch = launch
        if after_reset:
            self.now = RESET_EPOCH + 61
        reader.read()
        row, = self.store.all_records()
        self.assertEqual(row["conversation_pool"], "gemini", row["blocked_pool"])
        if after_reset:
            self.assertTrue(backend.usage()["pools"]["gemini"]["available"], backend.usage())
            self.assertTrue(run.engine.usage_for(row)["available"],
                            (run.engine.usage_for(row), backend.live_quota(), backend.usage()))
        self.receipt = receipt
        return backend

    def test_guarded_send_and_marker_proof(self):
        backend = self.ready()
        self.cycle()
        row, = self.store.all_records()
        self.assertEqual(row["state"], "queued", row["last_error"])
        self.assertEqual(len(self.launches), 1)
        self.assertEqual(self.launches[0][self.launches[0].index("--model") + 1], "gemini-4-hydrogen-low")
        self.assertEqual(self.plug.runtime.state.payers(row["interruption_id"], row["last_claim_at"]).keys(),
                         {"other_sessions"})
        backend._follow_thread.join(timeout=5)
        event = json.loads(self.receipt.read_text(encoding="utf-8"))
        text = event["message"]["content"]
        self.assertEqual(text.count(row["marker"]), 1)
        self.assertNotIn(row["marker"], self.launches[0])
        transcript = paths.transcript_full_path(self.home, UUID_TOP_A)
        with transcript.open("a", encoding="utf-8") as out:
            for step in ({"type": "USER_INPUT", "step_index": 36, "status": "DONE", "source": "USER_EXPLICIT",
                          "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(self.now)), "content": text},
                         {"type": "PLANNER_RESPONSE", "step_index": 37, "status": "DONE",
                          "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(self.now + 1))}):
                out.write(json.dumps(step) + "\n")
        with closing(sqlite3.connect(paths.conversation_db(self.home, UUID_TOP_A))) as db:
            db.executemany("INSERT INTO steps(idx, step_type, status) VALUES(?,?,3)", [(36, 14), (37, 15)])
            db.commit()
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("UPDATE conversation_summaries SET last_user_input_step_index=36, step_count=38")
            db.commit()
        self.now += 5
        self.cycle()
        self.now += 40
        self.cycle()
        self.assertEqual(self.store.get(row["interruption_id"])["state"], "recovered")
        self.assertEqual(len(self.launches), 1)

    def test_wrong_model_never_gets_input(self):
        self.ready("wrong_model")
        self.cycle()
        self.assertFalse(self.receipt.exists())
        self.assertEqual(len(self.launches), 1)
        row, = self.store.all_records()
        self.assertIn(row["state"], {"waiting_retry", "waiting_reset", "waiting_for_usage", "waiting_poll"})

    def test_open_terminal_waits_before_claim(self):
        self.ready(holders=lambda: [{"pid": 42}])
        self.cycle()
        row, = self.store.all_records()
        self.assertEqual(row["last_error"], "held_by_other_session")
        self.assertEqual(self.launches, [])
        self.assertEqual(row["attempt_count"], 0)

    def test_wrong_conversation_never_gets_input(self):
        backend = self.ready("wrong_conversation")
        self.cycle()
        self.assertFalse(self.receipt.exists())
        self.assertEqual(len(self.launches), 1)
        self.assertIsNone(backend._run)

    def test_terminal_takes_lock_after_init(self):
        backend = self.ready(holders=lambda: [{"pid": 42}] if self.launches else [])
        self.cycle()
        self.assertFalse(self.receipt.exists())
        self.assertEqual(len(self.launches), 1)
        self.assertIsNone(backend._run)

    def test_unverified_override_never_starts_a_turn(self):
        backend = self.ready()
        backend._credit_verified = False
        self.cycle()
        self.assertEqual(self.launches, [])
        row, = self.store.all_records()
        self.assertEqual(row["attempt_count"], 0)

    def test_disarm_cancels_waiting_and_releases_home(self):
        self.arm()
        self.cycle()
        row, = self.store.all_records()
        self.assertTrue(self.plug.runtime.arming.disarm("other_sessions", actor="dashboard")["done"])
        self.plug.runtime.states(fresh=True)
        self.cycle()
        saved = self.store.get(row["interruption_id"])
        self.assertEqual((saved["state"], saved["last_error"]), ("cancelled", "session_kind_off"))
        self.assertEqual(self.homes.runs, {})

    def test_pending_routes_name_by_home_key(self):
        from antigravity_auto_resume.control import Control
        from antigravity_auto_resume_advanced import surfaces
        self.arm()
        self.cycle()
        control = Control(self.product, plug=self.plug)
        row, = control.list_pending(source=self.primary.source)
        self.assertTrue(row["name"])
        self.assertEqual(surfaces.rows(self.plug.runtime, store=self.store, source=self.primary.source),
                         {"kinds": {row["interruption_id"]: "cli"}})

    def subagent(self, **row):
        """A subagent of the stopped conversation, with `row`'s columns set on it."""
        self.seed(UUID_TOP_B, parent=UUID_TOP_A)
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("UPDATE conversation_summaries SET app_data_dir='antigravity-cli'")     # seeding wrote the rows anew
            for name, value in row.items():
                db.execute("UPDATE conversation_summaries SET %s=? WHERE conversation_id=?" % name, (value, UUID_TOP_B))
            db.commit()

    def activity(self, holders=(), **row):
        """The CLI source's answer to the power action, with `row`'s columns set on the stopped conversation."""
        if row:
            with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
                db.execute("UPDATE conversation_summaries SET %s WHERE conversation_id=?"
                           % ", ".join(name + "=?" for name in row), (*row.values(), UUID_TOP_A))
                db.commit()
        source = CliSource(self.home, self.desktop)
        with patch("antigravity_auto_resume.win.inventory.resource_users", side_effect=lambda lock: list(holders)):
            return source.activity(now=self.now, booted=self.now - 3600)

    def lock(self, conversation=UUID_TOP_A):
        lock = paths.presence_lock(self.home, conversation)
        lock.parent.mkdir(exist_ok=True)
        lock.touch()

    def test_power_is_held_by_work_in_a_terminal_and_not_by_an_idle_one(self):
        self.lock()
        free = {"history": True, "running": 0, "queued": 0}
        self.assertEqual(self.activity([{"pid": 42}]), free, "a terminal left open runs nothing")
        self.assertEqual(self.activity([{"pid": 42}], not_fully_idle=1)["running"], 1)
        self.assertEqual(self.activity([]), free, "what an ended agy left unfinished goes on with nothing")

    def test_power_is_not_held_by_a_missing_lock_a_subagent_or_a_row_without_history(self):
        free = {"history": True, "running": 0, "queued": 0}
        self.assertEqual(self.activity([{"pid": 42}]), free, "a lock file that is not there is held by nobody")
        self.subagent()
        paths.transcript_full_path(self.home, UUID_TOP_B).unlink()
        self.assertEqual(self.activity([]), free, "a subagent has no transcript")
        paths.conversation_db(self.home, UUID_TOP_B).unlink()
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("UPDATE conversation_summaries SET parent_conversation_id=NULL WHERE conversation_id=?", (UUID_TOP_B,))
            db.commit()
        self.assertEqual(self.activity([]), free, "opened and never written to")

    def test_power_is_held_by_a_subagent_at_work_inside_an_open_terminal(self):
        self.lock()
        self.subagent(not_fully_idle=1)
        self.assertEqual(self.activity([{"pid": 42}])["running"], 1)
        self.assertEqual(self.activity([])["running"], 0)

    def test_power_is_unknown_where_the_store_cannot_be_read(self):
        with patch("antigravity_auto_resume.antigravity.history.list_conversations", side_effect=OSError):
            self.assertEqual(self.activity(), {"history": None, "running": None, "queued": None})

    def test_meter_composes_with_cli_send(self):
        backend = self.ready()
        self.arm("usage_meter")
        self.cycle()
        self.assertIs(backend.quota, self.primary.backend.quota)
        self.assertTrue(self.plug.runtime.state.meter())
        self.assertEqual(len(self.launches), 1)

    def test_pause_holds_cli_recovery_in_its_pool(self):
        self.ready(remaining=0.01)
        self.arm("usage_meter")
        self.arm("usage_pause")
        self.plug.runtime.state.save_meter(
            [{"bucket": "gemini", "window_minutes": 10080, "used_percent": 99,
              "reset_at": int(self.now + 86400)}], at=self.now)
        self.cycle()
        self.assertEqual(self.launches, [])
        row, = self.store.all_records()
        self.assertEqual(row["attempt_count"], 0)

    def test_send_now_carries_both_claim_units(self):
        from antigravity_auto_resume_advanced.control import sendnow
        self.ready()
        self.arm("send_now")
        row, = self.store.all_records()
        self.store.update(row["interruption_id"], at=self.now, next_retry_at=self.now + 500)
        with patch.object(sendnow, "wake", return_value=True):
            answer = sendnow.request(self.plug.runtime, row["interruption_id"])
        self.assertTrue(answer["done"], answer)
        self.cycle()
        self.assertEqual(len(self.launches), 1)
        row = self.store.get(row["interruption_id"])
        self.assertEqual(set(self.plug.runtime.state.payers(row["interruption_id"], row["last_claim_at"])),
                         {"send_now", "other_sessions"})

    def test_early_reset_reads_cli_pool_twice_before_send(self):
        self.ready(after_reset=False)
        self.arm("early_reset")
        until = self.now + 500
        while self.now < until and not self.launches:
            self.now += 30
            self.cycle()
        self.assertEqual(len(self.launches), 1)
        self.assertLess(self.now, RESET_EPOCH)
        self.assertEqual(self.plug.runtime.state.samples("early_reset").get("lifted"), 1)

    def test_capacity_retry_does_not_change_cli_quota_recovery(self):
        self.ready()
        self.arm("capacity_retry")
        self.cycle()
        row, = self.store.all_records()
        self.assertEqual(row["category"], "usage_limit")
        self.assertEqual(len(self.launches), 1)
        self.assertEqual(set(self.plug.runtime.state.payers(row["interruption_id"], row["last_claim_at"])),
                         {"other_sessions"})

    def test_prompt_queue_and_reset_message_refuse_cli_but_recovery_goes(self):
        from antigravity_auto_resume_advanced.control import prompts, resets
        self.ready()
        self.arm("prompt_queue")
        self.arm("reset_message")
        for control, argument in ((prompts, {"trigger": "after_turn"}),
                                  (resets, {"kind": "message", "bucket": "gemini",
                                            "minutes": 10080, "ordinal": 1})):
            result = control.add(self.plug.runtime, dict(argument, thread_id=UUID_TOP_A, words="Sample message",
                                                         generation=self.plug.runtime.state.meta()["generation"]))
            self.assertEqual(result["refusal"], "cli_conversation", result)
        self.cycle()
        self.assertEqual(len(self.launches), 1)

    def test_wake_sees_cli_wait_and_lets_go_at_reset(self):
        from antigravity_auto_resume_advanced.engine.wake import WakeForReset
        self.ready(after_reset=False)
        self.arm("wake_for_reset")
        due = []
        with patch.object(WakeForReset, "apply", lambda code, at: due.append(at)):
            self.cycle()
            self.assertEqual(due[-1], RESET_EPOCH + 60)
            self.now = RESET_EPOCH + 61
            self.cycle()
            self.assertIsNone(due[-1])

    def test_idle_update_sees_cli_wait(self):
        from antigravity_auto_resume_advanced.engine import updatecheck
        self.ready(after_reset=False)
        self.arm("idle_update_check")
        code = self.plug.runtime._code_of(self.plug.runtime.registry.get("idle_update_check"))
        boot = updatecheck.script_of(self.product)
        boot.parent.mkdir(parents=True)
        boot.write_text("# fake", encoding="utf-8")
        started = []
        code._managed = lambda: False
        code._start = started.append
        self.cycle()
        self.assertEqual(started, [])

    def test_power_tasks_are_held_by_cli_work_and_let_go_after_it(self):
        from antigravity_auto_resume import poweraction
        self.ready(after_reset=False)
        self.arm("power_after_tasks")
        cli, self.home = self.home, self.desktop
        self.summaries = []
        self.seed(UUID_TOP_B, ownership="antigravity")
        self.home = cli
        self.primary.source._desktop_processes = lambda: []
        self.cycle()
        with patch("antigravity_auto_resume.win.inventory.resource_users", return_value=[{"pid": 42}]):
            threads = [UUID_TOP_A, UUID_TOP_B]
            self.store.watcher_status = lambda: {"booted_at": self.now - 3600}
            self.assertIsNone(poweraction.judge_activity(self.primary.activity(threads)), self.primary.activity(threads))
            with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
                db.execute("UPDATE conversation_summaries SET not_fully_idle=1")
                db.commit()
            self.assertEqual(poweraction.judge_activity(self.primary.activity(threads)), poweraction.PowerWait.TURN_RUNNING)

    def test_push_is_told_of_cli_detection(self):
        self.arm("other_sessions")
        self.arm("push_notices")
        rt = self.plug.runtime
        code = rt._code_of(rt.registry.get("push_notices"))
        code._paused = lambda *_: False
        code._launch = lambda *_: None
        rt.arming.set_option("push_notices", "ntfy", 1, generation=rt.state.meta()["generation"], actor="dashboard")
        self.homes.sync(self.store, self.primary)
        run = self.homes.runs[home_key(self.home)]
        run.engine.notify = lambda event, detail: self.plug.notice(dict(detail, kind=event, at=self.now))
        self.cycle()
        self.assertTrue(code._scoped.outbox.waiting(self.now))

    def test_exit_before_init_never_gets_input(self):
        self.ready("exit")
        self.cycle()
        self.assertEqual(len(self.launches), 1)
        self.assertFalse(self.receipt.exists())

    def test_an_agy_that_never_takes_the_turn_is_not_started_without_end(self):
        """Fails with every refusal given back as if never tried: agy was then started again at every look."""
        self.ready("exit")
        for _ in range(120):
            self.cycle()
            self.now += 60
        row, = self.store.all_records()
        self.assertEqual((row["state"], row["last_error"]), ("failed", "queue_launch_retry_limit"))
        self.assertLessEqual(len(self.launches), 5)
        self.assertFalse(self.receipt.exists())

    def test_a_look_that_moved_before_the_first_byte_costs_no_try(self):
        self.ready(holders=lambda: [{"pid": 42}] if self.launches else [])
        self.cycle()
        row, = self.store.all_records()
        self.assertEqual((row["retry_count"], row["last_error"]), (0, "released_before_send"))

    def test_the_run_gets_its_own_settings_and_asks_before_a_tool(self):
        backend = self.ready()
        self.cycle()
        file = Path(self.launches[0][self.launches[0].index("--settings") + 1])
        self.assertEqual(json.loads(file.read_text(encoding="utf-8")),
                         {"useG1Credits": False, "toolPermission": "request-review"})
        backend._follow_thread.join(timeout=5)

    def test_a_conversation_without_its_one_folder_is_never_claimed(self):
        self.ready()
        for uris in ([], [self.root.as_uri(), self.root.as_uri()], [(self.root / "gone").as_uri()], ["file://host/share"]):
            with self.subTest(uris), closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
                db.execute("UPDATE conversation_summaries SET workspace_uris=?", (json.dumps(uris),))
                db.commit()
                self.now += 61
                self.cycle()
                row, = self.store.all_records()
                self.assertEqual((row["attempt_count"], row["last_error"], self.launches), (0, "loaded_state_unknown", []))

    def test_a_folder_s_name_may_hold_a_comma(self):
        from antigravity_auto_resume_advanced.engine.cli_backend import workspace
        folder = self.root / "one, two"
        folder.mkdir()
        self.assertEqual(workspace({"workspace_uris": json.dumps([folder.as_uri()])}), folder)
        self.assertIsNone(workspace({"workspace_uris": "%s,%s" % (folder.as_uri(), self.root.as_uri())}))

    def test_a_cli_store_that_cannot_be_read_costs_the_cli_alone(self):
        backend = self.ready()
        alone = self.primary.backend.usage()
        self.assertTrue(alone["pools"]["gemini"]["available"])
        with patch.object(CliSource, "conversations", side_effect=OSError):
            desktop, cli = self.primary.backend.usage(), backend.usage()
        self.assertTrue(desktop["pools"]["gemini"]["available"], "the desktop's recoveries go on")
        self.assertTrue(desktop["ai_credits_safe"])
        row, = self.store.all_records()
        self.assertIsNone(pools.pool_usage(cli, row["blocked_pool"])["available"])

    def test_credit_setting_is_trusted_from_the_version_it_was_seen_on(self):
        from antigravity_auto_resume_advanced.engine import cli_backend
        backend = self.ready()
        backend._credit_verified = None
        self.assertEqual(cli_backend.CREDIT_OVERRIDE_FROM, (1, 6, 1), "measured 2026-12-24 (plans/MEASUREMENTS.md)")
        for version, safe in (((1, 6, 1), True), ((1, 7, 0), True), ((1, 6, 0), False), (None, False)):
            backend._version_value = version
            self.assertIs(backend.credits_safe(), safe, version)
        with patch.object(cli_backend, "CREDIT_OVERRIDE_FROM", None):
            backend._version_value = (1, 7, 0)
            self.assertFalse(backend.credits_safe(), "a setting nobody saw work is not trusted")

    def test_an_unreadable_cli_store_holds_no_desktop_conversation_s_message(self):
        from antigravity_auto_resume_advanced.engine import cli_sessions
        self.assertTrue(cli_sessions.cli_conversation(UUID_TOP_A))
        cli, self.home = self.home, self.desktop
        self.summaries = []
        self.seed(UUID_TOP_B, ownership="antigravity")
        self.home = cli
        self.assertFalse(cli_sessions.cli_conversation(UUID_TOP_B))
        paths.summaries_db(self.home).write_bytes(b"not a database")
        self.assertFalse(cli_sessions.cli_conversation(UUID_TOP_B))
        self.assertTrue(cli_sessions.cli_conversation(UUID_TOP_A), "a conversation the desktop app does not know")

    def test_the_window_lists_the_runs_of_every_offered_capability_that_has_them(self):
        from antigravity_auto_resume_advanced.vocabulary import RunEnd
        source = (Path(__file__).resolve().parents[1] / "gui" / "AdvancedRuns.cs").read_text(encoding="utf-8")
        listed = set(re.findall(r'"(\w+)"', source.split("RunningIds = {", 1)[1].split("}", 1)[0]))
        having = {definition.id for definition in offered_registry(self.product.home)
                  if set(map(str, RunEnd)) <= set(definition.codes)}
        self.assertIn("other_sessions", having)
        self.assertLessEqual(having, listed)

    def test_no_init_is_bounded_and_never_gets_input(self):
        self.ready("no_init")
        with patch("antigravity_auto_resume_advanced.engine.cli_backend.START_SECONDS", 3):
            self.cycle()
        self.assertEqual(len(self.launches), 1)
        self.assertFalse(self.receipt.exists())

    def test_second_quota_stop_after_a_system_message_links_the_chain(self):
        backend = self.ready("exit_after")
        self.cycle()
        parent, = self.store.all_records()
        self.assertEqual(parent["state"], "queued")
        backend._follow_thread.join(timeout=5)
        self.assertFalse(backend._follow_thread.is_alive())
        text = json.loads(self.receipt.read_text(encoding="utf-8"))["message"]["content"]
        at = self.now + 1
        reset = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(self.now + 3600))
        transcript = paths.transcript_full_path(self.home, UUID_TOP_A)
        with transcript.open("a", encoding="utf-8") as out:
            out.write(json.dumps({"type": "USER_INPUT", "step_index": 36, "status": "DONE",
                                  "source": "USER_EXPLICIT", "created_at": at, "content": text}) + "\n")
        with closing(sqlite3.connect(paths.conversation_db(self.home, UUID_TOP_A))) as db:
            db.executemany("INSERT INTO steps(idx, step_type, status, step_payload) VALUES(?,?,3,?)",
                           [(36, 14, None), (37, 101, None), (38, 17, _stop(step=38, reset=reset, delay=None))])
            db.commit()
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db:
            db.execute("UPDATE conversation_summaries SET last_user_input_step_index=36, step_count=39")
            db.commit()
        self.now += 5
        self.cycle()
        self.now += 40
        self.cycle()
        child = next(row for row in self.store.all_records() if row["interruption_id"] != parent["interruption_id"])
        self.assertEqual(child["parent_interruption_id"], parent["interruption_id"])
        self.assertEqual(child["state"], "waiting_reset")
        self.assertEqual(len(self.launches), 1)

    def test_stop_of_running_cli_is_an_uncertain_submission_if_marker_missing(self):
        from antigravity_auto_resume_advanced import surfaces
        from antigravity_auto_resume_advanced.control import sendnow
        backend = self.ready("hang")
        self.cycle()
        row, = self.store.all_records()
        self.assertEqual(row["state"], "queued")
        with patch.object(sendnow, "wake", return_value=True):
            result = surfaces.headless_stop(self.plug.runtime, row["interruption_id"])
        self.assertTrue(result["done"], result)
        self.cycle()
        self.assertIsNone(backend._run)
        self.now += 301
        self.cycle()
        self.assertEqual(self.store.get(row["interruption_id"])["state"], "submission_unknown")
        self.now += 901
        self.cycle()
        self.assertEqual(len(self.launches), 1)

    def test_restart_with_claim_and_no_marker_never_retries(self):
        from antigravity_auto_resume_advanced.engine.cli_backend import CliBackend
        backend = self.ready()
        self.cycle()
        row, = self.store.all_records()
        self.assertEqual(row["state"], "queued")
        backend._follow_thread.join(timeout=5)
        run = self.homes.runs[home_key(self.home)]
        # A watcher that died left the row; a new backend has no child's handle.
        run.backend = run.engine.backend = CliBackend(backend.source, self.primary.backend, self.plug.runtime.state,
                                                      clock=lambda: self.now, credit_verified=True,
                                                      version=lambda *_: (1, 6, 1), launch=backend._launch,
                                                      inventory=lambda *_: [])
        self.now += 301
        self.cycle()
        self.assertEqual(self.store.get(row["interruption_id"])["state"], "submission_unknown")
        self.now += 901
        self.cycle()
        self.assertEqual(len(self.launches), 1)
        saved = self.plug.runtime.state.runs(live=False)
        self.assertEqual(saved[0]["end"], "lost")

    def test_both_homes_with_same_history_register_nothing(self):
        cli = self.home
        self.home = self.desktop
        self.summaries = []
        self.seed(UUID_TOP_A, ownership="antigravity")
        self.home = cli
        self.arm()
        self.cycle()
        self.assertEqual(self.store.all_records(), [])

    def test_quiet_hours_starting_during_cli_init_refuse_submit(self):
        from antigravity_auto_resume import settings
        backend = self.ready()
        self.now = ((int(self.now) // 60) + 1) * 60 + 10
        self.primary.backend.quota.read()
        lt = time.localtime(self.now)
        start_min = (lt.tm_hour * 60 + lt.tm_min + 1) % (24 * 60)
        end_min = (start_min + 60) % (24 * 60)
        values = dict(settings.defaults(), quiet_hours_start="%02d:%02d" % divmod(start_min, 60),
                      quiet_hours_end="%02d:%02d" % divmod(end_min, 60), quiet_hours_days="every_day")
        settings.save(self.product.settings_file, values)
        self.app._stored = settings.load(self.product.settings_file)       # as the watcher holds what it last read
        real_launch = backend._launch

        def launch_into_quiet(argv, cwd):
            child = real_launch(argv, cwd)
            self.now += 90
            return child

        backend._launch = launch_into_quiet
        self.cycle()
        self.assertEqual(len(self.launches), 1)
        self.assertFalse(self.receipt.exists())
        row, = self.store.all_records()
        self.assertIn(row["state"], machine.WAITING)
        self.assertIsNone(backend._run)
