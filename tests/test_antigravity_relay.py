"""The Antigravity sidecar and watcher share a local protocol, exercised with a fake agentapi."""
from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager, nullcontext
import importlib.util
import io
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from uuid import uuid4

from antigravity_auto_resume import chosen_runtime, config
from antigravity_auto_resume.antigravity import paths, relay
from test_antigravity_adapter import _seed_summaries_db

ROOT = Path(__file__).resolve().parents[1]
PLUGIN = ROOT / "antigravity-plugin"
SIDECAR = PLUGIN / "sidecars" / "relay"


def load_script(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


worker = load_script("run_antigravity_relay", SIDECAR / "run_relay.py")
stop_hook = load_script("antigravity_on_stop", PLUGIN / "scripts" / "on_stop.py")
CONVERSATION = "00000000-0000-4000-8000-000000000012"
TEXT = 'Line with "quotes", %PATH%, & and an emoji \N{ROCKET}\n[antigravity-auto-resume:0000000000000012]'
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)

FAKE_AGENTAPI = '''\
import json
from pathlib import Path
import sys
import time

events, mode, *arguments = sys.argv[1:]
with Path(events).open("a", encoding="utf-8") as stream:
    stream.write(json.dumps(arguments) + "\\n")
print(json.dumps(arguments))
print(json.dumps(arguments), file=sys.stderr)
if mode == "hang":
    time.sleep(30)
if mode == "fail":
    sys.exit(7)
'''


class RelayTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.home = Path(temporary.name)
        self.root = relay.relay_root(self.home)
        self.events = self.home / "fake-events.jsonl"
        self.fake = self.home / "fake_agentapi.py"
        self.fake.write_text(FAKE_AGENTAPI, encoding="utf-8")
        self.desktop = self.home / "desktop"
        _seed_summaries_db(self.desktop, [(CONVERSATION, None, 0, "IDLE", 0, 0, 0, 0)])
        self.app_identity = (os.getpid(), time.time())
        self.enterContext(patch.dict(os.environ, {config.ENV_HOME: str(self.home),
                                                 paths.ENV_ANTIGRAVITY_HOME: str(self.desktop)}))

    def make_worker(self, mode="success", *, use_store=False):
        with patch.object(worker, "desktop_liveness", return_value=lambda: True, create=True):
            sidecar = worker.Relay(
                relay, self.root, (sys.executable, "-I", "-B", str(self.fake), str(self.events), mode), threading.Event()
            )
        if not use_store:
            sidecar._permit = lambda _request: nullcontext(None)
            sidecar._plugin_enabled = lambda: True
        sidecar.beat(config.version())
        self.app_identity = (os.getpid(), sidecar.started)
        return sidecar

    def request_binding(self):
        return {"relay_identity": self.app_identity, "target_home_key": relay._home_key(self.desktop)}

    def client_send(self, text=TEXT, *, timeout, home=None):
        return relay.request_send(CONVERSATION, text, timeout=timeout, home=home, app_identity=self.app_identity,
                                  target_home=self.desktop)

    def request(self, **changes):
        created = time.time()
        request_id = uuid4().hex
        row = {"format": relay.REQUEST_FORMAT, "request_id": request_id, "conversation_id": CONVERSATION,
               "text": TEXT, "created_at": created, "expires_at": created + relay.MAX_REQUEST_AGE,
               **self.request_binding()}
        row.update(changes)
        path = self.root / "requests" / f"{request_id}.json"
        # Written as another program might, Infinity included: the product's own writer refuses NaN and Infinity,
        # and the relay must refuse a request carrying one.
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(json.dumps(row).encode("ascii"))
        return path, row

    def result(self, path):
        return json.loads((self.root / "results" / path.name).read_text(encoding="utf-8"))

    def calls(self):
        if not self.events.exists():
            return []
        return [json.loads(line) for line in self.events.read_text(encoding="utf-8").splitlines()]

    def test_watcher_and_relay_send_one_untouched_argument_and_keep_logs_content_free(self):
        sidecar = self.make_worker()
        other_receipt = sidecar.results / f"{uuid4().hex}.json"
        relay.atomic_json(other_receipt, {"outcome": "sent"})
        expected = ["send-message", "--as-user", CONVERSATION, TEXT]
        with patch.object(worker.subprocess, "Popen", wraps=subprocess.Popen) as run:
            with ThreadPoolExecutor(max_workers=1) as threads:
                live = threads.submit(sidecar.serve, config.version())
                try:
                    outcome = self.client_send(timeout=5, home=self.home)
                finally:
                    sidecar.stop.set()
                live.result(timeout=5)
        self.assertEqual(outcome, "sent")
        self.assertEqual(self.calls(), [expected])
        run.assert_called_once()
        self.assertIsInstance(run.call_args.args[0], list)
        self.assertFalse(run.call_args.kwargs["shell"])
        self.assertEqual(run.call_args.kwargs["creationflags"], NO_WINDOW)
        for stream in ("stdin", "stdout", "stderr"):
            self.assertEqual(run.call_args.kwargs[stream], subprocess.DEVNULL)
        self.assertEqual(list(sidecar.requests.iterdir()), [])
        claim, = sidecar.claims.iterdir()
        self.assertEqual(claim.read_bytes(), b"")
        self.assertEqual(list(sidecar.results.iterdir()), [other_receipt])
        logged = (self.root / "relay.jsonl").read_text(encoding="utf-8")
        row = json.loads(logged)
        self.assertEqual(set(row), {"format", "request_id", "outcome", "finished_at"})
        self.assertEqual(row["request_id"], claim.name)
        self.assertNotIn(CONVERSATION, logged)
        self.assertNotIn("quotes", logged)

    def test_duplicate_and_already_claimed_requests_cannot_send(self):
        sidecar = self.make_worker()
        path, row = self.request()
        sidecar.handle(path)
        self.assertEqual(self.result(path)["outcome"], "sent")

        restarted = self.make_worker()
        # Keep the request valid after the restart so the existing claim is what blocks it.
        relay.atomic_json(path, {**row, **self.request_binding()})
        restarted.handle(path)
        self.assertFalse(path.exists())

        pending, _ = self.request()
        (restarted.claims / pending.stem).touch()  # Earlier relay died before it could publish a result.
        restarted.handle(pending)
        self.assertFalse(pending.exists())
        self.assertFalse((restarted.results / pending.name).exists())
        self.assertEqual(len(self.calls()), 1)

    def test_two_claimers_race_for_the_same_request(self):
        sidecar = self.make_worker()
        path, _ = self.request()
        barrier = threading.Barrier(2)
        rename = Path.rename

        def racing_rename(source, target):
            if source == path:
                barrier.wait(timeout=5)
            return rename(source, target)

        with patch.object(type(path), "rename", racing_rename), ThreadPoolExecutor(max_workers=2) as threads:
            jobs = [threads.submit(sidecar.handle, path) for _ in range(2)]
            for job in jobs:
                job.result(timeout=5)
        self.assertEqual(self.result(path)["outcome"], "sent")
        self.assertEqual(len(self.calls()), 1)

    def test_a_request_windows_will_not_let_go_of_is_taken_at_a_later_look(self):
        # What the loser of the race above was once told instead of "not found" (CI, 2026-12-15).
        sidecar = self.make_worker()
        path, _ = self.request()
        with patch.object(type(path), "rename", side_effect=PermissionError(13, "Access is denied")):
            sidecar.handle(path)
        self.assertTrue(path.exists())
        self.assertEqual(self.calls(), [])
        sidecar.handle(path)
        self.assertEqual(self.result(path)["outcome"], "sent")
        self.assertEqual(len(self.calls()), 1)

    def test_a_request_something_holds_for_a_moment_is_still_read_and_sent(self):
        """Once taken, it was refused for its form where it could not be opened, and left unanswered where it could not be
        removed: a try lost, and a recovery held as one that may have arrived."""
        for name, held in (("open", 2), ("unlink", 2), ("unlink", 10 ** 6)):
            with self.subTest(name=name, held=held):
                sidecar = self.make_worker()
                path, _ = self.request()
                real, left = getattr(Path, name), [held]

                def once_free(target, *args, **kwargs):
                    if target.parent == sidecar.claims and target.suffix == ".part" and left[0]:
                        left[0] -= 1
                        raise PermissionError(13, "The process cannot access the file")
                    return real(target, *args, **kwargs)

                before = len(self.calls())
                with patch.object(type(path), name, once_free), patch.object(worker, "HELD_WAIT", 0):
                    sidecar.handle(path)
                self.assertEqual(self.result(path)["outcome"], "sent")
                self.assertEqual(len(self.calls()), before + 1)

    def test_failed_result_write_does_not_make_a_claim_sendable_again(self):
        sidecar = self.make_worker()
        path, row = self.request()
        with patch.object(relay, "atomic_json", side_effect=OSError), self.assertRaises(OSError):
            sidecar.handle(path)
        self.assertFalse((sidecar.results / path.name).exists())
        restarted = self.make_worker()
        relay.atomic_json(path, {**row, **self.request_binding()})
        restarted.handle(path)
        self.assertFalse((restarted.results / path.name).exists())
        self.assertEqual(len(self.calls()), 1)

    def test_expired_requests_and_bad_ids_do_not_start_a_child(self):
        sidecar = self.make_worker()
        expired = time.time() - 1
        cases = (
            ({"created_at": expired - relay.MAX_REQUEST_AGE, "expires_at": expired}, "expired"),
            ({"format": "other"}, "refused:format"),
            ({"request_id": "../wrong"}, "refused:request_id"),
            ({"request_id": uuid4().hex}, "refused:request_id"),
            ({"conversation_id": "--model=other"}, "refused:conversation_id"),
            ({"created_at": True}, "refused:timestamp"),
            ({"expires_at": float("inf")}, "refused:timestamp"),
            ({"text": "\0"}, "refused:text"),
            ({"text": " "}, "refused:text"),
            ({"text": "x" * (relay.MAX_TEXT + 1)}, "refused:text"),
            ({"text": "--model=other"}, "refused:text"),
        )
        with patch.object(worker.subprocess, "Popen") as run:
            for changes, expected in cases:
                with self.subTest(expected=expected):
                    path, _ = self.request(**changes)
                    sidecar.handle(path)
                    self.assertEqual(self.result(path)["outcome"], expected)
        run.assert_not_called()

    def claimed_worker(self, *, metadata=None, as_beta=False):
        from antigravity_auto_resume.antigravity import AntigravitySource
        from antigravity_auto_resume.domain import ids
        from antigravity_auto_resume.store import Store
        from test_antigravity_quota import QuotaHistoryTests, _stop

        fake = SimpleNamespace(home=self.desktop, summaries=[])
        database = QuotaHistoryTests._seed(fake, CONVERSATION, stop=_stop(), metadata=metadata)
        now = time.time()
        source = AntigravitySource(self.desktop)
        failure = source.latest(CONVERSATION)
        self.assertIsNotNone(failure)
        home_key = paths.record_home_key(self.desktop)
        key = ids.interruption_id(CONVERSATION, failure["turn_id"], failure["identity_at"], failure["ordinal"],
                                  home_key=home_key)
        record = {field: failure[field] for field in ("thread_id", "turn_id", "started_at", "completed_at",
                                                     "ordinal", "category", "limit_type", "uncertain")}
        record.update(interruption_id=key, reset_at=now - 5)
        if as_beta:
            record["completed_at"] = failure["identity_at"]     # 0.1.0-beta kept the time of the message here
        store = Store(config.Paths(self.home).state_dir)
        self.addCleanup(store.close)
        store.set_enabled(True, now)
        self.assertTrue(store.register(record, now, home_key=home_key, next_retry_at=now))
        self.assertTrue(store.reserve(key, now))
        plugin_settings = paths.plugins_root().parent / "config.json"
        plugin_settings.parent.mkdir(parents=True, exist_ok=True)
        relay.atomic_json(plugin_settings, {"plugins": {}})
        return self.make_worker(use_store=True), store, key, database, plugin_settings

    def after_request_check(self, sidecar, path, change):
        check = relay.request_problem
        called = False

        def crossed(request, request_id, now, **binding):
            nonlocal called
            problem = check(request, request_id, now, **binding)
            if not called:
                self.assertIsNone(problem)
                called = True
                change()
            return problem

        with patch.object(relay, "request_problem", crossed):
            sidecar.handle(path)
        self.assertTrue(called)
        self.assertEqual(self.calls(), [])

    def test_a_second_request_id_cannot_launch_the_same_durable_reservation(self):
        sidecar, store, key, _, _ = self.claimed_worker()
        prompt = "Continue\n\n" + store.get(key)["marker"]
        first, _ = self.request(text=prompt)
        sidecar.handle(first)
        self.assertEqual(self.result(first)["outcome"], "sent")
        restarted = self.make_worker(use_store=True)
        second, _ = self.request(text=prompt)
        restarted.handle(second)
        self.assertEqual(self.result(second)["outcome"], "unanswered")
        self.assertEqual(self.calls(), [["send-message", "--as-user", CONVERSATION, prompt]])

    def test_a_claim_is_matched_by_its_id_whichever_time_its_record_keeps(self):
        # A record of 0.1.0-beta keeps the time of the message, one made now the time the turn stopped.
        from test_antigravity_quota import USER_EPOCH
        from test_antigravity_source import _step_metadata

        stopped = _step_metadata(created=USER_EPOCH + 3600)
        for as_beta in (True, False):
            with self.subTest(as_beta=as_beta):
                self.doCleanups()
                self.setUp()
                sidecar, store, key, _, _ = self.claimed_worker(metadata=stopped, as_beta=as_beta)
                self.assertEqual(store.get(key)["completed_at"], USER_EPOCH if as_beta else USER_EPOCH + 3600)
                prompt = "Continue\n\n" + store.get(key)["marker"]
                for expected in ("sent", "unanswered"):         # and the second request starts no second child
                    pending, _ = self.request(text=prompt)
                    sidecar.handle(pending)
                    self.assertEqual(self.result(pending)["outcome"], expected)
                self.assertEqual(self.calls(), [["send-message", "--as-user", CONVERSATION, prompt]])

    def test_missing_durable_claim_refuses_even_with_the_same_relay_and_home(self):
        sidecar, store, key, _, _ = self.claimed_worker()
        pending, _ = self.request(text=TEXT)  # A drop is not authority to run an unrelated message.
        sidecar.handle(pending)
        self.assertEqual(self.result(pending)["outcome"], "refused:consent")
        self.assertEqual(self.calls(), [])
        self.assertEqual(store.get(key)["state"], "submitting")

    def test_desktop_exit_after_request_check_leaves_the_heartbeat_but_never_launches(self):
        sidecar, store, key, _, _ = self.claimed_worker()
        pending, _ = self.request(text=store.get(key)["marker"])
        def exit_app():
            sidecar.app_alive = lambda: False
        self.after_request_check(sidecar, pending, exit_app)
        self.assertEqual(relay.relay_state(home=self.home), "on")
        self.assertEqual(self.result(pending)["outcome"], "refused:app_exited")

    def test_plugin_disable_after_request_check_prevents_a_child(self):
        sidecar, store, key, _, plugin_settings = self.claimed_worker()
        pending, _ = self.request(text=store.get(key)["marker"])
        self.after_request_check(sidecar, pending, lambda: relay.atomic_json(
            plugin_settings, {"plugins": {"antigravity-auto-resume": {"enabled": False}}}))
        self.assertEqual(self.result(pending)["outcome"], "refused:disabled")

    def test_recovery_disable_after_request_check_prevents_a_child(self):
        sidecar, store, key, _, _ = self.claimed_worker()
        pending, _ = self.request(text=store.get(key)["marker"])
        self.after_request_check(sidecar, pending, lambda: store.set_enabled(False, time.time()))
        self.assertEqual(self.result(pending)["outcome"], "refused:consent")

    def test_replacement_after_request_check_prevents_the_old_child(self):
        sidecar, store, key, _, _ = self.claimed_worker()
        pending, _ = self.request(text=store.get(key)["marker"])
        self.after_request_check(sidecar, pending, self.make_worker)
        self.assertEqual(self.result(pending)["outcome"], "refused:relay_changed")

    def test_user_step_after_request_check_refuses_even_while_both_projections_lag(self):
        sidecar, store, key, database, _ = self.claimed_worker()
        pending, _ = self.request(text=store.get(key)["marker"])

        def input_arrives():
            with closing(sqlite3.connect(database)) as db, db:
                db.execute("INSERT INTO steps (idx, step_type, status) VALUES (36, 14, 3)")

        self.after_request_check(sidecar, pending, input_arrives)
        self.assertEqual(self.result(pending)["outcome"], "refused:conversation_unavailable")

    def test_unbound_requests_are_refused_without_starting_a_child(self):
        sidecar = self.make_worker()
        missing = (("relay_identity",), ("target_home_key",), ("relay_identity", "target_home_key"))
        with patch.object(worker.subprocess, "Popen", return_value=SimpleNamespace(returncode=0)) as run:
            for fields in missing:
                with self.subTest(missing=fields):
                    path, row = self.request()
                    for field in fields:
                        del row[field]
                    relay.atomic_json(path, row)
                    sidecar.handle(path)
                    self.assertEqual(self.result(path)["outcome"], "refused:unbound")
        run.assert_not_called()

    def test_client_requires_both_parts_of_the_binding_before_writing_any_file(self):
        for binding in ({}, {"app_identity": self.app_identity}, {"target_home": self.desktop}):
            with self.subTest(provided=tuple(binding)):
                self.assertEqual(relay.request_send(CONVERSATION, TEXT, timeout=0, **binding), "refused:unbound")
                self.assertFalse(self.root.exists())

    def test_client_withdraws_its_request_when_the_relay_is_off(self):
        self.assertEqual(relay.relay_state(home=self.home), "off")
        self.assertEqual(self.client_send(timeout=0.05), "withdrawn")
        self.assertEqual(list((self.root / "requests").iterdir()), [])
        self.assertEqual(self.calls(), [])

    def test_client_wait_ends_while_agentapi_is_still_running(self):
        sidecar = self.make_worker("hang")
        entered = threading.Event()
        run = subprocess.Popen
        unlink = Path.unlink
        withdrawal_attempts = []

        def launch(*args, **kwargs):
            entered.set()
            return run(*args, **kwargs)

        def track_unlink(path, *args, **kwargs):
            if path.parent == sidecar.requests and path.suffix == ".json":
                withdrawal_attempts.append(path)
            return unlink(path, *args, **kwargs)

        with (patch.object(relay, "SEND_TIMEOUT", 2), patch.object(worker.subprocess, "Popen", launch),
              patch.object(type(self.root), "unlink", track_unlink), ThreadPoolExecutor(max_workers=1) as threads):
            live = threads.submit(sidecar.serve, config.version())
            try:
                outcome = self.client_send(timeout=0.75, home=self.home)
                self.assertTrue(entered.is_set())
                self.assertEqual(outcome, "unanswered")
                self.assertEqual(list(sidecar.results.iterdir()), [])
            finally:
                sidecar.stop.set()
            live.result(timeout=5)
        self.assertEqual(len(withdrawal_attempts), 1)
        self.assertEqual(len(self.calls()), 1)

    def test_withdrawal_io_failure_stays_unanswered(self):
        unlink = Path.unlink
        attempted = []

        def deny_unlink(path, *args, **kwargs):
            if path.parent == self.root / "requests" and path.suffix == ".json":
                attempted.append(path)
                raise PermissionError
            return unlink(path, *args, **kwargs)

        with patch.object(type(self.root), "unlink", deny_unlink):
            self.assertEqual(self.client_send(timeout=0, home=self.home), "unanswered")
        self.assertEqual(list((self.root / "requests").glob("*.json")), attempted)
        self.assertEqual(len(attempted), 1)

    def test_client_refuses_option_like_text_before_dropping_a_file(self):
        self.assertEqual(self.client_send("--model=other", timeout=1, home=self.home), "refused:text")
        self.assertFalse(self.root.exists())

    def test_cleanup_discards_old_receipts_and_claims_but_keeps_recent_ones(self):
        sidecar = self.make_worker()
        now = time.time()
        old_receipt = sidecar.results / f"{uuid4().hex}.json"
        recent_receipt = sidecar.results / f"{uuid4().hex}.json"
        pending, _ = self.request(created_at=now - 4000, expires_at=now - 3970)
        old_claim = sidecar.claims / pending.stem
        recent_claim = sidecar.claims / uuid4().hex
        for target, age in ((old_receipt, 86500), (recent_receipt, 86300), (old_claim, 3700), (recent_claim, 3500)):
            target.touch()
            os.utime(target, (now - age, now - age))

        sidecar.cleanup()

        self.assertEqual(list(sidecar.results.iterdir()), [recent_receipt])
        self.assertEqual(list(sidecar.claims.iterdir()), [recent_claim])
        sidecar.handle(pending)  # A duplicate still carries its original timestamps after the claim is forgotten.
        self.assertEqual(self.result(pending)["outcome"], "expired")
        self.assertEqual(self.calls(), [])

    def test_crash_payloads_are_removed_at_start_and_periodically_without_sending(self):
        sidecar = self.make_worker()
        first, request = self.request()
        initial = first.rename(sidecar.claims / f"{first.stem}-{uuid4().hex}.part")
        followup = sidecar.claims / f"{first.stem}-{uuid4().hex}.part"
        fresh = sidecar.claims / f"{first.stem}-{uuid4().hex}.part"
        relay.atomic_json(fresh, request)
        old = time.time() - relay.MAX_REQUEST_AGE - 1
        os.utime(initial, (old, old))
        sweeps = []
        cleanup = sidecar.cleanup

        def add_late_payload():
            cleanup()
            sweeps.append((initial.exists(), followup.exists(), fresh.exists()))
            if len(sweeps) == 1:
                relay.atomic_json(followup, request)
                os.utime(followup, (old, old))
            else:
                sidecar.stop.set()

        with (patch.object(worker, "CLEANUP_INTERVAL", 0.01), patch.object(sidecar, "cleanup", add_late_payload),
              ThreadPoolExecutor(max_workers=1) as threads):
            live = threads.submit(sidecar.serve, config.version())
            try:
                live.result(timeout=5)
            finally:
                sidecar.stop.set()
        self.assertEqual(sweeps, [(False, False, True), (False, False, True)])
        self.assertEqual(self.calls(), [])

    def test_agentapi_timeout_is_reported_and_never_retried(self):
        sidecar = self.make_worker("hang")
        path, row = self.request()
        with patch.object(relay, "SEND_TIMEOUT", 0.75), patch.object(worker.subprocess, "Popen", wraps=subprocess.Popen) as run:
            sidecar.handle(path)
            relay.atomic_json(path, row)
            sidecar.handle(path)
        self.assertEqual(self.result(path)["outcome"], "timeout")
        run.assert_called_once()

    def test_nonzero_exit_retains_the_code_only(self):
        sidecar = self.make_worker("fail")
        path, _ = self.request()
        sidecar.handle(path)
        self.assertEqual(self.result(path)["outcome"], "failed:7")
        self.assertEqual(len(self.calls()), 1)

    def test_heartbeat_off_on_and_stale(self):
        self.assertEqual(relay.relay_state(home=self.home), "off")
        sidecar = self.make_worker()
        sidecar.beat(config.version())
        self.assertEqual(relay.relay_state(home=self.home), "on")
        path = self.root / "heartbeat.json"
        row = relay.read_json(path)
        self.assertEqual(set(row), {"format", "pid", "started_at", "last_beat_at", "version", "takes"})
        self.assertTrue(relay.relay_takes(relay.TAKES_RECORDS, home=self.home))
        self.assertFalse(relay.relay_takes("anything else", home=self.home))
        with patch.object(relay.time, "time", return_value=row["last_beat_at"] + relay.STALE_AFTER + 1):
            self.assertEqual(relay.relay_state(home=self.home), "stale")
            self.assertFalse(relay.relay_takes(relay.TAKES_RECORDS, home=self.home), "a relay that ended takes nothing")
        relay.atomic_json(path, {**row, "format": "other"})
        self.assertEqual(relay.relay_state(home=self.home), "stale")

    def test_old_protocol_heartbeat_cannot_authorize_a_new_request(self):
        self.make_worker()
        path = self.root / "heartbeat.json"
        row = relay.read_json(path)
        relay.atomic_json(path, {**row, "format": "antigravity-auto-resume-relay-heartbeat-v1"})
        self.assertEqual(relay.relay_status(home=self.home), ("stale", None))

    def test_fresh_heartbeat_from_another_product_version_is_on(self):
        self.make_worker().beat("0.0.1")
        self.assertEqual(relay.relay_state(home=self.home), "on")

    def test_liveness_binds_the_desktop_and_language_server_against_pid_reuse(self):
        from antigravity_auto_resume.antigravity import binary
        from antigravity_auto_resume.domain.errors import AdapterError
        from antigravity_auto_resume.win import kernel

        desktop = self.home / "Antigravity.exe"
        server = self.home / "language_server.exe"
        parent = 301
        pids = {parent: {"path": str(server), "created": 20},
                201: {"path": str(desktop), "created": 10},
                os.getpid(): {"path": "pythonw.exe", "created": 30}}
        def identity(pid):
            if pid not in pids:
                raise AdapterError("process_exited")
            return pids[pid]

        with (patch.object(binary, "desktop_binary_paths", return_value={"desktop": desktop, "language_server": server}),
              patch.object(worker.os, "getppid", return_value=parent),
              patch.object(kernel, "processes_named", return_value=[{"pid": parent, "parent": 201}]),
              patch.object(kernel, "process_identity", side_effect=identity)):
            alive = worker.desktop_liveness()
            self.assertTrue(alive())
            pids[parent] = {**pids[parent], "created": 40}
            self.assertFalse(alive())
            self.assertFalse(worker.desktop_liveness()())

    @contextmanager
    def _process_tree(self, desktop: Path | str, server: Path | str, *, app_created=10, server_created=20,
                      own_created=30):
        from antigravity_auto_resume.domain.errors import AdapterError
        from antigravity_auto_resume.win import kernel

        parent = 301
        pids = {parent: {"path": str(server), "created": server_created},
                201: {"path": str(desktop), "created": app_created},
                os.getpid(): {"path": "pythonw.exe", "created": own_created}}

        def identity(pid):
            if pid not in pids:
                raise AdapterError("process_exited")
            return pids[pid]

        with (patch.object(worker.os, "getppid", return_value=parent),
              patch.object(kernel, "processes_named", return_value=[{"pid": parent, "parent": 201}]),
              patch.object(kernel, "process_identity", side_effect=identity)):
            yield pids, parent

    def test_windows_wrapper_is_located_but_only_its_executable_is_run(self):
        desktop = self.home / "Programs/Antigravity/Antigravity.exe"
        executable = self.home / "Programs/Antigravity/resources/bin/language_server.exe"
        executable.parent.mkdir(parents=True)
        desktop.touch()
        executable.touch()
        with (patch.dict(os.environ, {"LOCALAPPDATA": str(self.home), "ANTIGRAVITY_LS_ADDRESS": "test"}),
              patch.object(sys, "platform", "win32"),
              patch.object(worker.shutil, "which", return_value=str(self.home / "agentapi.BAT")) as which,
              self._process_tree(desktop, executable)):
            self.assertEqual(worker.agentapi_command(), (str(executable), "agentapi"))
            which.assert_called_once_with("agentapi")
            which.return_value = str(self.home / "agentapi.cmd")
            self.assertEqual(worker.agentapi_command(), ())

    def test_default_folder_accepts_case_insensitively_without_signature_check(self):
        from antigravity_auto_resume.compat import probes

        desktop = self.home / "Programs/Antigravity/Antigravity.exe"
        server = self.home / "Programs/Antigravity/resources/bin/language_server.exe"
        server.parent.mkdir(parents=True)
        desktop.touch()
        server.touch()
        with (patch.dict(os.environ, {"LOCALAPPDATA": str(self.home), "ANTIGRAVITY_LS_ADDRESS": "test"}),
              patch.object(sys, "platform", "win32"),
              patch.object(worker.shutil, "which", return_value=str(self.home / "agentapi.BAT")),
              patch.object(probes, "signed_desktop", side_effect=AssertionError("default folder skips signing")),
              self._process_tree(str(desktop).lower(), str(server).lower())):
            self.assertTrue(worker.desktop_liveness()())
            self.assertEqual(worker.agentapi_command(), (str(server).lower(), "agentapi"))

    def test_signed_custom_install_folder_is_accepted_and_drives_agentapi_command(self):
        from antigravity_auto_resume.compat import probes

        default_server = self.home / "Programs/Antigravity/resources/bin/language_server.exe"
        default_server.parent.mkdir(parents=True)
        default_server.touch()
        custom_root = self.home / "CustomInstall" / "Antigravity"
        custom_desktop = custom_root / "Antigravity.exe"
        custom_server = custom_root / "resources" / "bin" / "language_server.exe"
        custom_server.parent.mkdir(parents=True)
        custom_desktop.touch()
        custom_server.touch()
        with (patch.dict(os.environ, {"LOCALAPPDATA": str(self.home), "ANTIGRAVITY_LS_ADDRESS": "test"}),
              patch.object(sys, "platform", "win32"),
              patch.object(worker.shutil, "which", return_value=str(self.home / "agentapi.BAT")),
              patch.object(probes, "signed_desktop", return_value=True) as signed,
              self._process_tree(str(custom_desktop).lower(), str(custom_server).lower()) as (pids, parent)):
            alive = worker.desktop_liveness()
            self.assertTrue(alive())
            self.assertEqual(worker.agentapi_command(), (str(custom_server).lower(), "agentapi"))
            self.assertEqual(os.path.normcase(str(signed.call_args.args[0])),
                             os.path.normcase(str(custom_desktop)))
            pids[parent] = {**pids[parent], "created": 40}
            self.assertFalse(alive())
            self.assertFalse(worker.desktop_liveness()())
            self.assertEqual(worker.agentapi_command(), ())

    def test_custom_install_refuses_unsigned_renamed_or_server_in_another_folder(self):
        from antigravity_auto_resume.compat import probes

        default_desktop = self.home / "Programs/Antigravity/Antigravity.exe"
        default_server = self.home / "Programs/Antigravity/resources/bin/language_server.exe"
        default_server.parent.mkdir(parents=True)
        default_desktop.touch()
        default_server.touch()

        custom_root = self.home / "CustomInstall" / "Antigravity"
        custom_desktop = custom_root / "Antigravity.exe"
        custom_renamed = custom_root / "OtherApp.exe"
        custom_server = custom_root / "resources" / "bin" / "language_server.exe"
        flat_server = custom_root / "language_server.exe"
        other_server = self.home / "OtherInstall" / "resources" / "bin" / "language_server.exe"
        for target in (custom_desktop, custom_renamed, custom_server, flat_server, other_server):
            target.parent.mkdir(parents=True, exist_ok=True)
            target.touch()

        cases = (
            ("unsigned", custom_desktop, custom_server, False),
            ("differently_named", custom_renamed, custom_server, True),
            ("server_in_another_folder", custom_desktop, other_server, True),
            ("server_at_wrong_relative_path", custom_desktop, flat_server, True),
            ("server_in_default_folder", custom_desktop, default_server, True),
        )
        with (patch.dict(os.environ, {"LOCALAPPDATA": str(self.home), "ANTIGRAVITY_LS_ADDRESS": "test"}),
              patch.object(sys, "platform", "win32"),
              patch.object(worker.shutil, "which", return_value=str(self.home / "agentapi.BAT"))):
            for label, app_path, server_path, is_signed in cases:
                with (self.subTest(case=label),
                      patch.object(probes, "signed_desktop", return_value=is_signed),
                      self._process_tree(app_path, server_path)):
                    self.assertFalse(worker.desktop_liveness()())
                    self.assertEqual(worker.agentapi_command(), ())


class PluginTests(unittest.TestCase):
    def test_antigravity_takes_every_tools_whole_name(self):
        """Antigravity 2.42.0 names a tool mcp_<plugin>_<server>_<tool> and keeps one longer than 64 characters off: with the
        server's key "auto-resume" the two switches of one conversation were 68 and 69 long, and the panel's switch was
        refused (2026-12-25). The two tools of exactly 64 were on."""
        from antigravity_auto_resume.mcp import tools
        root = Path(__file__).resolve().parents[1] / "antigravity-plugin"
        plugin = json.loads((root / "plugin.json").read_text(encoding="utf-8"))["name"]
        server, = json.loads((root / "mcp_config.json").read_text(encoding="utf-8"))["mcpServers"]
        self.assertEqual({name: len(name) for name in ("mcp_%s_%s_%s" % (plugin, server, tool["name"]) for tool in tools.TOOLS)
                          if len(name) > 64}, {})

    def test_measured_manifest_shapes_and_plugin_version(self):
        manifest = json.loads((PLUGIN / "plugin.json").read_text(encoding="utf-8"))
        self.assertEqual(set(manifest), {"$schema", "name", "displayName", "description", "version"})
        self.assertEqual(manifest["$schema"], "https://antigravity.google/schemas/v1/plugin.json")
        self.assertEqual(manifest["name"], "antigravity-auto-resume")
        self.assertEqual(manifest["displayName"], "Antigravity Auto Resume")
        self.assertEqual(manifest["version"], config.version())
        # What the card in Antigravity says of it: each thing the plugin gives, short enough to be read there.
        for given in ("settings panel", "tools", "skill", "relay"):
            self.assertIn(given, manifest["description"])
        self.assertLessEqual(len(manifest["description"]), 200)
        with tempfile.TemporaryDirectory(prefix="installed product ") as temporary:
            # The long form: the runtime is found by resolving, and a runner's TEMP can be an 8.3 short name.
            home = Path(temporary).resolve()
            plugin_home = home / "installed plugin"
            rendered = relay.render_plugin_commands(PLUGIN, plugin_home, home=home)
            sidecar = rendered["sidecars/relay/sidecar.json"]
            self.assertEqual(set(sidecar), {"command", "args", "restart_policy", "display_name", "description", "env"})
            python = home / "runtime" / "pythonw.exe"
            self.assertEqual(sidecar["command"], str(python))
            source = home / "app" / "src"
            self.assertEqual(sidecar["args"], ["-I", "-B", "run_relay.py", str(source)])
            self.assertTrue((SIDECAR / sidecar["args"][2]).is_file())
            self.assertEqual(sidecar["restart_policy"], "on-failure")
            from antigravity_auto_resume import edition

            self.assertEqual(sidecar["env"], {relay.ENV_RELAY_HOME: str(home),
                                              relay.ENV_RELAY_EDITION: edition.name().value})
            group, = rendered["hooks.json"].values()
            self.assertEqual(set(group), {"Stop"})
            command, = group["Stop"]
            self.assertEqual(command, {"type": "command", "timeout": 10, "command": '"%s" -I -B "%s" "%s" "%s"' % (
                python, plugin_home / "scripts" / "on_stop.py", source, home)})

            version = "3.15.2"
            chosen = chosen_runtime.folder(home, version)
            chosen.mkdir(parents=True)
            for name in chosen_runtime.required(version):
                (chosen / name).touch()
            (chosen.parent / "chosen.json").write_text(json.dumps({"version": version}), encoding="utf-8")
            rendered = relay.render_plugin_commands(PLUGIN, plugin_home, home=home)
            self.assertEqual(rendered["sidecars/relay/sidecar.json"]["command"], str(home / "runtime" / "pythonw.exe"))

    def test_stop_hook_drains_stdin_with_a_bound(self):
        with tempfile.TemporaryDirectory() as temporary:
            body = io.BytesIO(b"x" * (2 * 1024 * 1024))
            with (patch.object(sys, "stdin", SimpleNamespace(buffer=body)), patch.object(sys, "stdout", io.StringIO()),
                  patch.object(sys, "path", sys.path.copy()), patch.dict(os.environ, {config.ENV_HOME: temporary})):
                self.assertEqual(stop_hook.main(str(ROOT / "src"), temporary), 0)
            self.assertEqual(body.tell(), 1024 * 1024)

    def test_stop_hook_keeps_one_latest_record_and_still_allows_stop(self):
        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary)
            environment = {name: os.environ[name] for name in ("SystemRoot", "TEMP", "TMP") if name in os.environ}
            environment[config.ENV_HOME] = str(home)
            path = relay.relay_root(home) / "stop.json"
            previous = 0
            for _ in range(3):
                run = subprocess.run(
                    [sys.executable, "-I", "-B", str(PLUGIN / "scripts" / "on_stop.py"), str(ROOT / "src"),
                     str(home / "unused-default")],
                    input=json.dumps({"conversationId": CONVERSATION, "lastUserInput": TEXT}), capture_output=True,
                    env=environment, text=True, encoding="utf-8", creationflags=NO_WINDOW, timeout=5, check=True,
                )
                self.assertEqual(json.loads(run.stdout), {"decision": "stop"})
                self.assertEqual(list(path.parent.iterdir()), [path])
                row = json.loads(path.read_text(encoding="utf-8"))
                self.assertEqual(set(row), {"event", "at"})
                self.assertEqual(row["event"], "stop")
                self.assertGreater(row["at"], previous)
                previous = row["at"]


class WhatTheRelayTouchesTests(unittest.TestCase):
    """A31: what Antigravity gives its sidecar is used only to run agentapi.

    The sidecar's environment carries the language server's address and its CSRF token, which agentapi reads for
    itself. The relay's code may ask whether the address is there (outside a sidecar agentapi cannot send), but it
    reads no value Antigravity put there, names no token, never opens daemon\\hub_*.json and calls no private RPC.
    """
    SOURCES = (ROOT / "src" / "antigravity_auto_resume" / "antigravity" / "relay.py", SIDECAR / "run_relay.py",
               PLUGIN / "scripts" / "on_stop.py")
    # The product's own folders: the only environment values the relay and its hook read.
    READABLE = {config.ENV_HOME, relay.ENV_RELAY_HOME, "ENV_HOME", "ENV_RELAY_HOME"}

    def test_no_token_file_or_private_call_is_named(self):
        for path in self.SOURCES:
            text = path.read_text(encoding="utf-8").lower()
            for word in ("csrf", "token", "hub_", "retrieveuserquotasummary", "x-codeium"):
                with self.subTest(path=path.name, word=word):
                    self.assertNotIn(word, text)

    def test_only_the_products_own_variables_are_read(self):
        import ast
        for path in self.SOURCES:
            tree = ast.parse(path.read_text(encoding="utf-8"))
            for node in ast.walk(tree):
                name = None
                if isinstance(node, ast.Subscript) and ast.unparse(node.value) == "os.environ":
                    name = ast.unparse(node.slice)
                elif (isinstance(node, ast.Call) and ast.unparse(node.func) in ("os.environ.get", "os.getenv")
                      and node.args):
                    name = ast.unparse(node.args[0])
                if name is None:
                    continue
                with self.subTest(path=path.name, name=name):
                    self.assertIn(name.split(".")[-1].strip("'\""), self.READABLE)

    def test_the_server_address_is_only_asked_for_by_presence(self):
        import ast
        tree = ast.parse((SIDECAR / "run_relay.py").read_text(encoding="utf-8"))
        uses = [node for node in ast.walk(tree)
                if isinstance(node, ast.Constant) and node.value == "ANTIGRAVITY_LS_ADDRESS"]
        self.assertEqual(len(uses), 1)
        compares = [node for node in ast.walk(tree) if isinstance(node, ast.Compare)
                    and any(isinstance(c, ast.Constant) and c.value == "ANTIGRAVITY_LS_ADDRESS"
                            for c in [node.left, *node.comparators])]
        self.assertEqual(len(compares), 1)
        self.assertTrue(all(isinstance(op, (ast.In, ast.NotIn)) for op in compares[0].ops))
