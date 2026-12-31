"""The edition audit over the Rust-shaped archives (PLAN 1.1, seat S8.1): scripts/build/edition_audit.py's checks, unchanged,
with the Rust payload's executables read as (d) reads ours.

scripts/build/edition_audit.py proves from the Python release's bytes that the standard archive holds nothing of the advanced
edition. Its checks (a) to (g) are this module's too, called as they are; what differs is only what the Rust payload
is made of, and each difference is the same allowance the Python audit already makes, in the Rust payload's own form:

  * (d) reads every executable of ours - the window and the MCP launcher as before, and the Rust binaries
    (app/bin, and car-legacy in runtime/) - for the advanced window's names and literals, in UTF-8 and UTF-16.
    RUST_EXECUTABLE_ALLOWED lets three of them spell the package's name and nothing else:
      - codex-auto-resume.exe and car_core.dll link car-policy's edition look (plug/edition.rs), which tells an
        installation's edition by whether the package's folder is beside the core, as edition.py does: the allowance
        ALLOWED gives edition.py itself (src/rust/tools/check_groundwork.py allows the same line in the source);
      - codex-auto-resume-setup.exe refuses an edition change without -AllowEditionChange (BRIDGE.md section 4) and
        so tells which edition is installed by the package's folder, as install.ps1 and the installer window do: the
        allowance EXECUTABLE_ALLOWED gives the window and SETUP_ALLOWED the setup program.
    car-legacy (runtime/) has none: it names no edition. In a Rust binary - app/bin, car-legacy and, since D18, the
    MCP launcher (rust_release.RUST_BUILT) - (d) leaves out the window's literals that are one plain lowercase word,
    which the standard library's own messages carry (`plain_word`), by the rule edition_audit.one_word gives (c).
  * (b), (c), (d) and (h) know the advanced Rust workspace too (`inventory`): the bytes of its every file, the names its
    crates declare and their strings.
  * (d) reads a literal of the advanced window as a sign of the advanced edition only where the core does not declare
    it - edition_audit.Inventory's rule ("a literal the core's own contains" is the core's), with the core read where
    each executable is made from (`Core`):
      - a Rust binary: every string literal of the standard workspace's shipped crates (car-bin, car-host, car-legacy, car-window, car-tray
        and the crates their [dependencies] reach; car-harness and every #[cfg(test)] item left out), every file those
        crates embed (include_str!/include_bytes!: the catalogs, the panel's assets) and the
        string literals of the locked third-party crates the standard build compiles (Cargo.lock; libsqlite3-sys says
        "Error code" as the advanced window does). The Rust core declares the protocol's fields, the vocabulary and the
        catalogs' words (client_id, inProgress, five_hour, Sent to Codex, ...) as core's Python and C# always did;
    A literal only the advanced tree declares is still found in any of them, as a planted one is (tests/test_rust_release.py).
  * (f) lets the editions differ where each builds its own: the window and the manifest's display name as before, and
    (D2) the three binaries of app/bin, and the handover marker's `edition` (BRIDGE.md: the edition the archive is).
    The advanced archive adds only in its own places, and has the package's __init__.py, which is all an old
    Test-Archive and edition reader look for (the Rust core has no plug.py to require).
  * (g) and (c) read every other entry as they always do. The stubs of D9 are text and spell no advanced name.
  * (e) builds the standard archive again from `git archive HEAD` with src/advanced/ deleted - the Rust workspace
    and this archive - in another folder, and needs the same bytes (`--rebuild`; slow). That is also the
    reproducibility proof: two builds, two folders, one archive.
  * (h) reads the one-file Setup exes around the two archives where they are in the dist folder (S8.2's choice:
    scripts/build/make_setup.py's Rust carrier, which `rust_release.py --setup` builds): each carries its own
    edition's archive byte for byte with its SHA-256, and the standard one holds nothing of the advanced edition
    outside it - edition_audit.check_setups, as the Python audit reads them; with --rebuild, the standard one is built
    again around (e)'s rebuilt archive and must be the same file. `--setups` makes them required.

    python scripts/build/rust_edition_audit.py --dist build/dist/rust --version 0.6.27-alpha [--rebuild] [--setups]
"""
from __future__ import annotations

import argparse
import dataclasses
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import edition_audit as audit  # noqa: E402
import make_release  # noqa: E402
import make_setup  # noqa: E402
import rust_release  # noqa: E402

CORE = "payload/app/bin/codex-auto-resume.exe"
DLL = "payload/app/bin/car_core.dll"
SETUP = rust_release.SETUP
RUST_EXECUTABLES = audit.EXECUTABLES + rust_release.BINARIES
EDITION_LOOK = audit.ALLOWED[("payload/app/src/codex_auto_resume/edition.py", audit.PACKAGE)]
RUST_EXECUTABLE_ALLOWED = dict(audit.EXECUTABLE_ALLOWED)
RUST_EXECUTABLE_ALLOWED.update({
    (CORE, audit.PACKAGE): "car-policy's edition look (plug/edition.rs) - " + EDITION_LOOK,
    (DLL, audit.PACKAGE): "car-policy's edition look (plug/edition.rs) - " + EDITION_LOOK,
    (SETUP, audit.PACKAGE): "the setup program refuses an edition change by install.ps1's rule - "
                            + audit.SETUP_ALLOWED[audit.PACKAGE],
})
# (f): what each edition builds for itself.
PER_EDITION = (audit.WINDOW,) + tuple(rust_release.EDITION_BINARIES.values())
REQUIRED_ADVANCED = ("payload/app/src/%s/__init__.py" % make_release.ADVANCED_PACKAGE,)
# (a) and (f): what only the advanced archive carries (rust_release.ADVANCED_BINARIES: MW's helper program). A standard
# archive holding it - at its place, under another name, or its bytes anywhere - is refused; the advanced one must have it.
ADVANCED_ONLY = tuple(rust_release.ADVANCED_BINARIES.values())
# (f): the two programs that link car-adv in the advanced build (D2, S7.3d: the core and the DLL the host loads). The
# advanced archive's copy of either being the standard one's bytes is an advanced archive without the advanced edition.
ADVANCED_CORES = (CORE, DLL)


# One plain lowercase word (`capacity`, `returned`): every Rust binary carries such words in the standard library's own
# messages ("capacity overflow"). One rule with scripts/build/edition_audit.py's (d), which reads the Rust-built MCP launcher
# by it too (seat ui4).
plain_word = audit.plain_word


# ------------------------------------------------------------------------------------- what the core declares
# The standard workspace targets in the archive and the separately published setup carrier.
SHIPPED_CRATES = ("car-bin", "car-host", "car-legacy", "car-window", "car-tray", "car-installer")
STANDARD_WORKSPACE = "src/rust"
_RAW = re.compile(r'[bc]?r(#*)"')
_CHAR = re.compile(r"b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]{1,8}\}|.)|[^'\\\n])'")
_WORD = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
_ESCAPE = re.compile(r"\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]{1,8}\}|\r?\n\s*|.)", re.S)
_SIMPLE = {"n": "\n", "r": "\r", "t": "\t", "0": "\0", "\\": "\\", '"': '"', "'": "'"}
_SKIPPED = ("tests", "benches", "examples")


def rust_tokens(text: str) -> list:
    """A Rust source as (kind, value) tokens: 'string' (the literal's value, its escapes read), 'word', 'lifetime',
    'char', 'punct'. Comments - line, block (nested) and doc - are dropped: what a comment says is not a literal."""
    tokens, i, n = [], 0, len(text)
    while i < n:
        c = text[i]
        if c.isspace():
            i += 1
        elif text.startswith("//", i):
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
        elif c in "bcr" and (raw := _RAW.match(text, i)) is not None:
            hashes = raw.group(1)
            end = text.find('"' + hashes, raw.end())
            end = n if end < 0 else end
            tokens.append(("string", text[raw.end():end]))
            i = end + 1 + len(hashes)
        elif c == '"' or (c in "bc" and text.startswith('"', i + 1)):
            j, value = i + (1 if c == '"' else 2), []
            while j < n and text[j] != '"':
                if text[j] == "\\":
                    escape = _ESCAPE.match(text, j)
                    if escape is None:
                        j += 1
                        continue
                    value.append(_unescape(escape.group()))
                    j = escape.end()
                else:
                    value.append(text[j])
                    j += 1
            tokens.append(("string", "".join(value)))
            i = j + 1
        elif c == "'" or (c == "b" and text.startswith("'", i + 1)):
            literal = _CHAR.match(text, i)
            if literal is not None:
                tokens.append(("char", literal.group()))
                i = literal.end()
            else:
                life = _WORD.match(text, i + 1)
                tokens.append(("lifetime", life.group() if life else ""))
                i = life.end() if life else i + 1
        elif (word := _WORD.match(text, i)) is not None:
            tokens.append(("word", word.group()))
            i = word.end()
        else:
            tokens.append(("punct", c))
            i += 1
    return tokens


def _unescape(escape: str) -> str:
    body = escape[1:]
    if body.startswith("x"):
        return chr(int(body[1:], 16))
    if body.startswith("u{"):
        return chr(int(body[2:-1].replace("_", ""), 16))
    if body[:1] in ("\r", "\n"):
        return ""                          # a line continuation: the break and the next line's indent are not in it
    return _SIMPLE.get(body, body)


def _without_tests(tokens: list) -> list:
    """The tokens without every item under `#[cfg(test)]`: a test module's strings are never in a shipped binary, and a
    test that asserts an advanced word is absent spells it."""
    kept, i = [], 0
    while i < len(tokens):
        if [value for _kind, value in tokens[i:i + 7]] == ["#", "[", "cfg", "(", "test", ")", "]"]:
            i += 7
            depth = 0
            while i < len(tokens):
                kind, value = tokens[i]
                i += 1
                if kind != "punct":
                    continue
                if value == "{":
                    depth += 1
                elif value == "}":
                    depth -= 1
                    if depth == 0:
                        break
                elif value == ";" and depth == 0:
                    break
            continue
        kept.append(tokens[i])
        i += 1
    return kept


def rust_source(text: str, here: Path) -> tuple[set, list]:
    """A shipped Rust file's string literals (its #[cfg(test)] items left out) and the files it embeds, as paths or
    glob patterns: include_str!("x") and include_str!(concat!("dir/", $name, ".json")) read from `here`."""
    tokens = _without_tests(rust_tokens(text))
    literals = {value for kind, value in tokens if kind == "string"}
    embedded = []
    for index, (kind, value) in enumerate(tokens):
        if kind != "word" or value not in ("include_str", "include_bytes"):
            continue
        rest = tokens[index + 1:index + 40]
        if [v for _k, v in rest[:2]] != ["!", "("]:
            continue
        pattern, depth = [], 0
        for k, v in rest[2:]:
            if k == "punct" and v == "(":
                depth += 1
            elif k == "punct" and v == ")":
                if depth == 0:
                    break
                depth -= 1
            elif k == "string":
                pattern.append(v)
            elif k == "word" and v != "concat" and (not pattern or pattern[-1] != "*"):
                pattern.append("*")                # a macro's `$locale`: any name there
        if pattern:
            embedded.append(here / "".join(pattern))
    return literals, embedded


def _strings(value) -> set:
    if isinstance(value, str):
        return {value}
    found = set()
    if isinstance(value, dict):
        found |= set(value)
        value = list(value.values())
    if isinstance(value, list):
        for item in value:
            found |= _strings(item)
    return found


def _embedded(path: Path) -> set:
    """An embedded file as the binary holds it: its whole text, and a JSON file's strings as the core reads them."""
    data = path.read_bytes().decode("utf-8", "replace")
    found = {data}
    if path.suffix.lower() == ".json":
        try:
            found |= _strings(json.loads(data))
        except ValueError:
            pass
    return found


def _toml(path: Path) -> dict:
    import tomllib
    return tomllib.loads(path.read_text(encoding="utf-8"))


def _normal_dependencies(manifest: dict) -> dict:
    """A crate's [dependencies] and [target.*.dependencies] - what is compiled into it; never [dev-dependencies]."""
    found = dict(manifest.get("dependencies", {}))
    for table in manifest.get("target", {}).values():
        found.update(table.get("dependencies", {}))
    return found


class Core:
    """What the standard product declares, read from its own sources, for (d): `rust_all(literals)` - which of them the
    crates of a Rust binary declare. Derived from the sources every time, never from a list of allowed words."""

    def __init__(self, root: Path = ROOT, cargo_home: Path | None = None):
        self.root = root
        workspace = root / STANDARD_WORKSPACE
        tracked = audit.tracked(root, STANDARD_WORKSPACE + "/crates")
        crates, registry, queue = set(), set(), list(SHIPPED_CRATES)
        while queue:
            name = queue.pop()
            if name in crates:
                continue
            crates.add(name)
            for dependency, spec in _normal_dependencies(_toml(workspace / "crates" / name / "Cargo.toml")).items():
                if isinstance(spec, dict) and "path" in spec:
                    queue.append(Path(spec["path"]).name)
                else:
                    registry.add(spec.get("package", dependency) if isinstance(spec, dict) else dependency)
        self.crates = tuple(sorted(crates))
        self.literals = set()
        for name in self.crates:
            prefix = "%s/crates/%s/" % (STANDARD_WORKSPACE, name)
            for entry in tracked:
                if not entry.startswith(prefix) or not entry.endswith(".rs"):
                    continue
                if entry[len(prefix):].split("/", 1)[0] in _SKIPPED:
                    continue
                path = root / entry
                literals, embedded = rust_source(path.read_text(encoding="utf-8"), path.parent)
                self.literals |= literals
                for pattern in embedded:
                    for found in (sorted(pattern.parent.glob(pattern.name)) if "*" in pattern.name else [pattern]):
                        if found.is_file():
                            self.literals |= _embedded(found)
        self.packages = self._locked(workspace / "Cargo.lock", registry)
        home = cargo_home or Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
        self.sources = [folder for index in sorted((home / "registry" / "src").glob("*"))
                        for folder in (index / ("%s-%s" % package) for package in self.packages) if folder.is_dir()]
        self._decided = {}

    @staticmethod
    def _locked(lock: Path, names: set) -> list:
        """The third-party packages the shipped crates compile, by Cargo.lock: every locked version of each name they
        depend on, and what each of those depends on."""
        if not lock.is_file():
            return []
        by_name = {}
        for package in _toml(lock).get("package", []):
            if str(package.get("source", "")).startswith("registry+"):
                by_name.setdefault(package["name"], []).append(package)
        found, queue = set(), list(names)
        while queue:
            for package in by_name.get(queue.pop(), []):
                key = (package["name"], package["version"])
                if key not in found:
                    found.add(key)
                    queue.extend(dependency.split(" ")[0] for dependency in package.get("dependencies", []))
        return sorted(found)

    def rust_all(self, literals) -> set:
        """Which of `literals` the standard build's Rust declares: the shipped crates' literals and embedded files
        first, then the locked third-party crates' string literals (each file read once, and tokenized only when it
        spells a literal still open)."""
        literals = list(literals)
        open_ = {literal for literal in literals if literal not in self._decided}
        for literal in sorted(open_):
            if any(literal in declared for declared in self.literals):
                self._decided[literal] = True
        open_ = {literal for literal in open_ if literal not in self._decided}
        for folder in self.sources:
            if not open_:
                break
            for path in sorted(folder.rglob("*.rs")):
                if not open_:
                    break
                if path.relative_to(folder).parts[0] in _SKIPPED:
                    continue
                data = path.read_bytes()
                spelled = {literal for literal in open_ if literal.encode("utf-8") in data}
                if not spelled:
                    continue
                declared, _ = rust_source(data.decode("utf-8", "replace"), path.parent)
                for literal in spelled:
                    if any(literal in value for value in declared):
                        self._decided[literal] = True
                        open_.discard(literal)
        for literal in open_:
            self._decided[literal] = False
        return {literal for literal in literals if self._decided.get(literal)}


_CORES = {}


def core(root: Path = ROOT) -> Core:
    """The repository's core, read once per process."""
    if root not in _CORES:
        _CORES[root] = Core(root)
    return _CORES[root]


# ---------------------------------------------------------------------------------- what the advanced Rust declares
ADVANCED_RUST = "src/advanced/rust"
# A Rust literal shorter than this is the standard library's or SQLite's own as often as it is ours ("cannot convert
# float", "INSERT OR REPLACE INTO "), and neither one's source is among what `Core` reads.
RUST_LITERAL = 24
_DECLARES = ("fn", "struct", "enum", "trait", "type", "const", "static", "mod", "union")
_PLACEHOLDER = re.compile(r"\{[^{}]*\}")


def rust_declared(text: str) -> tuple[set, set]:
    """(names, literals) of an advanced Rust file, its #[cfg(test)] items left out: what it declares, and its strings as a
    binary holds them - a format's, the pieces between its placeholders."""
    tokens = _without_tests(rust_tokens(text))
    names = {value for (_, before), (kind, value) in zip(tokens, tokens[1:]) if kind == "word" and before in _DECLARES}
    literals = {piece for kind, value in tokens if kind == "string" for piece in {value, *_PLACEHOLDER.split(value)}}
    return names, literals


def inventory(root: Path = ROOT) -> audit.Inventory:
    """edition_audit.inventory, and the advanced workspace beside it: the bytes of its every file, for (b), the joined
    names its crates declare and the standard product's sources never spell, for (c), and its crates' strings, for (d) and
    (h), which leave out what the standard Rust declares."""
    there = audit._git(root, "ls-files", "-z").decode("utf-8").split("\0")
    tree = audit.inventory(root, without=())
    core_files = [name for name in there if name and not name.startswith("src/advanced/")]
    # A file both workspaces have (the toolchain pin, a licence) is no sign of either.
    shared = {hashlib.sha256((root / name).read_bytes()).hexdigest() for name in core_files
              if name.startswith(STANDARD_WORKSPACE + "/")}
    spelled = set()
    for name in core_files:
        if name.endswith((".rs", ".py", ".ps1", ".js", ".json")) and not name.startswith(("tests/", "scripts/build/")):
            spelled |= set(_WORD.findall((root / name).read_text(encoding="utf-8-sig")))
    digests, names, literals = set(), set(), set()
    for name in audit.tracked(root, ADVANCED_RUST + "/crates", ADVANCED_RUST):
        data = (root / name).read_bytes().replace(b"\r\n", b"\n")
        forms = {hashlib.sha256(form).hexdigest() for form in (data, data.replace(b"\n", b"\r\n"))}
        if data.strip() and not forms & shared:
            digests |= forms
        parts = name[len(ADVANCED_RUST) + 1:].split("/")
        if parts[0] != "crates" or parts[2] in _SKIPPED or not name.endswith(".rs"):
            continue
        declared, held = rust_declared(data.decode("utf-8"))
        names |= declared | {parts[1].replace("-", "_")}
        literals |= held
    return dataclasses.replace(
        tree, digests=tree.digests | digests,
        names=tree.names | {name for name in names - spelled if audit.distinctive(name)},
        literals=tree.literals | {literal for literal in literals if len(literal.strip()) >= RUST_LITERAL})


_EIGHT = re.compile(rb"[\t\n\r\x20-\x7e]{%d,}" % audit.MIN_LENGTH)
_SIXTEEN = re.compile(rb"(?:[\t\n\r\x20-\x7e]\x00){%d,}" % audit.MIN_LENGTH)


def held_literals(data: bytes, literals) -> list:
    """Which of `literals` an executable holds, in UTF-8 or UTF-16, sorted: `audit._holds` for each, read from the
    program's own runs of text, since thousands of searches through a whole program take minutes."""
    eight, sixteen = b"\0".join(_EIGHT.findall(data)), b"\0\0".join(_SIXTEEN.findall(data))
    return [literal for literal in sorted(literals)
            if (literal.encode("ascii") in eight or literal.encode("utf-16-le") in sixteen
                if re.fullmatch(r"[\t\n\r\x20-\x7e]{%d,}" % audit.MIN_LENGTH, literal) else audit._holds(data, literal, word=False))]


def check_executables(standard: dict, tree: audit.Inventory, declared: Core | None = None) -> tuple[list, set]:
    """(d) over every executable of ours in the Rust payload; the findings and the allowances that were needed. A
    literal of the advanced window counts where the core does not declare it (`Core`), and in a Rust binary where it is
    not one plain lowercase word (`plain_word`)."""
    declared = declared or core()
    found, used = [], set()
    for entry in RUST_EXECUTABLES:
        data = standard.get(entry)
        if data is None:
            found.append("(d) the standard archive has no %s to read" % entry)
            continue
        for name in sorted(tree.window):
            if not audit._holds(data, name, word=name not in (audit.PACKAGE, audit.SKILL, audit.SENTINEL)):
                continue
            if (entry, name) in RUST_EXECUTABLE_ALLOWED:
                used.add((entry, name))
            else:
                found.append("(d) %s holds %s" % (entry, name))
        held = held_literals(data, tree.literals)
        if entry in rust_release.RUST_BUILT:
            held = [literal for literal in held if not plain_word(literal)]
            ours = declared.rust_all(held)
            held = [literal for literal in held if literal not in ours]
        found += ["(d) %s holds the literal %r" % (entry, literal) for literal in held]
    return found, used


def _markers(standard: bytes, advanced: bytes) -> list:
    try:
        ours, theirs = json.loads(standard), json.loads(advanced)
    except ValueError:
        return ["(f) the handover marker cannot be read"]
    if ours.get("edition") != "standard" or theirs.get("edition") != "advanced":
        return ["(f) the handover markers do not name their own editions"]
    if dict(ours, edition="advanced") != theirs or standard.replace(b'"standard"', b'"advanced"') != advanced:
        return ["(f) the handover markers differ in more than the edition"]
    return []


def check_superset(standard: dict, advanced: dict) -> list:
    """(f) for the Rust payload."""
    found = []
    for name, data in standard.items():
        if name not in advanced:
            found.append("(f) %s is missing from the advanced archive" % name)
        elif name in PER_EDITION:
            continue
        elif name == audit.MANIFEST:
            found += audit._manifests(data, advanced[name])
        elif name == rust_release.MARKER:
            found += _markers(data, advanced[name])
        elif advanced[name] != data:
            found.append("(f) %s differs in the advanced archive" % name)
    for name in advanced:
        if name not in standard and name not in ADVANCED_ONLY and not any(name.startswith(place)
                                                                          for place in audit.PLACEMENTS):
            found.append("(f) the advanced archive adds %s outside its own places" % name)
    for name in REQUIRED_ADVANCED:
        if name not in advanced:
            found.append("(f) the advanced archive has no %s" % name)
    if audit.WINDOW in standard and advanced.get(audit.WINDOW) == standard[audit.WINDOW]:
        found.append("(f) the advanced archive carries the standard window")
    for name in ADVANCED_CORES:
        if name in standard and advanced.get(name) == standard[name]:
            found.append("(f) the advanced archive's %s is the standard edition's: it carries no car-adv" % name)
    return found


def check_advanced_only(standard: dict, advanced: dict) -> list:
    """(a) The standard archive carries nothing only the advanced edition builds - by its place, its file name anywhere,
    or the advanced archive's bytes of it under any name; (f) the advanced archive carries each."""
    found = []
    for entry in ADVANCED_ONLY:
        data = advanced.get(entry)
        if data is None:
            found.append("(f) the advanced archive has no %s" % entry)
        leaf = entry.rsplit("/", 1)[-1].lower()
        for name, held in standard.items():
            if name == entry or name.replace("\\", "/").rsplit("/", 1)[-1].lower() == leaf:
                found.append("(a) the standard archive carries %s, the advanced edition's alone" % name)
            elif data is not None and held == data:
                found.append("(a) %s has the bytes of the advanced edition's %s" % (name, entry))
    return found


def rebuild_standard(root: Path, work: Path, release: str, setup: bool = False) -> Path:
    """(e): the standard Rust-shaped archive built again from `git archive HEAD` with src/advanced/ deleted first, in
    another folder: its Rust workspace, its window, its archive."""
    tree = work / "tree"
    with tarfile.open(fileobj=io.BytesIO(audit._git(root, "archive", "--format=tar", "HEAD"))) as exported:
        exported.extractall(tree, filter="data")
    shutil.rmtree(tree / "src" / "advanced")
    legacy = tree / "advanced"
    if legacy.exists():
        shutil.rmtree(legacy)
    if (tree / "src" / "advanced").exists():
        raise SystemExit("(e) src/advanced/ could not be deleted from the exported tree")
    bash = shutil.which("bash")
    environment = dict(os.environ, CARGO_BUILD_JOBS=os.environ.get("CARGO_BUILD_JOBS", "2"))
    steps = (("cargo build", [bash, "-c", ". tools/rustflags.sh release && cargo build --release --locked"],
              tree / "src" / "rust"),
             ("rust_release.py", [sys.executable, str(tree / "scripts" / "build" / "rust_release.py"), "--edition", "standard",
                                  "--version", release, "--output", str(work / "dist")] + (["--setup"] if setup else []),
              tree))
    for step, command, folder in steps:
        done = subprocess.run(command, cwd=folder, env=environment, capture_output=True, text=True, encoding="utf-8",
                              errors="replace", timeout=3600, creationflags=audit.NO_WINDOW)
        if done.returncode != 0:
            raise SystemExit("(e) the rebuild's %s failed:\n%s" % (step, (done.stderr or done.stdout)[-3000:]))
    return work / "dist" / rust_release.archive_name("standard", release)


def check_setups(standard: Path, advanced: Path, setups: tuple, root: Path, tree: audit.Inventory) -> list:
    """(h), but for the rebuild. The setup program links the same Rust libraries and catalogs as the other programs, so
    (d)'s literal test is applied to it; every name and the digest checks are the audit's own."""
    image = setups[0].read_bytes()
    try:
        start, end = make_setup.carried_span(image)
    except ValueError:
        outside = b""  # check_setups reports the invalid resource
    else:
        outside = image[:start] + image[end:]
    literals = {word for word in held_literals(outside, tree.literals) if not plain_word(word)}
    exclusive = literals - core(root).rust_all(literals)
    return audit.check_setups(standard.read_bytes(), advanced.read_bytes(), image, setups[1].read_bytes(),
                              dataclasses.replace(tree, literals=frozenset(exclusive)))


def run(standard: Path, advanced: Path, release: str, rebuild: bool, root: Path = ROOT,
        tree: audit.Inventory | None = None, setups: tuple | None = None) -> tuple[list, set]:
    """Every finding, and the allowances that were needed. `tree` is the repository's advanced inventory, when the
    caller has it already; `setups`, the standard and the advanced one-file Setup exe for (h)."""
    tree = tree or inventory(root)
    ours, theirs = audit.entries(standard), audit.entries(advanced)
    opened = audit.expand(ours)
    found = audit.check_paths(opened) + audit.check_digests(opened, tree)
    names, used_names = audit.check_names(opened, tree)
    found += names
    executables, used = check_executables(ours, tree)
    found += executables
    found += audit.check_binaries({name: data for name, data in opened.items() if name not in RUST_EXECUTABLES})
    found += check_superset(ours, theirs)
    found += check_advanced_only(ours, theirs)
    if setups:
        found += check_setups(standard, advanced, setups, root, tree)
    if rebuild:
        with tempfile.TemporaryDirectory(prefix="rust-edition-audit-") as work:
            rebuilt = rebuild_standard(root, Path(work), release, setup=bool(setups))
            found += audit.check_rebuild(standard, rebuilt)
            if setups:
                found += audit.check_setup_rebuild(setups[0], rebuilt.parent / setups[0].name)
    return found, used | used_names


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="The edition audit over the Rust-shaped archives.")
    parser.add_argument("--dist", default=str(rust_release.OUT))
    parser.add_argument("--version", default=None)
    parser.add_argument("--rebuild", action="store_true", help="(e): build the standard archive again without src/advanced/")
    parser.add_argument("--setups", action="store_true", help="(h): the two one-file Setup exes must be there")
    args = parser.parse_args(argv)
    release = args.version or rust_release.version()
    standard = Path(args.dist) / rust_release.archive_name("standard", release)
    advanced = Path(args.dist) / rust_release.archive_name("advanced", release)
    for archive in (standard, advanced):
        if not archive.is_file():
            raise SystemExit("missing %s - build both editions with scripts/build/rust_release.py" % archive)
    setups = tuple(Path(args.dist) / make_setup.setup_name(edition, release) for edition in ("standard", "advanced"))
    if not all(setup.is_file() for setup in setups):
        if args.setups:
            raise SystemExit("missing %s - build them with scripts/build/rust_release.py --setup" % " or ".join(map(str, setups)))
        setups = None
    print("edition audit of %s and %s%s%s" % (standard.name, advanced.name,
                                            ", and their Setup exes" if setups else "",
                                            " (with (e)'s rebuild)" if args.rebuild else ""))
    found, used = run(standard, advanced, release, args.rebuild, setups=setups)
    for entry, name in sorted(used):
        print("  allowed: %s spells %s" % (entry, name))
    for line in found:
        print("  " + line)
    if found:
        print("the standard archive is not proven free of the advanced edition")
        return 1
    print("  (a)-(%s)%s found nothing: the standard archive holds none of the advanced edition"
          % ("h" if setups else "g", "" if args.rebuild else " but (e)"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
