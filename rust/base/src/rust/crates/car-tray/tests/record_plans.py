"""Regenerate plans.jsonl from the reference layout functions, without a renderer.

Run from the repository root with PYTHONPATH=src;tests. The row needs only
a synthetic waiting task, and all the text measurements are SurfaceJob's.
"""
import json
from pathlib import Path
import sys
from types import SimpleNamespace
from unittest.mock import patch

from test_surface_parity import SurfaceJob
import test_tray_tipcard as tips
from codex_auto_resume import interface
from codex_auto_resume.ui.tray import words


def records():
    task = dict(interruption_id="k1", thread_id="t1", waiting=True)
    fixture = SimpleNamespace(POPUP_NOW=1800000000., popup_view=lambda locale: (None, {"tasks": [task]}))
    with patch.dict(sys.modules, make_screenshots=fixture):
        job = SurfaceJob()
        job.menu()
        job.tip()
    yield {"snapshots": tips.FIXTURES, "now": tips.NOW}
    for locale, strings in interface.STRINGS.items():
        examples = []
        for name, snapshot in tips.FIXTURES.items():
            for edition in ("standard", "advanced"):
                parts = words.tooltip_parts(snapshot, strings, tips.NOW, edition)
                shell = words.tooltip(snapshot, strings, tips.NOW, edition)
                examples.append([name, edition, shell, words.tooltip_joined(parts)])
        yield {"locale": locale, "words": examples}
    for name, table in job.stand_in.job_tables().items():
        yield {"name": name, "table": table}
    for case in job.cases:
        key = case["id"]
        answer = job.expected[key]
        if key.startswith("menu/row/") and case["scale"] == 1:
            yield {"name": "row/" + case["locale"], "table": case["entries"]}
        record = {"id": key, **answer}
        if case["surface"] == "tip":
            record["day"] = case["day"]
        yield record


if __name__ == "__main__":
    lines = [json.dumps(row, ensure_ascii=False, separators=(",", ":")) for row in records()]
    Path(__file__).with_name("plans.jsonl").write_bytes(("\n".join(lines) + "\n").encode("utf-8"))
