"""Fail-closed Antigravity continuation send channel stub (waits for A-M4, A-M7, A-M8)."""
from __future__ import annotations

from pathlib import Path

from . import binary, paths, usage
from .stubs import UnmeasuredCapabilityError

AWAITS_INTERFACE = ("A-M4", "A-M8")
AWAITS_SEND = ("A-M4", "A-M7")


class AntigravityBackend:
    """Fail-closed transport backend adhering to Engine's backend contract until A-M4/A-M7/A-M8 settle."""

    def __init__(
        self,
        home: Path | str | None = None,
        *,
        local_app_data: Path | str | None = None,
    ):
        self.home = Path(home) if home is not None else paths.default_home()
        self.local_app_data = Path(local_app_data) if local_app_data is not None else None

    def check_interface(self) -> dict:
        """Report channel availability without spawning external binaries."""
        return {
            "available": False,
            "state": "unavailable",
            "reason": "unmeasured:A-M4,A-M8",
            "awaits": AWAITS_INTERFACE,
        }

    def engine_checks(self) -> dict:
        """Report overall backend readiness (fail-closed until A-M4 and A-M8 settle)."""
        return {
            "ok": False,
            "state": "unavailable",
            "interface": self.check_interface(),
            "desktop": binary.desktop_binary_paths(self.local_app_data),
            "awaits": AWAITS_INTERFACE,
        }

    def usage(self) -> dict:
        """Return fail-closed two-pool quota snapshot pending A-M3, A-M9, and A-M10."""
        return usage.probe_usage(self.home)

    def app_identity(self):
        """Return running desktop host identity (None until A-M4/A-M7 settle)."""
        return None

    def loaded(self, thread_id: str, app_identity) -> str:
        """Report thread loaded state without attaching to the real desktop host."""
        _ = (thread_id, app_identity)
        return "unknown"

    def holder(self, thread_id: str):
        """Return active holder metadata (None until A-M4/A-M7 settle)."""
        _ = thread_id
        return None

    def delete_queue(self, thread_id: str, queue_id: str) -> bool:
        """Antigravity has no external Codex queue table to delete from."""
        _ = (thread_id, queue_id)
        return False

    def send(
        self,
        conversation_id: str,
        prompt: str,
        *,
        blocked_pool: str | None = None,
        **_kwargs,
    ) -> dict:
        """Refuse fail-closed; never spawns processes, opens sockets, or writes transcripts."""
        _ = (conversation_id, prompt, blocked_pool)
        raise UnmeasuredCapabilityError(
            AWAITS_SEND,
            "Antigravity continuation send",
            "Delivery channel and desktop coexistence are not measured yet",
        )
