"""Golden cases of `agy`'s conversations and runs. See export2.py."""
import contextlib
import io
import json
import os
import random
import threading
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from antigravity_auto_resume.antigravity import history, source, transcript
from antigravity_auto_resume.domain import errors as domain_errors, pools
from antigravity_auto_resume_advanced.engine import cli_backend, cli_process, cli_sessions
from antigravity_auto_resume_advanced.vocabulary import RunEnd
from export2_relay import KEY, MARK, OTHER, UUID, save

MODELS = ["gemini-sample-1", "claude-sample", "sample_other"]
FOLDER = "C:\\Work\\Sample Project"


def version_cases():
    rng = random.Random(5501)
    raws = ["1.6.1", "agy 1.6.1", "agy version 1.6.1\n", "agy  version 1.6.1", "agy version  1.7.0", "agy1.6.1", "v1.6.1", "agy v1.6.2",
            "1.6", "1.6.1.2", "1.6.1-beta", " \t\r\n1.6.1\x0b\x0c", "01.06.001", "", "agy", "agy version", "99999999999.1.1", "1.6.x",
            "agy version v2.0.0", "version 1.6.1", "agy\t1.6.1", "1.6.0", "1.5.99", "\u00a01.6.1", "-1.6.1", "1..6.1", "agy  1.6.1"]
    raws += [rng.choice(["", "agy ", "agy version ", "v", "agy v"]) + ".".join(str(rng.randrange(12)) for _ in range(rng.choice([3, 3, 3, 2, 4])))
             for _ in range(200)]
    cases = []
    for raw in raws:
        with mock.patch.object(cli_backend, "Child", lambda *_a, **_k: SimpleNamespace(version=lambda: raw.encode())):
            found = cli_backend.version_of("agy", ".")
        cases.append(dict(raw=raw, version=found, enough=found is not None and found >= cli_backend.MIN_VERSION))
    save("cli_version", cases)


def workspace_cases():
    rng = random.Random(5502)
    items = ["file:///C:/Work/Sample%20Project", "file:///c%3A/Work/a", "file:///C:/", "file://host/share/a", "FILE:///D:/x/./y//z/",
             "C:\\Work\\a", "C:/Work/a", "C:relative", "work", "\\\\server\\share\\a", "//server/share/a", "\\\\?\\C:\\x", "", " ", "file:///",
             "file://", "file:///C:/a?b=c", "file:///C:/a#b", "file:///C:/%ED%95%9C%EA%B8%80", "file:///C:/\ud55c%20\uae00", "file:///C:/%FF%20x",
             "file:///C:/a%2", "file:///C:/a%zz", "file:///C:/a,b", "C:\\a,C:\\b", "C:\\a\nC:\\b", "https://example.invalid/x", "file:////server/share",
             "file:///C:/a/../b", "\\rooted", "/rooted", "file:///C|/x", "file:///C:/a\tb", "file:/C:/x", " C:\\Work\\a ", "file:///C:/a;b", "z:/",
             "file:///C:/x%00y", "C:\\a\\.\\b\\", ".", "file:///home/x"]
    raws = [None, 3, [], [None], ["C:\\a", "C:\\b"], [3, "C:\\a"], "[", "[]", '["C:\\\\a"]', ' ["file:///C:/a"]', '["C:/a","C:/b"]', "[1]", {"a": 1}]
    raws += items + [[item] for item in items] + [json.dumps([item]) for item in items]
    for _ in range(300):
        picked = [rng.choice(items) for _ in range(rng.choice([1, 1, 2, 3]))]
        raws.append(rng.choice([picked, json.dumps(picked), ",".join(picked), "\n".join(picked), "\r\n\u2028".join(picked)]))
    cases = []
    for raw in raws:
        row = {"workspace_uris": raw}
        try:
            first = source._first_workspace_path(raw)
        except ValueError:
            first = "!"
        with (mock.patch.object(cli_backend.config, "is_link", lambda _p: False), mock.patch.object(Path, "is_dir", lambda _p: True),
              mock.patch.object(Path, "resolve", lambda p, strict=False: p)):
            try:
                found = cli_backend.workspace(row)
            except ValueError:
                found = None
        labels = None if first == "!" else source.AntigravitySource._labels(dict(row, title=None))["project"]
        cases.append(dict(raw=raw, first=first, project=labels, folder=None if found is None else str(found)))
    save("cli_workspace", cases)


class Backend(cli_backend.CliBackend):
    def __init__(self, facts):
        self.facts = facts
        self._run = object() if facts["live_run"] else None
        self._version_value = None
        self._credit_verified = facts["credits"]
        self.home = None
        self.source = SimpleNamespace(collision=lambda _t: self._read("desktop_history"),
                                      _conversation_row=lambda _t: {} if self._read("listed") else None,
                                      failure_matches=lambda _c: self._read("same_stop"), latest=lambda _t: self.facts["found"])

    def _read(self, name):
        if self.facts[name] is None:
            raise OSError
        return self.facts[name]

    def app_identity(self):
        return ("agy", 1, 2) if self.facts["engine"] else None

    def holder(self, _thread):
        return self.facts["holder"]


def hold_cases():
    rng = random.Random(5503)
    cases = []
    for _ in range(1000):
        odd = lambda good, *bad: good if rng.randrange(12) else rng.choice(bad)
        model = odd(rng.choice(MODELS), None, "", "a b", "x" * 128, "x" * 129, "\ud55c", "claude-sample\n", 5)
        facts = dict(thread=odd(UUID, UUID.upper(), "x"), live_run=odd(False, True), engine=odd(True, False), desktop_history=odd(False, True, None),
                     listed=odd(True, False, None), holder=odd("none", "session", "unknown"), idle=odd(True, False, None), credits=odd(True, False),
                     same_stop=odd(True, False, None), latest=odd(7, 8, None), id=odd(KEY, OTHER),
                     found=odd(dict(category="usage_limit", conversation_model=model), None, dict(category="timeout", conversation_model=model)),
                     folder=odd(FOLDER, None))
        claim = dict(interruption_id=KEY, blocked_pool=odd(pools.pool_for_model(model), "gemini", "unknown"), ordinal=7)
        backend = Backend(facts)

        def is_idle(_home, _thread):
            if facts["idle"] is None:
                raise OSError
            return facts["idle"]

        with (mock.patch.object(cli_backend.history, "conversation_is_idle", is_idle),
              mock.patch.object(cli_backend.history, "read_latest_step", lambda *_a: None if facts["latest"] is None else {"idx": facts["latest"]}),
              mock.patch.object(cli_backend, "workspace", lambda _r: facts["folder"]), mock.patch.object(cli_backend, "home_key", lambda _h: "h"),
              mock.patch.object(cli_backend.errors, "identify", lambda *_a: facts["id"])):
            loaded = backend.loaded(facts["thread"], ("agy", 1, 2))
            try:
                bound = backend._bound_stop(facts["thread"], claim, ("agy", 1, 2))
            except OSError:
                bound = None
        cases.append(dict(facts=facts, claim=claim, loaded=loaded, bound=bound is not None))
    save("cli_hold", cases)


def quota_cases():
    rng = random.Random(5504)
    cases = []
    for _ in range(600):
        odd = lambda good, *bad: good if rng.randrange(5) else rng.choice(bad)
        pool = odd("gemini", "claude_gpt", "unknown")
        facts = dict(now=10000.0, age=odd(rng.uniform(0, 300), None, 0, 300, 300.5, -1.0), available=odd(True, False, None),
                     other=rng.choice([True, False, None]), safe=odd(True, False, None), stopped=odd(None, 9000.0, 9700.0, 9999.0, 10000.0, 10001.0), pool=pool)
        backend = Backend.__new__(Backend)
        backend.clock = lambda: facts["now"]
        reading = {"gemini": {"available": facts["available"]}, "claude_gpt": {"available": facts["other"]}}
        backend.live_quota = lambda _longest: (facts["age"], reading)
        backend.usage = lambda: {"stopped_at": {pool: facts["stopped"]}, "ai_credits_safe": facts["safe"]}
        cases.append(dict(facts=facts, allowed=backend._quota_now({"blocked_pool": pool})))
    save("cli_quota", cases)


INIT = {"event": "init", "conversation_id": UUID, "init": {"cwd": FOLDER, "model": MODELS[0], "permission_mode": "request-review"}}


def run_cases():
    """CliBackend.send whole: the store, the guards, the process and its pipes are stand-ins."""
    rng = random.Random(5505)
    cases = []
    folders = [FOLDER.lower(), FOLDER + "\\", FOLDER.replace("\\", "/"), "C:\\Work\\x\\..\\Sample Project", "C:\\Work\\.\\Sample Project", "D:\\Work\\Sample Project",
               "Work\\Sample Project", "", None, 4, FOLDER + " ", "c:/WORK//sample project", "\\\\server\\share\\x", "C:\\Work\\Sample Projec\u212a"]
    for index in range(1102):
        odd = lambda good, *bad: good if rng.randrange(14) else rng.choice(bad)
        event = json.loads(json.dumps(INIT))
        if rng.randrange(3) == 0:
            event["init"]["cwd"] = rng.choice(folders)
        event["init"]["model"] = odd(MODELS[0], MODELS[1], None)
        event["init"]["permission_mode"] = odd("request-review", "always-proceed", None)
        event["conversation_id"] = odd(UUID, UUID.replace("1", "2"), None)
        event["event"] = odd("init", "x")
        line = odd(json.dumps(event), "", "x", "[]", json.dumps(event) + "x", '{"event":"init"}', '{"event":"init","init":[]}') + "\n"
        facts = dict(credits=odd(True, False), claim=odd(True, False), thread=odd(UUID, "x"), home=odd("h", "other"),
                     text=odd("Go on. " + MARK, "none", MARK + MARK, "Go \"on\" \\ \n\t\x01\u007f \ud55c\uae00 \U0001f600 \u2028" + MARK, MARK.replace("c3", "d4")),
                     bound=[odd(True, False, None) for _ in range(3)], quota=[odd(True, False) for _ in range(3)], hours=odd(1, 0, 12, 13, 3, "2"),
                     start=odd(True, False, None), launch=odd(True, False, None), child=odd(True, False), written=odd(True, False), late=odd(None, 0, 2, 3))
        if index >= 1100:
            facts.update(credits=True, claim=True, thread=UUID, home="h", text="Go on. " + MARK,
                         bound=[True]*3, quota=[True]*3, hours=1, start=True, launch=True,
                         child=True, written=True, late=None, model=MODELS[1] if index == 1100 else "-bad")
            line = json.dumps(dict(INIT, init=dict(INIT["init"], model=MODELS[1]))) + "\n"
        moments, launched, lines, ends = [0], [], [], []

        def monotonic():
            # The deadline is asked for once, then at the start guard, and twice under the launch guard.
            asked = moments[0]
            moments[0] += 1
            return 0.0 if asked == 0 or facts["late"] is None or asked - 1 < facts["late"] else 1000.0

        class Backend2(cli_backend.CliBackend):
            def __init__(self):
                self.home = self.state = None
                self._bound, self._quota = iter(facts["bound"]), iter(facts["quota"])
                self.clock = lambda: 5.0
                self._run = None

            def credits_safe(self):
                return facts["credits"]

            def _bound_stop(self, *_a):
                found = next(self._bound)
                if found is None:
                    raise OSError
                return (MODELS[0], Path(FOLDER)) if found else None

            def _quota_now(self, _claim, *, pool=None):
                assert pool == ("claude_gpt" if facts.get("model") else None)
                return next(self._quota)

            def _settings(self):
                return "settings.json"

            def _launch(self, argv, cwd):
                if not facts["child"]:
                    raise OSError
                launched.append([*argv[1:], str(cwd)])
                return SimpleNamespace(stop=lambda: None)

            def _follow(self, *_a):
                pass

        class Stream:
            def __init__(self, _child):
                pass

            def wait_init(self, _deadline):
                got = []
                child = SimpleNamespace(stdout=io.BytesIO(line.encode()))
                cli_process.StreamRun._read(SimpleNamespace(child=child, init=SimpleNamespace(put=got.append)))
                return got[0]

            def submit(self, text, _deadline):
                sink = SimpleNamespace(write=lambda data: lines.append(data.decode()) or len(data), flush=lambda: None, close=lambda: None)
                cli_process.StreamRun.submit(SimpleNamespace(child=SimpleNamespace(stdin=sink), clock=lambda: 0.0, owner=None), text, 5.0)
                return facts["written"]

            stop = close_empty = lambda self: None

        backend = Backend2()
        backend.state = SimpleNamespace(options=lambda _c: {cli_backend.OptionKey.CEILING_HOURS: facts["hours"]}, run_started=lambda *_a, **_k: None,
                                        run_ended=lambda _k, end: ends.append(end.value))
        claim = dict(interruption_id=KEY, thread_id=UUID, home_key="h", marker=MARK) if facts["claim"] else None
        fake_time = SimpleNamespace(monotonic=monotonic, time=lambda: 5.0)
        with (mock.patch.object(cli_backend, "home_key", lambda _h: facts["home"]), mock.patch.object(cli_backend, "StreamRun", Stream),
              mock.patch.object(cli_backend, "time", fake_time)):
            answer = backend.send(facts["thread"], facts["text"], launch_guard=contextlib.nullcontext(facts["launch"]),
                                  start_guard=contextlib.nullcontext(facts["start"]), app_identity=("agy",), recovery_claim=claim, model=facts.get("model"))
        cases.append(dict(facts=facts, line=line, outcome=answer["outcome"], code=answer.get("error_code"), launched=launched, written=lines, ends=ends))
    save("cli_run", cases)


def folder_cases():
    """The folder comparison alone, over many letters."""
    rng = random.Random(5506)
    letters = "abAB\u00e9\u00c9\u0130\u0131\u212a\u017f\u1e9e\u00df\u03a3\u03c3\u03c2\u2126\u03c9\u03a9\u01c5\u01c4\u01c6\u0410\u0430\uac00\uff21\uff41\u0345\u0399\u1fbe\u10a0\u2d00\u13a0\uab70\U00010400\U00010428\u2160\u2170"
    cases = []
    for i in range(1500):
        word = "".join(rng.choice(letters) if i % 3 else chr(rng.choice([rng.randrange(0x20, 0x250), rng.randrange(0x370, 0x590), rng.randrange(0x1e00, 0x2000)]))
                       for _ in range(rng.randrange(1, 4)))
        word = word.translate({ord(c): None for c in '\\/:'})
        other = rng.choice([word, word.upper(), word.lower(), word.swapcase(), word[::-1]])
        said, wanted = "C:\\w\\" + rng.choice(["", ".\\", "x\\..\\", "..\\..\\w\\"]) + other, "c:\\W\\" + word
        same = os.path.normcase(os.path.normpath(said)) == os.path.normcase(wanted)
        cases.append(dict(said=said, wanted=wanted, same=same))
    # Every capital letter of the first planes with one small letter: Windows pairs fewer of them than Unicode does.
    for code in [*range(0x80, 0xd800), *range(0xe000, 0x20000)]:
        big = chr(code)
        if len(big.lower()) == 1 and big.lower() != big:
            cases.append(dict(said="C:\\" + big, wanted="C:\\" + big.lower(), same=os.path.normcase(big) == os.path.normcase(big.lower())))
    save("cli_folder", cases)


def store_cases():
    rng = random.Random(5507)
    cases = []
    parent = {"a": None, "b": "a", "c": "b", "d": "e", "e": "d", "f": "gone"}
    names = {key: UUID[:-1] + key for key in parent}
    for _ in range(500):
        locks = {key: rng.choice(["missing", "missing", "free", "held", "unsafe" if rng.randrange(4) == 0 else "free"]) for key in parent}
        by_id = {names[key]: {"conversation_id": names[key], "parent_conversation_id": names.get(up, up)} for key, up in parent.items()}
        kind = {names[key]: word for key, word in locks.items()}
        fake = SimpleNamespace(home=None)
        which = rng.choice(sorted(names))
        with (mock.patch.object(cli_sessions.paths, "presence_lock", lambda _h, c: SimpleNamespace(name=c, is_file=lambda: kind[c] != "missing")),
              mock.patch.object(cli_sessions, "safe_file", lambda _h, lock: kind[lock.name] != "unsafe"),
              mock.patch.object(cli_sessions.inventory, "resource_users", lambda lock: [1] if kind[lock.name] == "held" else [])):
            try:
                found = cli_sessions.CliSource._open(fake, by_id[names[which]], by_id)
            except PermissionError:
                found = None
        cases.append(dict(rows=[[names[key], names.get(up, up), locks[key]] for key, up in parent.items()], which=names[which], open=found))
    owners = []
    for _ in range(500):
        def side():
            rows = [dict(created_at_epoch=rng.choice([1.7e9 + rng.randrange(6), 1.7e9 + rng.randrange(6), None if rng.randrange(6) == 0 else 1.7e9]))
                    for _ in range(rng.randrange(3))]
            return dict(complete=rng.randrange(6) > 0, user_inputs=rows, turns=[*rows, *([dict(created_at_epoch=1.7e9 + rng.randrange(6))] if rng.randrange(2) else [])],
                        errors=[dict(created_at_epoch=1.7e9 + rng.randrange(6))] if rng.randrange(3) == 0 else [])
        there, here = side(), side()
        with mock.patch.object(cli_sessions.transcript, "read_transcript_full", lambda root, _c: there if root == "desktop" else here):
            went = cli_sessions.went_on_in_desktop("desktop", "cli", UUID)
        owners.append(dict(desktop=there, cli=here, went=went))
    listed = []
    for thread in (UUID, "x"):
        for store_there in (True, False):
            for row in (None, {"source": "CORTEX_TRAJECTORY_SOURCE_CLI"}, {"source": "x"}, {"source": None}):
                for cli_history in (True, False):
                    for cli_row in (True, False, None):
                        def rows(home, ownership=True):
                            if home == "cli" and cli_row is None:
                                raise OSError
                            if home == "cli":
                                return [dict(conversation_id=UUID, app_data_dir="antigravity-cli")] if cli_row else []
                            return [] if row is None else [dict(row, conversation_id=UUID)]
                        with (mock.patch.object(cli_sessions.paths, "resolve_home", lambda: "desktop"),
                              mock.patch.object(cli_sessions, "local_home", lambda _d: "cli" if store_there else None),
                              mock.patch.object(cli_sessions.history, "list_conversations", rows),
                              mock.patch.object(cli_sessions, "history_exists", lambda *_a: cli_history),
                              mock.patch.object(cli_sessions.paths, "summaries_db", lambda _h: Path("s")),
                              mock.patch.object(cli_sessions, "safe_file", lambda *_a: True)):
                            found = cli_sessions.cli_conversation(thread)
                        listed.append(dict(thread=thread, store=store_there, row=row, history=cli_history, cli_row=cli_row, cli=found))
    ends = []
    for _ in range(300):
        facts = dict(ours=rng.randrange(4) > 0, ended=rng.choice([None, "completed", "failed", "capped", "lost"]), stop=rng.randrange(3) == 0,
                     now=rng.choice([10.0, 20.0, 30.0]), ends_by=20.0)
        written = []
        run = SimpleNamespace(stop=lambda: None)
        backend = SimpleNamespace(clock=lambda: facts["now"], _run=run if facts["ours"] else None, _run_key="k", _ends_by=20.0,
                                  _end=RunEnd(facts["ended"]) if facts["ended"] else None,
                                  state=SimpleNamespace(runs=lambda: [dict(capability=cli_backend.CAPABILITY, interruption_id="k", stop_requested_at=1.0 if facts["stop"] else None)],
                                                        run_ended=lambda _k, end: written.append(end.value), prune_runs=lambda *_a, **_k: None))
        cli_backend.CliBackend.tend(backend)
        ends.append(dict(facts=facts, end=written[0] if written else None))
    save("cli_store", dict(open=cases, went=owners, listed=listed, tend=ends))


def run():
    version_cases()
    workspace_cases()
    hold_cases()
    quota_cases()
    run_cases()
    folder_cases()
    store_cases()
