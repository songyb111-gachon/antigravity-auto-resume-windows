"""Fail-closed Antigravity continuation send channel stub (waits for A-M4, A-M7, A-M8)."""
from __future__ import annotations

from .stubs import UnmeasuredCapabilityError

AWAITS_INTERFACE = ("A-M4", "A-M8")
AWAITS_SEND = ("A-M4", "A-M7")


class AntigravityBackend:
    """Stub transport backend that refuses every send until A-M4, A-M7, and A-M8 settle."""

    def check_interface(self) -> dict:
        """Report channel availability without spawning external binaries."""
        return {
            "available": False,
            "state": "unavailable",
            "reason": "unmeasured:A-M4,A-M8",
            "awaits": AWAITS_INTERFACE,
        }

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
