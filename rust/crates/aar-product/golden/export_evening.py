"""Rebuild tests/joined/upgrade.sql with 0.1.4 in an empty scratch directory."""
from contextlib import closing
from pathlib import Path
import sys

from antigravity_auto_resume.antigravity.passed import step_turn_id
from antigravity_auto_resume.domain import errors
from antigravity_auto_resume.store import Store

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "fixtures/published"))
from make_published import _dump_sqlite

START = 1797768000.0  # app::EVENING, the time of the second user step


def export(directory):
    directory.mkdir()
    with closing(Store(directory, migrate=True, clock=lambda: START)) as store:
        store.set_enabled(True, START - 100)
        for n in range(1, 9):
            thread = f"0a1b2c3d-0001-4000-8000-{n:012x}"
            reset = START + (7200 if n == 8 else 3600 if n == 1 else 600)
            pool = "claude_gpt" if n == 8 else "gemini"
            # The stable identity uses user step 2's time, while the error is step 3.
            row = dict(thread_id=thread, turn_id=step_turn_id(thread, 3), ordinal=3,
                       started_at=START, completed_at=START + 2, reset_at=reset,
                       limit_type="five_hour", uncertain=False)
            key = errors.identify(dict(row, identity_at=START))
            assert store.register(dict(row, interruption_id=key), START + 10, next_retry_at=reset,
                                  user_turn_id=step_turn_id(thread, 2),
                                  conversation_pool=pool, blocked_pool=pool)
            if n in (3, 4, 5):
                assert store.reserve(key, START + 700)
            if n == 5:
                assert store.correlate(key, step_turn_id(thread, 4), START + 710, status="inProgress")
                store.update(key, at=START + 720, state="turn_completed", recovery_turn_status="completed")
                store.update(key, at=START + 730, state="recovered", outcome_at=START + 730)
            if n == 6:
                store.cancel_interruption(key, START + 20, actor="gui")
            if n == 7:
                store.set_thread_enabled(thread, False, at=START + 20)
    _dump_sqlite(directory / "state.sqlite", directory / "upgrade.sql")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("generation requires Python assertions")
    export(Path(sys.argv[1]))
