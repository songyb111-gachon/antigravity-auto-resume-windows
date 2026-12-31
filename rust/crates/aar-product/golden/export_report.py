"""The 0.1.4 oracle for joined/report.rs: this PC's own report and Worked here, over the published homes.

Every home, log and answer lies in the scratch scene the test names."""
import json
from pathlib import Path
import sys
import time

from antigravity_auto_resume import config, ownreport
from antigravity_auto_resume.ownreport import worked

PUBLISHED = Path(__file__).resolve().parents[3] / "fixtures/published"
sys.path.insert(0, str(PUBLISHED))
from make_published import NOW, _home_from

# (seconds from NOW, text). The records of the published homes began between NOW - 4500 and NOW.
LOGS = {
    "one": [(-9000, "watcher started (pid 11, state enabled)"),
            (-8999, "compatibility: VERIFIED for Desktop 2.43.1 (bundled data)"),
            (900, "compatibility: VERIFIED for Desktop 2.43.1 (bundled data)")],
    "changed": [(-9000, "watcher started (pid 11, state enabled)"),
                (-8999, "compatibility: COMPATIBLE for Desktop 2.40.0 (no data names it)"),
                (-1500, "watcher started (pid 12, state enabled)"),
                (-1499, "compatibility: CHECKED for Desktop 2.43.1.7 (bundled data)"),
                (-700, "(doctor, pid 13) compatibility: VERIFIED for Desktop 2.43.1 (bundled data)"),
                (-600, "compatibility: INCOMPATIBLE for Desktop 2.44.0 (cached data)"),
                (-500, "compatibility: VERIFIED for Desktop 2.44 (not a version)"),
                (-400, "engine codex-cli 0.155.0 passed")],
    "silent": [(-9000, "watcher started (pid 11, state enabled)")],
}
VIEWS = [{"version": version, "compatibility": word}
         for version, word in (("2.43.1", "VERIFIED"), ("2.43.1.7", "CHECKED"), ("2.40.0", "COMPATIBLE"),
                               ("2.44.0", "INCOMPATIBLE"), ("2.43", "VERIFIED"), (None, "UNKNOWN"))]


def run(root):
    answers = []
    for tag in ("v0.1.0", "v0.1.4"):
        for name, lines in LOGS.items():
            folder = f"{tag}-{name}"
            home = root / folder
            _home_from(PUBLISHED / tag, home)
            paths = config.Paths(home)
            stamp = lambda at: time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(NOW + at))
            paths.log_file.write_text("".join(f"[{stamp(at)}] {text}\n" for at, text in lines), encoding="utf-8")
            for view in VIEWS:
                found = ownreport.write(paths, now=NOW, view=lambda: view)
                if "refusal" not in found:
                    found = json.loads(found["text"])
                    del found["product_version"], found["recorded_at"]
                answers.append({"home": folder, "view": view, "report": found,
                                "worked": worked.worked_here(paths, view["version"])})
    # What makes the comparison worth something: counted and refused reports, and each answer of Worked here.
    states = {answer["worked"]["state"] for answer in answers}
    assert states == {"counted", "none_yet", "unavailable"}, states
    assert any("refusal" in answer["report"] for answer in answers)
    assert any(version["counted"] and version["counted"]["worked"] for answer in answers
               for version in answer["report"].get("versions", []))
    (root / "answers.json").write_text(json.dumps(answers, allow_nan=False), encoding="utf-8")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("the oracle requires Python assertions")
    run(Path(sys.argv[1]))
