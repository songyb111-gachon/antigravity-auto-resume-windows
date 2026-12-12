"""Sidecar started by Antigravity. Only the local watcher's drop folder can ask it to send."""
from __future__ import annotations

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


def _remove_older(paths, cutoff: float) -> None:
    for path in paths:
        try:
            info = path.lstat()
            if stat.S_ISREG(info.st_mode) and info.st_mtime < cutoff:
                path.unlink()
        except OSError:
            pass  # A reader or another relay can win this cleanup race.


def agentapi_command() -> tuple[str, ...]:
    """Resolve the app-supplied launcher as in Check 6 and invoke its measured A-M1 target directly."""
    from antigravity_auto_resume.antigravity.binary import desktop_binary_paths

    if sys.platform != "win32" or "ANTIGRAVITY_LS_ADDRESS" not in os.environ:
        return ()
    wrapper = shutil.which("agentapi")
    if not wrapper or Path(wrapper).name.lower() != "agentapi.bat":
        return ()
    # The batch launcher forwards %* through cmd.exe. Calling the same executable avoids shell expansion of the text.
    executable = desktop_binary_paths()["language_server"]
    return (str(executable), "agentapi") if executable.is_file() else ()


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

    def beat(self, version: str) -> None:
        try:
            self.protocol.atomic_json(self.root / "heartbeat.json", {
                "format": self.protocol.BEAT_FORMAT, "pid": os.getpid(), "started_at": self.started,
                "last_beat_at": time.time(), "version": version,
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

    def _send(self, request: dict) -> str:
        if not self.command:
            return "refused:agentapi_unavailable"
        if self.stop.is_set():
            return "refused:stopping"
        try:
            run = subprocess.run(
                [*self.command, "send-message", "--as-user", request["conversation_id"], request["text"]],
                stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                shell=False, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                timeout=self.protocol.SEND_TIMEOUT,
            )
        except subprocess.TimeoutExpired:
            return "timeout"
        except OSError:
            return "refused:launch"
        return "sent" if run.returncode == 0 else f"failed:{run.returncode}"

    def handle(self, path: Path) -> None:
        request_id = path.stem
        if not self.protocol.REQUEST_ID.fullmatch(request_id) or not path.is_file():
            return
        result = self.results / path.name
        # Rename takes the pending file out of the drop atomically, even when two relays saw it in the listing.
        working = self.claims / f"{request_id}-{uuid4().hex}.part"
        try:
            path.rename(working)
            request = self.protocol.read_json(working)
            working.unlink()
        except FileNotFoundError:
            return
        try:
            # Leave a content-free claim before starting the child. A second copy of the request cannot reuse its ID.
            (self.claims / request_id).touch(exist_ok=False)
        except FileExistsError:
            return
        outcome = self.protocol.request_problem(request, request_id, time.time()) or self._send(request)
        row = {"format": self.protocol.RESULT_FORMAT, "request_id": request_id, "outcome": outcome,
               "finished_at": time.time()}
        self.protocol.atomic_json(result, row)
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
