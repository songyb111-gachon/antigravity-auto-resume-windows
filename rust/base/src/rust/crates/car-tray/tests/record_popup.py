"""Record SurfaceJob popup, card and protocol cases without any GUI."""
import json
import math
from pathlib import Path
import sys
import time
from types import SimpleNamespace
from unittest.mock import patch

from test_surface_parity import SurfaceJob
from codex_auto_resume import interface
from codex_auto_resume.ui.popup import PopupModel


def view(locale):
    now = 1800000000.
    strings = interface.STRINGS[locale]
    model = PopupModel(strings)
    rows = [
        dict(interruption_id="7"*64, thread_id="t1", category="usage_limit", name="example-project",
             state="waiting_reset", reset_at=now+2540, eligible_at=now+2540),
        dict(interruption_id="8"*64, thread_id="t2", category="network_transient", name="example-service",
             state="waiting_backoff", eligible_at=now+95),
    ]
    status = dict(enabled=True, watcher_running=True, watcher=dict(running=True, ticking=True, engine_state="ready"))
    model.apply_outcome(("read",), ("ok", dict(rows=rows, status=status)), now)
    return strings, model.view(now)


def card_view(locale):
    from codex_auto_resume import l10n, notice_card, notifier, notify
    previous = l10n.preference()
    try:
        l10n.set_preference(locale)
        with patch.object(notify, "_local_time", lambda when: time.strftime("%H:%M", time.gmtime(when))):
            notice = notifier.build("interruption", dict(thread_id="11111111-1111-7111-8111-111111111111",
                                    interruption_id="1"*64, reset_at=1800002540., category="usage_limit"),
                                    dict(name="example-project", project=None, cwd_basename=None))
            return notice_card.view(notice)
    finally:
        l10n.set_preference(previous)


def records():
    with patch.dict(sys.modules, make_screenshots=SimpleNamespace(POPUP_NOW=1800000000., popup_view=view, card_view=card_view)):
        job = SurfaceJob()
        job.popup()
        job.card()
        job.place()
        job.popup_motion()
        job.menu()
        job.tip()
        job.paint()
        job.shape()
        job.DAY_MOMENTS = [333.3]
        job.DAY_WITHIN = [[40.0, 120.5]]
        job.days()
    yield {"surface": "bidi", "texts": [".. 가나다", "123 مرحبا", "!!", "abc"], "id": "bidi/mixed",
           "expected": ["L", "R", None, "L"]}
    for key, table in job.stand_in.job_tables().items():
        yield {"name": key, "table": table}
    for case in job.cases:
        if case["surface"] == "paint" and case["id"] not in {
            "paint/popup/picture/en/1.5", "paint/card/three/ko/1.5", "paint/tip/metered/ar/1.5",
        }:
            continue
        if case["surface"] == "days":
            if case["look"] != "birthday":
                continue
            expected = job.expected[case["id"]]
            yield dict(case, points=case["points"][::37], expected=dict(expected, marks=expected["marks"][::37]))
            continue
        if case["surface"] in ("tip", "menu"):
            if case["locale"] != "en" or case["scale"] != 1.0:
                continue
            if "strings" in case:
                case = dict(case, strings={"popup.a11y_press": case["strings"]["popup.a11y_press"]})
        expected = job.expected[case["id"]]
        if case["surface"] == "card_life":
            # An infinite hold has no JSON number. Use the job's own input spelling.
            expected = [[*row[:3], "inf" if math.isinf(row[3]) else row[3], *row[4:]] for row in expected]
        yield dict(case, expected=expected)


if __name__ == "__main__":
    lines = [json.dumps(row, ensure_ascii=False, separators=(",", ":"), allow_nan=False) for row in records()]
    Path(__file__).with_name("popup.jsonl").write_bytes(("\n".join(lines) + "\n").encode("utf-8"))
