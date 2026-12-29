"""Golden cases of the paths that are never opened. See export2.py. Only names are judged; no path is touched."""
import json
import random
from pathlib import Path, PureWindowsPath

from antigravity_auto_resume.antigravity import paths

OUT = Path(__file__).resolve().parents[1] / "tests" / "golden"
ABOVE = ["C:", "D:", "Users", "ExampleUser", "Gauthier", "my tokens", "Network", ".codex", "data", "secrets"]
INSIDE = ["antigravity", "config", "plugins", "brain", "conversations", "daemon", "network", "Local Storage", "IndexedDB",
          "Session Storage", "oauth", "presence", ".system_generated", "logs", ".codex-auto-resume", ".gemini", "Credits"]
LAST = ["conversation_summaries.db", "transcript_full.jsonl", "hub_01.json", "hub_01.txt", "Cookies", "Local State",
        "app_storage.json", "Network", "oauth_token.json", "my_password.txt", "APIKEY", "api_key", "csrf", "secret.bin", "x.lock",
        "sidecar.json", "\uac00.db", "Cookies.bak"]


def run():
    rng = random.Random(1412)
    cases = []
    for _ in range(1200):
        parts = ["C:\\"] + [rng.choice(ABOVE[2:]) for _ in range(rng.randrange(3))]
        if rng.random() < 0.8:
            parts.append(rng.choice([".gemini", ".gemini", ".GEMINI"]))
        parts += [rng.choice(INSIDE) for _ in range(rng.choice([0, 0, 1, 1, 2, 3]))]
        if rng.random() < 0.85:
            parts.append(rng.choice(LAST))
        path = PureWindowsPath(*parts)
        for above in (False, True):
            cases.append({"path": str(path), "above": above, "forbidden": paths.is_forbidden_secret_path(path, above=above)})
    (OUT / "forbidden.json").write_text(json.dumps(cases, ensure_ascii=True) + "\n", encoding="utf-8")
    print("forbidden", len(cases))
