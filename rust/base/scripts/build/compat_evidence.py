"""Compatibility evidence checked by the archive builder."""
import json
from pathlib import Path


def supports(record: dict, version: str, name: str, level: str) -> bool:
    if (record["format"] != "codex-auto-resume-compat-evidence/1"
            or record["codex_version"] not in (version, version.removeprefix("codex-cli "))
            or record["verdict"] not in ("CHECKED", "PASS")):
        return False
    claim = record["capabilities"][name]
    if claim["level"] != level:
        return False
    if level == "CHECKED":
        local = record["local_checks"]
        return (type(local["reports"]) is int and local["reports"] > 0
                and isinstance(local["covers"], list) and name in local["covers"])
    rows = record["records"]
    if (record["verdict"] != "PASS" or not isinstance(rows, list)
            or type(claim["confirmed"]) is not int or not 0 < claim["confirmed"] <= len(rows)
            or not claim["last_confirmed"] or claim["missed"] != 0):
        return False
    # A user can take over a turn after it made progress. A detection-only
    # capability may have been confirmed later than the last delivered turn.
    return (any(claim["last_confirmed"] in (row["detected_at"], row["delivered_at"], row["outcome_at"])
                for row in rows)
            and any(row["delivered_at"] and row["outcome_at"] and row["gates_passed"] > 0
                    and row["state"] in ("recovered", "handed_over", "stopped_by_user")
                    and isinstance(row["progress_items"], dict)
                    and any(type(n) is int and n > 0 for n in row["progress_items"].values())
                    for row in rows))


def check_evidence(baseline: Path, root: Path) -> None:
    """A staged claim needs the evidence in the source tree. Installed readers never follow citations."""
    records = {}
    for engine in json.loads(baseline.read_bytes())["engines"]:
        version = engine["version"]
        for capability, claim in engine["capabilities"].items():
            for citation in claim.get("evidence", []):
                path = root / citation
                if not path.is_file():
                    raise SystemExit("missing compatibility evidence: " + citation)
                if claim["state"] not in ("VERIFIED", "CHECKED"):
                    continue
                try:
                    if citation not in records:
                        records[citation] = json.loads(path.read_bytes())
                    record = records[citation]
                    matches = supports(record, version, capability, claim["state"])
                except (OSError, ValueError, KeyError, TypeError):
                    matches = False
                if not matches:
                    raise SystemExit(f"invalid compatibility evidence for {version} {capability}: {citation}")
