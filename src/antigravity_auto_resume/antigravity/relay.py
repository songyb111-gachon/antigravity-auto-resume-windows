"""Local file protocol shared by the watcher and its Antigravity plugin sidecar."""
from __future__ import annotations

from contextlib import nullcontext
import hashlib
import json
import math
import os
from pathlib import Path
import re
import tempfile
import time
from uuid import uuid4

from .. import chosen_runtime, config
from ..domain import public
from ..domain.ids import is_digest, is_interruption_id, is_uuid
from ..domain.pools import valid_model_id
from ..jsonfile import write_json_atomic
from . import paths
from .history import conversation_is_idle

# Older sidecars did not recheck consent at child launch. Mixed installs must refuse, not bypass that check.
REQUEST_FORMAT = "antigravity-auto-resume-relay-request-v2"
RESULT_FORMAT = "antigravity-auto-resume-relay-result-v2"
BEAT_FORMAT = "antigravity-auto-resume-relay-heartbeat-v2"
# What this version's relay takes beside a recovery, as its heartbeat says. One started before an update goes on running
# until Antigravity is restarted, says nothing of it, and refuses what it does not know.
TAKES_RECORDS = "record_claim"
TAKES_MODEL = "model"
TAKES = (TAKES_RECORDS, TAKES_MODEL)
ENV_RELAY_EDITION = "ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION"
ENV_RELAY_HOME = "ANTIGRAVITY_AUTO_RESUME_RELAY_HOME"
REQUEST_ID = re.compile(r"[0-9a-f]{32}")
_PRELAUNCH_REFUSALS = frozenset({
    "agentapi_unavailable", "app_exited", "consent", "conversation_id", "conversation_unavailable",
    "disabled", "drop_folder", "format", "launch", "model", "relay_changed", "request_id", "stopping",
    "text", "timestamp", "unbound",
})
NOT_STARTED = frozenset({"expired", "withdrawn"}) | frozenset("refused:" + word for word in _PRELAUNCH_REFUSALS)
# Withdrawal is proved by the client's own unlink, never by a receipt.
_RECEIPT_OUTCOME = re.compile(r"sent|timeout|unanswered|failed:-?[0-9]+")


def _receipt_outcome(value) -> bool:
    return isinstance(value, str) and (
        _RECEIPT_OUTCOME.fullmatch(value) is not None or (value in NOT_STARTED and value != "withdrawn")
    )
# Allow a 2,000-character continuation with extra words and the marker, within the Windows command-line limit.
MAX_TEXT = 4096
MAX_RECORD = 64 * 1024  # Enough for the JSON escapes of MAX_TEXT non-BMP characters.
# Check 6 took 7.53 s to accept a send. Allow a slow start while bounding unattended work.
SEND_TIMEOUT = 20
MAX_REQUEST_AGE = 30
POLL_INTERVAL = 0.1
BEAT_INTERVAL = 2
STALE_AFTER = 4 * BEAT_INTERVAL  # Allow a few missed writes while the files are being read.


def relay_root(home: Path | str | None = None) -> Path:
    """Use the watcher's product home, which is separate from the conversation store."""
    return config.Paths(home or os.environ.get(config.ENV_HOME) or config.installed_home()).home / "relay"


def relay_directory(path: Path, *, create: bool = False) -> Path:
    if config.is_link(path):
        raise OSError("Refusing a link in the relay drop folder")
    if create:
        path.mkdir(exist_ok=True)
    return path


def atomic_json(path: Path, row: dict) -> None:
    stream = tempfile.NamedTemporaryFile(dir=path.parent, suffix=".part", delete=False, mode="wb")
    temporary = Path(stream.name)
    try:
        with stream:
            stream.write(json.dumps(row, allow_nan=False).encode("ascii"))
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


def read_json(path: Path) -> dict:
    try:
        if config.is_link(path) or not path.is_file():
            return {}
        with path.open("rb") as stream:
            raw = stream.read(MAX_RECORD + 1)
        row = json.loads(raw.decode("utf-8")) if len(raw) <= MAX_RECORD else None
    except (OSError, ValueError, RecursionError):
        return {}
    return row if isinstance(row, dict) else {}


def append_event(path: Path, row: dict) -> None:
    """An unavailable log must never affect a request."""
    try:
        if not config.is_link(path):
            with path.open("ab", buffering=0) as stream:
                stream.write((json.dumps(row, allow_nan=False) + "\n").encode("ascii"))
    except OSError:
        pass


def record_stop(home: Path) -> None:
    try:
        root = relay_directory(relay_root(home), create=True)
        atomic_json(root / "stop.json", {"event": "stop", "at": time.time()})
    except OSError:
        pass


def _timestamp(value) -> bool:
    # Comparisons exclude non-finite values without converting unchecked JSON integers to float.
    return type(value) in (int, float) and 0 < value < math.inf


def _payload_problem(conversation_id, text) -> str | None:
    if not is_uuid(conversation_id):
        return "refused:conversation_id"
    # The engine's continuation text never starts with a dash. The measured command has no option terminator,
    # so a leading dash could be parsed as an agentapi option.
    if (not isinstance(text, str) or len(text) > MAX_TEXT or not text.strip() or text.startswith("-")
            or "\0" in text or re.search(r"[\ud800-\udfff]", text)):
        return "refused:text"
    return None


def request_problem(row: dict, request_id: str, now: float, *, home=None) -> str | None:
    if row.get("format") != REQUEST_FORMAT:
        return "refused:format"
    if not REQUEST_ID.fullmatch(request_id) or row.get("request_id") != request_id:
        return "refused:request_id"
    if not _identity_shape(row.get("relay_identity")) or not is_digest(row.get("target_home_key")):
        return "refused:unbound"
    created, expires = row.get("created_at"), row.get("expires_at")
    if not _timestamp(created) or not _timestamp(expires) or not created <= expires <= created + MAX_REQUEST_AGE:
        return "refused:timestamp"
    own = row.get("record_claim")
    if own is not None and (not isinstance(own, dict) or set(own) != {"record_id", "claimed_at"}
                            or not is_interruption_id(own["record_id"])
                            or not _timestamp(own["claimed_at"]) or own["claimed_at"] > created):
        return "refused:consent"
    if created > now:
        return "refused:timestamp"
    if now >= expires:
        return "expired"
    problem = _payload_problem(row.get("conversation_id"), row.get("text"))
    if problem:
        return problem
    model = row.get("model")
    if model is not None and not valid_model_id(model):
        return "refused:model"
    # A replacement sidecar must never claim a request addressed to its predecessor.
    product_home = home or os.environ.get(config.ENV_HOME) or os.environ.get(ENV_RELAY_HOME)
    _, identity = relay_status(home=product_home)
    if identity is None or identity[0] != os.getpid() or row["relay_identity"] != list(identity):
        return "refused:relay_changed"
    try:
        desktop = paths.default_home()
        if row["target_home_key"] != _home_key(desktop) or not conversation_is_idle(desktop, row["conversation_id"]):
            return "refused:conversation_unavailable"
    except (OSError, ValueError, RuntimeError):
        return "refused:conversation_unavailable"
    return None if relay_status(home=product_home)[1] == identity else "refused:relay_changed"


def _identity_shape(value) -> bool:
    return (isinstance(value, (list, tuple)) and len(value) == 2 and type(value[0]) is int
            and value[0] > 0 and _timestamp(value[1]))


def _home_key(home: Path) -> str:
    return hashlib.sha256(os.fsencode(os.path.normcase(home.resolve()))).hexdigest()


def relay_status(*, home: Path | str | None = None) -> tuple[str, tuple[int, int | float] | None]:
    """No heartbeat means off. An old or invalid heartbeat cannot establish that the relay is on."""
    try:
        path = relay_directory(relay_root(home)) / "heartbeat.json"
        path.lstat()
    except FileNotFoundError:
        return "off", None
    except OSError:
        return "stale", None
    row = read_json(path)
    started, last_beat, pid = row.get("started_at"), row.get("last_beat_at"), row.get("pid")
    if (row.get("format") == BEAT_FORMAT and type(pid) is int and pid > 0
            and _timestamp(started) and _timestamp(last_beat)
            and started <= last_beat <= time.time() <= last_beat + STALE_AFTER):
        return "on", (pid, started)
    return "stale", None


def relay_takes(what: str, *, home: Path | str | None = None) -> bool:
    """Whether the relay that runs now says it takes `what` (TAKES)."""
    state, identity = relay_status(home=home)
    if state != "on":
        return False
    row = read_json(relay_directory(relay_root(home)) / "heartbeat.json")
    takes = row.get("takes")
    return (row.get("pid"), row.get("started_at")) == identity and isinstance(takes, list) and what in takes


def relay_state(*, home: Path | str | None = None) -> str:
    return relay_status(home=home)[0]


def request_send(conversation_id: str, text: str, *, timeout: float, home: Path | str | None = None,
                 launch_guard=None, app_identity=None, target_home: Path | None = None, record_claim=None,
                 model: str | None = None) -> str:
    """Return the relay's outcome, or withdraw an unclaimed request when the wait ends."""
    if type(timeout) not in (int, float) or not 0 <= timeout < math.inf:
        raise ValueError("Relay timeout must be finite and nonnegative")
    if not _identity_shape(app_identity) or target_home is None:
        return "refused:unbound"
    problem = _payload_problem(conversation_id, text)
    if problem:
        return problem
    if model is not None and not valid_model_id(model):
        return "refused:model"

    request_id = uuid4().hex
    row = {"format": REQUEST_FORMAT, "request_id": request_id, "conversation_id": conversation_id, "text": text}
    if record_claim is not None:
        row["record_claim"] = record_claim
    if model is not None:
        row["model"] = model
    try:
        row.update(relay_identity=app_identity, target_home_key=_home_key(target_home))
        root = relay_directory(relay_root(home), create=True)
        results = relay_directory(root / "results")
        requests = relay_directory(root / "requests", create=True)
        pending = requests / f"{request_id}.json"
    except (OSError, ValueError, RuntimeError):
        return "refused:drop_folder"

    publishing = False
    try:
        # Cancel and Pause are serialized with publication. Release the store before waiting for the reply.
        with launch_guard if launch_guard is not None else nullcontext(True) as permitted:
            if permitted is not True:
                return "refused:consent"
            deadline = time.monotonic() + min(timeout, MAX_REQUEST_AGE + SEND_TIMEOUT)
            created = time.time()
            row.update(created_at=created, expires_at=created + min(timeout, MAX_REQUEST_AGE))
            publishing = True
            atomic_json(pending, row)
    except Exception:
        # A guard exit or a file error after publication may leave a request the relay has already taken.
        return "unanswered" if publishing else "refused:consent"

    path = results / f"{request_id}.json"
    while time.monotonic() < deadline:
        result = read_json(path)
        outcome = result.get("outcome")
        generation = result.get("relay_identity")
        if (result.get("format") == RESULT_FORMAT and result.get("request_id") == request_id
                and _identity_shape(generation) and generation == list(app_identity)
                and result.get("target_home_key") == row["target_home_key"]
                and _timestamp(result.get("finished_at")) and result["finished_at"] >= row["created_at"]
                and _receipt_outcome(outcome)):
            try:
                path.unlink()
            except OSError:
                pass  # The relay's retention sweep can remove a receipt we could not delete.
            return outcome
        remaining = deadline - time.monotonic()
        if remaining > 0:
            time.sleep(min(POLL_INTERVAL, remaining))
    # Unlink and the relay's rename compete for the same entry. Only a successful unlink proves it was unclaimed.
    try:
        pending.unlink()
    except OSError:
        return "unanswered"
    return "withdrawn"


def render_plugin_commands(templates: Path, plugin_home: Path, *, home: Path | str | None = None) -> dict:
    """Render the manifest templates for an installed copy before exposing it to Antigravity.

    The tools' server gets absolute paths throughout: Antigravity expands nothing in a server's `command`. It works in
    the product's folder, not the plugin's, so a running server never keeps setup from replacing the plugin's."""
    product = relay_root(home).parent
    python = product / chosen_runtime.BUNDLED / "pythonw.exe"
    source = product / "app" / "src"
    hook_script = plugin_home.resolve() / "scripts" / "on_stop.py"
    hook_paths = (python, hook_script, source, product)
    if any(re.search(r'[%!"\r\n]', str(path)) for path in hook_paths):
        raise ValueError("A path cannot be represented safely in the Stop hook command")

    sidecar = json.loads((templates / "sidecars" / "relay" / "sidecar.json").read_text(encoding="utf-8"))
    sidecar["command"] = str(python)
    sidecar["args"] = [str(source) if arg == "@APP_SRC@" else arg for arg in sidecar["args"]]
    from .. import edition

    sidecar["env"][ENV_RELAY_HOME] = str(product)
    sidecar["env"][ENV_RELAY_EDITION] = edition.name().value
    hooks = json.loads((templates / "hooks.json").read_text(encoding="utf-8"))
    hooks["antigravity-auto-resume-passive-stop"]["Stop"][0]["command"] = (
        '"%s" -I -B "%s" "%s" "%s"' % hook_paths
    )
    servers = json.loads((templates / "mcp_config.json").read_text(encoding="utf-8"))
    words = {"@PYTHONW@": python, "@RUN_MCP@": plugin_home.resolve() / "mcp" / "run_mcp.py",
             "@APP_SRC@": source, "@PRODUCT_HOME@": product}
    for server in servers["mcpServers"].values():
        server["command"] = str(words[server["command"]])
        server["args"] = [str(words.get(arg, arg)) for arg in server["args"]]
        server["cwd"] = str(words[server["cwd"]])
    return {"sidecars/relay/sidecar.json": sidecar, "hooks.json": hooks, "mcp_config.json": servers}


def plugin_copy(home: Path | None, product: Path, installed: str) -> dict:
    """Read the installed plugin's rendered edition and its binding to this installation."""
    result = {"installed": installed, "copy": None, "matches": False, "state": "unreadable"}
    if home is None:
        return result
    root = paths.plugins_root({paths.ENV_ANTIGRAVITY_HOME: str(home)})
    folder = root / "antigravity-auto-resume"
    sidecar = folder / "sidecars" / "relay" / "sidecar.json"
    try:
        for path in (root.parent.parent, root.parent, root, folder, sidecar.parent.parent, sidecar.parent):
            paths.assert_safe_read_path(path, above=True)
            if config.is_link(path):
                return result
        folder.stat()
    except FileNotFoundError:
        return dict(result, state="missing")
    except (OSError, ValueError):
        return result
    if read_json(folder / "plugin.json").get("name") != folder.name:
        return result
    env = read_json(sidecar).get("env")
    if not isinstance(env, dict) or env.get(ENV_RELAY_EDITION) not in ("standard", "advanced"):
        return result
    copy = env[ENV_RELAY_EDITION]
    bound = env.get(ENV_RELAY_HOME)
    try:
        # Windows can render the installed root with an 8.3 name and later open it by its long name.
        candidate = Path(bound) if isinstance(bound, str) else None
        binding_matches = (candidate is not None and candidate.is_absolute()
                           and not candidate.drive.startswith("\\") and product.samefile(candidate))
    except (OSError, ValueError):
        binding_matches = False
    if not binding_matches:
        return dict(result, copy=copy, state="other_installation")
    return dict(result, copy=copy, matches=copy == installed, state="present")


RELAY_SEEN_FORMAT = "antigravity-auto-resume/relay-seen/1"
RELAY_SEEN_MAX_BYTES = 4096


def read_relay_seen(path: Path | str) -> dict | None:
    """Fail-closed reader for config/relay-seen.json: version words and booleans only, never a path."""
    target = Path(path)
    try:
        if config.is_link(target) or not target.is_file():
            return None
        with target.open("rb") as stream:
            raw = stream.read(RELAY_SEEN_MAX_BYTES + 1)
        if len(raw) > RELAY_SEEN_MAX_BYTES:
            return None
        found = json.loads(raw.decode("utf-8"))
    except (OSError, ValueError, TypeError, RecursionError, MemoryError):
        return None
    if not isinstance(found, dict) or found.get("format") != RELAY_SEEN_FORMAT:
        return None
    return {
        "format": RELAY_SEEN_FORMAT,
        "code_version": public.version_word(found.get("code_version")),
        "last_seen_version": public.version_word(found.get("last_seen_version")),
        "updated_from": public.version_word(found.get("updated_from")),
        "unseen_after_update": found.get("unseen_after_update") if type(found.get("unseen_after_update")) is bool else False,
    }


class RelaySeen:
    """Remember whether this product version has seen Antigravity's relay on, across updates.

    After an update from version X, Antigravity's plugin sidecar only restarts when Antigravity itself restarts.
    If version X had seen the relay on and this version has not yet seen it on, `look` reports X while Antigravity
    runs and until the relay comes on, and persists that state in config/relay-seen.json so watcher restarts keep it.
    While Antigravity is closed there is nothing to restart, and nothing is said.
    """

    def __init__(self, path: Path | str, code_version: str | None, log=None):
        self.path = Path(path)
        self.code_version = public.version_word(code_version)
        self.log = log or (lambda *_: None)
        before = read_relay_seen(self.path) or {}
        self._kept = before
        previous = before.get("code_version")
        last_seen = before.get("last_seen_version")
        if self.code_version is None:
            self.seen_current = True
            self.updated_from = None
            return
        self.seen_current = last_seen == self.code_version
        if self.seen_current:
            self.updated_from = None
        elif previous and previous != self.code_version and last_seen is not None:
            self.updated_from = before.get("updated_from") or last_seen
        elif before.get("updated_from") and last_seen is not None:
            self.updated_from = before["updated_from"]
        else:
            self.updated_from = None

    def look(self, relay_on: bool, desktop_open: bool = False) -> str | None:
        """Record whether the relay is on now; return the prior version while unseen after an update and Antigravity
        runs (`desktop_open`), else None."""
        if self.code_version is None:
            return None
        last_seen = self._kept.get("last_seen_version")
        if relay_on is True:
            self.updated_from = None
            self.seen_current = True
            last_seen = self.code_version
        unseen = bool(self.updated_from and desktop_open and not self.seen_current and last_seen is not None)
        if unseen and not self._kept.get("unseen_after_update"):
            self.log(
                "since this product was updated from %s, Antigravity's relay has not been seen on, which that version "
                "saw; restart Antigravity",
                self.updated_from,
            )
        state = {
            "format": RELAY_SEEN_FORMAT,
            "code_version": self.code_version,
            "last_seen_version": last_seen,
            "updated_from": self.updated_from,
            "unseen_after_update": unseen,
        }
        if state != self._kept:
            self._kept = state
            try:
                if not config.is_link(self.path):
                    write_json_atomic(self.path, state, "relay-seen.")
            except (OSError, ValueError):
                pass
        return self.updated_from if unseen else None
