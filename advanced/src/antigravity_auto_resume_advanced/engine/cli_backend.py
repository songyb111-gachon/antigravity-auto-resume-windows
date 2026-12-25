# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The agy backend: a claim, one validated init, one stdin event, then marker reconciliation."""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import subprocess
import threading
import time

from antigravity_auto_resume import config, failures
from antigravity_auto_resume.antigravity import history, paths, relay, usage
from antigravity_auto_resume.antigravity.source import _first_workspace_path
from antigravity_auto_resume.domain import errors, ids, pools
from antigravity_auto_resume.win.inventory import resource_users
from .cli_process import Child, StreamRun, START_SECONDS
from .cli_sessions import CAPABILITY, home_key, safe_file
from ..vocabulary import OptionKey, RunEnd

# The first agy that was seen to take the one-run setting that keeps AI credits off, and to answer one continuation out of
# the quota with no credit drawn (2026-12-24, on 1.6.1; 1.6.4 takes the setting too). None would send nothing.
CREDIT_OVERRIDE_FROM = (1, 6, 1)
MIN_VERSION = (1, 6, 1)
# Given back as if never tried: a guard said no, or what was looked at moved, before one byte was written.
REFUSED = {"outcome": "not_started", "error_code": "queue_consent_refused"}
# An agy that could not be started, or came up as another run than the one asked for: nothing was written either, and it is
# counted, so it waits longer each time and ends (engine/delivery.py) instead of starting agy again at every look.
NO_RUN = {"outcome": "not_started", "error_code": "cli_run_refused"}


def version_of(path, cwd):
    raw = Child([str(path), "--version"], cwd, version=True).version()
    match = re.fullmatch(rb"(?:agy(?: version)? +)?v?([0-9]+)[.]([0-9]+)[.]([0-9]+)", raw.strip())
    return tuple(int(n) for n in match.groups()) if match else None


def workspace(row):
    """The one local folder `row`'s conversation works in, or None: none, several, one gone since, or one elsewhere."""
    raw = row.get("workspace_uris")
    if isinstance(raw, str) and raw.strip().startswith("["):
        raw = json.loads(raw)
    listed = isinstance(raw, list)
    if listed and len(raw) == 1:
        raw = raw[0]
    if not isinstance(raw, str) or "\n" in raw or (not listed and "," in raw):     # unlisted, a comma parts two folders
        return None
    # A remote file URI must never be interpreted as a local path.
    if raw.lower().startswith("file://") and not raw.lower().startswith("file:///"):
        return None
    plain = _first_workspace_path([raw])
    if plain is None:
        return None
    folder = Path(plain)
    if (not folder.is_absolute() or folder.drive.startswith(("\\", "//"))
            or any(config.is_link(part) for part in (folder, *folder.parents)) or not folder.is_dir()):
        return None
    return folder.resolve(strict=True)


class CliBackend:
    binds_app_identity = True
    allows_uncertain_resend = False
    requires_live_quota = True
    named_engine = False
    engine_version = None

    def __init__(self, source, primary, state, *, clock=time.time, version=version_of,
                 launch=Child, inventory=resource_users, credit_verified=None):
        self.source, self.home = source, source.home
        self.primary, self.quota, self.state = primary, primary.quota, state
        self.clock, self._version, self._launch, self._inventory = clock, version, launch, inventory
        self._credit_verified = credit_verified
        self._stamp, self._version_value = None, None
        self._run, self._run_key, self._end = None, None, None
        self._ends_by = None
        self._follow_thread = None
        self.source.active_run = lambda: self._run is not None

    def app_identity(self):
        try:
            path = self.quota.executable()
            if (path is None or not path.is_absolute() or path.drive.startswith(("\\", "//"))
                    or any(config.is_link(part) for part in (path, *path.parents))):
                self._stamp, self._version_value = None, None
                return None
            facts = path.stat()
            stamp = (path, facts.st_size, facts.st_mtime_ns)
            if stamp != self._stamp:
                self._version_value = self._version(path, self.state.path.parent)
                self._stamp = stamp if self._version_value is not None else None
            if self._version_value is not None and self._version_value >= MIN_VERSION:
                return stamp
        except Exception:
            self._stamp, self._version_value = None, None
        return None

    def engine_state(self):
        identity = self.app_identity()
        if identity is None:
            return "incompatible" if self._version_value is not None else "unknown"
        return "checked"

    def check_interface(self):
        state = self.engine_state()
        return {"available": state == "checked", "state": state,
                "reason": None if state == "checked" else "engine_unknown"}

    def engine_checks(self):
        interface = self.check_interface()
        return dict(ok=interface["available"], interface=interface, state=interface["state"], reason=interface["reason"])

    def usage(self):
        found = usage.probe_usage(self.source.desktop, now=self.clock(), live=self.quota.read, age=self.quota.age,
                                  extra_sources=(self.source,))
        if found.get("extra_unread"):            # our own stops: without them no reading says that this quota is free
            found = dict(found, ai_credits_safe=False, reason="quota_stop_unknown")
        return found

    def live_quota(self, longest=None, refresh=True):
        return self.quota.snapshot(longest) if refresh else self.quota.newest()

    def holder(self, thread):
        try:
            if not ids.is_uuid(thread):
                return "unknown"
            lock = paths.presence_lock(self.home, thread)
            if not safe_file(self.home, lock) or not lock.is_file():
                return "unknown"
            return "session" if self._inventory(lock) else "none"
        except Exception:
            return "unknown"

    def credits_safe(self):
        if self._credit_verified is not None:
            return self._credit_verified is True
        return (CREDIT_OVERRIDE_FROM is not None and self._version_value is not None
                and self._version_value >= CREDIT_OVERRIDE_FROM)

    def loaded(self, thread, app_identity):
        try:
            if not ids.is_uuid(thread) or self._run is not None or self.app_identity() != app_identity or app_identity is None:
                return "unknown"
            if self.source.collision(thread) or self.source._conversation_row(thread) is None:
                return "unknown"
            holder = self.holder(thread)
            if holder == "session":
                return "elsewhere"
            if holder != "none" or not history.conversation_is_idle(self.home, thread):
                return "unknown"
            if not self.credits_safe():
                return "unknown"
            return "loaded" if self._target(thread) is not None else "unknown"
        except Exception:
            return "unknown"

    def delete_queue(self, thread, queue_id):
        return False

    def _bound_stop(self, thread, claim, identity):
        if self.loaded(thread, identity) != "loaded" or not self.source.failure_matches(claim):
            return None
        target = self._target(thread)
        if (target is None or errors.identify(target[0], home_key(self.home)) != claim["interruption_id"]
                or pools.pool_for_model(target[1]) != claim["blocked_pool"]):
            return None
        latest = history.read_latest_step(self.home, thread)
        return target[1:] if latest is not None and latest["idx"] == claim["ordinal"] else None

    def _target(self, thread):
        """(the stop, its model, the conversation's folder) a run would have, or None: a stop that names no model, or a
        conversation without exactly one folder still on this PC, is never claimed to be given back again."""
        found = self.source.latest(thread)
        model = found.get("conversation_model") if found and found.get("category") == failures.USAGE_LIMIT else None
        if not isinstance(model, str) or re.fullmatch(r"[A-Za-z0-9_.-]{1,128}", model) is None:
            return None
        folder = workspace(self.source._conversation_row(thread))
        return (found, model, folder) if folder is not None else None

    def _quota_now(self, claim, pool=None):
        target = pool or claim["blocked_pool"]
        now = self.clock()
        age, reading = self.live_quota(pools.READING_SECONDS)
        if age is None or not 0 <= age <= pools.READING_SECONDS:
            return False
        entry = reading.get(target)
        usage_now = self.usage()
        stopped = usage_now["stopped_at"].get(target)
        return (usage_now.get("ai_credits_safe") is True and isinstance(entry, dict) and entry.get("available") is True
                and (stopped is None or now - age >= stopped))

    def _settings(self):
        path = self.state.path.parent / "cli-run-settings.json"
        if any(config.is_link(part) for part in (path, *path.parents)):
            raise OSError("linked settings file")
        # request-review: whatever the person's own agy asks, a run nobody watches never approves a tool by itself.
        relay.atomic_json(path, {"useG1Credits": False, "toolPermission": "request-review"})
        return path

    def send(self, thread, prompt, *, launch_guard=None, start_guard=None, app_identity=None, recovery_claim=None,
             model=None):
        deadline = time.monotonic() + START_SECONDS
        claim = recovery_claim
        child = stream = None
        attempted = registered = False
        key = None
        try:
            if (not self.credits_safe() or claim is None or launch_guard is None or start_guard is None
                    or claim.get("thread_id") != thread or claim.get("home_key") != home_key(self.home)
                    or ids.find_markers(prompt) != [claim.get("marker")]):
                return REFUSED
            target_pool = None
            if model is not None:
                if not pools.valid_model_id(model):
                    return REFUSED
                target_pool = pools.model_prefix_pool(model)
                if target_pool not in pools.KNOWN_POOLS:
                    return REFUSED
            key = claim["interruption_id"]
            bound = self._bound_stop(thread, claim, app_identity)
            if bound is None or not self._quota_now(claim, pool=target_pool):
                return REFUSED
            stop_model, cwd = bound
            send_model = model if model is not None else stop_model
            hours = self.state.options(CAPABILITY).get(OptionKey.CEILING_HOURS, 1)
            if type(hours) is not int or not 1 <= hours <= 12:
                return REFUSED
            settings = self._settings()
            argv = [str(app_identity[0]), "--conversation", thread, "--input-format", "stream-json",
                    "--output-format", "stream-json", "--settings", str(settings),
                    "--model", send_model, "--print-timeout", str(hours) + "h"]
            with start_guard as permitted:
                if permitted is not True or time.monotonic() >= deadline:
                    return REFUSED
                child = self._launch(argv, cwd)
            stream = StreamRun(child)
            init = stream.wait_init(deadline)
            if (init is None or init[0] != thread or init[2] != send_model or init[3] != "request-review"
                    or not isinstance(init[1], str) or not Path(init[1]).is_absolute()
                    or os.path.normcase(os.path.normpath(init[1])) != os.path.normcase(str(cwd))):
                return NO_RUN
            if self._bound_stop(thread, claim, app_identity) != bound or not self._quota_now(claim, pool=target_pool):
                return REFUSED
            # Persist the run before writing: a killed watcher leaves its row and core's durable claim.
            started = self.clock()
            ends = started + hours * 3600
            self.state.run_started(key, CAPABILITY, thread, started_at=started, ends_by=ends)
            registered = True
            with launch_guard as permitted:
                if permitted is not True:
                    return REFUSED
                if time.monotonic() >= deadline:
                    return NO_RUN
                # Last look inside the launch guard, before the first byte. Quiet hours that began while agy came up closed
                # the guard itself (engine/options._launch_now).
                if self._bound_stop(thread, claim, app_identity) != bound or not self._quota_now(claim, pool=target_pool):
                    return REFUSED
                if time.monotonic() >= deadline:
                    return NO_RUN
                attempted = True
                accepted = stream.submit(prompt, deadline)
            self._run, self._run_key, self._ends_by = stream, key, ends
            self._end = None
            follower = threading.Thread(target=self._follow, args=(stream, hours * 3600),
                                        name="agy-run", daemon=True)
            self._follow_thread = follower
            follower.start()
            stream = None
            return {"outcome": "accepted" if accepted else "unknown"}
        except Exception:
            return {"outcome": "unknown"} if attempted else NO_RUN
        finally:
            if stream is not None:
                if attempted:
                    stream.stop()
                else:
                    stream.close_empty()
            elif child is not None and not attempted:
                child.stop()
            if registered and not attempted:
                try:
                    self.state.run_ended(key, RunEnd.REFUSED_SETTINGS)
                except Exception:
                    pass

    def _follow(self, stream, seconds):
        try:
            code = stream.child.wait(timeout=seconds)
            end = RunEnd.COMPLETED if code == 0 else RunEnd.FAILED
        except subprocess.TimeoutExpired:
            end = RunEnd.CAPPED
        except Exception:
            end = RunEnd.LOST
        finally:
            stream.stop()
        if self._run is stream:
            self._end = end

    def has_live_run(self):
        return self._run is not None

    def tend(self):
        """One watcher tick: keep only lifecycle, including the persisted Stop request."""
        live = [row for row in self.state.runs() if row["capability"] == CAPABILITY]
        for row in live:
            key = row["interruption_id"]
            if self._run is None or self._run_key != key:
                self.state.run_ended(key, RunEnd.LOST)
                continue
            end = self._end
            if row.get("stop_requested_at") is not None:
                end = RunEnd.INTERRUPTED
            elif self.clock() >= self._ends_by:
                end = RunEnd.CAPPED
            if end is not None:
                self._run.stop()
                self.state.run_ended(key, end)
                self._run, self._run_key = None, None
        self.state.prune_runs(self.clock() - 86400, capability=CAPABILITY)

    def close(self):
        if self._run is not None:
            self._run.stop()
            self.state.run_ended(self._run_key, RunEnd.INTERRUPTED)
            self._run, self._run_key = None, None
