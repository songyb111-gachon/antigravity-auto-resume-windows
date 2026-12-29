"""Golden cases of whether a route may be offered. See export2.py."""
import json
import random
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from antigravity_auto_resume.antigravity import history, relay, transport, usage
from antigravity_auto_resume.compat import desktopdata, probes, views
from antigravity_auto_resume.domain import pools
from antigravity_auto_resume.engine import impossible, livequota
from antigravity_auto_resume.runtime import app as runtime_app
from export2_relay import UUID, save


def compat_cases():
    rng = random.Random(7701)
    versions = ["2.38.0", "2.38.0.0", "2.38.0.1", "02.38.0", "2.38", "2.38.0.1.1", "2.38.0\n", " 2.38.0", "", None, 3, "99999.99999.99999", "100000.1.1", "0.0.0",
                "2.38.00", "2.38.0.01", "2.38.-1", "\uff12.38.0", "2.38.x", "v2.38.0", "2.38.0.99999", "2..0"]
    versions += [".".join(str(rng.choice([0, 1, 9, 10, 38, 99999, 100000])) for _ in range(rng.choice([2, 3, 3, 3, 4, 4, 5]))) for _ in range(500)]
    words = [w.value for w in desktopdata.CompatState]
    cases = []
    for version in versions:
        data = None if rng.randrange(5) == 0 else dict(default=rng.choice(words), versions={v: rng.choice(words) for v in ["2.38.0", version] if isinstance(v, str) and rng.randrange(3)})
        word = desktopdata.verdict_for(version, data)
        cases.append(dict(version=version, data=data, word=word, gate=desktopdata.GATE_WORDS[desktopdata.CompatState(word)].value))
    save("ready_compat", cases)


def engine_cases():
    cases = []
    for home in (True, False):
        for state in ("on", "off", "stale"):
            for identity in ((1, 2.0), None):
                for word in desktopdata.CompatState:
                    fake = SimpleNamespace(relay_status=lambda: (state, identity), desktop_home="h" if home else None,
                                           desktop_verdict=SimpleNamespace(gate_word=lambda: desktopdata.GATE_WORDS[word].value))
                    cases.append(dict(home=home, state=state, identity=identity is not None, word=word.value, gate=runtime_app.App.engine_state(fake)))
    save("ready_engine", cases)
    cases = []
    for state in ("on", "off", "stale"):
        for same in (True, False):
            for idle in (True, False):
                for after in (True, False):
                    for cli in (True, False):
                        fake = SimpleNamespace(extra_usage_sources=[SimpleNamespace(excludes_primary=lambda _t: cli)], product_home=None, home=None,
                                               app_identity=lambda: (1, 2.0) if after else (1, 3.0))
                        beat = (1, 2.0) if state == "on" else None
                        with mock.patch.object(transport.relay, "relay_status", lambda **_k: (state, beat)), mock.patch.object(transport, "conversation_is_idle", lambda *_a: idle):
                            word = transport.AntigravityBackend.loaded(fake, UUID, (1, 2.0) if same else (4, 2.0))
                        cases.append(dict(state=state, same=same, idle=idle, after=after, cli=cli, loaded=word))
    save("ready_loaded", cases)
    cases = [dict(state=state, source=source, word=views.relay_word(dict(relay=state, version_source=source)))
             for state in ("on", "off", "stale") for source in (None, probes.RUNNING, "installed")]
    save("ready_word", cases)


def plugin_cases():
    rng = random.Random(7702)
    cases = []
    good_plugin, bound = {"name": "antigravity-auto-resume"}, "C:\\Sample\\App"
    for _ in range(600):
        odd = lambda usual, *bad: usual if rng.randrange(8) else rng.choice(bad)
        folder = odd("there", "missing", "link", "fault")
        env = {"ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION": odd(rng.choice(["standard", "advanced"]), "x", None, "Standard"),
               "ANTIGRAVITY_AUTO_RESUME_RELAY_HOME": odd(bound, None, 5, "App", "\\\\server\\share\\App", "D:\\Other", "\\Sample\\App", "C:App", "")}
        files = {"plugin.json": odd(json.dumps(good_plugin), None, "{", "[]", '{"name":"x"}', "{}"),
                 "sidecar.json": odd(json.dumps({"env": env}), None, "x", "{}", '{"env":[]}', '{"env":{}}')}
        installed = rng.choice(["standard", "advanced"])
        same = odd(True, False, None)

        def read_json(path):
            try:
                row = json.loads(files[path.name] or "")
            except ValueError:
                return {}
            return row if isinstance(row, dict) else {}

        def stat(_path, **_k):
            if folder == "missing":
                raise FileNotFoundError
            if folder == "fault":
                raise OSError

        def samefile(candidate):
            if same is None:
                raise OSError
            return same and str(candidate) == bound
        with (mock.patch.object(relay.paths, "assert_safe_read_path", lambda p, **_k: p), mock.patch.object(relay.config, "is_link", lambda _p: folder == "link"),
              mock.patch.object(relay, "read_json", read_json), mock.patch.object(Path, "stat", stat)):
            found = relay.plugin_copy(Path("C:/none"), SimpleNamespace(samefile=samefile), installed)
        cases.append(dict(folder=folder, plugin=files["plugin.json"], sidecar=files["sidecar.json"], same=same, bound=bound, installed=installed,
                          state=found["state"], copy=found["copy"], matches=found["matches"]))
    save("ready_plugin", cases)


class Engine(livequota.LiveQuotaMixin):
    def __init__(self, facts, snapshot):
        self._model_choice = None
        self.facts, self.snapshot = facts, snapshot
        self.clock = lambda: facts["now"]
        self._usage_cache, self._lifted = None, {}
        self.backend = SimpleNamespace(requires_live_quota=facts["requires_live"], live_quota=lambda _longest: None if facts["live"] is None else
                                       (facts["live"]["age"], facts["live"]["pools"]))

    def usage(self):
        return self.snapshot


def bucket(rng):
    return dict(window=rng.choice(["5h", "weekly"]), remaining=rng.choice([0.0, 0.5, 1.0]), disabled=rng.randrange(8) == 0)


def quota_cases():
    """usage_for with nothing brought forward, over the entries `usage._combined` and `quota.parse_usage` make."""
    rng = random.Random(7703)
    now, cases = 1_760_000_000.0, []
    for _ in range(1500):
        odd = lambda usual, *bad: usual if rng.randrange(7) else rng.choice(bad)
        both = [dict(window="5h", remaining=0.5, disabled=False), dict(window="weekly", remaining=0.25, disabled=False)]

        def entry():
            word = rng.choice(["live_reading", "live_reading", "quota_stop_reset", "quota_stop_reset", "quota_stop_unknown", "agy_missing", "agy_timeout", "agy_reading_pending", "pool_absent"])
            available = {"live_reading": odd(True, False), "quota_stop_reset": odd(True, False)}.get(word, None)
            return dict(available=available, reset_at=None if available else now + 50, reason=word, buckets=both if word == "live_reading" and available else [])

        def reading():
            available = odd(True, False, None)
            return dict(available=available, reset_at=None, reason="live_reading" if available is not None else "pool_absent",
                        buckets=odd(both, [], both[:1], [bucket(rng), bucket(rng)]) if available else [])
        pool = odd("gemini", "claude_gpt", "unknown")
        detected = odd(now - rng.choice([5, 100, 1000]), None, now + 10)
        facts = dict(now=now, requires_live=rng.randrange(3) == 0, category=rng.choice(["usage_limit", "server_5xx"]), pool=pool, conversation_pool=odd(pool, "gemini", "unknown"),
                     detected_at=detected, completed_at=odd(now - rng.choice([10, 200, 3000]), None), stopped=odd(None, now - 5, now - 150, now - 5000),
                     entries={"gemini": entry(), "claude_gpt": entry()}, live=odd(dict(age=odd(rng.uniform(0, 300), None, 0.0, 300.0, 301.0), pools={"gemini": reading(), "claude_gpt": reading()}), None))
        row = dict(blocked_pool=pool, conversation_pool=facts["conversation_pool"], category=facts["category"], detected_at=detected, completed_at=facts["completed_at"])
        snapshot = dict(ai_credits_safe=True, pools=facts["entries"], stopped_at={pool: facts["stopped"]})
        found = Engine(facts, snapshot).usage_for(row)
        cases.append(dict(facts=facts, available=found.get("available"), reason=found.get("reason")))
    save("ready_quota", cases)


def run():
    compat_cases()
    engine_cases()
    plugin_cases()
    quota_cases()
