"""Read-only Antigravity 2.0 conversation source adapter over measured A-M1 storage."""
from __future__ import annotations

from pathlib import Path
from typing import Callable

from ..domain import ids
from . import delivery, errors, history, paths, transcript
from .pools import POOL_UNKNOWN


class AntigravitySource:
    """Read-only adapter exposing Antigravity desktop conversations and pool state.

    All file reads pass through `paths.assert_safe_read_path` (B11 secret guard), and
    failure classification remains fail-closed via `errors.classify_error` until A-M2 settles.
    """

    def __init__(self, home: Path | str | None = None):
        self.home = Path(home) if home is not None else paths.default_home()

    def conversations(self, *, include_subagents: bool = False) -> list[dict]:
        """List desktop conversations, excluding subagents by default (A15)."""
        return history.list_conversations(self.home, include_subagents=include_subagents)

    def read_conversation(self, conversation_id: str) -> dict:
        """Read one conversation's untruncated `transcript_full.jsonl` metadata and turns."""
        return transcript.read_transcript_full(self.home, conversation_id)

    def conversation_pool(self, conversation_id: str) -> tuple[str | None, str]:
        """Return `(conversation_model, conversation_pool)` for `conversation_id`."""
        parsed = self.read_conversation(conversation_id)
        return (parsed["conversation_model"], parsed["conversation_pool"])

    def has_marker(self, conversation_id: str, marker: str) -> bool:
        """Return True iff `marker` appears on a trusted USER_INPUT step in `transcript_full.jsonl`."""
        return delivery.check_marker_in_transcript(self.home, conversation_id, marker)

    def presence_locked(self, conversation_id: str) -> bool:
        """Read-only check whether `presence/<uuid>.lock` currently exists."""
        if not ids.is_uuid(conversation_id):
            return False
        lock_path = paths.assert_safe_read_path(paths.presence_lock(self.home, conversation_id))
        return lock_path.is_file()

    def progress(self, conversation_id: str, after_step_index: int) -> dict:
        """Check whether USER_INPUT or PLANNER_RESPONSE steps exist after `after_step_index`."""
        parsed = self.read_conversation(conversation_id)
        later_turn = any(
            isinstance(turn.get("step_index"), int)
            and not isinstance(turn.get("step_index"), bool)
            and turn["step_index"] > after_step_index
            for turn in parsed["turns"]
        )
        return {
            "later_turn": later_turn,
            "last_step_index": parsed["last_step_index"],
            "markers": tuple(parsed["markers"]),
        }

    def latest_failures(
        self,
        *,
        include_subagents: bool = False,
        classifier: Callable[..., dict] | None = None,
    ) -> list[dict]:
        """Return recoverable non-superseded failures; fails closed with default `errors.classify_error`."""
        classify = errors.classify_error if classifier is None else classifier
        found = []
        for conv in self.conversations(include_subagents=include_subagents):
            conversation_id = conv["conversation_id"]
            parsed = self.read_conversation(conversation_id)
            if not parsed["exists"] or not parsed["errors"]:
                continue
            latest_err = max(
                parsed["errors"],
                key=lambda item: item["step_index"]
                if isinstance(item.get("step_index"), int) and not isinstance(item.get("step_index"), bool)
                else -1,
            )
            err_step = latest_err.get("step_index")
            if isinstance(err_step, int) and not isinstance(err_step, bool):
                superseded = any(
                    isinstance(turn.get("step_index"), int)
                    and not isinstance(turn.get("step_index"), bool)
                    and turn["step_index"] > err_step
                    for turn in parsed["turns"]
                )
                if superseded:
                    continue
            conv_model = latest_err.get("model") or parsed["conversation_model"]
            classified = classify(latest_err, conversation_model=conv_model)
            if not isinstance(classified, dict) or not classified.get("recoverable"):
                continue
            found.append({
                "thread_id": conversation_id,
                "conversation_model": classified.get("conversation_model", conv_model),
                "conversation_pool": classified.get("conversation_pool", parsed["conversation_pool"]),
                "blocked_pool": classified.get("blocked_pool", POOL_UNKNOWN),
                "step_index": err_step,
                "category": classified.get("category"),
                "reset_at": classified.get("reset_at"),
                "uncertain": bool(classified.get("uncertain", False)),
            })
        return found

    def elsewhere(self, home: Path | str) -> "AntigravitySource":
        """Build an `AntigravitySource` pointing at another scratch/desktop home."""
        return type(self)(Path(home))
