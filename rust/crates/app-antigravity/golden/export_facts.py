"""Compare the product adapters to 0.1.4 on an invented desktop."""
import json
from types import SimpleNamespace
from unittest.mock import patch
from antigravity_auto_resume.commands import status
from antigravity_auto_resume.compat import views, reported, desktopdata, probes
from antigravity_auto_resume.mcp.server import Server
from pathlib import Path
import sqlite3
import tempfile

from export import field

from antigravity_auto_resume.antigravity import paths, passed
from antigravity_auto_resume.antigravity.source import AntigravitySource

ROOT = Path(__file__).resolve().parents[3]
ID = "11111111-1111-4111-8111-111111111111"
CHILD = "22222222-2222-4222-8222-222222222222"
SQL = f"""
CREATE TABLE conversation_summaries(conversation_id, parent_conversation_id, nesting_depth,
    status, step_count, last_user_input_step_index, not_fully_idle, killed, title, workspace_uris);
INSERT INTO conversation_summaries VALUES
    ('{ID}', NULL, 0, 'IDLE', 1, 0, 0, 0, '  Paper   boat ', '["file:///D:/place/Blue%20lake"]'),
    ('{CHILD}', '{ID}', 1, 'IDLE', 0, 0, 0, 0, 'Child', NULL);
"""


def export(home):
    db = sqlite3.connect(home / "conversation_summaries.db")
    db.executescript(SQL)
    db.close()
    source = AntigravitySource(home)
    transcript = paths.transcript_full_path(home, ID)
    transcript.parent.mkdir(parents=True)
    rows = [dict(step_index=i, type=kind, created_at="2025-10-01T00:00:00Z", status="DONE")
            for i, kind in enumerate(["USER_INPUT", "PLANNER_RESPONSE"])]
    lines = "".join(json.dumps(row) + "\n" for row in rows)
    transcript.write_text(lines, encoding="utf-8")
    steps = paths.conversation_db(home, ID)
    steps.parent.mkdir()
    create = """CREATE TABLE steps(idx, step_type, status, step_payload);
    INSERT INTO steps VALUES(0,14,3,NULL), (1,15,3,NULL);"""
    error = "INSERT INTO steps VALUES(2,17,3,NULL);"
    db = sqlite3.connect(steps)
    db.executescript(create)

    def check():
        return source.diagnostic_turns(1760000000., 1700000000., newest=10, deadline=None)

    done = check()
    evidence = {passed.step_turn_id(ID, i): source.rescan_evidence(ID, passed.step_turn_id(ID, i)) for i in range(3)}
    db.executescript(error)
    db.close()
    failed = check()
    # Desktop writes the error only to the steps database.
    raw = field(5, 1) + field(21, 0) + field(28, 1) + field(29, 0)
    update = f"""ALTER TABLE conversation_summaries ADD COLUMN raw_summary BLOB;
    UPDATE conversation_summaries SET raw_summary=X'{raw.hex()}', step_count=3,
      status='CASCADE_RUN_STATUS_IDLE' WHERE nesting_depth=0;"""
    info = [{"@type": "type.googleapis.com/google.rpc.ErrorInfo",
             "reason": "MODEL_CAPACITY_EXHAUSTED", "metadata": {"model": "sample-gemini"}}]
    inner = field(1, "Overloaded.") + field(6, "tttt-2") + field(7, 503) + field(10, json.dumps(info))
    payload = field(1, 17) + field(4, 3) + field(24, field(3, inner) + field(5, 1))
    stopped = f"INSERT INTO steps VALUES(2,17,3,X'{payload.hex()}');"
    db = sqlite3.connect(home / "conversation_summaries.db")
    db.executescript(update)
    db.close()
    db = sqlite3.connect(steps)
    db.execute("UPDATE steps SET step_payload=? WHERE idx=2", (payload,))
    db.commit()
    db.close()
    stop = check()
    latest = source.rescan_evidence(ID, passed.step_turn_id(ID, 2))
    product = SimpleNamespace(home=home, desktop_compat_file=home / "desktop-compat.json", ensure=lambda: None)
    data = dict(format="antigravity-auto-resume-desktop-compat/1", sequence=2, published="2026-12-14",
                default="CHECKED", versions={"2.3.4": "INCOMPATIBLE"})
    table = dict(format="antigravity-auto-resume-reported/1",
                 versions=[dict(version="2.3.4", reports=2, worked=1, failed=2, neither=0, both=1)])
    bundled = home / "antigravity_compat.json"
    bundled.write_text(json.dumps(data), encoding="utf-8")
    reports = home / "reported.json"
    reports.write_text(json.dumps(table), encoding="utf-8")
    with (patch.object(desktopdata, "BUNDLED_DESKTOP_DATA", bundled),
          patch.object(reported, "BUNDLED", reports),
          patch("antigravity_auto_resume.antigravity.quota.agy_path", return_value=home),
          patch.object(views, "_desktop_now", return_value=(probes.DesktopFound(None, "running"), "2.3.4"))):
        view = views.desktop_view(product, home, private=False, relay_state=("on", (42, 1760000000.0)))
        control = SimpleNamespace(get_status=lambda: dict(desktop=view, watcher={}))
        summary = Server._status(SimpleNamespace(control=control))["desktop"]
        imported = desktopdata.import_desktop_data(product, bundled)
        refused = desktopdata.import_desktop_data(product, reports)
    relay_words = {}
    for origin in ["running", "default_folder", "none"]:
        for state in ["on", "off", "stale", "unknown"]:
            relay_words[origin + "." + state] = views.relay_word(dict(relay=state, version_source=origin))
    app = SimpleNamespace(desktop_home=home, paths=product, relay_status=lambda: ("off", None),
                          agy_exe=None, source=lambda: source)

    def output(**changes):
        desktop = dict(view, relay="off", relay_reachable=False, identity=None)
        desktop.update(changes)
        with patch.object(status, "desktop_view", return_value=desktop):
            return list(status._desktop_lines(app))[1:]

    lines_running = output()
    lines_closed = output(version_source="default_folder", agy_found=False)
    return dict(update=update, stopped=stopped, stop=stop, latest=latest,
                lines_running=lines_running, lines_closed=lines_closed, relay_words=relay_words,
                view=view, summary=summary, data=data, table=table, imported=imported, refused=refused,
                lines=lines, create=create, error=error, done=done, failed=failed, evidence=evidence,
                sql=SQL, labels=source.identities(), project=source.project_key(ID))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=ROOT / "target/scratch") as folder:
        result = export(Path(folder))
    (ROOT / "crates/aar-product/tests/facts.json").write_text(
        json.dumps(result, indent=2) + "\n", encoding="utf-8")
