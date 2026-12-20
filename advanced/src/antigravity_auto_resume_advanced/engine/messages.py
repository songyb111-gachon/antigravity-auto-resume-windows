# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""A person's queued messages into Antigravity conversations: prompt_queue at P2 (v0.1.2).

engine/queued.py says which message of each conversation is due. Here is what holds one back:

* A recovery of its conversation that is not over: the recovery goes first, and the message once its turn has ended.
* A turn that runs. A message never goes into a running turn, and Antigravity has no queue that was measured to take one,
  so "after this turn" waits for that turn's end here. A message stored with v0.6.26's other choice waits the same way.
* What cannot be read: unknown never sends.

The first two waits are the product's own, so a message loses none of its day by them - a weekly limit may take several.

Core does the rest with its own checks, and sends each message once (engine/plugrecords.py).
"""
from __future__ import annotations

from antigravity_auto_resume.domain import states

from ..vocabulary import PromptReason, PromptState, PromptTrigger
from .queued import Queue

# A recovery that is not over: it waits, is being sent, or its turn is still watched.
UNFINISHED = states.STATES - states.TERMINAL
# How far the day of a message held so may fall behind before it is moved on.
MOVE_AFTER = 3600


class MessageQueue(Queue):
    """The capability's code where its messages go to Antigravity."""
    __slots__ = ("_turns",)

    def __init__(self, paths, *, turns=None):
        super().__init__(paths)
        self._turns = turns

    def records(self, view):
        if self._scoped is not None and self._scoped.prompts.on():
            try:
                self._keep(self._scoped.prompts, view)
            except Exception:                        # noqa: BLE001 - tried again at the next P2
                pass
        return super().records(view)

    def _keep(self, handle, view) -> None:
        """The day a message has to go in does not run while its conversation's recovery is not over or its turn runs."""
        now, seen, busy = handle.now(), set(), self._recovering(view)
        for row in handle.prompts(pending=True):
            if row["thread_id"] in seen:
                continue
            seen.add(row["thread_id"])
            if (row["trigger"] != PromptTrigger.RECURRING and row["state"] in (PromptState.WAITING, PromptState.READY)
                    and row["due_at"] is not None and now - row["due_at"] >= MOVE_AFTER
                    and (row["thread_id"] in busy or self._running(row["thread_id"]))):
                handle.change(row["prompt_id"], due_at=now)

    @staticmethod
    def _recovering(view) -> set:
        return {record["thread_id"] for record in view.records_in(UNFINISHED)}

    def _running(self, thread):
        """Whether the conversation's latest turn runs now, or None where that cannot be said."""
        try:
            from .powertasks import Turns
            latest = (self._turns or Turns(self.paths)).latest(thread)
        except Exception:                            # noqa: BLE001 - unreadable is unknown
            return None
        if latest is None:
            return False
        return None if latest.status is None else latest.status == "inProgress"

    def _waits(self, row, view) -> bool:
        return row["thread_id"] in self._recovering(view) or self._running(row["thread_id"]) is not False

    def _held(self, handle, row, view) -> tuple:
        if row["thread_id"] in self._recovering(view):
            return True, False
        running = self._running(row["thread_id"])
        if running and row["reason"] != PromptReason.TURN_RUNNING:
            handle.change(row["prompt_id"], reason=PromptReason.TURN_RUNNING)
        return running is not False, running is None and row["trigger"] != PromptTrigger.RECURRING


def make(paths) -> MessageQueue:
    return MessageQueue(paths)
