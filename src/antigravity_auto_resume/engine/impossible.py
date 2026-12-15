"""Whether recovery cannot work here: a judge of the watcher's own looks on Antigravity.

An update - of Antigravity or its plugin copy - can leave every waiting recovery waiting for ever under a word that is
not true: retrying after a relay contract mismatch, or waiting on a quota reading `agy usage --json` answered in a shape
this version does not know. Each look of the watcher is put here as a handful of facts it already has, and when one of
the rules below has held long enough, one word says so to a person. It never sends, never holds anything back and never
decides that a conversation is ready: every gate runs as it did.

The recovery rules, each judged only while the Antigravity relay is on and a record waits for it:

    relay_refuses    a due record waits after a send refusal (`queue_process_not_started` or `thread_submission_cooldown`)
                     and the running relay generation's last answer is an incurable refusal (contract mismatch or broken
                     `agentapi` launch, not an ordinary stop/disable/busy refusal)
    usage_protocol   a record has waited 30 minutes on a quota reading `agy usage --json` answered in a shape this version
                     does not know or timed out on (engine/outcome.py, the usage_probe_broken_* reasons)

and the detection rules, judged while the Antigravity relay is on, whether or not anything waits:

    engine_missing       no Antigravity adapter could be built (with readable settings), 3 ticks running
    history_unreadable   Antigravity's history could not be read for detection, 3 ticks running

What keeps it from crying wolf: nothing is judged while the relay is not on; ordinary waits (quota exhausted, relay off,
missing `agy`, signed-out account, stopping/disabled relay) never match; a recovery rule holds only over HOLD_SECONDS
(or USAGE_HOLD_SECONDS) of looks at most GAP_SECONDS apart, at least LOOKS of them; and a rule is cleared by the first
look that does not find it.

Pure: the facts are handed in (runtime/loop.py gathers them), and the clock is the caller's.
"""
from __future__ import annotations

# The words themselves, and what the watcher writes of them beside its heartbeat, are domain/public.py's: a surface
# reads them there without importing the engine.
from ..domain.public import DETECTION_RULES, RECOVERY_RULES, WORDS  # noqa: F401

# How long a recovery rule holds before it is said, and usage_protocol's, which waits on usage reads a limit spaces out.
HOLD_SECONDS = 600.0
USAGE_HOLD_SECONDS = 1800.0
# Looks further apart than this - a PC that slept, a watcher that was busy - start the count again.
GAP_SECONDS = 300.0
# The fewest looks a recovery rule must hold on; and the ticks running a detection rule must.
LOOKS = 5
TICKS = 3
# How often the watcher looks for the recovery rules.
LOOK_EVERY_SECONDS = 60.0

# The reasons a record waits under after the relay refused a send: `queue_process_not_started` right after the refusal,
# and `thread_submission_cooldown` while the 15-minute claim cooldown holds it between retries (engine/delivery.py,
# engine/dispatch.py).
RELAY_WAIT_REASONS = frozenset({"queue_process_not_started", "thread_submission_cooldown"})
# Relay refusals (antigravity/relay.py NOT_STARTED) that no waiting can cure: a contract mismatch between the watcher
# and the plugin's sidecar copy, or a broken `agentapi` launch. Ordinary refusals (stopping, disabled, app_exited,
# consent, conversation_unavailable, relay_changed, text, conversation_id, timestamp, expired, withdrawn) are excluded.
RELAY_REFUSAL_OUTCOMES = frozenset({
    "refused:agentapi_unavailable",
    "refused:format",
    "refused:launch",
    "refused:request_id",
    "refused:unbound",
})
USAGE_BROKEN_REASONS = frozenset({"usage_probe_broken_answer", "usage_probe_broken_request",
                                  "usage_probe_broken_start"})

# Which way an `agy usage --json` reading broke (antigravity/quota.py -> antigravity/usage.py -> domain/pools.py):
# output in a shape this version cannot read (`agy_output_unreadable`, `pool_absent`, `no_binding_bucket`) or no answer
# in time (`agy_timeout`). Missing `agy` (`agy_missing`), a refresh in flight (`agy_reading_pending`), and `agy_failed`
# (which also covers a signed-out account or backend failure because `run_agy` collapses non-zero exits) stay
# `usage_unknown` and never trigger `usage_protocol`.
_USAGE_BROKEN = {
    "agy_output_unreadable": "usage_probe_broken_answer",
    "pool_absent": "usage_probe_broken_answer",
    "no_binding_bucket": "usage_probe_broken_answer",
    "agy_timeout": "usage_probe_broken_start",
}


def usage_reason(limits, results=None):
    """The reason a record waits on a usage read that said neither available nor not (`limits`, the pool's usage
    answer): a usage_probe_broken_* reason where `agy usage --json` answered in an unknown shape or timed out, else
    usage_unknown."""
    _ = results
    reason = limits.get("reason") if isinstance(limits, dict) else None
    return _USAGE_BROKEN.get(reason, "usage_unknown")


def recovery_facts(*, reasons, relay_outcome=None, relay_identity_matches=False):
    """{rule: True | False} for one look, from what was read: `reasons`, the waiting records' reasons; `relay_outcome`,
    the running relay's last send answer; `relay_identity_matches`, whether that answer came from the relay generation
    currently on."""
    seen = frozenset(reasons) if reasons else frozenset()
    refuses = (bool(seen & RELAY_WAIT_REASONS) and relay_identity_matches is True
               and relay_outcome in RELAY_REFUSAL_OUTCOMES)
    usage = bool(seen & USAGE_BROKEN_REASONS)
    return {"relay_refuses": refuses, "usage_protocol": usage}


class Judge:
    """The watcher's judge of its own looks: `look` for the recovery rules, `tick` for the detection rules, and `word`,
    the one word to say now or None."""

    def __init__(self):
        self._since = {}            # rule -> (first time, looks, last time)
        self._ticks = dict.fromkeys(DETECTION_RULES, 0)

    def look(self, now, app_runs, facts):
        """One look for the recovery rules. `facts` maps a rule to True (it holds), False or None (not judged); a rule
        not named, and every rule where the app does not run, is not judged - and neither keeps its count."""
        for rule in RECOVERY_RULES:
            found = facts.get(rule) if app_runs is True else None
            if found is not True:
                self._since.pop(rule, None)
                continue
            first, looks, last = self._since.get(rule, (now, 0, now))
            if now - last > GAP_SECONDS or now < last:
                first, looks = now, 0
            self._since[rule] = (first, looks + 1, now)

    def tick(self, app_runs, facts):
        """One tick for the detection rules: `facts` maps engine_missing and history_unreadable to whether each was
        met this tick. Counted only while the app runs; a tick that did not meet one starts it again."""
        for rule in DETECTION_RULES:
            self._ticks[rule] = self._ticks[rule] + 1 if app_runs is True and facts.get(rule) is True else 0

    def word(self, now):
        """The word to say now - "detection_blocked:<rule>" or "recovery_blocked:<rule>", the first of WORDS that
        holds - or None."""
        for rule in DETECTION_RULES:
            if self._ticks[rule] >= TICKS:
                return "detection_blocked:" + rule
        for rule in RECOVERY_RULES:
            held = self._since.get(rule)
            hold = USAGE_HOLD_SECONDS if rule == "usage_protocol" else HOLD_SECONDS
            if held is not None and held[1] >= LOOKS and now - held[0] >= hold:
                return "recovery_blocked:" + rule
        return None
