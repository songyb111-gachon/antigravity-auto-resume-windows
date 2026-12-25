"""Exercise the installed edition in a fresh interpreter with Codex tripwires."""
from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from contextlib import ExitStack
from unittest.mock import patch


PACKAGE = "antigravity_auto_resume_advanced"


def exercise(root, plant=False):
    home = Path(root)
    blocked = (home / "fake-codex", home / ".codex", home / "AppData" / "Local" / "OpenAI",
               home / "AppData" / "Roaming" / "OpenAI")
    os.environ.update(CODEX_HOME=str(blocked[0]), HOME=str(home), USERPROFILE=str(home),
                      LOCALAPPDATA=str(home / "AppData" / "Local"), APPDATA=str(home / "AppData" / "Roaming"))
    violations = []

    def path_check(value):
        if isinstance(value, (str, bytes, os.PathLike)):
            path = Path(os.fsdecode(value)).absolute()
            if any(path == folder or folder in path.parents for folder in blocked):
                violations.append("Codex path")
                raise AssertionError(violations[-1])

    def audit(event, arguments):
        if event == "import" and arguments[0].startswith(PACKAGE + ".codex"):
            violations.append("Codex import")
            raise AssertionError(violations[-1])
        if event in ("open", "os.listdir", "os.scandir", "sqlite3.connect"):
            path_check(arguments[0])
        if event == "subprocess.Popen":
            executable = str(arguments[0]).replace(chr(92), "/").split("/")[-1].lower()
            if executable in ("codex", "codex.exe", "codex.cmd", "codex.bat"):
                violations.append("Codex process")
            else:
                violations.append("unexpected process")
            raise AssertionError(violations[-1])
        if event in ("socket.connect", "winreg.SetValue"):
            violations.append(event)
            raise AssertionError(event)

    for name in ("stat", "lstat"):
        original = getattr(os, name)
        def checked(value, *args, original=original, **kwargs):
            path_check(value)
            return original(value, *args, **kwargs)
        setattr(os, name, checked)
    sys.addaudithook(audit)
    if plant:
        try:
            (blocked[0] / "config.toml").open(encoding="utf-8")
        except AssertionError:
            pass

    from antigravity_auto_resume import config
    from antigravity_auto_resume.domain import usage
    from antigravity_auto_resume.domain.plug import Alternative, Surface, DEFER
    buckets = dict(vars(usage))
    from antigravity_auto_resume_advanced import plug, policy, registry, runtime, pythoncheck, credentials, ledger
    from antigravity_auto_resume_advanced.control import courier as card, pythons
    from antigravity_auto_resume_advanced.courier import __main__ as courier, launch, keep, pythonorg
    from antigravity_auto_resume_advanced.win import job, stopflag
    from antigravity_auto_resume_advanced.hook.handler import Hands

    class Stop:
        def hold(self): pass
        def signalled(self): return False
        def wait(self, seconds): return False

    class Secrets:
        def read(self, *args): return None

    installation = home / "installation"
    (installation / "runtime").mkdir(parents=True)
    (installation / "runtime" / "python.exe").touch()
    offered = registry.offered_registry(installation)
    assert set(offered.ids) == {
        "crash_restart", "push_notices", "python_choice", "idle_update_check",
        "usage_analytics", "usage_meter", "usage_pause", "early_reset", "pool_switch", "send_now", "capacity_retry",
        "prompt_queue", "reset_message", "start_with_codex", "wake_for_reset", "power_after_tasks", "other_sessions",
        "local_api", "local_api_actions", "local_api_lan", "telegram_remote", "telegram_continue", "fleet_view", "compat_report",
    }, offered.ids
    paths = config.Paths(installation)
    paths.ensure()
    with ExitStack() as stack:
        stack.enter_context(patch.object(registry, "REGISTRY", offered))
        stack.enter_context(patch.object(runtime, "REGISTRY", offered))
        stack.enter_context(patch.object(policy, "read", return_value=policy.NONE))
        stack.enter_context(patch.object(keep, "secrets_of", return_value=Secrets()))
        stack.enter_context(patch.object(credentials, "WindowsCredentials", side_effect=AssertionError("credentials")))
        stack.enter_context(patch.object(pythons, "bundled_version", return_value="3.14.5"))
        made = plug.create(paths)
        rt = made.runtime
        assert rt.registry is offered
        assert dict(vars(usage)) == buckets
        for definition in offered:
            statement = rt.arming.statement(definition)
            assert statement["engine_version"] is None, statement
            warnings = [str(word) for word in rt.arming.warnings(definition)]
            assert warnings == (["unmeasured"] if definition.id == "usage_analytics" else []), warnings
            result = rt.arming.arm(definition.id, state="armed", revision=definition.revision,
                                   generation=rt.state.meta()["generation"], acknowledged_version=None,
                                   warnings=warnings, actor="dashboard", keep_on=True)
            assert result["done"], result
        assert set(rt.states(fresh=True).values()) == {"armed"}
        from antigravity_auto_resume.antigravity.transport import AntigravityBackend
        desktop = home / "desktop"
        adapters = made.extra_homes(desktop, AntigravityBackend(desktop, product_home=paths.home),
                                    made.sessions(), set())
        assert len(adapters) == 1 and adapters[0].enabled and adapters[0].source.latest_failures() == []
        from antigravity_auto_resume_advanced.engine import powertasks, wake
        from antigravity_auto_resume_advanced.win import waketimer
        stack.enter_context(patch.object(waketimer, "WakeTimer", side_effect=AssertionError("real wake timer")))
        assert made.start_route({"in_job": False}) is not DEFER
        assert made.power({"nonce": "fedcba9876543210"})["tasks"] == "unknown"
        assert made.surface(Surface.BRIDGE, {"command": "advanced-power-tasks", "argument": {}})["running"] == []
        crash = rt._code_of(offered.get("crash_restart"))
        crash._stop = Stop()
        assert made.supervise({"phase": "start"}) == Alternative.SUPERVISE
        assert made.supervise({"phase": "ended", "exit_code": 1, "clean": False}) == Alternative.RESTART
        pushed = rt._code_of(offered.get("push_notices"))
        pushed._paused = lambda paths: False
        for name in ("local_api", "telegram_remote"):
            definition = offered.get(name)
            if definition is not None:
                resident_code = rt._code_of(definition)
                resident_code._running = lambda paths: True
        started = []
        pushed._launch = lambda paths, now: started.append(now)
        result = rt.arming.set_option("push_notices", "ntfy", 1,
                                      generation=rt.state.meta()["generation"], actor="dashboard")
        assert result["done"], result
        for capability, key, value in (("usage_meter", "warn_five_hour", 80), ("usage_pause", "pause_weekly", 98)):
            result = rt.arming.set_option(capability, key, value, generation=rt.state.meta()["generation"],
                                          actor="dashboard")
            assert result["done"], result
        made.notice({"kind": "resumed"})
        errand = made.tick({})
        assert errand is not DEFER
        errand.run(None)
        assert started
        assert made.surface(Surface.BRIDGE, {"command": "advanced-analytics", "argument": {}})["done"]
        assert made.surface(Surface.BRIDGE, {"command": "advanced-models", "argument": {"list": False}})["done"]
        from antigravity_auto_resume_advanced.engine import updatecheck
        update = rt._code_of(offered.get("idle_update_check"))
        script = updatecheck.script_of(paths)
        script.parent.mkdir(parents=True)
        script.write_text("# stand-in", encoding="utf-8")
        update._managed = lambda: False
        update._run = lambda script, home: (10, "update: available 0.1.1 0.1.2")
        update._start = lambda target: target()
        update._installed = lambda: "0.1.1"
        class Idle:
            def records_in(self, states): return []
            def thread_enabled(self, thread): return True
            def live_quota(self):
                return 0, {
                    "gemini": {"buckets": [
                        {"window": "5h", "remaining": 0.1, "fraction": True, "disabled": False,
                         "reset_at": now + 3600}]},
                }
        # A real tick after arming is later than the confirmation's timestamp.
        now = rt.state.clock() + updatecheck.LOOK_EVERY
        rt.state.clock = lambda: now
        update._looked = None
        errand = made.tick(Idle())
        assert errand is not DEFER
        errand.run(None)
        assert update.offered() == ("0.1.2", False), (update._said, update._line)
        assert made.surface(Surface.TRAY, {})["meter"]["windows"][0]["bucket"] == "gemini"
        made.tick(Idle())
        assert made.surface(Surface.TRAY, {})["update"]["notices"][0]["version"] == "0.1.2"
        assert made.surface(Surface.BRIDGE, {"command": "advanced-send-now",
                                              "argument": {"interruption_id": "a" * 64}})["refusal"] == "invalid_request"
        asked = {"thread_id": "11111111-1111-4111-8111-111111111111", "words": "Synthetic", "trigger": "after_turn",
                 "generation": rt.state.meta()["generation"]}
        queued = made.surface(Surface.BRIDGE, {"command": "advanced-prompt-add", "argument": asked})
        assert queued["done"] and len(queued["prompts"]) == 1, queued
        assert made.surface(Surface.STATUS, {})["prompts"] == 1
        assert made.records(Idle()) is DEFER, "its conversation cannot be read here"
        followed = made.surface(Surface.BRIDGE, {"command": "advanced-prompt-follow",
                                                 "argument": {"prompt": queued["prompt"]}})
        assert followed is not DEFER, "a follow-through is asked of this edition"
        gone = made.surface(Surface.BRIDGE, {"command": "advanced-prompt-cancel", "argument": {
            "prompt": queued["prompt"], "generation": rt.state.meta()["generation"]}})
        assert gone["done"], gone
        assert made.schedule({"state": "waiting_backoff", "interruption_id": "a" * 64}, now) is DEFER
        assert made.model({"interruption_id": "a" * 64, "thread_id": "11111111-1111-4111-8111-111111111111",
                           "blocked_pool": "gemini", "model_due": False}) is DEFER
        assert made.admission({"category": "server_5xx", "antigravity": True, "takes": frozenset()}) is DEFER
        assert made.supervise({"phase": "runtime"}) is DEFER
        assert rt.action(offered.get("python_choice")).paths == paths
        # Hidden capabilities are not usable, even if requested through a direct bridge.
        assert rt.arming.arm("status_feed", state="armed", revision=1, generation=0,
                             acknowledged_version=None, actor="dashboard")["refusal"] == "unknown_capability"
        assert made.claim_ledger(None, {"record_id": "a" * 64, "phase": "waiting"}, 0, ()) == Alternative.HOLD
        assert made.claim_ledger(None, {"record_id": "a" * 64, "phase": "claim"}, 0, ()) == Alternative.HOLD
        assert made.surface(Surface.BRIDGE, {"command": "advanced-python", "argument": {}})["done"]
        assert card.view(rt, secrets=Secrets())["done"]
        for surface in (Surface.STATUS, Surface.TRAY, Surface.DIAGNOSTICS):
            assert made.surface(surface, {})["on"] == len(offered.ids)
        listing = made.surface(Surface.BRIDGE, {"command": "advanced-list", "argument": {}})
        assert {row["id"] for row in listing["capabilities"]} == set(offered.ids)
        assert made.surface(Surface.MCP, {"request": "tools"})["tools"]
        listing = made.surface(Surface.MCP, {"request": "call", "tool": "list_advanced_capabilities",
                                              "arguments": {}})
        assert listing is not DEFER
        assert made.surface(Surface.BRIDGE, {"command": "measure", "argument": {}}) is DEFER
        assert made.codex(None, None) is None and made.served_elsewhere == frozenset()
        assert not Hands.live(paths).armed()
        # What the pages read, each once: none of it is asked of Codex.
        for command in ("advanced-conversations", "advanced-prompts", "advanced-resets", "advanced-power-tasks", "advanced-fleet",
                        "advanced-watch-log"):
            assert made.surface(Surface.BRIDGE, {"command": command, "argument": {}}) is not DEFER, command
        # The courier uses its actual production runtime constructor, not a test registry factory.
        with patch.object(runtime, "create_runtime", wraps=runtime.create_runtime) as make:
            assert courier.work(paths, {"mode": "drain", "channel": None},
                                paused=lambda paths: False, secrets=Secrets()) == courier.EXIT_DONE
            assert make.call_count == 1
        assert courier.check() == courier.EXIT_DONE
        from antigravity_auto_resume_advanced.control import remote
        assert remote.api_view(rt, secrets=Secrets(), running=lambda rt: False, watcher=lambda rt: False)["done"]
        assert remote.pair_state(rt, secrets=Secrets(), running=lambda rt: False, watcher=lambda rt: False)["done"]
        from antigravity_auto_resume_advanced.control import fleet
        assert fleet.view(rt)["done"]
        assert rt.action(offered.get("compat_report")).paths == paths
        with patch.object(job, "_kernel", return_value="job") as kernel:
            assert launch._kernel() == "job"
            kernel.assert_called_once()
        from antigravity_auto_resume.domain.plug import Edition
        made.edition_changed(Edition.STANDARD)
        assert set(rt.states(fresh=True).values()) <= {"off"}
        rt.state.close()
    # Every module the alternate interpreter is asked to verify is safe to import.
    checked_names = pythoncheck.module_names(Path(plug.__file__).resolve().parents[1])
    assert not any(name.startswith(PACKAGE + ".codex") for name in checked_names)
    observed = {name for name in sys.modules if name.startswith(PACKAGE + '.')}
    assert observed == set(checked_names) - {PACKAGE}, (observed - set(checked_names), set(checked_names) - observed)
    assert not pythoncheck.failures(checked_names)
    assert not any(name.startswith(PACKAGE + ".codex") for name in sys.modules)
    loaded = sorted(name for name in sys.modules if name == PACKAGE or name.startswith(PACKAGE + "."))
    print("\n".join(loaded), flush=True)
    assert not any(name.startswith(PACKAGE + ".codex") for name in loaded), loaded
    assert not violations, violations


class NoCodexTests(unittest.TestCase):
    def child(self, plant=False):
        with tempfile.TemporaryDirectory() as folder:
            return subprocess.run([sys.executable, str(Path(__file__)), folder, str(int(plant))],
                                  capture_output=True, text=True, encoding="utf-8",
                                  creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0), timeout=90)

    def test_the_offered_edition_never_reaches_codex(self):
        child = self.child()
        print(child.stdout)
        self.assertEqual(child.returncode, 0, child.stderr)

    def test_a_planted_access_trips_the_guard_even_if_caught(self):
        child = self.child(plant=True)
        self.assertNotEqual(child.returncode, 0)
        self.assertIn("Codex path", child.stderr)


if __name__ == "__main__":
    exercise(sys.argv[1], sys.argv[2] == "1")
