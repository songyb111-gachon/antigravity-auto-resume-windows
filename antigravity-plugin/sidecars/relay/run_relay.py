"""Sidecar started by Antigravity. Only the local watcher's drop folder can ask it to send."""
from __future__ import annotations

from contextlib import contextmanager
import hashlib
import os
from pathlib import Path
import shutil
import signal
import stat
import subprocess
import sys
import threading
import time
from uuid import uuid4

RESULT_RETENTION = 24 * 60 * 60
CLAIM_RETENTION = 60 * 60
CLEANUP_INTERVAL = 30
# A request just taken can be held for a moment by a scanner, or by the other relay whose rename came second.
HELD_LOOKS, HELD_WAIT = 20, 0.05


def _remove_older(paths, cutoff: float) -> None:
    for path in paths:
        try:
            info = path.lstat()
            if stat.S_ISREG(info.st_mode) and info.st_mtime < cutoff:
                path.unlink()
        except OSError:
            pass  # A reader or another relay can win this cleanup race.


def _same_path(left: str | Path, right: str | Path) -> bool:
    return os.path.normcase(str(Path(left))) == os.path.normcase(str(Path(right)))


def _desktop_tree():
    """Bind the measured sidecar process tree (Antigravity.exe -> language_server.exe -> self)."""
    from antigravity_auto_resume.antigravity import binary
    from antigravity_auto_resume.compat import probes
    from antigravity_auto_resume.win import kernel

    expected = binary.desktop_binary_paths()
    parent = os.getppid()
    try:
        server = kernel.process_identity(parent)
        entries = kernel.processes_named(("language_server.exe",))
        app_pid = next(item["parent"] for item in entries if item["pid"] == parent)
        app = kernel.process_identity(app_pid)
        own = kernel.process_identity(os.getpid())
        if (not isinstance(server.get("path"), str) or not isinstance(app.get("path"), str)
                or not app["created"] <= server["created"] <= own["created"]):
            return None
        server_path = Path(server["path"])
        app_path = Path(app["path"])
        if not app_path.is_absolute() or not server_path.is_absolute():
            return None
        default_match = (_same_path(server_path, expected["language_server"])
                         and _same_path(app_path, expected["desktop"]))
        if not default_match:
            relative_server = expected["language_server"].relative_to(expected["desktop"].parent)
            if (os.path.normcase(app_path.name) != os.path.normcase(expected["desktop"].name)
                    or not _same_path(server_path, app_path.parent / relative_server)
                    or not probes.signed_desktop(app_path)):
                return None
    except (StopIteration, OSError, RuntimeError, ValueError, TypeError):
        return None
    return {"parent": parent, "server": server, "app_pid": app_pid, "app": app, "server_path": server_path}


def agentapi_command() -> tuple[str, ...]:
    """Resolve the app-supplied launcher as in Check 6 and invoke its measured A-M1 target directly."""
    if sys.platform != "win32" or "ANTIGRAVITY_LS_ADDRESS" not in os.environ:
        return ()
    wrapper = shutil.which("agentapi")
    if not wrapper or Path(wrapper).name.lower() != "agentapi.bat":
        return ()
    # The batch launcher forwards %* through cmd.exe. Calling the same executable avoids shell expansion of the text.
    bound = _desktop_tree()
    if bound is None:
        return ()
    executable = bound["server_path"]
    return (str(executable), "agentapi") if executable.is_file() else ()


def desktop_liveness():
    """Bind the measured sidecar process tree and check it again at launch."""
    from antigravity_auto_resume.win import kernel

    bound = _desktop_tree()
    if bound is None:
        return lambda: False
    parent, server, app_pid, app = bound["parent"], bound["server"], bound["app_pid"], bound["app"]

    def alive():
        try:
            return kernel.process_identity(parent) == server and kernel.process_identity(app_pid) == app
        except (OSError, RuntimeError, ValueError):
            return False

    return alive


class Relay:
    def __init__(self, protocol, root: Path, command: tuple[str, ...], stop: threading.Event):
        self.protocol = protocol
        self.root = protocol.relay_directory(root, create=True)
        self.requests = protocol.relay_directory(root / "requests", create=True)
        self.claims = protocol.relay_directory(root / "claims", create=True)
        self.results = protocol.relay_directory(root / "results", create=True)
        self.command = command
        self.stop = stop
        self.started = time.time()
        self.app_alive = desktop_liveness()

    def beat(self, version: str) -> None:
        try:
            path = self.root / "heartbeat.json"
            last = self.protocol.read_json(path).get("started_at")
            if not self.app_alive() or (self.protocol._timestamp(last) and last > self.started):
                return
            self.protocol.atomic_json(path, {
                "format": self.protocol.BEAT_FORMAT, "pid": os.getpid(), "started_at": self.started,
                "last_beat_at": time.time(), "version": version, "takes": list(self.protocol.TAKES),
            })
        except OSError:
            # A reader can briefly hold the file open on Windows. The next beat is independent.
            pass

    def _heartbeat(self, version: str) -> None:
        while not self.stop.wait(self.protocol.BEAT_INTERVAL):
            self.beat(version)

    def cleanup(self) -> None:
        now = time.time()
        receipts = (path for path in self.results.glob("*.json") if self.protocol.REQUEST_ID.fullmatch(path.stem))
        _remove_older(receipts, now - RESULT_RETENTION)
        # A re-dropped copy keeps its original created_at and expires_at. It expires well before its claim does.
        markers = (path for path in self.claims.glob("*") if self.protocol.REQUEST_ID.fullmatch(path.name))
        _remove_older(markers, now - CLAIM_RETENTION)
        _remove_older(self.claims.glob("*.part"), now - self.protocol.MAX_REQUEST_AGE)

    def _plugin_enabled(self):
        # Check 6: Disable writes this plugin's enabled flag before it stops the sidecar.
        paths = self.protocol.paths
        config_path = paths.plugins_root().parent / "config.json"
        try:
            document = self.protocol.read_json(paths.assert_safe_read_path(config_path.resolve(strict=True)))
        except (OSError, ValueError, RuntimeError):
            return False
        plugins = document.get("plugins", {})
        if not document or not isinstance(plugins, dict):
            return False
        plugin = plugins.get("antigravity-auto-resume", {})
        return isinstance(plugin, dict) and plugin.get("enabled", True) is True

    @contextmanager
    def _permit(self, request):
        """Hold the durable claim's final consent through spawn, never through the child's wait."""
        from antigravity_auto_resume import edition
        from antigravity_auto_resume.antigravity.source import AntigravitySource
        from antigravity_auto_resume.domain import ids
        from antigravity_auto_resume.store import Store

        paths = self.protocol.paths
        home = paths.resolve_home()
        state = self.protocol.config.Paths(self.root.parent).state_dir
        markers = ids.find_markers(request["text"])
        if (home is None or request["target_home_key"] != self.protocol._home_key(home)
                or len(markers) != 1 or not (state / "state.sqlite").is_file()):
            yield "refused:consent"
            return
        thread, marker = request["conversation_id"], markers[0]
        home_key = paths.record_home_key(home)
        # A separate reader can verify the claim inside the consent transaction without nesting transactions.
        with Store(state, check=False) as store, Store(state, check=False) as read:
            own = request.get("record_claim")
            if own is not None:
                key, submitted = own["record_id"], float(own["claimed_at"])
                if self._attempt_path(key, submitted).is_file():
                    yield "unanswered"
                    return
                source = AntigravitySource(home)
                binding = source.message_claim_binding(thread, marker, request["text"], home_key, time.time())
                if binding is None or ids.short_marker(key) != marker:
                    yield "refused:conversation_unavailable"
                    return
                ledger = edition.load(self.protocol.config.Paths(self.root.parent))
                record = dict(own, thread_id=thread, marker=marker, **binding)
                with store.relay_record_guard(record, ledger, time.time()) as permitted:
                    if not permitted:
                        yield "refused:consent"
                        return
                    # No source fact can change while the claim is being checked without another look.
                    if source.message_claim_binding(thread, marker, request["text"], home_key, time.time()) != binding:
                        yield "refused:conversation_unavailable"
                        return
                    with self._attempt(key, submitted) as problem:
                        yield problem
                return
            rows = [row for row in read.claimed_on_thread(thread)
                    if row["marker"] == marker and row["home_key"] == home_key
                    and row["state"] == "submitting" and not row["legacy"]]
            if len(rows) != 1:
                yield "refused:consent"
                return
            row = rows[0]
            key, submitted = row["interruption_id"], row["submitted_at"]
            with store.submission_guard(key) as permitted:
                if (not permitted or submitted is None or submitted > request["created_at"]
                        or read.get(key) != row):
                    yield "refused:consent"
                    return
                if not AntigravitySource(home).failure_matches(row):
                    yield "refused:conversation_unavailable"
                    return
                with self._attempt(key, submitted) as problem:
                    yield problem

    def _attempt_path(self, key, submitted):
        attempt = hashlib.sha256(("attempt\0%s\0%r" % (key, submitted)).encode("ascii")).hexdigest()[:32]
        return self.claims / attempt

    @contextmanager
    def _attempt(self, key, submitted):
        """A second request ID for a durable reservation cannot start another child, even after a crash."""
        try:
            self._attempt_path(key, submitted).touch(exist_ok=False)
        except FileExistsError:
            yield "unanswered"
            return
        yield None

    def _request_problem(self, request, request_id):
        problem = self.protocol.request_problem(request, request_id, time.time(), home=self.root.parent)
        if problem is None and request["relay_identity"] != [os.getpid(), self.started]:
            return "refused:relay_changed"
        return problem

    def _send(self, request: dict) -> str:
        if not self.command:
            return "refused:agentapi_unavailable"
        child = None
        guard_failed = False
        try:
            with self._permit(request) as problem:
                if problem is not None:
                    return problem
                problem = self._request_problem(request, request["request_id"])
                if problem is not None:
                    return problem
                if self.stop.is_set():
                    return "refused:stopping"
                if not self.app_alive():
                    return "refused:app_exited"
                if not self._plugin_enabled():
                    return "refused:disabled"
                model = request.get("model")
                if model is not None and not self.protocol.valid_model_id(model):
                    return "refused:model"
                argv = [*self.command, "send-message", "--as-user"]
                if model is not None:
                    argv.append(f"--model={model}")
                argv.extend([request["conversation_id"], request["text"]])
                try:
                    child = subprocess.Popen(
                        argv,
                        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                        shell=False, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                    )
                except OSError:
                    return "refused:launch"
        except Exception:
            if child is None:
                return "refused:consent"
            guard_failed = True
        try:
            code = child.wait(timeout=self.protocol.SEND_TIMEOUT)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()
            return "timeout"
        return "unanswered" if guard_failed else ("sent" if code == 0 else f"failed:{code}")

    def _out_of_drop(self, working: Path) -> dict:
        """The request of a file just taken out of the drop, and the file gone. One that something holds for a moment is
        looked at again: it is not a request of the wrong form, nor one to leave without an answer. A file that stays
        held after it was read is the clean-up's."""
        for _look in range(HELD_LOOKS):
            try:
                with working.open("rb"):
                    pass
                break
            except PermissionError:
                time.sleep(HELD_WAIT)
        request = self.protocol.read_json(working)
        for _look in range(HELD_LOOKS):
            try:
                working.unlink()
                break
            except PermissionError:
                time.sleep(HELD_WAIT)
        return request

    def handle(self, path: Path) -> None:
        request_id = path.stem
        if not self.protocol.REQUEST_ID.fullmatch(request_id) or not path.is_file():
            return
        result = self.results / path.name
        # Rename takes the pending file out of the drop atomically, even when two relays saw it in the listing.
        working = self.claims / f"{request_id}-{uuid4().hex}.part"
        try:
            path.rename(working)
        except (FileNotFoundError, PermissionError):
            # Another relay took it: Windows answers either way while that rename is under way. A request something
            # else holds for a moment is still in the drop, and the next look takes it.
            return
        try:
            request = self._out_of_drop(working)
        except FileNotFoundError:
            return
        try:
            # Leave a content-free claim before starting the child. A second copy of the request cannot reuse its ID.
            (self.claims / request_id).touch(exist_ok=False)
        except FileExistsError:
            return
        outcome = self._request_problem(request, request_id) or self._send(request)
        row = {"format": self.protocol.RESULT_FORMAT, "request_id": request_id, "outcome": outcome,
               "finished_at": time.time()}
        binding = {}
        if self.protocol._identity_shape(request.get("relay_identity")):
            binding["relay_identity"] = request["relay_identity"]
        if self.protocol.is_digest(request.get("target_home_key")):
            binding["target_home_key"] = request["target_home_key"]
        self.protocol.atomic_json(result, {**row, **binding})
        self.protocol.append_event(self.root / "relay.jsonl", row)

    def serve(self, version: str) -> None:
        self.beat(version)
        heartbeat = threading.Thread(target=self._heartbeat, args=(version,), daemon=True)
        heartbeat.start()
        try:
            next_cleanup = time.monotonic()
            while not self.stop.is_set():
                if time.monotonic() >= next_cleanup:
                    self.cleanup()
                    next_cleanup = time.monotonic() + CLEANUP_INTERVAL
                for path in sorted(self.requests.glob("*.json")):
                    if self.stop.is_set():
                        break
                    try:
                        self.handle(path)
                    except OSError:
                        # A claimed send with a filesystem error remains uncertain until there is independent proof.
                        pass
                self.stop.wait(self.protocol.POLL_INTERVAL)
        finally:
            self.stop.set()
            heartbeat.join()


def main(source: str) -> int:
    # -I ignores PYTHONPATH. The rendered manifest names the product's installed app/src explicitly.
    sys.path.insert(0, source)
    from antigravity_auto_resume.antigravity import relay

    stop = threading.Event()

    def stopping(_signal, _frame):
        stop.set()

    for name in ("SIGINT", "SIGTERM", "SIGBREAK"):
        if hasattr(signal, name):
            signal.signal(getattr(signal, name), stopping)
    try:
        home = os.environ.get(relay.config.ENV_HOME) or os.environ.get(relay.ENV_RELAY_HOME)
        if not home:
            return 1
        worker = Relay(relay, relay.relay_root(home), agentapi_command(), stop)
        worker.serve(relay.config.version())
    except OSError:
        # Paths and exceptions can carry user data. The app may restart the relay after an I/O failure.
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
