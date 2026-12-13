"""The v0.6.20 probes (issue #50, plans/v0619-design/D-issue50.md): MIMG - an image beside the words in Codex's queue -
and MSTEER - turn/steer for the exact active turn. Each is driven here through a fake session alone: the fakes refuse a
method the measurement did not declare, as the real session does, and nothing opens a real Codex, writes to a real
conversation or sends anything. A record is written through evidence.build, so each observation is content-free or the
run fails.

What these hold, beyond the shape of every probe: MIMG's picture is a file in a scratch folder the run removes, and the
add is never repeated after an answer that did not come; MSTEER calls turn/steer once on every path that reaches it,
never again after an uncertain answer, and not at all unless the history says the turn it names is running.

    ANTIGRAVITY_AR_EDITION=advanced PYTHONPATH="src;advanced/src;tests" python -m unittest test_advanced_measure_v020
"""
from __future__ import annotations

import base64
import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import advancedcase  # noqa: E402,F401  (puts src, advanced/src and tests on the path)
from antigravity_auto_resume_advanced.codex.legacy.errors import AdapterError  # noqa: E402
from antigravity_auto_resume_advanced import images, measure, measured  # noqa: E402
from antigravity_auto_resume_advanced.codex import protocol, turns  # noqa: E402
from antigravity_auto_resume_advanced.vocabulary import Measurement, Verdict  # noqa: E402
from test_advanced_measure_stage4 import THREAD, TURN, VERSIONS, Backend, FakeSession, refused  # noqa: E402

MIMG, MSTEER, MOPEN, MSTEER2 = Measurement.MIMG, Measurement.MSTEER, Measurement.MOPEN, Measurement.MSTEER2
OTHER_TURN = "deadbeef-0000-7000-8000-00000000cafe"
MESSAGE_ID = "00000000-0000-7000-8000-0000000000ff"
PNG_MAGIC = b"\x89PNG\r\n\x1a\n"


def item_of(params):
    return {"id": "q", "clientUserMessageId": params["clientUserMessageId"], "input": params["input"]}


class Case(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: shutil.rmtree(self.dir, ignore_errors=True))
        for name, value in (("_MC1_QUEUE_SECONDS", 0.05), ("_MC1_START_SECONDS", 0.05), ("_M2B_POLL_SECONDS", 0.01),
                            ("_MSTEER_LOOK_SECONDS", 0.05), ("_MSTEER_POLL_SECONDS", 0.01)):
            patcher = patch.object(measure, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        self.sessions, self.looked_for = [], []

    def calls(self):
        return [(method, params) for session in self.sessions for method, params in session.calls]

    def methods(self):
        return [method for method, _params in self.calls()]

    def run_probe(self, measurement, replies, *, thread=THREAD, recorded=True, started="inProgress", backend=None):
        def factory(measured_one):
            self.sessions.append(FakeSession(measured_one, replies))
            return self.sessions[-1]

        def history(ctx, client_id):
            self.looked_for.append(client_id)
            return recorded
        with patch.object(measure, "_client_recorded", history), \
                patch.object(measure, "_latest_kinds", lambda ctx: (started, False, True)):
            summary = measure.run(measurement, session_factory=factory, backend=backend or Backend(self.dir),
                                  versions=VERSIONS, thread=thread, clock=lambda: 1_800_000_000.0, directory=self.dir)
        text = Path(summary["recorded"]).read_text(encoding="utf-8")
        for private in (THREAD, TURN, OTHER_TURN):
            self.assertNotIn(private, text)
        return json.loads(text)


class AllowListTests(Case):
    def test_each_probe_is_registered_with_exactly_the_methods_it_calls(self):
        """Fails with the probes reverted: the ids have no probe and no allow-list."""
        self.assertIs(measure.PROBES[MIMG], measure._mimg)
        self.assertIs(measure.PROBES[MSTEER], measure._msteer)
        self.assertEqual(protocol.methods_for(MIMG), {"initialize", "initialized", "thread/queue/add",
                                                      "thread/queue/list"})
        self.assertEqual(protocol.methods_for(MSTEER), {"initialize", "initialized", "turn/steer"})
        self.assertIn("turn/steer", protocol.ADVANCED_METHODS)

    def test_no_capability_may_call_what_only_these_two_declared(self):
        """turn/steer is a measurement's until a capability's own row is added with the capability."""
        for capability, methods in protocol.CAPABILITY_METHODS.items():
            with self.subTest(capability):
                self.assertNotIn("turn/steer", methods)

    def test_both_were_measured_on_0165(self):
        """2026-10-29, by the measurement session on codex-cli 0.165.0-alpha.1.2: MIMG passed (a local image file beside
        the words, shown as the person's own and run); MSTEER failed (turn/steer refused, -32600, from the product's own
        app-server session for the turn the Desktop was running). Made again on codex-cli 0.167.0-alpha.3.2 on 2026-11-08, with
        the same verdicts."""
        self.assertEqual(measured.MEASURED[MIMG], (Verdict.PASS, "codex-cli 0.167.0-alpha.3.2"))
        self.assertEqual(measured.MEASURED[MSTEER], (Verdict.FAIL, "codex-cli 0.167.0-alpha.3.2"))

    def test_the_ids_are_the_words_the_bridge_and_the_runbook_use(self):
        self.assertEqual((str(MIMG), str(MSTEER)), ("mimg", "msteer"))


class ImageTests(Case):
    def replies(self, *, add=None, taken=True):
        seen = self.seen = {"files": []}

        def queue_add(params):
            image = params["input"][1]
            path = image.get("path")
            if path is not None:
                seen["path"] = path
                seen["bytes"] = Path(path).read_bytes()
            seen["adds"] = seen.get("adds", []) + [params]
            return add(params) if add is not None else {"queuedSubmission": item_of(params)}

        def queue_list(params):
            return {"data": [] if taken else [{"id": "q", "clientUserMessageId": seen["adds"][-1]["clientUserMessageId"]}]}
        return {"thread/queue/add": queue_add, "thread/queue/list": queue_list}

    def test_without_a_conversation_it_opens_no_session(self):
        record = self.run_probe(MIMG, self.replies(), thread=None)
        self.assertEqual((record["verdict"], record["observed"]["add_calls"]), ("blocked", 0))
        self.assertEqual(self.sessions, [])

    def test_a_local_image_file_beside_the_words_is_queued_taken_and_found_by_its_client_id(self):
        record = self.run_probe(MIMG, self.replies())
        self.assertEqual(record["verdict"], "blocked", "the person who watched settles it")
        observed = record["observed"]
        self.assertEqual((observed["add_calls"], observed["local_image_accepted"], observed["queued_input_items"],
                          observed["queued_keeps_image"], observed["taken"], observed["turn_started"],
                          observed["client_id_on_user_item"]), (1, True, 1 + images.MOST_IMAGES, True, True, True, True))
        # v0.6.22: as many pictures as a message may hold, and the queued submission holding every one.
        self.assertEqual((observed["pictures_sent"], observed["queued_images"], observed["queued_keeps_all"]),
                         (images.MOST_IMAGES, images.MOST_IMAGES, True))
        self.assertNotIn("data_address_accepted", observed, "a second shape is tried only after a refusal")
        self.assertEqual(self.methods(), ["thread/queue/add", "thread/queue/list"])
        added = self.seen["adds"][0]
        self.assertEqual(added["threadId"], THREAD)
        self.assertEqual([part["type"] for part in added["input"]], ["text"] + ["localImage"] * images.MOST_IMAGES)
        self.assertEqual(self.looked_for, [added["clientUserMessageId"]])
        self.assertIn("picture", record["note"])

    def test_the_picture_is_a_real_png_that_exists_while_the_add_is_made_and_is_removed_after(self):
        self.run_probe(MIMG, self.replies())
        self.assertTrue(self.seen["bytes"].startswith(PNG_MAGIC))
        self.assertFalse(Path(self.seen["path"]).exists(), "the picture is removed when the run ends")
        self.assertFalse(Path(self.seen["path"]).parent.exists(), "and so is its scratch folder")

    def test_the_picture_is_one_half_transparent_red_pixel(self):
        """RGBA 255, 0, 0, 127 - not white, whatever the note once called it. Fails with the comment's picture changed."""
        import struct
        import zlib
        png = base64.b64decode(measure._MIMG_PNG_BASE64)
        self.assertTrue(png.startswith(PNG_MAGIC))
        chunks, at = {}, 8
        while at < len(png):
            size, kind = struct.unpack(">I4s", png[at:at + 8])
            chunks[kind] = png[at + 8:at + 8 + size]
            at += 12 + size
        width, height, depth, color = struct.unpack(">IIBB", chunks[b"IHDR"][:10])
        self.assertEqual((width, height, depth, color), (1, 1, 8, 6), "one RGBA pixel")
        scanline = zlib.decompress(chunks[b"IDAT"])
        self.assertEqual(list(scanline), [1, 255, 0, 0, 127], "filter Sub on a single pixel: red, half transparent")
        self.assertIn("red pixel", self.run_probe(MIMG, self.replies())["note"])

    def test_the_record_holds_neither_the_picture_nor_where_it_was(self):
        record = self.run_probe(MIMG, self.replies())
        text = json.dumps(record)
        self.assertNotIn(self.seen["path"], text)
        self.assertNotIn("car-mimg", text)
        self.assertNotIn(measure._MIMG_PNG_BASE64, text)

    def test_a_refused_local_file_is_followed_once_by_the_data_address_under_another_client_id(self):
        def add(params):
            if params["input"][1]["type"] == "localImage":
                return refused("thread/queue/add", -32602)
            return {"queuedSubmission": item_of(params)}
        record = self.run_probe(MIMG, self.replies(add=add))
        observed = record["observed"]
        self.assertEqual((observed["add_calls"], observed["local_image_accepted"], observed["local_image_refusal_code"],
                          observed["data_address_accepted"], observed["queued_keeps_image"]), (2, False, -32602, True,
                                                                                                True))
        adds = self.seen["adds"]
        self.assertEqual([call["input"][1]["type"] for call in adds], ["localImage", "image"])
        self.assertTrue(adds[1]["input"][1]["url"].startswith("data:image/png;base64,"))
        self.assertEqual(base64.b64decode(adds[1]["input"][1]["url"].split(",", 1)[1])[:8], PNG_MAGIC)
        self.assertNotEqual(adds[0]["clientUserMessageId"], adds[1]["clientUserMessageId"])
        self.assertEqual(self.looked_for, [adds[1]["clientUserMessageId"]])
        self.assertEqual(record["verdict"], "blocked")

    def test_both_shapes_refused_is_a_fail_with_the_codes_and_nothing_followed(self):
        record = self.run_probe(MIMG, self.replies(add=lambda params: refused("thread/queue/add", -32600)))
        self.assertEqual(record["verdict"], Verdict.FAIL)
        observed = record["observed"]
        self.assertEqual((observed["add_calls"], observed["local_image_accepted"], observed["data_address_accepted"],
                          observed["local_image_refusal_code"], observed["data_address_refusal_code"]),
                         (2, False, False, -32600, -32600))
        self.assertEqual(self.methods(), ["thread/queue/add", "thread/queue/add"], "no queue followed, no history")
        self.assertEqual(self.looked_for, [])
        self.assertIn("refused", record["note"])

    def test_an_answer_that_did_not_come_is_never_followed_by_a_second_add(self):
        """The message may be queued: adding it again could send it twice. Fails with the retry rule back."""
        record = self.run_probe(MIMG, self.replies(add=lambda params: AdapterError("protocol_timeout")))
        self.assertEqual(record["verdict"], "blocked")
        observed = record["observed"]
        self.assertEqual((observed["add_calls"], observed["add_answer_uncertain"], observed["local_image_accepted"]),
                         (1, True, False))
        self.assertEqual(self.methods(), ["thread/queue/add"])
        self.assertEqual(self.looked_for, [])
        self.assertFalse(Path(self.seen["path"]).parent.exists(), "the scratch folder goes on this path too")

    def test_an_item_the_app_never_takes_is_recorded_as_not_taken(self):
        record = self.run_probe(MIMG, self.replies(taken=False))
        observed = record["observed"]
        self.assertEqual((record["verdict"], observed["taken"], observed["turn_started"]), ("blocked", False, False))
        self.assertIn("remove it", record["note"])

    def test_a_submission_without_the_image_is_recorded_as_one(self):
        record = self.run_probe(MIMG, self.replies(add=lambda params: {"queuedSubmission": {
            "id": "q", "clientUserMessageId": params["clientUserMessageId"], "input": params["input"][:1]}}))
        observed = record["observed"]
        self.assertEqual((observed["queued_input_items"], observed["queued_keeps_image"]), (1, False))

    def test_a_method_it_did_not_declare_is_refused_by_the_session(self):
        def sneak(params):
            raise protocol.SessionRefused("method not permitted for this session")
        record = self.run_probe(MIMG, self.replies(add=sneak))
        self.assertEqual(record["verdict"], "blocked")
        self.assertTrue(record["note"].startswith("not reached"))


class RunningTurn:
    """A stand-in for the history's latest turn: only what MSTEER reads of it."""

    def __init__(self, turn_id, status):
        self.turn_id, self.status = turn_id, status


class Steer2Tests(Case):
    """MSTEER2: the same steer through the Desktop's IPC pipe (codex/ipc.steer_turn, the connection the forced stop uses),
    after MSTEER's refusal from our own session. The hand is a fake: no pipe is touched."""

    def run_ipc(self, word="steered", *, latest=(RunningTurn(TURN, "inProgress"),), held=True, thread=THREAD,
                recorded=True, wired=True, history_error=False):
        order = list(latest)
        self.hand_calls = calls = []

        def newest(self_, thread_id):
            if history_error:
                raise turns.TurnsUnavailable("the turn history cannot be read")
            return order.pop(0) if len(order) > 1 else order[0]

        def hand(thread_id, text, message):
            calls.append((thread_id, text, message))
            if isinstance(word, Exception):
                raise word
            return word

        def factory(measured_one):
            self.sessions.append(FakeSession(measured_one, {}))
            return self.sessions[-1]

        def history(ctx, client_id):
            self.looked_for.append(client_id)
            return recorded
        with patch.object(turns.Turns, "latest", newest), patch.object(measure, "_client_recorded", history), \
                patch.object(measure, "_look", lambda ctx, t: (held, 1 if held else 0)):
            summary = measure.run(MSTEER2, session_factory=factory, backend=Backend(self.dir), versions=VERSIONS,
                                  thread=thread, clock=lambda: 1_800_000_000.0, directory=self.dir,
                                  hands={"steer_ipc": hand} if wired else None)
        text = Path(summary["recorded"]).read_text(encoding="utf-8")
        for private in (THREAD, TURN, OTHER_TURN):
            self.assertNotIn(private, text)
        return json.loads(text)

    def test_it_is_registered_with_no_protocol_method_and_opens_no_session(self):
        self.assertIs(measure.PROBES[MSTEER2], measure._msteer2)
        self.assertEqual(protocol.MEASUREMENT_METHODS[MSTEER2], ())
        self.assertEqual(str(MSTEER2), "msteer2")
        # failed on 0.165.0-alpha.1.2 (the app never showed the line), passed on 0.167.0-alpha.3.2 (2026-11-08)
        self.assertEqual(measured.MEASURED[MSTEER2], (Verdict.PASS, "codex-cli 0.167.0-alpha.3.2"))
        self.run_ipc()
        self.assertEqual(self.sessions, [])

    def test_an_accepted_steer_is_called_once_with_the_sample_client_id_and_looked_for_in_the_history(self):
        record = self.run_ipc()
        self.assertEqual(record["verdict"], "blocked", "that it showed in the running turn is the person's to confirm")
        observed = record["observed"]
        self.assertEqual((observed["steer_calls"], observed["steer_accepted"], observed["answer_uncertain"],
                          observed["pipe_reached"], observed["owner_found"], observed["app_refused"],
                          observed["client_id_on_user_item"], observed["latest_turn_unchanged"],
                          observed["held_by_app"]), (1, True, False, True, True, False, True, True, True))
        self.assertEqual(self.hand_calls, [(THREAD, measure._MSTEER_TEXT, measure._SAMPLE_MSTEER2_CLIENT_ID)])
        self.assertEqual(self.looked_for[0], measure._SAMPLE_MSTEER2_CLIENT_ID)

    def test_a_refusal_or_a_version_mismatch_is_a_fail_and_the_hand_is_called_once(self):
        for word in ("refused", "version_mismatch"):
            with self.subTest(word):
                record = self.run_ipc(word)
                self.assertEqual(record["verdict"], Verdict.FAIL)
                self.assertEqual((record["observed"]["steer_calls"], record["observed"]["app_refused"],
                                  record["observed"]["steer_accepted"], record["observed"]["version_mismatch"]),
                                 (1, True, False, word == "version_mismatch"))
                self.assertEqual(len(self.hand_calls), 1)
                self.assertEqual(self.looked_for, [])

    def test_an_answer_that_did_not_come_is_uncertain_and_the_hand_is_never_called_again(self):
        """The line may be in the turn. Fails with the retry rule back."""
        for word in ("unconfirmed", "broken", None, RuntimeError("the hand raised")):
            with self.subTest(word=word):
                record = self.run_ipc(word)
                self.assertEqual(record["verdict"], "blocked")
                self.assertEqual((record["observed"]["steer_calls"], record["observed"]["answer_uncertain"],
                                  record["observed"]["steer_accepted"]), (1, True, False))
                self.assertEqual(len(self.hand_calls), 1, "called once, whatever came back")
                self.assertIn("not sent again", record["note"])
                self.assertEqual(self.looked_for, [], "no history is read for a line that may or may not be there")

    def test_no_app_or_no_owner_wrote_nothing_and_is_left_to_the_person(self):
        for word, owner in (("no_pipe", False), ("no_client", False), ("no_answer", True)):
            with self.subTest(word):
                record = self.run_ipc(word)
                self.assertEqual(record["verdict"], "blocked")
                observed = record["observed"]
                self.assertEqual((observed["steer_accepted"], observed["answer_uncertain"], observed["owner_found"]),
                                 (False, False, owner))
                self.assertEqual(observed["pipe_reached"], word != "no_pipe")
                self.assertNotIn("not sent again", record["note"])

    def test_unless_the_history_says_the_turn_runs_the_hand_is_never_called(self):
        for latest in ((RunningTurn(TURN, "completed"),), (None,)):
            with self.subTest(latest=latest):
                record = self.run_ipc(latest=latest)
                self.assertEqual((record["verdict"], record["observed"]["steer_calls"], self.hand_calls),
                                 ("blocked", 0, []))
        record = self.run_ipc(history_error=True)
        self.assertEqual((record["observed"]["history_read"], self.hand_calls), (False, []))
        record = self.run_ipc(thread=None)
        self.assertEqual((record["verdict"], record["observed"]["steer_calls"], self.hand_calls), ("blocked", 0, []))

    def test_an_unwired_hand_calls_nothing_and_says_so(self):
        record = self.run_ipc(wired=False)
        self.assertEqual((record["verdict"], record["observed"]["steer_calls"]), ("blocked", 0))
        self.assertIn("not wired", record["note"])

    def test_a_new_turn_after_the_steer_or_a_line_never_shown_is_recorded(self):
        record = self.run_ipc(latest=(RunningTurn(TURN, "inProgress"), RunningTurn(OTHER_TURN, "inProgress")),
                              recorded=False)
        self.assertEqual((record["observed"]["latest_turn_unchanged"], record["observed"]["client_id_on_user_item"]),
                         (False, False))

    def test_the_live_hand_is_the_channels_steer_and_answers_its_word(self):
        from antigravity_auto_resume_advanced.codex import ipc
        with patch.object(ipc, "steer_turn", lambda thread, text, message=None, **kw: ipc.Steer.STEERED):
            hands = measure.live_hands(backend=Backend(self.dir))
            self.assertEqual(hands["steer_ipc"](THREAD, "x", MESSAGE_ID), "steered")

    def test_the_record_is_content_free(self):
        for value in self.run_ipc()["observed"].values():
            self.assertTrue(isinstance(value, (bool, int)) or value is None, value)


class LookTests(Case):
    """Who holds a conversation: core's loaded check and Restart Manager, never thread/loaded/list on our own session
    (codex-cli 0.165, 2026-10-29: the Desktop held the conversation, its writer lock was taken, core's check showed one
    holder - and the list stayed empty, which made MOPEN fail on a conversation the Desktop had loaded)."""

    class Core:
        """Core's Backend as _look reads it: the paired app identity, and its loaded check's word."""
        def __init__(self, word, identity=("server",)):
            self.codex_home, self.word, self.identity, self.asked = Path("C:/scratch-codex-home"), word, identity, []

        def app_identity(self):
            return self.identity

        def loaded(self, thread, identity):
            self.asked.append((thread, identity))
            return self.word

    def look(self, backend, users):
        with patch("antigravity_auto_resume.windows.resource_users", lambda path, *more: users(path)):
            return measure._look(measure.Context(MOPEN, backend=backend, thread=THREAD), THREAD)

    def test_the_app_holding_the_lock_is_core_loaded_and_one_holder(self):
        core = self.Core("loaded")
        seen = []
        self.assertEqual(self.look(core, lambda path: seen.append(path) or [{"pid": 1, "created": 2}]), (True, 1))
        self.assertEqual(core.asked, [(THREAD, ("server",))], "core's own check, with the app paired")
        self.assertEqual(seen[0].name, THREAD + ".lock")
        self.assertEqual(seen[0].parent.name, "thread-writer-locks")

    def test_every_other_word_of_core_is_not_the_app(self):
        for word in ("notLoaded", "elsewhere", "unknown"):
            with self.subTest(word):
                self.assertEqual(self.look(self.Core(word), lambda path: []), (False, 0))

    def test_a_lock_held_by_some_other_process_counts_as_a_holder_not_as_the_app(self):
        self.assertEqual(self.look(self.Core("elsewhere"), lambda path: [{"pid": 7}]), (False, 1))

    def test_an_app_that_is_not_paired_is_not_asked_and_the_lock_is_still_read(self):
        core = self.Core("loaded", identity=None)
        self.assertEqual(self.look(core, lambda path: [{"pid": 7}]), (False, 1))
        self.assertEqual(core.asked, [])

    def test_a_lock_that_cannot_be_read_is_none_and_never_a_guess(self):
        def broken(path):
            raise OSError("x")
        self.assertEqual(self.look(self.Core("notLoaded"), broken), (False, None))
        self.assertEqual(measure._look(measure.Context(MOPEN, thread=THREAD), THREAD), (False, None),
                         "no backend, no Codex home")

    def test_no_probe_asks_our_own_session_for_the_conversations_the_app_holds(self):
        """Fails with a probe back on thread/loaded/list: the list never shows what the Desktop loads on 0.165."""
        import inspect
        for probe in (measure._mopen, measure._mqo, measure._mqp, measure._mqg, measure._msteer):
            with self.subTest(probe.__name__):
                self.assertNotIn("loaded/list", inspect.getsource(probe))
        for measurement in (Measurement.MOPEN, Measurement.MQO, Measurement.MQP, Measurement.MQG, MSTEER):
            with self.subTest(measurement):
                self.assertNotIn("thread/loaded/list", protocol.MEASUREMENT_METHODS[measurement])


class SteerTests(Case):
    def run_steer(self, *, steer=None, latest=(RunningTurn(TURN, "inProgress"),), held=True, thread=THREAD,
                  recorded=True, history_error=False):
        """MSTEER against a fake: the history's latest turn is each of `latest` in turn (the last again); turn/steer
        answers `steer`; the app holds the conversation or not."""
        order = list(latest)

        def newest(self_, thread_id):
            if history_error:
                raise turns.TurnsUnavailable("the turn history cannot be read")
            return order.pop(0) if len(order) > 1 else order[0]
        asked = self.asked = []

        def answer(params):
            asked.append(params)
            return steer(params) if steer is not None else {"turnId": params["expectedTurnId"]}
        replies = {"turn/steer": answer}
        with patch.object(turns.Turns, "latest", newest),                 patch.object(measure, "_look", lambda ctx, thread: (held, 1 if held else 0)):
            return self.run_probe(MSTEER, replies, thread=thread, recorded=recorded)

    def steers(self):
        return [params for method, params in self.calls() if method == "turn/steer"]

    def test_without_a_conversation_nothing_is_called(self):
        record = self.run_steer(thread=None)
        self.assertEqual((record["verdict"], record["observed"]["steer_calls"]), ("blocked", 0))
        self.assertEqual(self.sessions, [])

    def test_unless_the_history_says_the_turn_runs_nothing_is_called(self):
        for latest in ((RunningTurn(TURN, "completed"),), (None,)):
            with self.subTest(latest=latest):
                self.sessions.clear()
                record = self.run_steer(latest=latest)
                self.assertEqual((record["verdict"], record["observed"]["turn_in_progress"],
                                  record["observed"]["steer_calls"]), ("blocked", False, 0))
                self.assertEqual(self.sessions, [], "no session, so nothing could be sent")

    def test_an_unreadable_history_calls_nothing(self):
        record = self.run_steer(history_error=True)
        self.assertEqual((record["verdict"], record["observed"]["history_read"], record["observed"]["steer_calls"]),
                         ("blocked", False, 0))
        self.assertEqual(self.sessions, [])

    def test_an_accepted_steer_names_the_exact_active_turn_once_and_is_looked_for_in_the_history(self):
        record = self.run_steer()
        self.assertEqual(record["verdict"], "blocked", "that it showed in the turn is the person's to confirm")
        observed = record["observed"]
        self.assertEqual((observed["steer_calls"], observed["steer_accepted"], observed["answer_uncertain"],
                          observed["answer_names_same_turn"], observed["client_id_on_user_item"],
                          observed["latest_turn_unchanged"], observed["held_by_app"]),
                         (1, True, False, True, True, True, True))
        self.assertEqual(self.methods(), ["turn/steer"], "who holds it is core's check, never a list from our session")
        steer, = self.steers()
        self.assertEqual((steer["threadId"], steer["expectedTurnId"], steer["clientUserMessageId"]),
                         (THREAD, TURN, measure._SAMPLE_MSTEER_CLIENT_ID))
        self.assertEqual(steer["input"], [{"type": "text", "text": measure._MSTEER_TEXT}])
        self.assertEqual(self.looked_for[0], measure._SAMPLE_MSTEER_CLIENT_ID)

    def test_a_refusal_is_a_fail_with_its_code_and_the_call_is_made_once(self):
        record = self.run_steer(steer=lambda params: refused("turn/steer", -32600))
        self.assertEqual(record["verdict"], Verdict.FAIL)
        observed = record["observed"]
        self.assertEqual((observed["steer_calls"], observed["steer_accepted"], observed["answer_uncertain"],
                          observed["refusal_code"]), (1, False, False, -32600))
        self.assertEqual(len(self.steers()), 1)
        self.assertEqual(self.looked_for, [], "a refusal delivered nothing, so there is nothing to look for")

    def test_an_answer_that_did_not_come_is_uncertain_and_never_followed_by_a_second_call(self):
        """The line may be in the turn: calling again could put it there twice. Fails with the retry rule back."""
        for failure in (AdapterError("protocol_timeout"), AdapterError("protocol_unavailable")):
            with self.subTest(failure.args):
                self.sessions.clear()
                record = self.run_steer(steer=lambda params, failure=failure: failure)
                self.assertEqual(record["verdict"], "blocked")
                observed = record["observed"]
                self.assertEqual((observed["steer_calls"], observed["steer_accepted"], observed["answer_uncertain"]),
                                 (1, False, True))
                self.assertNotIn("refusal_code", observed)
                self.assertEqual(len(self.steers()), 1)
                self.assertIn("not sent again", record["note"])

    def test_an_answer_naming_another_turn_is_recorded_as_one(self):
        record = self.run_steer(steer=lambda params: {"turnId": OTHER_TURN})
        self.assertFalse(record["observed"]["answer_names_same_turn"])
        record = self.run_steer(steer=lambda params: {})
        self.assertFalse(record["observed"]["answer_names_same_turn"])

    def test_a_new_turn_after_the_steer_is_recorded_as_a_changed_latest_turn(self):
        record = self.run_steer(latest=(RunningTurn(TURN, "inProgress"), RunningTurn(OTHER_TURN, "inProgress")))
        self.assertFalse(record["observed"]["latest_turn_unchanged"])

    def test_a_line_the_history_never_shows_is_recorded_as_not_seen(self):
        record = self.run_steer(recorded=False)
        self.assertFalse(record["observed"]["client_id_on_user_item"])
        self.assertEqual(record["observed"]["steer_accepted"], True)

    def test_a_conversation_the_app_does_not_hold_is_recorded_not_stopped_on(self):
        """The call still is made once: the answer to it is what is measured."""
        record = self.run_steer(held=False)
        self.assertEqual((record["observed"]["held_by_app"], record["observed"]["holders"],
                          record["observed"]["steer_calls"]), (False, 0, 1))

    def test_the_record_is_content_free(self):
        record = self.run_steer()
        for value in record["observed"].values():
            self.assertTrue(isinstance(value, (bool, int)) or value is None, value)


class OpenLimitTests(unittest.TestCase):
    """MOPEN's limit and buckets (the owner's decision of 2026-10-29; codex-cli 0.165.0-alpha.1.2, this PC: the window came
    forward 7.1 s after the link and the app took the writer lock 13.4 s after it)."""

    def test_the_limit_is_thirty_seconds_and_the_poll_is_faster_than_a_read(self):
        self.assertEqual(measure._MOPEN_SECONDS, 30.0, "was 10 s in the verdict, 30 s in the wait: now one number, 30")
        self.assertTrue(0.2 <= measure._MOPEN_POLL_SECONDS <= 0.5)
        source = Path(measure.__file__).read_text(encoding="utf-8")
        self.assertIn("13.4 s", source[source.index("_MOPEN_SECONDS = 30.0") - 400:source.index("_MOPEN_SECONDS = 30.0")],
                      "the constant says what was measured")

    def test_a_load_is_a_rounded_bucket_up_to_the_limit(self):
        for seconds, bucket in ((None, "never"), (0.4, "under_2s"), (2.0, "s2_to_10"), (10.0, "s2_to_10"),
                                (13.4, "s10_to_20"), (20.0, "s10_to_20"), (20.1, "s20_to_30"), (30.0, "s20_to_30")):
            with self.subTest(seconds):
                self.assertEqual(measure._loaded_bucket(seconds), bucket)

    def test_the_buckets_are_closed_words_a_record_may_hold(self):
        from antigravity_auto_resume_advanced import evidence
        for bucket in ("never", "under_2s", "s2_to_10", "s10_to_20", "s20_to_30"):
            evidence.build(MOPEN, Verdict.FAIL, {"loaded_seconds": bucket}, product_version="0.6.20",
                           codex_version="codex-cli 0.165.0-alpha.1.2", windows_build="10.0.26300",
                           recorded_at="2026-10-29T00:00Z", note="x")


if __name__ == "__main__":
    unittest.main()
