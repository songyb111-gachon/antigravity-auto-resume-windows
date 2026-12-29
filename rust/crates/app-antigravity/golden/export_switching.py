"""Golden cases for pool-switch decisions (`advanced/.../engine/poolswitch.py`).

Runs the real `PoolSwitch` with in-memory fakes for `scoped`, ledger, and lister,
and writes every answer to `tests/golden/switching.json`. Pass the unpacked adv013 tree as the only argument.
"""
import sys
from pathlib import Path
from types import SimpleNamespace

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(Path(__file__).resolve().parent), str(root / "src"), str(root / "advanced/src")]

from antigravity_auto_resume.domain import pools, states
from antigravity_auto_resume.domain.plug import DEFER
from antigravity_auto_resume_advanced.engine import models as model_mod, poolswitch
from antigravity_auto_resume_advanced.vocabulary import OptionKey
from compact import save

NOW = 20000.0
GEMINI = "gemini-4-neon-medium"
GEMINI_ALT = "gemini-4-neon-high"
CLAUDE = "claude-opus-5-5-high"
CLAUDE_ALT = "claude-sonnet-4-5-medium"
GPT = "gpt-5"


def make_entry(available, reason, reset_at=None, five_h=None, weekly=None):
    buckets = []
    for window, left in (("5h", five_h), ("weekly", weekly)):
        if left is not None:
            buckets.append({
                "id": f"b-{window}",
                "window": window,
                "disabled": False,
                "remaining": left,
                "fraction": True,
                "reset_at": NOW + 3600.0,
            })
    return {
        "available": available,
        "reset_at": reset_at,
        "reason": reason,
        "buckets": buckets,
    }


def make_reading(kind):
    table = {
        "none": None,
        "pending": {p: make_entry(None, pools.READING_PENDING) for p in ("gemini", "claude_gpt")},
        "failed": {p: make_entry(None, "agy_failed") for p in ("gemini", "claude_gpt")},
        "spent": {p: make_entry(False, "live_reading", reset_at=NOW + 1800.0, five_h=0.0, weekly=0.5) for p in ("gemini", "claude_gpt")},
        "low_5h": {p: make_entry(True, "live_reading", five_h=0.09, weekly=0.80) for p in ("gemini", "claude_gpt")},
        "low_weekly": {p: make_entry(True, "live_reading", five_h=0.50, weekly=0.20) for p in ("gemini", "claude_gpt")},
        "good": {p: make_entry(True, "live_reading", five_h=0.50, weekly=0.50) for p in ("gemini", "claude_gpt")},
    }
    return table[kind]


class FakeLedger:
    def __init__(self, active=None, rows=None, before=None, ours=()):
        self._active = dict(active) if active is not None else None
        self._before, self._ours = before, frozenset(ours)
        self.rows = {k: dict(v) for k, v in (rows or {}).items()}
        self.returned_calls = 0

    def active(self, thread_id, home_key=""):
        return dict(self._active) if self._active is not None else None

    def first_model(self, thread_id, model, *, home_key=""):
        return self._before or model

    def ours(self, thread_id, *, home_key=""):
        return self._ours

    def mark_returned(self, thread_id, home_key="", at=None):
        self.returned_calls += 1
        self._active = None

    def record(self, key, thread_id, *, home_key="", from_model=None, from_pool="",
               to_model="", to_pool="", returning=False, at=None):
        self.rows[key] = {
            "interruption_id": key,
            "thread_id": thread_id,
            "home": home_key,
            "from_model": from_model,
            "from_pool": from_pool,
            "to_model": to_model,
            "to_pool": to_pool,
            "returning": bool(returning),
            "state": "submitting",
            "answer_model": None,
            "verified_at": None,
        }

    def for_interruption(self, key):
        row = self.rows.get(key)
        return dict(row) if row is not None else None

    def update(self, key, **fields):
        self.rows[key].update(fields)

    def waiting(self):
        return self._active is not None

    def unverified(self):
        return [dict(r) for r in self.rows.values()
                if r["state"] in ("submitting", "sent")]


class FakeScoped:
    def __init__(self, *, now=NOW, armed=True, options=None, wordings=None, ledger=None):
        self._now = now
        self._armed = armed
        self._options = dict(options or {})
        self._wordings = dict(wordings or {})
        self.pool_switches = ledger if ledger is not None else FakeLedger()
        self.counts = []

    def now(self):
        return self._now

    def stored_on(self):
        return self._armed

    def options(self):
        return dict(self._options)

    def wordings(self):
        return dict(self._wordings)

    def count(self, code):
        self.counts.append(code)


class FakeLister:
    def __init__(self, status, listed, fresh_taken_at=NOW):
        self._status = status
        self._listed = dict(listed) if listed is not None else None
        self._fresh_taken_at = fresh_taken_at
        self.list_calls = 0
        self.fresh_calls = 0

    def list_models(self, now=None, *, refresh=True):
        self.list_calls += 1
        return self._status, (dict(self._listed) if self._listed is not None else None)

    def fresh(self, now=None):
        self.fresh_calls += 1
        if self._status == "listing_unavailable" or self._listed is None:
            return "listing_unavailable", None
        at = NOW if now is None else now
        if at < self._fresh_taken_at - 1 or at - self._fresh_taken_at > model_mod.CACHE_SECONDS:
            return "listing_stale", None
        return "ok", dict(self._listed)

    def name(self, model):
        if self._listed is None:
            return model
        return self._listed.get(model, model)


def run_decide_case(name, *, model_due=False, blocked_pool="gemini", conversation_model=GEMINI,
                    primary_home=True, relay_takes_model=True, reading_kind="good",
                    reading_at=NOW - 10.0, stop_at=NOW - 60.0, min_percent=None,
                    return_mode=None, wordings=None, active=None, before=None, ours=(),
                    lister_status="ok", listed=None):
    options = {}
    if min_percent is not None:
        options[OptionKey.POOL_MIN_PERCENT] = min_percent
    if return_mode is not None:
        options[OptionKey.POOL_RETURN_MODE] = return_mode
    if wordings is None:
        wordings = {"pool_switch_to_claude": CLAUDE, "pool_switch_to_gemini": GEMINI}
    if listed is None and lister_status == "ok":
        listed = {GEMINI: "Gemini", CLAUDE: "Claude", GPT: "GPT"}
    ledger = FakeLedger(active=active, before=before, ours=ours)
    scoped = FakeScoped(now=NOW, options=options, wordings=wordings, ledger=ledger)
    lister = FakeLister(lister_status, listed)
    ps = poolswitch.PoolSwitch(SimpleNamespace(home=None), lister=lister)
    ps.bind(scoped)
    reading = make_reading(reading_kind)
    key = "a" * 64
    record = {
        "interruption_id": key,
        "thread_id": "12345678-1234-4234-8234-123456789abc",
        "home_key": "",
        "model_due": model_due,
        "blocked_pool": blocked_pool,
        "conversation_model": conversation_model,
        "primary_home": primary_home,
        "relay_takes_model": relay_takes_model,
        "live_reading": reading,
        "reading_at": reading_at,
        "completed_at": stop_at,
        "detected_at": stop_at,
    }
    ans = ps.model(record)
    if ans is DEFER:
        offer_out = None
    else:
        pending = ps._pending[key]
        offer_out = {
            "model": ans.model,
            "pool": ans.pool,
            "from_model": pending["from_model"],
            "from_pool": pending["from_pool"],
            "returning": pending["returning"],
            "early": ans.early,
            "min_percent": ans.min_percent,
        }
    return {
        "name": name,
        "model_due": model_due,
        "blocked_pool": blocked_pool,
        "conversation_model": conversation_model,
        "before": before,
        "ours": list(ours),
        "primary_home": primary_home,
        "relay_takes_model": relay_takes_model,
        "reading": reading,
        "reading_at": reading_at,
        "stop_at": stop_at,
        "now": NOW,
        "min_percent": min_percent,
        "return_mode": return_mode,
        "wordings": wordings,
        "active": active,
        "lister_status": lister_status,
        "listed": listed,
        "expected": {
            "offer": offer_out,
            "counted": scoped.counts[0] if scoped.counts else None,
            "mark_returned": ledger.returned_calls > 0,
            "lister_asked": lister.list_calls > 0,
        },
    }


def decide_cases():
    out = []
    # Both pools happy path + CLI home (primary_home=False with relay_takes_model=False)
    out.append(run_decide_case("switch_gemini_to_claude"))
    out.append(run_decide_case("switch_claude_to_gemini", blocked_pool="claude_gpt", conversation_model=CLAUDE))
    out.append(run_decide_case("switch_to_gpt", wordings={"pool_switch_to_claude": GPT}))
    out.append(run_decide_case("switch_cli_home_ignores_relay", primary_home=False, relay_takes_model=False))
    out.append(run_decide_case("switch_mismatched_from_model_cleared", conversation_model=CLAUDE))
    out.append(run_decide_case("switch_missing_from_model", conversation_model=None))
    out.append(run_decide_case("switch_custom_min_25", min_percent=25))
    out.append(run_decide_case("switch_invalid_min_0_defaults_10", min_percent=0))
    out.append(run_decide_case("switch_invalid_min_99_defaults_10", min_percent=99))
    out.append(run_decide_case("switch_unknown_blocked_pool", blocked_pool="unknown"))

    # No pick
    out.append(run_decide_case("no_pick_gemini", wordings={}))
    out.append(run_decide_case("no_pick_whitespace", wordings={"pool_switch_to_claude": "   "}))
    out.append(run_decide_case("no_pick_claude", blocked_pool="claude_gpt", conversation_model=CLAUDE, wordings={"pool_switch_to_claude": CLAUDE}))

    # Wrong pool prefix
    out.append(run_decide_case("wrong_prefix_gemini_for_claude", wordings={"pool_switch_to_claude": GEMINI}))
    out.append(run_decide_case("wrong_prefix_claude_for_gemini", blocked_pool="claude_gpt", conversation_model=CLAUDE,
                               wordings={"pool_switch_to_gemini": CLAUDE}))
    out.append(run_decide_case("wrong_prefix_invalid_id", wordings={"pool_switch_to_claude": "-bad"}))

    # Relay unsupported
    out.append(run_decide_case("relay_false", relay_takes_model=False))
    out.append(run_decide_case("relay_none", relay_takes_model=None))

    # Reading problems (lister must NOT be asked)
    out.append(run_decide_case("reading_none", reading_kind="none", reading_at=None))
    out.append(run_decide_case("reading_pending", reading_kind="pending", reading_at=None))
    out.append(run_decide_case("reading_failed", reading_kind="failed"))
    out.append(run_decide_case("reading_old", reading_at=NOW - 301.0))
    out.append(run_decide_case("reading_clock_back", reading_at=NOW + 2.0))
    out.append(run_decide_case("reading_before_stop", reading_at=NOW - 70.0, stop_at=NOW - 60.0))
    out.append(run_decide_case("reading_both_spent", reading_kind="spent"))
    out.append(run_decide_case("reading_below_threshold_10", reading_kind="low_5h"))
    out.append(run_decide_case("reading_below_threshold_25", reading_kind="low_weekly", min_percent=25))
    out.append(run_decide_case("reading_exact_threshold_20_passes", reading_kind="low_weekly", min_percent=20))

    # Lister outcomes (reading is good, so lister IS asked)
    out.append(run_decide_case("lister_unavailable", lister_status="listing_unavailable", listed=None))
    out.append(run_decide_case("lister_stale", lister_status="listing_stale", listed=None))
    out.append(run_decide_case("lister_model_left", listed={GEMINI: "Gemini", CLAUDE_ALT: "Alt"}))

    # Active switch: early return during _decide_switch (pool B also hit limit before reset)
    active_g_to_c = {"from_model": GEMINI, "from_pool": "gemini", "to_model": CLAUDE, "to_pool": "claude_gpt"}
    active_c_to_g = {"from_model": CLAUDE, "from_pool": "claude_gpt", "to_model": GEMINI, "to_pool": "gemini"}
    out.append(run_decide_case("early_return_to_gemini", blocked_pool="claude_gpt", conversation_model=CLAUDE,
                               wordings={}, active=active_g_to_c))
    out.append(run_decide_case("early_return_to_claude", blocked_pool="gemini", conversation_model=GEMINI,
                               wordings={}, active=active_c_to_g))
    out.append(run_decide_case("early_return_stay_uses_pick", blocked_pool="claude_gpt", conversation_model=CLAUDE,
                               return_mode=model_mod.RETURN_STAY, wordings={"pool_switch_to_gemini": GEMINI_ALT},
                               active=active_g_to_c))
    out.append(run_decide_case("early_return_stay_no_pick", blocked_pool="claude_gpt", conversation_model=CLAUDE,
                               return_mode=model_mod.RETURN_STAY, wordings={}, active=active_g_to_c))
    out.append(run_decide_case("early_return_user_picked_other_uses_pick", blocked_pool="claude_gpt",
                               conversation_model=CLAUDE_ALT, wordings={"pool_switch_to_gemini": GEMINI_ALT},
                               active=active_g_to_c))

    # Due return (_decide_return, model_due=True): early MUST be False
    out.append(run_decide_case("due_return_to_gemini", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=CLAUDE, wordings={}, active=active_g_to_c))
    out.append(run_decide_case("due_return_to_claude", model_due=True, blocked_pool="gemini",
                               conversation_model=GEMINI, wordings={}, active=active_c_to_g))
    out.append(run_decide_case("due_return_conv_model_none", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=None, wordings={}, active=active_g_to_c))
    out.append(run_decide_case("due_return_no_active", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=CLAUDE, active=None))
    out.append(run_decide_case("due_return_stay_mode", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=CLAUDE, return_mode=model_mod.RETURN_STAY, active=active_g_to_c))
    out.append(run_decide_case("due_return_missing_from_model", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=CLAUDE,
                               active={"from_model": None, "from_pool": "gemini", "to_model": CLAUDE, "to_pool": "claude_gpt"}))
    out.append(run_decide_case("due_return_already_on_first_marks_returned", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=GEMINI, active=active_g_to_c))
    out.append(run_decide_case("due_return_user_picked_other", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=CLAUDE_ALT, active=active_g_to_c))
    out.append(run_decide_case("due_return_relay_unsupported", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=CLAUDE, relay_takes_model=False, active=active_g_to_c))
    out.append(run_decide_case("due_return_below_threshold", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=CLAUDE, reading_kind="low_5h", active=active_g_to_c))
    out.append(run_decide_case("due_return_model_not_listed", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=CLAUDE, listed={CLAUDE: "Claude"}, active=active_g_to_c))
    out.append(run_decide_case("due_return_cli_home", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=CLAUDE, primary_home=False, relay_takes_model=False,
                               active=active_g_to_c))

    # Another capability of this edition put the conversation on its model: nobody picked that one.
    out.append(run_decide_case("switch_names_the_model_before_ours", conversation_model=GEMINI_ALT, before=GEMINI,
                               ours=(GEMINI, GEMINI_ALT)))
    out.append(run_decide_case("early_return_from_a_model_of_ours", blocked_pool="claude_gpt", conversation_model=CLAUDE_ALT,
                               before=CLAUDE, ours=(GEMINI, CLAUDE, CLAUDE_ALT), wordings={}, active=active_g_to_c))
    out.append(run_decide_case("due_return_from_a_model_of_ours", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=CLAUDE_ALT, ours=(GEMINI, CLAUDE, CLAUDE_ALT), wordings={}, active=active_g_to_c))
    out.append(run_decide_case("due_return_from_a_model_nobody_of_ours_named", model_due=True, blocked_pool="claude_gpt",
                               conversation_model=GPT, ours=(GEMINI, CLAUDE, CLAUDE_ALT), wordings={}, active=active_g_to_c))
    return out


def recheck_cases():
    out = []
    active_g_to_c = {"from_model": GEMINI, "from_pool": "gemini", "to_model": CLAUDE, "to_pool": "claude_gpt"}
    full_list = {GEMINI: "Gemini", CLAUDE: "Claude"}
    def rc(name, **over):
        cfg = dict(armed=True, from_pool="gemini", target_pool="claude_gpt", model=CLAUDE,
                   returning=False, return_mode=1, active=None,
                   wordings={"pool_switch_to_claude": CLAUDE}, status="ok", listed=full_list, taken_at=NOW - 10.0)
        cfg.update(over)
        return name, cfg
    combos = [
        rc("ok_switch"),
        rc("ok_return", from_pool="claude_gpt", target_pool="gemini", model=GEMINI, returning=True, active=active_g_to_c, wordings={}),
        rc("ok_edge_600s", taken_at=NOW - 600.0),
        rc("ok_edge_clock_jitter", taken_at=NOW + 1.0),
        rc("disarmed", armed=False),
        rc("wrong_prefix", model=GEMINI, wordings={"pool_switch_to_claude": GEMINI}),
        rc("pick_changed", wordings={"pool_switch_to_claude": CLAUDE_ALT}),
        rc("pick_cleared", wordings={}),
        rc("return_stay_mode", from_pool="claude_gpt", target_pool="gemini", model=GEMINI, returning=True, return_mode=2, active=active_g_to_c, wordings={}),
        rc("return_no_active", from_pool="claude_gpt", target_pool="gemini", model=GEMINI, returning=True, active=None, wordings={}),
        rc("return_different_from", from_pool="claude_gpt", target_pool="gemini", model=GEMINI_ALT, returning=True, active=active_g_to_c, wordings={}, listed={GEMINI_ALT: "Alt"}),
        rc("listing_unavailable", status="listing_unavailable", listed=None, taken_at=NOW),
        rc("listing_stale", taken_at=NOW - 601.0),
        rc("listing_clock_back", taken_at=NOW + 1.5),
        rc("model_not_in_fresh", listed={GEMINI: "Gemini"}),
    ]
    for name, cfg in combos:
        ledger = FakeLedger(active=cfg["active"])
        scoped = FakeScoped(now=NOW, armed=cfg["armed"],
                            options={OptionKey.POOL_RETURN_MODE: cfg["return_mode"]},
                            wordings=cfg["wordings"], ledger=ledger)
        lister = FakeLister(cfg["status"], cfg["listed"], fresh_taken_at=cfg["taken_at"])
        ps = poolswitch.PoolSwitch(SimpleNamespace(home=None), lister=lister)
        ps.bind(scoped)
        ok = ps._recheck(
            from_pool=cfg["from_pool"], target_pool=cfg["target_pool"], model=cfg["model"],
            returning=cfg["returning"], thread_id="12345678-1234-4234-8234-123456789abc", home_key="",
        )
        assert lister.list_calls == 0, "recheck must never spawn"
        out.append({
            "name": name,
            "armed": cfg["armed"],
            "from_pool": cfg["from_pool"],
            "target_pool": cfg["target_pool"],
            "model": cfg["model"],
            "returning": cfg["returning"],
            "return_mode": cfg["return_mode"],
            "active": cfg["active"],
            "wordings": cfg["wordings"],
            "listed": cfg["listed"] if cfg["status"] == "ok" else None,
            "taken_at": cfg["taken_at"],
            "now": NOW,
            "expected": ok,
        })
    return out


def moved_and_verify_cases():
    moved_out = []
    key = "b" * 64
    tid = "12345678-1234-4234-8234-123456789abc"

    # Pending -> submitting transitions
    for name, has_pending, sending in (
        ("pending_matches_submitting", True, CLAUDE),
        ("pending_mismatched_sending", True, GEMINI),
        ("pending_none_sending", True, None),
        ("no_pending_submitting", False, CLAUDE),
    ):
        ledger = FakeLedger()
        scoped = FakeScoped(now=NOW, ledger=ledger)
        ps = poolswitch.PoolSwitch(SimpleNamespace(home=None), lister=FakeLister("ok", {CLAUDE: "Claude"}))
        ps.bind(scoped)
        if has_pending:
            ps._pending[key] = {
                "thread_id": tid, "home_key": "", "from_model": GEMINI, "from_pool": "gemini",
                "to_model": CLAUDE, "to_pool": "claude_gpt", "returning": False,
            }
        ps.moved({"interruption_id": key, "sending_model": sending}, "submitting")
        row = ledger.for_interruption(key)
        moved_out.append({
            "name": name,
            "kind": "pending" if has_pending else "none",
            "to_model": CLAUDE if has_pending else None,
            "row_state": None,
            "record_state": "submitting",
            "sending_model": sending,
            "expected": row["state"] if row is not None else None,
        })

    # Recorded row state transitions
    record_states = sorted(states.WAITING) + ["queued", "cancelled", "superseded", "submission_unknown", "stopped_by_user"]
    for row_state in ("submitting", "sent", "cancelled", "verified", "mismatched"):
        for rstate in record_states:
            ledger = FakeLedger(rows={key: {
                "interruption_id": key, "thread_id": tid, "home": "",
                "from_model": GEMINI, "from_pool": "gemini", "to_model": CLAUDE, "to_pool": "claude_gpt",
                "returning": False, "state": row_state,
            }})
            scoped = FakeScoped(now=NOW, ledger=ledger)
            ps = poolswitch.PoolSwitch(SimpleNamespace(home=None), lister=FakeLister("ok", {CLAUDE: "Claude"}))
            ps.bind(scoped)
            ps.moved({"interruption_id": key}, rstate)
            after = ledger.for_interruption(key)["state"]
            moved_out.append({
                "name": f"{row_state}_on_{rstate}",
                "kind": "recorded",
                "to_model": CLAUDE,
                "row_state": row_state,
                "record_state": rstate,
                "sending_model": None,
                "expected": after if after != row_state else None,
            })

    # Verify cases across row states, returning flag, and answer models
    verify_out = []
    for row_state in ("submitting", "sent", "verified", "mismatched", "cancelled"):
        for returning in (False, True):
            for ans_name, answer in (
                ("none", None),
                ("empty", ""),
                ("blank", "  \t\n "),
                ("match", CLAUDE),
                ("match_trimmed", f"  {CLAUDE} \r\n"),
                ("mismatch", GEMINI),
            ):
                ledger = FakeLedger(rows={key: {
                    "interruption_id": key, "thread_id": tid, "home": "",
                    "from_model": GEMINI, "from_pool": "gemini", "to_model": CLAUDE, "to_pool": "claude_gpt",
                    "returning": returning, "state": row_state,
                }})
                scoped = FakeScoped(now=NOW, ledger=ledger)
                ps = poolswitch.PoolSwitch(SimpleNamespace(home=None), lister=FakeLister("ok", {CLAUDE: "Claude", GEMINI: "Gemini"}))
                ps.bind(scoped)
                trip = ps.moved({"interruption_id": key, "answer_model": answer}, "turn_completed")
                after = ledger.for_interruption(key)
                notices = ps.notices()
                verify_out.append({
                    "name": f"{row_state}_{'ret' if returning else 'sw'}_{ans_name}",
                    "row_state": row_state,
                    "to_model": CLAUDE,
                    "returning": returning,
                    "answer_model": answer,
                    "expected": {
                        "new_state": after["state"] if after["state"] != row_state else None,
                        "answer_model": after.get("answer_model"),
                        "mark_returned": ledger.returned_calls > 0,
                        "count": scoped.counts[0] if scoped.counts else None,
                        "notice": notices[0]["kind"] if notices else None,
                        "trip": str(trip) if trip is not None else None,
                    },
                })
    return moved_out, verify_out


def run():
    moved, verify = moved_and_verify_cases()
    save("switching", {
        "decide": decide_cases(),
        "recheck": recheck_cases(),
        "moved": moved,
        "verify": verify,
    })


if __name__ == "__main__":
    run()
