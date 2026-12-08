"""Shared exception for unmeasured Antigravity 2.0 capabilities."""
from __future__ import annotations


class UnmeasuredCapabilityError(RuntimeError):
    """Raised when an unmeasured Antigravity operation is called (fail-closed)."""

    def __init__(self, measurement_ids: tuple[str, ...], capability: str, detail: str = ""):
        self.measurement_ids = tuple(measurement_ids)
        self.capability = str(capability)
        self.detail = str(detail)
        joined = ", ".join(self.measurement_ids)
        message = f"{self.capability} is disabled pending measurement {joined}"
        if self.detail:
            message = f"{message}: {self.detail}"
        super().__init__(message)
