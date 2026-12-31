"""List identity literals in both workspaces. Run python -B src/rust/tools/product_names.py ROOT.

Each row is path:line, class and the exact Rust spelling as JSON. Keep duplicates, including
separate literals on one line. Test code includes examples, the differential harness and modules
declared only by cfg(test). The class is a review aid, never a replacement rule.
"""
import argparse
import io
import tokenize
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tests"))
import rustscan as rs  # noqa: E402

MATCH = re.compile(r"codex|openai|chatgpt|auto[-_ ]?resume|songyb111|(?<!\w)car_|car-(?:core|setup)", re.I)
APP = re.compile(r"^(?:openai(?:[. /].*)?|chatgpt(?:\.exe)?|codex(?: desktop|\.exe|-cli)?|"
                 r"\.codex|CODEX_HOME|codex://threads/|.*\\(?:codex|chatgpt)\.exe|"
                 r".*openai\.codex.*|.*codex-ipc|\.codex-global-state\.json)$", re.I)
PRODUCT = re.compile(r"^(?:CODEX_(?:AR|AUTO_RESUME)_|CAR_|CodexAutoResume|codex-auto-resume|"
                     r"codex_auto_resume|[.]owned-by-|Created by |songyb111|DisableAutoResume|"
                     r"DISABLE_AUTO_RESUME|car_core|Codex Auto Resume(?:$|\.lnk| Settings$))")
OLD = re.compile(r"^(?:\[.*auto-resume:|urn:.*auto-resume:|codex-auto-resume[-/]\S+/1$|"
                 r"car_(?:start|stop|bridge|next_event|post_action|free)$|CODEX_AUTO_RESUME_LEGACY_ENTRY)")
WORDS = re.compile(r"^(?:usage: |[a-z_.]+\.(?:.*codex.*)|(?:auto_resume|codex-auto-resume-control) )")


def category(path, value, test):
    if test:
        return "test"
    if "/car-legacy/" in path or path.endswith("_gen.rs") or OLD.search(value):
        return "history"
    if path.endswith("car-brand/src/codex.rs"):
        return "app name" if APP.fullmatch(value) else "product name"
    if APP.fullmatch(value):
        return "app name"
    if WORDS.search(value) or len(value) > 300 or value.startswith(("Codex Auto Resume is ", "Codex Auto Resume cannot ")):
        return "words"
    if value.startswith(("car-codex", "../car-codex", "car-adv-codex")):
        return "history"
    if PRODUCT.search(value) or re.search(r"auto[-_ ]?resume|songyb111|\.codex-plugin", value, re.I):
        if " " not in value or value.startswith(("Created by ", "URL:", "Codex Auto Resume")):
            return "product name"
    if " " in value or value.startswith(("diag.", "page.", "overlay.")):
        return "words"
    return "app protocol"


def files(root):
    tree = rs.Tree(root)
    for workspace, rel in rs.WORKSPACES.items():
        tests = set()
        for folder in tree.crates(workspace).values():
            tests.update(tree.test_files(folder))
        count = 0
        for directory in ("crates", "tools", "tests"):
            for file in sorted((root / rel / directory).rglob("*.rs")):
                name = file.relative_to(root).as_posix()
                if "target" in file.relative_to(root).parts:
                    continue
                count += 1
                test = name in tests or any(part in file.relative_to(root).parts for part in
                                            ("tests", "examples", "benches", "car-harness"))
                yield name, tree.read(name), test
        if not count:
            raise rs.ScanError(f"No Rust files in {rel}")


def literals(name, text, test):
    spans = []
    tokens = rs.tokenize(text, spans)
    shipped = set() if test else {id(t) for t in rs.cut_tests(tokens)}
    for token, (start, end) in zip(tokens, spans):
        if token.kind == "str":
            yield token.line, text[start:end], token.text, id(token) not in shipped



# Cargo target names, PE resources, the panel, catalogues and build/test scripts also ship
# spellings. Shell and JS scans are lexical, never expand substitutions or execute a script.
QUOTED = re.compile(r'''"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`''')
ASSETS = {".toml", ".manifest", ".json", ".jsonl", ".js", ".html", ".ps1", ".sh", ".py", ".txt"}


def asset_literals(path, text):
    if path.suffix == ".py":
        for t in tokenize.generate_tokens(io.StringIO(text).readline):
            if t.type == tokenize.STRING and MATCH.search(t.string):
                yield t.start[0], t.string
        return
    for number, line in enumerate(text.splitlines(), 1):
        if not MATCH.search(line) or line.lstrip().startswith(("//", "#", "<!--")):
            continue
        if path.name == "published.txt":
            for field in line.split("\t"):
                if MATCH.search(field):
                    yield number, field
        else:
            for found in QUOTED.finditer(line):
                if MATCH.search(found.group()):
                    yield number, found.group()


def assets(root):
    for rel in rs.WORKSPACES.values():
        for path in sorted((root / rel).rglob("*")):
            if path.suffix not in ASSETS or "target" in path.relative_to(root).parts or not path.is_file():
                continue
            name = path.relative_to(root).as_posix()
            if path == Path(__file__).resolve() or path.name == "test_product_names.py":
                continue
            for n, spelling in asset_literals(path, path.read_text(encoding="utf8")):
                if "/locales/" in name:
                    label = "words"
                elif "/tests/" in name or "/tools/" in name or path.name == "audit.json":
                    label = "test"
                elif path.suffix == ".manifest":
                    label = "history"
                else:
                    label = category(name, spelling[1:-1], False)
                yield name, n, label, spelling


def scan(root):
    yield from assets(root)
    for name, text, test in files(root):
        if MATCH.search(text):
            for line, spelling, value, in_test in literals(name, text, test):
                if MATCH.search(value):
                    yield name, line, category(name, value, in_test), spelling


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    for path, line, label, spelling in scan(args.root.resolve()):
        print(f"{path}:{line}\t{label}\t{json.dumps(spelling)}")
