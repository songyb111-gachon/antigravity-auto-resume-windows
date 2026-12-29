"""Golden cases for model-switch decision helpers (`models.py`: direction_for_pool, reading_problem, earlier_reset_for)."""
import sys
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parent))

from antigravity_auto_resume.domain import pools
from antigravity_auto_resume_advanced.engine import models
from compact import save


def make_entry(available, reason, reset_at=None, five_h=None, weekly=None, has_reset=True):
    buckets = []
    for window, left in (("5h", five_h), ("weekly", weekly)):
        if left is not None:
            buckets.append({
                "id": f"b-{window}",
                "window": window,
                "disabled": False,
                "remaining": left,
                "fraction": True,
                "reset_at": 20000.0 if has_reset else None,
            })
    return {
        "available": available,
        "reset_at": reset_at,
        "reason": reason,
        "buckets": buckets,
    }


def direction_cases():
    out = []
    for pool in ("gemini", "claude_gpt", "unknown", "", "other"):
        key, target = models.direction_for_pool(pool)
        out.append({
            "from_pool": pool,
            "wording": None if key is None else str(key),
            "target": target,
        })
    return out


def reading_problem_cases():
    now = 10000.0
    cases = []
    readings = [
        ("none", None),
        ("pending", {
            "gemini": make_entry(None, pools.READING_PENDING),
            "claude_gpt": make_entry(None, pools.READING_PENDING),
        }),
        ("failed", {
            "gemini": make_entry(None, "agy_failed"),
            "claude_gpt": make_entry(None, "agy_failed"),
        }),
        ("spent", {
            "gemini": make_entry(False, "live_reading", reset_at=12000.0, five_h=0.0, weekly=0.5),
            "claude_gpt": make_entry(False, "live_reading", reset_at=11500.0, five_h=0.0, weekly=0.4),
        }),
        ("low_5h", {
            "gemini": make_entry(True, "live_reading", five_h=0.09, weekly=0.80),
            "claude_gpt": make_entry(True, "live_reading", five_h=0.10, weekly=0.80),
        }),
        ("low_weekly", {
            "gemini": make_entry(True, "live_reading", five_h=0.50, weekly=0.05),
            "claude_gpt": make_entry(True, "live_reading", five_h=0.50, weekly=0.25),
        }),
        ("missing_weekly", {
            "gemini": make_entry(True, "live_reading", five_h=0.80, weekly=None),
            "claude_gpt": make_entry(True, "live_reading", five_h=0.80, weekly=0.80),
        }),
        ("good", {
            "gemini": make_entry(True, "live_reading", five_h=0.50, weekly=0.50),
            "claude_gpt": make_entry(True, "live_reading", five_h=0.25, weekly=0.20),
        }),
    ]
    for rname, reading in readings:
        for reading_at in (None, now - 301.0, now - 300.0, now - 50.0, now, now + 1.0, now + 1.5):
            for stop_at in (None, now - 100.0, now - 50.0, now - 10.0):
                for target in ("gemini", "claude_gpt", "unknown"):
                    for min_pct in (10, 25):
                        if reading_at is None and stop_at is not None and min_pct != 10:
                            continue
                        ans = models.reading_problem(reading, reading_at, stop_at, target, min_pct, now)
                        cases.append({
                            "reading_name": rname,
                            "reading": reading,
                            "reading_at": reading_at,
                            "stop_at": stop_at,
                            "target_pool": target,
                            "min_percent": min_pct,
                            "now": now,
                            "expected": ans,
                        })
    # Also test invalid min_percent (0 and 101)
    good = readings[-1][1]
    for min_pct in (0, 101):
        ans = models.reading_problem(good, now - 5.0, now - 10.0, "claude_gpt", min_pct, now)
        cases.append({
            "reading_name": "good",
            "reading": good,
            "reading_at": now - 5.0,
            "stop_at": now - 10.0,
            "target_pool": "claude_gpt",
            "min_percent": min_pct,
            "now": now,
            "expected": ans,
        })
    return cases


def earlier_reset_cases():
    now = 10000.0
    cases = []
    wordings_list = [
        {},
        {"pool_switch_to_claude": "  "},
        {"pool_switch_to_claude": "claude-sonnet"},
        {"pool_switch_to_gemini": "gemini-pro"},
        {"pool_switch_to_claude": "claude-sonnet", "pool_switch_to_gemini": "gemini-pro"},
    ]
    waiting_list = [
        [],
        [{"category": "server_5xx", "blocked_pool": "gemini"}],
        [{"category": "usage_limit", "blocked_pool": "unknown"}],
        [{"category": "usage_limit", "blocked_pool": "gemini"}],
        [{"category": "usage_limit", "blocked_pool": "claude_gpt"}],
        [
            {"category": "usage_limit", "blocked_pool": "gemini"},
            {"category": "usage_limit", "blocked_pool": "claude_gpt"},
        ],
    ]
    readings = [
        None,
        {
            "gemini": make_entry(False, "live_reading", reset_at=10500.0),
            "claude_gpt": make_entry(False, "live_reading", reset_at=10300.0),
        },
        {
            "gemini": make_entry(False, "live_reading", reset_at=9999.0),
            "claude_gpt": make_entry(False, "live_reading", reset_at=10000.0),
        },
        {
            "gemini": make_entry(True, "live_reading", reset_at=10100.0),
            "claude_gpt": make_entry(False, "live_reading", reset_at=None),
        },
        {
            "gemini": make_entry(False, "live_reading", reset_at=10200.0),
            "claude_gpt": make_entry(None, "agy_failed", reset_at=10100.0),
        },
    ]
    for wordings in wordings_list:
        for waiting in waiting_list:
            for reading in readings:
                view = SimpleNamespace(
                    live_quota=lambda refresh=False, r=reading: (0.0, r) if r is not None else (None, None),
                    records_in=lambda _states, w=waiting: w,
                )
                ans = models.earlier_reset_for(view, now, wordings)
                cases.append({
                    "waiting": waiting,
                    "reading": reading,
                    "now": now,
                    "wordings": wordings,
                    "expected": ans,
                })
    return cases


def run():
    save("models_decisions", {
        "directions": direction_cases(),
        "reading_problems": reading_problem_cases(),
        "earlier_resets": earlier_reset_cases(),
    })


if __name__ == "__main__":
    run()
