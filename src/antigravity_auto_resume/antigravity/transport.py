"""Engine transport for the Antigravity desktop app's send relay."""
from __future__ import annotations

from contextlib import contextmanager, nullcontext
from pathlib import Path

from ..domain import ids
from ..domain.errors import AdapterError
from ..domain.pools import valid_model_id
from . import paths, quota, relay, usage
from .history import conversation_is_idle

_CURRENT_APP = object()


class AntigravityBackend:
    """Publish one request per engine send, then report what the relay can prove."""

    codex_exe = None
    codex_home = None
    engine_version = None
    named_engine = False
    binds_app_identity = True
    allows_uncertain_resend = False

    # What a home the edition supplies answers otherwise (runtime/homes.py ExtraHomes): that a continuation goes only on a
    # live reading of its pool, and that a run of its own is going.
    requires_live_quota = False

    @staticmethod
    def has_live_run() -> bool:
        return False

    def __init__(
        self,
        home: Path | str | None = None,
        *,
        product_home: Path | str | None = None,
        quota_reader: quota.QuotaReader | None = None,
        agy_exe: Path | None = None,
    ):
        self.home = Path(home) if home is not None else paths.default_home()
        self.product_home = relay.relay_root(product_home).parent
        # One reading of `agy usage --json` serves every record for five minutes (Check 9: run it rarely).
        self.quota = quota_reader if quota_reader is not None else quota.QuotaReader(
            cwd=self.product_home, locate=lambda: quota.agy_path(named=agy_exe))
        # The last outcome returned by the relay and the relay identity it came from, for the watcher's self-check.
        self.last_relay_result: tuple[str, tuple[int, int | float] | None] | None = None
        self.extra_usage_sources = ()     # stores of other homes that spend the same pools (runtime/homes.py ExtraHomes)

    def check_interface(self) -> dict:
        """Report channel availability without spawning external binaries."""
        state = relay.relay_state(home=self.product_home)
        return {"available": state == "on", "state": state, "reason": None if state == "on" else f"relay_{state}"}

    def takes_records(self) -> bool:
        """Whether the relay that runs takes a message of the edition's own: one from before an update refuses each."""
        return relay.relay_takes(relay.TAKES_RECORDS, home=self.product_home)

    def takes_model(self) -> bool:
        """Whether the relay that runs advertises taking an explicit `--model` argument."""
        return relay.relay_takes(relay.TAKES_MODEL, home=self.product_home)

    def engine_checks(self) -> dict:
        """The heartbeat establishes relay availability, with no desktop version probe."""
        interface = self.check_interface()
        return {"ok": interface["available"], "state": interface["state"], "reason": interface["reason"],
                "interface": interface}

    def _compatible(self):
        interface = self.check_interface()
        if not interface["available"]:
            raise AdapterError(interface["reason"])

    def usage(self) -> dict:
        """Each pool from its newest quota stop and the live `agy usage` reading (usage.probe_usage). The engine asks
        only for a record at its usage gate or a person's Retry now or Rescan, and `agy` runs at most once per
        quota.CACHE_SECONDS."""
        return usage.probe_usage(self.home, live=self.quota.read, age=self.quota.age,
                                 extra_sources=self.extra_usage_sources)

    def live_quota(self, longest=None, refresh=True):
        """The same reader used at the usage gate, without the stop-derived reset fallback: (its age, the reading). One
        older than `longest` seconds, where that is given, is read again in the background. Without `refresh`, the one
        held now or None, and nothing is read."""
        if self.app_identity() is None and not self.extra_usage_sources:
            return None
        return self.quota.snapshot(longest) if refresh else self.quota.newest()

    def app_identity(self):
        """The heartbeat's pid and start time identify one desktop-managed relay."""
        return relay.relay_status(home=self.product_home)[1]

    def loaded(self, thread_id: str, app_identity) -> str:
        """A11 requires a live relay and an idle conversation, including one outside the app's view."""
        if any(source.excludes_primary(thread_id) for source in self.extra_usage_sources):
            return "unknown"
        state, identity = relay.relay_status(home=self.product_home)
        if state == "off":
            return "notLoaded"
        if (identity is not None and identity == app_identity and conversation_is_idle(self.home, thread_id)
                and self.app_identity() == identity):
            return "loaded"
        return "unknown"

    def holder(self, thread_id: str):
        """A presence file cannot authorize an alternative send while the app is closed."""
        return "unknown"

    def delete_queue(self, thread_id: str, queue_id: str) -> bool:
        """The relay has no take-back operation for an accepted send."""
        return False

    @contextmanager
    def _drop_guard(self, conversation_id, app_identity, launch_guard):
        with launch_guard if launch_guard is not None else nullcontext(True) as permitted:
            yield permitted is True and self.loaded(conversation_id, app_identity) == "loaded"

    def send(
        self,
        conversation_id: str,
        prompt: str,
        *,
        launch_guard=None,
        app_identity=_CURRENT_APP,
        record_claim=None,
        model: str | None = None,
        **_kwargs,
    ) -> dict:
        """An accepted relay receipt still needs the transcript marker to prove delivery."""
        markers = ids.find_markers(prompt)
        short_length = len(ids.MARKER_PREFIX) + ids.SHORT_MARKER_DIGITS + 1
        if not ids.is_uuid(conversation_id) or len(markers) != 1 or len(markers[0]) != short_length:
            return {"outcome": "not_started", "error_code": "relay_preflight_failed"}
        if model is not None:
            if not valid_model_id(model):
                return {"outcome": "not_started", "error_code": "relay_refused_model"}
            if not self.takes_model():
                return {"outcome": "not_started", "error_code": "relay_no_model"}
        if app_identity is _CURRENT_APP:
            app_identity = self.app_identity()
        if self.loaded(conversation_id, app_identity) != "loaded":
            return {"outcome": "not_started", "error_code": "queue_consent_refused"}
        try:
            extra = {}
            if record_claim is not None:
                extra["record_claim"] = record_claim
            if model is not None:
                extra["model"] = model
            outcome = relay.request_send(
                conversation_id, prompt, timeout=relay.MAX_REQUEST_AGE + relay.SEND_TIMEOUT,
                home=self.product_home, launch_guard=self._drop_guard(conversation_id, app_identity, launch_guard),
                app_identity=app_identity, target_home=self.home, **extra,
            )
        except Exception:
            outcome = "unanswered"
        self.last_relay_result = (outcome, app_identity) if isinstance(outcome, str) else None
        if outcome == "sent":
            return {"outcome": "accepted"}
        if outcome == "refused:consent":
            return {"outcome": "not_started", "error_code": "queue_consent_refused"}
        if isinstance(outcome, str) and outcome in relay.NOT_STARTED:
            return {"outcome": "not_started", "error_code": "relay_" + outcome.replace(":", "_")}
        # No receipt, an unfamiliar result, or a launched child that failed can all hide a send.
        return {"outcome": "unknown", "error_code": "relay_result_unknown"}
