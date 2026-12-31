"""Put the product table's names back into the sources after a merge: python -B src/rust/tools/apply_names.py ROOT [--check]

Upstream spells its own names (`"codex-auto-resume.exe"`). A sister product needs the row of the table in their place
(`car_config::names::LAUNCHER`). names/sites.tsv lists every place once: the file it stood in, the old line and the new
one. A place is found by its words, never by its line number, so a line that moved or was wrapped anew is still found:
first in its own file, then in its crate, then anywhere, the last two only when it spells a name of ours. A literal of the
table on a line the list does not know is replaced as well, where one row alone has it and the place takes an expression,
and so is a name inside a longer text: `"usage: codex-auto-resume x"` becomes `concat!("usage: ", .., " x")`.

In a new line `@slug@` is the row `slug` in the form its crate can reach, `@include:slug@` always reads the table's
source, and `@text:slug@` is the literal itself, for format! and its like. names/kept.tsv holds what stays spelled and why.

The answer ends with the entries that found no home and the names still spelled. --check writes nothing and answers 1
when anything is left to do. A second run changes nothing.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
from collections import Counter, defaultdict, namedtuple
import difflib
from fnmatch import fnmatchcase
from itertools import groupby
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2] / "tests"))
import rustscan as rs  # noqa: E402

TABLE = "src/rust/crates/car-brand/src/codex.rs"
LINES, LONG_LINES = "tests/data/rust_names_lines.json", 700
ROW = re.compile(r'^    (\w+) (\w+) = (".*");$', re.M)
MARK = re.compile(r"@(?:(include|text):)?(\w+)@")
# Ours, in every spelling. APP is the vocabulary of the app that is watched.
OURS = re.compile(r"codex[-_ .]?auto[-_ ]?resume|codex_ar_|auto_resume(?:\.py)?$|songyb111|disableautoresume|auto-resume\.log"
                  r"|^car_", re.I)
APP = re.compile(r"codex|openai|chatgpt", re.I)
# Where the text that a macro reads as a format stands among its arguments.
FORMATS = {"format": 0, "print": 0, "println": 0, "eprint": 0, "eprintln": 0, "panic": 0, "format_args": 0,
           "unreachable": 0, "todo": 0, "write": 1, "writeln": 1}
# These read a text or a pattern before any other macro is known to them.
CLOSED = {"env", "option_env", "include", "include_str", "include_bytes", "matches", "assert_matches", "w", "s", "h"}
CAPTURE = re.compile(r"(?<!\{)(?:\{\{)*\{([A-Za-z_]\w*)(?=[:}])")
# The crates that carry the table as a macro of literals (car-brand/src/literal.rs), and how others reach it.
TEXT_CRATES = ("car-config", "car-brand", "car-machine", "car-legacy")
Site = namedtuple("Site", "hint old new")
Word = namedtuple("Word", "key start end value")     # key: the token as spelt; value: a text's meaning, else None
Left = namedtuple("Left", "file line value")


def meaning(spelling):
    """What a text literal says; None for a byte or C string, which no row of the table can stand for."""
    if spelling.startswith("r"):
        return spelling[spelling.index('"') + 1:spelling.rindex('"')]
    if not spelling.startswith('"'):
        return None
    simple = {"n": "\n", "r": "\r", "t": "\t", "0": "\0", "\\": "\\", '"': '"', "'": "'"}

    def one(found):
        body = found.group(1)
        if body[0] == "u":
            return chr(int(body[2:-1].replace("_", ""), 16))
        if body[0] == "x":
            return chr(int(body[1:], 16))
        return "" if body[0] in "\r\n" else simple[body]
    return re.sub(r"\\(u\{[0-9A-Fa-f_]+\}|x[0-9A-Fa-f]{2}|\r?\n\s*|.)", one, spelling[1:-1], flags=re.S)


def words(text, shipped_only=False):
    """The tokens, without the comma rustfmt puts before a closing bracket when it wraps a line."""
    spans = []
    tokens = rs.tokenize(text, spans)
    kept = {id(token) for token in rs.cut_tests(tokens)} if shipped_only else None
    out = []
    for at, (token, (start, end)) in enumerate(zip(tokens, spans)):
        if kept is not None and id(token) not in kept:
            continue
        following = tokens[at + 1].text if at + 1 < len(tokens) and tokens[at + 1].kind == "punct" else ""
        if token.kind == "punct" and token.text == "," and following in (")", "]", "}"):
            continue
        spelt = text[start:end]
        out.append(Word(spelt, start, end, meaning(spelt) if token.kind == "str" else None))
    return out


def line_words(text):
    found = words(text)
    while found and found[-1].key == ",":
        found.pop()
    return found


class Table:
    def __init__(self, text):
        rows = ROW.findall(text)
        self.constant = {field: constant for field, constant, _ in rows}
        self.constant["port"] = "PORT"
        self.value = {field: meaning(spelling) for field, _, spelling in rows}
        if len(rows) != len(self.value):
            raise SystemExit("the table has a name twice")
        self.fields = defaultdict(list)
        for field, value in self.value.items():
            self.fields[value].append(field)

        ours = [value for field, value in self.value.items() if self.alone(value) and "{" not in value and " " not in value.strip()
                and not value.endswith((".py", ".lnk")) and len(value) > 14 or field == "name"]
        # A name within a longer text. The longest is tried first: the repository's address holds the slug.
        self.within = re.compile(r"(?<![A-Za-z0-9])(?:" + "|".join(re.escape(each) + (r"(?![A-Za-z0-9])" if each[-1].isalnum() else "")
                                 for each in sorted(ours, key=len, reverse=True)) + ")")

    def alone(self, value):
        """The one row a text of ours can only be."""
        found = self.fields.get(value, ())
        return found[0] if len(found) == 1 and OURS.search(value) else None


class Sources:
    """The shipped Rust files of both workspaces, and the form in which each can name a row."""

    def __init__(self, root):
        self.root, self.text, self.crate, self.deps, self.changed = root, {}, {}, {}, set()
        tree = rs.Tree(root)
        for workspace in rs.WORKSPACES:
            if not (root / rs.WORKSPACES[workspace]).is_dir():
                continue
            for folder in tree.crates(workspace).values():
                folder = folder if isinstance(folder, str) else Path(folder).as_posix()
                manifest = tomllib.loads((root / folder / "Cargo.toml").read_text("utf8"))
                self.deps[folder] = set(manifest.get("dependencies", {}))
                tests = set(tree.test_files(folder))
                for path in sorted((root / folder).rglob("*.rs")):
                    name = path.relative_to(root).as_posix()
                    inner = path.relative_to(root / folder).parts
                    if name in tests or inner[0] in ("tests", "examples", "benches") or "car-harness" in folder:
                        continue
                    if name.startswith("src/rust/crates/car-brand/src/") and inner[-1] in ("codex.rs", "names.rs", "literal.rs"):
                        continue
                    self.text[name] = path.read_bytes().decode("utf8")
                    self.crate[name] = folder

    def names(self, file, field, how, table):
        if field not in table.constant:
            raise SystemExit(f"no row named {field}: {file}")
        folder = self.crate[file]
        inner = file[len(folder) + 1:]
        if how == "text":
            own = folder.rsplit("/", 1)[1]
            if own in TEXT_CRATES:
                return f"product_text!({field})"
            library = next((package for package in TEXT_CRATES if package in self.deps[folder]), None)
            if library is None or not inner.startswith("src/"):
                return None
            return f"{library.replace('-', '_')}::product_text!({field})"
        if how != "include" and inner.startswith("src/"):
            if folder.endswith(("/car-config", "/car-brand")):
                return f"crate::names::{table.constant[field]}"
            for package in ("car-config", "car-brand"):
                if package in self.deps[folder]:
                    return f"{package.replace('-', '_')}::names::{table.constant[field]}"
        up = os.path.relpath("src/rust/crates/car-brand/src/product.in", os.path.dirname(file)).replace("\\", "/")
        return f'include!("{up}").{field}'

    def fill(self, file, text, table):
        return MARK.sub(lambda found: self.names(file, found[2], found[1], table), text)


class Files:
    """Tokens of the current text, read again only after a change."""

    def __init__(self, sources):
        self.sources, self.kept = sources, {}

    def words(self, file):
        text = self.sources.text[file]
        if file not in self.kept or self.kept[file][0] is not text:
            found = words(text, True)
            places = defaultdict(list)
            for at, word in enumerate(found):
                places[word.key].append(at)
            self.kept[file] = (text, found, places)
        return self.kept[file][1:]

    def places(self, file, wanted):
        text = self.sources.text[file]
        if any(word.value is not None and word.key not in text for word in wanted):
            return
        found, index = self.words(file)
        keys = [word.key for word in wanted]
        rare = min(range(len(keys)), key=lambda at: len(index.get(keys[at], ())))
        for place in index.get(keys[rare], ()):
            first = place - rare
            if first >= 0 and [word.key for word in found[first:first + len(keys)]] == keys:
                yield found[first:first + len(keys)]


def edits(site, old, place, fill):
    """The spans of the found place that differ, with their new text: comments and wrapping around them stay."""
    marks = []

    def one_word(found):
        marks.append(found.group())
        return f"__mark{len(marks) - 1}__"
    line = MARK.sub(one_word, site.new)
    new = line_words(line)
    match = difflib.SequenceMatcher(None, [w.key for w in old], [w.key for w in new], autojunk=False)
    for kind, a, b, c, d in match.get_opcodes():
        if kind == "equal":
            continue
        text = line[new[c].start:new[d - 1].end] if d > c else ""
        text = fill(re.sub(r"__mark(\d+)__", lambda found: marks[int(found[1])], text))
        if a == b:
            if a == 0:
                raise SystemExit(f"a new line may not begin with words of its own: {site.old}")
            yield place[a - 1].end, place[a - 1].end, text
        else:
            yield place[a].start, place[b - 1].end, text


def put(text, changes):
    parts, at = [], 0
    for start, end, new in sorted(changes):
        parts += (text[at:start], new)
        at = end
    return "".join(parts) + text[at:]


def read_sites(path):
    sites = []
    for number, line in enumerate(path.read_text("utf8").splitlines(), 1):
        if line and not line.startswith("#"):
            hint, old, new = line.split("\t")
            sites.append(Site(hint, json.loads(old), json.loads(new)))
            if not MARK.search(sites[-1].new) or old == new:
                raise SystemExit(f"{path.name}:{number}: the new line names no row")
    return sites


def read_kept(path):
    rows = [line.split("\t") for line in path.read_text("utf8").splitlines() if line and not line.startswith("#")]
    if any(len(row) != 3 or not row[2].strip() for row in rows):
        raise SystemExit(f"{path.name}: a row is a file, a text and a reason")
    return rows


def crate_of(file):
    parts = file.split("/")
    return "/".join(parts[:parts.index("crates") + 2])


def replace_in(sources, files, table, file, sites):
    """All of one file's entries over one reading of it. Answers the entries that have their place here."""
    at_home, changes = set(), set()
    for site in sites:
        old, filled = line_words(site.old), sources.fill(file, site.new, table)
        here = {change for place in files.places(file, old) for change in edits(site, old, place, lambda text: sources.fill(file, text, table))}
        if here or any(True for _ in files.places(file, line_words(filled))):
            at_home.add(site)
        changes |= here
    ordered = sorted(changes)
    for (_, end, one), (start, _, other) in zip(ordered, ordered[1:]):
        if start < end or (start == end and one == other):
            raise SystemExit(f"two entries want different names in one place of {file}: {one} and {other}")
    if changes:
        sources.text[file] = put(sources.text[file], changes)
        sources.changed.add(file)
    return at_home


def replace_sites(sources, files, table, sites):
    """Every listed place. Answers the entries without a home and those known only by the row they put there."""
    waiting, homeless, loose = [], [], []
    for file, group in groupby(sorted(sites), key=lambda site: site.hint):
        group = list(group)
        found = replace_in(sources, files, table, file, group) if file in sources.text else set()
        waiting += [site for site in group if site not in found]
    for site in waiting:
        # A line that says nothing of ours ("logs") could mean anything elsewhere: only its own file is searched for it.
        if any(word.value is not None and OURS.search(word.value) for word in line_words(site.old)):
            near = [file for file in sources.text if sources.crate[file] == crate_of(site.hint)]
            far = [file for file in sources.text if file not in near]
            if any([replace_in(sources, files, table, file, [site]) for file in near]) or any(
                    [replace_in(sources, files, table, file, [site]) for file in far]):
                continue
        # rustfmt may have put braces around it, or the line around the row has changed since.
        named = [sources.names(site.hint, m[2], m[1], table) for m in MARK.finditer(site.new)] if site.hint in sources.text else []
        whole = re.sub(r"\s", "", sources.text.get(site.hint, ""))
        if named and all(re.search(re.escape(re.sub(r"\s", "", name)) + r"(?!\w)", whole) for name in named):
            loose.append(site)
        else:
            homeless.append(site)
    return homeless, loose


def surroundings(found, at):
    """The macro a text stands in (or None), its argument there, whether an attribute holds it, and where that ends."""
    depth, commas, step = 0, 0, at - 1
    while step >= 0:
        key = found[step].key
        if key in (")", "]", "}"):
            depth += 1
        elif key in ("(", "[", "{"):
            if depth == 0:
                break
            depth -= 1
        elif key == "," and depth == 0:
            commas += 1
        step -= 1
    else:
        return None, 0, False, None
    if found[step].key == "[" and step and found[step - 1].key == "#":
        return None, commas, True, None
    if step < 2 or found[step - 1].key != "!":
        return None, commas, False, None
    end, depth = at + 1, 0
    while end < len(found) and (depth or found[end].key not in (")", "]", "}")):
        depth += (found[end].key in ("(", "[", "{")) - (found[end].key in (")", "]", "}"))
        end += 1
    return found[step - 2].key, commas, False, end


def is_pattern(found, at):
    after = [word.key for word in found[at + 1:at + 3]]
    return after[:1] == ["|"] or after == ["=", ">"] or (at > 0 and found[at - 1].key == "|") or after[:1] == ["if"]


def known(sources, table, file, found, at):
    """The edits that put rows in the place of one text: the whole of it, or the names within it."""
    word = found[at]
    field = table.alone(word.value)
    macro, argument, attribute, end = surroundings(found, at)
    if attribute or macro in CLOSED:
        return []
    if is_pattern(found, at):
        name = field and sources.names(file, field, None, table)
        return [(word.start, word.end, name)] if name and not name.startswith("include!") else []
    literal = FORMATS.get(macro) == argument or macro == "concat"
    if field and not literal:
        return [(word.start, word.end, sources.names(file, field, None, table))]
    opening, closing = word.key.index('"') + 1, word.key.rindex('"')
    first, last = word.key[:opening], word.key[closing:]
    pieces, end_of = [], opening
    for part in ([None] if field else table.within.finditer(word.key, opening, closing)):
        start, stop = part.span() if part else (opening, closing)
        text = sources.names(file, field or table.fields[part.group()][0], "text", table)
        if text is None:
            return []
        if start > end_of:
            pieces.append(first + word.key[end_of:start] + last)
        pieces.append(text)
        end_of = stop
    if not pieces:
        return []
    if end_of < closing:
        pieces.append(first + word.key[end_of:closing] + last)
    changes = [(word.start, word.end, pieces[0] if len(pieces) == 1 else f"concat!({', '.join(pieces)})")]
    # A format made by a macro cannot take a variable by its name alone.
    if literal and macro != "concat":
        given = {found[i].key for i in range(at + 1, end - 1) if found[i + 1].key == "=" and found[i - 1].key == ","}
        taken = [name for name in dict.fromkeys(CAPTURE.findall(word.key)) if name not in given]
        if taken:
            changes.append((found[end - 1].end, found[end - 1].end, "".join(f", {name} = {name}" for name in taken)))
            if end - 1 == at:
                (start, stop, text), (_, _, more) = changes
                changes = [(start, stop, text + more)]
    return changes


def replace_known(sources, files, table, kept):
    for file, text in list(sources.text.items()):
        if not OURS.search(text) and "auto" not in text and ".join(" not in text:
            continue
        found, _ = files.words(file)
        # A folder or file of the installation is a row too. The app's own crate joins the app's folders.
        joins = not sources.crate[file].endswith("-codex")
        changes = []
        for at, word in enumerate(found):
            rows = table.fields.get(word.value, ()) if word.value and joins and 2 <= at < len(found) - 1 else ()
            if len(rows) == 1 and [found[i].key for i in (at - 2, at - 1, at + 1)] == ["join", "(", ")"]:
                changes.append((word.start, word.end, sources.names(file, rows[0], None, table)))
            elif word.value and OURS.search(word.value) and not reason(kept, file, word.value):
                changes += known(sources, table, file, found, at)
        if changes:
            sources.text[file] = put(text, changes)
            sources.changed.add(file)


def reason(kept, file, value):
    return next((why for where, what, why in kept if fnmatchcase(file, where) and fnmatchcase(value, what)), None)


def left_over(sources, files, table):
    """Names still spelled: every text with a name of ours in it, and every text that is a row about the app."""
    for file, text in sources.text.items():
        if not OURS.search(text) and not APP.search(text) and "auto" not in text:
            continue
        for word in files.words(file)[0]:
            value = word.value
            if value is None and word.key[:2] in ('b"', 'c"', "br", "cr") and '"' in word.key:
                value = word.key[word.key.index('"') + 1:word.key.rindex('"')]
            if value and (OURS.search(value) or (value in table.fields and APP.search(value))):
                yield Left(file, text.count("\n", 0, word.start) + 1, value)


def formatted(root, sources, changed):
    """rustfmt over the changed files alone (it would follow every `mod` from a file it is given by path). A generated
    file keeps its own shape."""
    def one(file):
        text = sources.text[file].encode("utf8")
        if file.endswith("_gen.rs"):
            return file, text
        done = subprocess.run(["rustfmt", "--edition", "2024", "--emit", "stdout", "--quiet"], cwd=root, capture_output=True,
                              input=text, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        if done.returncode or not done.stdout:
            raise SystemExit(f"rustfmt refused {file}: {done.stderr.decode('utf8', 'replace')[:400]}")
        return file, done.stdout
    with ThreadPoolExecutor(4) as pool:
        return list(pool.map(one, changed))


def count_lines(root, grown):
    """Add to LINES what this run added to a long file: tests/test_rust_structure.py holds such a file to its length."""
    grown = {file: lines for file, lines in grown.items() if lines > 0}
    if not grown or not (root / LINES).is_file():
        return
    lines = Counter(json.loads((root / LINES).read_text("utf8")))
    lines.update(grown)
    (root / LINES).write_text(json.dumps(dict(sorted(lines.items())), indent=2) + "\n", "utf8", newline="\n")


def run(root, sites, kept, check=False, fmt=True):
    table = Table((root / TABLE).read_text("utf8"))
    sources = Sources(root)
    files = Files(sources)
    before = dict(sources.text)
    homeless, loose = replace_sites(sources, files, table, sites)
    replace_known(sources, files, table, kept)
    changed = sorted(file for file in sources.changed if sources.text[file] != before[file])
    left = [each for each in left_over(sources, files, table) if not reason(kept, each.file, each.value)]
    if not check:
        plain = [(file, sources.text[file].encode("utf8")) for file in changed]
        written = list(formatted(root, sources, changed) if fmt else plain)
        for file, data in written:
            (root / file).write_bytes(data)
        count_lines(root, {file: len(data.decode("utf8").splitlines()) - len(before[file].splitlines())
                           for file, data in written if len(data.decode("utf8").splitlines()) > LONG_LINES})
    return changed, homeless, loose, left


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("root", type=Path)
    parser.add_argument("--check", action="store_true", help="write nothing; answer 1 when something is left to do")
    parser.add_argument("--no-fmt", action="store_true", help="leave the changed files as the replacement made them")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    sites, kept = read_sites(HERE / "names/sites.tsv"), read_kept(HERE / "names/kept.tsv")
    changed, homeless, loose, left = run(root, sites, kept, args.check, not args.no_fmt)
    for file in changed:
        print("would change" if args.check else "changed", file)
    for site in loose:
        print(f"known by its row only: {site.hint}\t{json.dumps(site.old, ensure_ascii=False)}")
    for site in homeless:
        print(f"no home: {site.hint}\t{json.dumps(site.old, ensure_ascii=False)}")
    for (file, value), count in sorted(Counter((each.file, each.value) for each in left).items()):
        line = next(each.line for each in left if (each.file, each.value) == (file, value))
        print(f"still spelled: {file}:{line} x{count}\t{json.dumps(value[:160], ensure_ascii=False)}")
    print(f"{len(sites)} entries, {len(changed)} files {'to change' if args.check else 'changed'}, {len(loose)} known by "
          f"their row only, {len(homeless)} without a home, {len(left)} names still spelled")
    return 1 if homeless or left or (args.check and changed) else 0


if __name__ == "__main__":
    sys.exit(main())
