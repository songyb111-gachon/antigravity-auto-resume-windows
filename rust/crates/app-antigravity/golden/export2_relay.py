"""Golden cases of the relay protocol. See export2.py."""
import contextlib
import importlib.util
import json
import random
import subprocess
from pathlib import Path, PurePosixPath
from types import SimpleNamespace
from unittest import mock

import antigravity_auto_resume
from antigravity_auto_resume import edition, store
from antigravity_auto_resume.antigravity import paths, relay, source, transport
from antigravity_auto_resume.domain import ids, public
from antigravity_auto_resume_advanced.engine import cli_sessions

from compact import OUT, save
REFERENCE = Path(antigravity_auto_resume.__file__).resolve().parents[2]
_spec = importlib.util.spec_from_file_location(
    "run_relay", REFERENCE / "antigravity-plugin" / "sidecars" / "relay" / "run_relay.py")
run_relay = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(run_relay)

UUID = "12345678-1234-4234-8234-123456789abc"
RID = "0123456789abcdef" * 2
HOME, OTHER = "a1" * 32, "b2" * 32
KEY = "c3" * 32
MARK = ids.short_marker(KEY)
PID, STARTED, NOW = 4242, 900.25, 1000.5


def parsed(text):
    try:
        row = json.loads(text)
    except (ValueError, RecursionError):
        return {}
    return row if isinstance(row, dict) else {}


def good_request():
    return {"format": relay.REQUEST_FORMAT, "request_id": RID, "conversation_id": UUID,
            "text": "Go on, please.\n\n" + MARK, "relay_identity": [PID, STARTED], "target_home_key": HOME,
            "created_at": NOW - 2, "expires_at": NOW + 28}


def mutate(rng, row, choices, count):
    row = dict(row)
    for _ in range(count):
        name = rng.choice(list(choices))
        value = rng.choice(choices[name])
        if value is ...:
            row.pop(name, None)
        else:
            row[name] = value
    return row


REQUEST_CHOICES = {
    "format": [..., "x", relay.REQUEST_FORMAT[:-1] + "1", 2, None],
    "request_id": [..., "f" * 32, RID.upper(), 7],
    "conversation_id": [..., UUID.upper(), UUID[:-1], "", None, 3, UUID + "\n", "{" + UUID + "}"],
    "text": [..., "", " \t\n", "\x1c\x1d\x1e\x1f", "\u2003\u3000", "-x", " -x", "a\0b", None, 5, "x" * 4096, "x" * 4097,
             "\U0001f600" * 4096, "\U0001f600" * 4097, "\u200b", "\ufeff", "no marker", MARK + " and " + MARK,
             MARK + ids.short_marker(OTHER), "\x85", "\x00"],
    "relay_identity": [..., [PID, STARTED + 1], [PID + 1, STARTED], [PID], [PID, STARTED, 1], [0, STARTED], [True, STARTED],
                       [str(PID), STARTED], [PID, 0], [PID, None], [float(PID), STARTED], "x", {}, [PID, True]],
    "target_home_key": [..., OTHER, HOME.upper(), HOME[:-1], "", None, 4],
    "created_at": [..., NOW, NOW + .01, NOW + 5, 0, -1, True, "1", None, NOW - 30, NOW - 29.75, NOW - 60, 999, 1000, 1001,
                   1e400, 10 ** 400],
    "expires_at": [..., NOW, NOW - .01, NOW + 28.5, NOW - 2, NOW - 3, True, 1e400, "x", 1001, 1000, NOW + 0.001],
    "record_claim": [None, {}, {"record_id": KEY, "claimed_at": NOW - 5}, {"record_id": KEY, "claimed_at": NOW - 1},
                     {"record_id": KEY, "claimed_at": NOW - 2}, {"record_id": KEY[:-1], "claimed_at": NOW - 5},
                     {"record_id": KEY, "claimed_at": True}, {"record_id": KEY, "claimed_at": 990},
                     {"record_id": KEY, "claimed_at": NOW - 5, "x": 1}, {"record_id": KEY}, [], "x", 0, False,
                     {"record_id": KEY, "claimed_at": -1}],
}


def request_cases():
    rng = random.Random(4401)
    cases = []
    inputs = [good_request()]
    for name, values in REQUEST_CHOICES.items():
        for value in values:
            row = good_request()
            if value is ...:
                row.pop(name)
            else:
                row[name] = value
            inputs.append(row)
    inputs += [mutate(rng, good_request(), REQUEST_CHOICES, rng.choice((0, 0, 1, 1, 2, 3))) for _ in range(900)]
    own = SimpleNamespace(protocol=relay, root=PurePosixPath("/none/relay"), started=STARTED)
    for i, row in enumerate(inputs):
        text = json.dumps(row)
        if i % 53 == 52:
            text = rng.choice(["", "[]", "null", text[:-1], "[" * 90000, '"x"', text + "x"])
        request_id = rng.choice([RID] * 12 + ["f" * 32, RID.upper(), "x"])
        now = rng.choice([NOW] * 8 + [NOW + 28, NOW + 27.999, NOW - 2, NOW - 2.001, NOW + 100])
        run = [PID, STARTED]
        before = rng.choice([run] * 14 + [None, [PID, STARTED + 1], [PID + 1, STARTED]])
        after = before if rng.randrange(12) else rng.choice([None, [PID, STARTED + 1]])
        desktop = rng.choice([HOME] * 14 + [OTHER, None])
        idle = rng.choice([True] * 12 + [False, None])
        states = iter([before, after])

        def home_key(_home):
            if desktop is None:
                raise ValueError
            return desktop

        def is_idle(_home, _conversation):
            if idle is None:
                raise OSError
            return idle

        with (mock.patch("time.time", lambda: now), mock.patch("os.getpid", lambda: PID),
              mock.patch.object(relay, "relay_status", lambda **_: ("", (lambda v: None if v is None else tuple(v))(next(states)))),
              mock.patch.object(relay.paths, "default_home", lambda: None),
              mock.patch.object(relay, "_home_key", home_key), mock.patch.object(relay, "conversation_is_idle", is_idle)):
            problem = run_relay.Relay._request_problem(own, parsed(text), request_id)
        cases.append(dict(raw=text if len(text) < 60000 else None, deep=len(text) if len(text) >= 60000 else 0,
                          id=request_id, now=now, before=before, after=after, home=desktop, idle=idle, expected=problem))
    save("relay_request", cases)


BEAT_CHOICES = {
    "format": [..., "x", None], "pid": [..., 0, -1, True, 1.0, "1", None],
    "started_at": [..., 0, True, NOW, NOW + 1, 10, 1e400, None], "takes": [..., [], ["record_claim"], ["x", "record_claim"], "record_claim",
                                                                           None, [1], {"record_claim": 1}],
    "last_beat_at": [..., NOW, NOW + .1, NOW - 8, NOW - 8.001, NOW - 1, 1000, True, None, 5],
    "version": [..., "1.2.3", "v1.2.3-beta.1", "Version 0.9.1 (build)", "none", "", None, 3, "9" * 40, "x" * 260 + " 1.2",
                "a.1", "a..b 2x", "\uff11.2", "C:/somewhere/1.0", "-1.2", "ab-1.2 3.4", "1" * 32],
}


def beat_cases():
    rng = random.Random(4402)
    good = {"format": relay.BEAT_FORMAT, "pid": PID, "started_at": STARTED, "last_beat_at": NOW - 1, "version": "0.1.2",
            "takes": ["record_claim"]}
    inputs = [good]
    for name, values in BEAT_CHOICES.items():
        for value in values:
            row = dict(good)
            row.pop(name) if value is ... else row.update({name: value})
            inputs.append(row)
    inputs += [mutate(rng, good, BEAT_CHOICES, rng.choice((0, 1, 1, 2, 2))) for _ in range(500)]
    cases = []
    for row in inputs:
        there = rng.choice(["read"] * 20 + ["missing", "unreadable"])

        def lstat():
            if there == "missing":
                raise FileNotFoundError
            if there == "unreadable":
                raise PermissionError

        class Folder:
            def __truediv__(self, _name):
                return SimpleNamespace(lstat=lstat)

        text = json.dumps(row)
        with (mock.patch("time.time", lambda: NOW), mock.patch.object(relay, "relay_directory", lambda *_a, **_k: Folder()),
              mock.patch.object(relay, "relay_root", lambda *_a: None), mock.patch.object(relay, "read_json", lambda _p: parsed(text))):
            state, identity = relay.relay_status()
            takes = relay.relay_takes("record_claim")
        cases.append(dict(file=there, raw=text, now=NOW, state=state, identity=identity, takes=takes,
                          version=public.version_word(row.get("version"))))
    save("relay_beat", cases)


def outcome_cases():
    rng = random.Random(4403)
    words = sorted(relay._PRELAUNCH_REFUSALS)
    texts = ["sent", "timeout", "unanswered", "expired", "withdrawn", "sent ", "Sent", "", "failed", "failed:", "failed:-",
             "failed:0", "failed:1", "failed:-1", "failed:+1", "failed:--1", "failed:3221225794", "failed:1\n", "failed:007",
             "failed:\u0661", "failed:1.0", "failed:" + "9" * 30, "refused:", "refused:x", "refused:consent ", "REFUSED:consent"]
    texts += ["refused:" + word for word in words] + words
    alphabet = "sentfaildrou:-0123456789 "
    texts += ["".join(rng.choice(alphabet) for _ in range(rng.randrange(14))) for _ in range(200)]
    texts += ["failed:%d" % rng.randrange(-2**33, 2**33) for _ in range(300)]
    cases = []
    backend = transport.AntigravityBackend.__new__(transport.AntigravityBackend)
    backend.product_home = backend.home = None
    backend.loaded = lambda *_: "loaded"
    for text in texts:
        with mock.patch.object(relay, "request_send", lambda *_a, **_k: text):
            answer = backend.send(UUID, "Go on. " + MARK, app_identity=(PID, STARTED))
        cases.append(dict(text=text, receipt=relay._receipt_outcome(text), outcome=answer["outcome"], code=answer.get("error_code")))
    save("relay_outcome", cases)


def name_cases():
    rng = random.Random(4404)
    cases = []
    fake = SimpleNamespace(claims=PurePosixPath("claims"))
    for i in range(600):
        key = "".join(rng.choice("0123456789abcdef") for _ in range(64))
        at = float(rng.choice([rng.uniform(1e9, 2e9), rng.randrange(10**9, 2 * 10**9), round(rng.uniform(1e9, 4e9), rng.randrange(8)),
                               rng.uniform(1, 1e4), 1.5]))
        folder = "c:\\users\\sample %d\\%s" % (i, rng.choice(["home", "\ud55c\uae00", "caf\u00e9", ""]))
        with mock.patch("os.path.normcase", lambda p: p), mock.patch("os.path.realpath", lambda p: p):
            homes = [relay._home_key(SimpleNamespace(resolve=lambda: folder)), paths.record_home_key(folder), cli_sessions.home_key(folder)]
        cases.append(dict(key=key, at=at, attempt=run_relay.Relay._attempt_path(fake, key, at).name, folder=folder, homes=homes,
                          marker=ids.short_marker(key)))
    save("relay_name", cases)
    # The attempt file alone, for every way Python spells a float. A file of this name is what an older version leaves.
    moments = [0.0, 1.0, 1700000000.0, 1700000000.5, 1700000000.25, 1712345678.1234567, 1712345678.123457, 0.1, 0.30000000000000004,
               1.2345678901234567, 9007199254740991.0, 9007199254740992.0, 9007199254740993.0, 1234567890123456.7, 9999999999999998.0,
               1e15, 1e16, 1e17, 1.5e16, 12345678901234567.0, 1.2345678901234567e+20, 1e21, 1e22, 1e100, 1.7976931348623157e308,
               0.0001, 0.00012345, 0.00009999, 1e-5, 1.5e-05, 1e-7, 1.2345e-10, 1e-100, 5e-324, 2.2250738585072014e-308,
               -0.0, -1.5, -1e16, -1e-5, 100000.0, 1e5, 123456789.0]
    for _ in range(500):
        moments.append(rng.choice([rng.uniform(1.6e9, 1.9e9), rng.uniform(0, 1), rng.uniform(1, 10) * 10.0 ** rng.randrange(-300, 300),
                                   float(rng.randrange(10 ** 18)), round(rng.uniform(1.6e9, 1.9e9), 6)]))
    cases = []
    for i, at in enumerate(moments):
        key = [KEY, "legacy_key-1", "A" * 128][0 if i % 5 else i // 5 % 3]
        cases.append(dict(key=key, at=at, spelled=repr(at), file=run_relay.Relay._attempt_path(fake, key, at).name))
    save("relay_attempt", cases)


ANSWER_CHOICES = {
    "format": [..., "x"], "request_id": [..., "f" * 32], "outcome": ["timeout", "failed:3", "withdrawn", "expired", "refused:consent", "x", ..., 4],
    "finished_at": [..., NOW - .001, NOW, NOW + 60, True, None], "relay_identity": [..., [PID, STARTED + 1], [PID + 1, STARTED], [PID], None],
    "target_home_key": [..., OTHER, None],
}


def send_cases():
    """relay.request_send whole, with its files, its clock and its answer given here."""
    rng = random.Random(4405)
    cases = []
    for index in range(902):
        text = rng.choice(["Go on. " + MARK] * 40 + [t for t in REQUEST_CHOICES["text"][1:] if not isinstance(t, str) or len(t) < 4096]
                          + ["-" + MARK, "a\0" + MARK, MARK + "x" * 4096])
        conversation = rng.choice([UUID] * 80 + REQUEST_CHOICES["conversation_id"][1:])
        identity = rng.choice([[PID, STARTED]] * 80 + REQUEST_CHOICES["relay_identity"][1:])
        permitted = rng.choice([True] * 8 + [False, None, 1])
        fault = rng.choice([None] * 12 + ["guard", "write", "leave"])
        timeout = rng.choice([50, 50, 20, 0, 5.5])
        claim = rng.choice([None, None, None, {"record_id": KEY, "claimed_at": NOW - 3}])
        good = {"format": relay.RESULT_FORMAT, "request_id": RID, "outcome": "sent", "finished_at": NOW + 1,
                "relay_identity": [PID, STARTED], "target_home_key": HOME}
        answer = rng.choice([None, 1, 1, 1])
        answer = None if answer is None else mutate(rng, good, ANSWER_CHOICES, rng.choice((0, 0, 1, 1, 2)))
        removed = rng.randrange(3) > 0
        model = None
        if index >= 900:
            model = "claude-sample" if index == 900 else "-bad"
            conversation, identity, text = UUID, [PID, STARTED], "Go on. " + MARK
            permitted, fault, timeout, claim, answer = True, None, 50, None, good
        written, clock = [], [0.0]

        @contextlib.contextmanager
        def guard():
            if fault == "guard":
                raise OSError
            yield permitted
            if fault == "leave":
                raise OSError

        def write(_path, row):
            if fault == "write":
                raise OSError
            written.append(json.loads(json.dumps(row)))

        class Entry:
            def __truediv__(self, name):
                return Entry() if name in ("requests", "results") else Entry()

            def unlink(self):
                if not removed:
                    raise OSError

        def tick():
            clock[0] += 7
            return clock[0]

        with (mock.patch("time.time", lambda: NOW), mock.patch("time.monotonic", tick), mock.patch("time.sleep", lambda _s: None),
              mock.patch.object(relay, "uuid4", lambda: SimpleNamespace(hex=RID)), mock.patch.object(relay, "_home_key", lambda _h: HOME),
              mock.patch.object(relay, "relay_root", lambda *_a: Entry()), mock.patch.object(relay, "relay_directory", lambda p, **_k: p),
              mock.patch.object(relay, "atomic_json", write), mock.patch.object(relay, "read_json", lambda _p: answer or {})):
            outcome = relay.request_send(conversation, text, timeout=timeout, launch_guard=guard(), app_identity=identity,
                                         target_home=1, record_claim=claim, model=model)
        cases.append(dict(**({"model": model} if model else {}), text=text, conversation=conversation, identity=identity, permitted="one" if type(permitted) is int else permitted,
                          fault=fault, timeout=timeout, claim=claim, answer=answer, removed=removed, now=NOW, outcome=outcome,
                          request=written[0] if written else None))
    save("relay_send", cases)


def worker_cases():
    """run_relay.Relay._send whole. The store, the source, the marker files and the child are stand-ins."""
    rng = random.Random(4406)
    cases = []
    for index in range(1202):
        odd = lambda good, *bad: good if rng.randrange(14) else rng.choice(bad)
        claim = rng.choice([None, {"record_id": KEY, "claimed_at": odd(NOW - 5, NOW - 2, 990)}])
        request = dict(good_request(), text=odd("Go on. " + MARK, "no marker", MARK + ids.short_marker(OTHER), "x " + ids.short_marker(OTHER)))
        if claim is not None:
            request["record_claim"] = claim
        rows = [dict(marker=odd(MARK, ids.short_marker(OTHER)), home_key=odd("d4" * 32, OTHER), state=odd("submitting", "waiting"),
                     legacy=odd(False, True), interruption_id=KEY, submitted_at=odd(NOW - 5, None, NOW - 1.9, NOW - 2))
                for _ in range(odd(1, 0, 2, 2))]
        facts = dict(command=odd(True, False), permitted=odd(True, False), unchanged=odd(True, False), same_stop=odd(True, False),
                     bound=odd(True, False), still_bound=odd(True, False), attempted=odd(False, True), marker=odd("made", "exists", "failed"),
                     stopping=odd(False, True), alive=odd(True, False), enabled=odd(True, False), launch=odd(True, False),
                     code=rng.choice([0, 0, 0, 1, -7, None]), guard_kept=odd(True, False), second=odd(None, "expired", "refused:relay_changed"))
        if index >= 1200:
            request = dict(good_request(), model="claude-sample" if index == 1200 else "-bad")
            rows = [dict(marker=MARK, home_key="d4" * 32, state="submitting", legacy=False,
                         interruption_id=KEY, submitted_at=NOW - 5)]
            facts.update(command=True, permitted=True, unchanged=True, same_stop=True, attempted=False,
                         marker="made", stopping=False, alive=True, enabled=True, launch=True,
                         code=0, guard_kept=True, second=None, reserved_model="claude-sample")
        started = []

        class Child:
            def wait(self, timeout=None):
                if facts["code"] is None and timeout is not None:
                    raise subprocess.TimeoutExpired("x", timeout)
                return facts["code"]

            def kill(self):
                pass

        def popen(arguments, **_kwargs):
            if not facts["launch"]:
                raise OSError
            started.append(arguments[1:])
            return Child()

        class FakeStore:
            def __init__(self, *_a, **_k):
                pass

            def __enter__(self):
                return self

            def __exit__(self, *_a):
                return False

            def claimed_on_thread(self, _thread):
                return rows

            def get(self, _key):
                fitting = [row for row in rows if row["marker"] in request["text"] and row["home_key"] == "d4" * 32
                           and row["state"] == "submitting" and not row["legacy"]]
                return fitting[0] if facts["unchanged"] else None

            @contextlib.contextmanager
            def submission_guard(self, _key):
                yield facts["permitted"]
                if not facts["guard_kept"]:
                    raise OSError

            @contextlib.contextmanager
            def relay_record_guard(self, *_a):
                yield facts["permitted"]
                if not facts["guard_kept"]:
                    raise OSError

        looks = iter([{"b": 1} if facts["bound"] else None, {"b": 1} if facts["still_bound"] else {"b": 2}])

        class FakeSource:
            def __init__(self, *_a):
                pass

            def message_claim_binding(self, *_a):
                return next(looks)

            def failure_matches(self, _row):
                return facts["same_stop"]

        def touch(exist_ok):
            if facts["marker"] == "exists":
                raise FileExistsError
            if facts["marker"] == "failed":
                raise PermissionError

        protocol = SimpleNamespace(
            paths=SimpleNamespace(resolve_home=lambda: 1, record_home_key=lambda _h: "d4" * 32), _home_key=lambda _h: HOME,
            valid_model_id=relay.valid_model_id, config=SimpleNamespace(Paths=lambda _p: SimpleNamespace(state_dir=Truthy())), SEND_TIMEOUT=20)
        own = SimpleNamespace(protocol=protocol, root=SimpleNamespace(parent=None), command=("x",) if facts["command"] else (),
                              stop=SimpleNamespace(is_set=lambda: facts["stopping"]), app_alive=lambda: facts["alive"],
                              _plugin_enabled=lambda: facts["enabled"], _request_problem=lambda *_a: facts["second"],
                              _attempt_path=lambda *_a: SimpleNamespace(is_file=lambda: facts["attempted"], touch=touch))
        own._attempt = lambda key, at: run_relay.Relay._attempt(own, key, at)
        own._permit = lambda row: run_relay.Relay._permit(own, row)
        with (mock.patch.object(store, "Store", FakeStore), mock.patch.object(source, "AntigravitySource", FakeSource),
              mock.patch.object(edition, "load", lambda *_a: None), mock.patch.object(run_relay.subprocess, "Popen", popen)):
            outcome = run_relay.Relay._send(own, request)
        cases.append(dict(request=json.dumps(request), id=RID, now=NOW, rows=rows, facts=facts, outcome=outcome, started=started))
    save("relay_worker", cases)


class Truthy:
    """A state folder in which the store's file is there."""
    def __truediv__(self, _name):
        return SimpleNamespace(is_file=lambda: True)


def plugin_cases():
    cases = []
    name = "antigravity-auto-resume"
    documents = ["", "{}", "[]", "null", "x", '{"plugins":{}}', '{"plugins":[]}', '{"plugins":null}', '{"a":1}',
                 '{"plugins":{"other":{"enabled":false}}}']
    for value in ("{}", "null", "[]", '{"enabled":true}', '{"enabled":false}', '{"enabled":1}', '{"enabled":null}', '{"enabled":"true"}', '{"x":1}'):
        documents.append('{"plugins":{"%s":%s}}' % (name, value))
    entry = SimpleNamespace(resolve=lambda strict: 1)
    root = SimpleNamespace(parent=type("P", (), {"__truediv__": lambda self, _n: entry})())
    for text in documents:
        protocol = SimpleNamespace(paths=SimpleNamespace(plugins_root=lambda: root, assert_safe_read_path=lambda p: p),
                                   read_json=lambda _p: parsed(text))
        cases.append(dict(raw=text, enabled=run_relay.Relay._plugin_enabled(SimpleNamespace(protocol=protocol))))
    save("relay_plugin", cases)


def seen_cases():
    """relay.RelaySeen over a run of looks, with what it keeps caught here."""
    rng = random.Random(4407)
    versions = [None, "0.1.0", "0.1.1", "0.2.0-beta.1", "v3", "none"]
    cases = []
    for _ in range(700):
        kept = rng.choice([None, 1, 1, 1])
        if kept is not None:
            kept = {"format": rng.choice([relay.RELAY_SEEN_FORMAT] * 9 + ["x"]), "code_version": rng.choice(versions),
                    "last_seen_version": rng.choice(versions), "updated_from": rng.choice(versions),
                    "unseen_after_update": rng.choice([True, False, 1, None])}
        text = None if kept is None else json.dumps(kept)
        version = rng.choice(versions)
        written = []
        looks = [(rng.random() < .3, rng.random() < .7) for _ in range(rng.randrange(1, 5))]
        stream = mock.mock_open(read_data=(text or "").encode())
        target = SimpleNamespace(is_file=lambda: text is not None, open=stream)
        with (mock.patch.object(relay, "Path", lambda _p: target), mock.patch.object(relay.config, "is_link", lambda _p: False),
              mock.patch.object(relay, "write_json_atomic", lambda _p, row, _n: written.append(dict(row)))):
            seen = relay.RelaySeen("x", version)
            start = [seen.seen_current, seen.updated_from]
            answers = []
            for on, is_open in looks:
                before = len(written)
                said = seen.look(on, is_open)
                answers.append([said, written[-1] if len(written) > before else None])
        cases.append(dict(kept=text, version=version, start=start, looks=looks, answers=answers))
    save("relay_seen", cases)


def run():
    request_cases()
    beat_cases()
    outcome_cases()
    name_cases()
    send_cases()
    worker_cases()
    plugin_cases()
    seen_cases()
