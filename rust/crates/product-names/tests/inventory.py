# Inventory literal spellings, including prose and templates. Run with python -B.
import ast
import io
import json
import re
import tokenize
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
BRAND = re.compile(r"antigravity[\W_]*auto[\W_]*resume", re.I)
QUOTED = re.compile(r'''"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*' '''.strip())


def strings(path):
    source = path.read_text(encoding="utf-8-sig")
    if path.suffix == ".py":
        for token in tokenize.generate_tokens(io.StringIO(source).readline):
            if token.type == tokenize.STRING:
                try:
                    value = ast.literal_eval(token.string)
                except (ValueError, SyntaxError):
                    value = token.string
                yield value.decode(errors="replace") if isinstance(value, bytes) else value
    else:
        for match in QUOTED.finditer(source):
            value = match.group()
            if path.suffix == ".json":
                yield json.loads(value)
            else:
                yield value[1:-1].replace("\\\\", "\\")


def main():
    names = set()
    for path in (HERE.parent / "src").glob("*.rs"):
        for literal in re.findall(r'^\s+\w+ \w+ = (".*");$', path.read_text(encoding="utf-8"), re.M):
            names.add(ast.literal_eval(literal))
    hits = Counter()
    for root in "src advanced/src scripts build gui antigravity-plugin plugin".split():
        for path in (ROOT / root).rglob("*"):
            if path.suffix in {".py", ".cs", ".ps1", ".cmd", ".json", ".manifest", ".js", ".css", ".sources", ".txt"}:
                hits.update(s for s in strings(path) if BRAND.search(s))
    for value, count in sorted(hits.items()):
        print("covered" if value in names else "review", count, json.dumps(value, ensure_ascii=False), sep="\t")
    print(f"{sum(hits[v] for v in names)}/{hits.total()} occurrences, "
          f"{len(names & hits.keys())}/{len(hits)} distinct strings covered exactly")


if __name__ == "__main__":
    main()
