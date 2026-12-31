"""Prove, from the two archives' bytes, that the standard one holds nothing of the advanced edition.

The standard archive is built from a list of trees that does not name `src/advanced/`
(scripts/build/make_release.py), so it cannot hold the advanced code - by construction. This is the
proof that does not take the build script's word for it. It reads the archives that were built,
the repository they were built from, and nothing else, and fails the build on any of eight findings:

  (a) an entry of the standard archive lies where the advanced edition's files go;
  (b) an entry of the standard archive is, byte for byte, a file of the advanced tree;
  (c) a text entry of the standard archive spells an identifier the advanced tree declares, or
      the line every shipped advanced file begins with - except the few lines of edition
      machinery in ALLOWED, each with its reason. A name that is one English word, capitalised
      or in capitals, is looked for only as an identifier in code (`identifiers`);
  (d) one of our own executables in the standard archive holds a name or a string literal of
      the advanced window;
  (e) the standard archive built again from `git archive HEAD`, with `src/advanced/` deleted before
      the build, is not the same file. This is the one that proves the standard bytes do not
      depend on the advanced tree at all: not merely that nothing of it is found, but that
      removing it changes nothing;
  (f) an entry of the standard archive is missing from the advanced one, or differs there -
      except the settings window, which each edition builds for itself, and the manifest's
      display name - or the advanced archive adds anything outside its own two places;
  (g) a binary entry holds the package's, the skill's or the sentinel's name, in UTF-8 or
      UTF-16, or is compiled Python outside the runtime - or is an archive the audit cannot
      open. (a), (b), (c) and (g) read every member of an entry that is itself a ZIP (`expand`)
      as they read an entry, so a zipped copy of the package is found where a copy would be;
  (h) a setup program (scripts/build/make_setup.py) does not carry its edition's archive byte for byte, or
      not its SHA-256; the standard one holds, outside the archive it carries, a name or a literal (d)
      looks for, the package's, the skill's or the sentinel's name, or the advanced archive's digest;
      or the standard one built again, around (e)'s rebuilt archive, is not the same file.

Run in the release build job after both archives and both setup programs are built:

    python scripts/build/edition_audit.py [--dist build/dist]

(e) builds the standard edition again, executables included, so it needs what a release build
needs: Windows, Cargo and Python. The tests (tests/test_edition_audit.py) hold
every check to small archives made for the purpose, where each finding can be put in on
purpose and seen to be caught.
"""
from __future__ import annotations

import argparse
import ast
from dataclasses import dataclass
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
import tokenize
import zipfile

ROOT = Path(__file__).resolve().parents[2]
_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import make_release  # noqa: E402
import make_setup  # noqa: E402

NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)     # no console window under a parent with none
PACKAGE = make_release.ADVANCED_PACKAGE
SKILL = make_release.ADVANCED_SKILL
# What every shipped file under src/advanced/ says in its first lines (tests/editions.py, SENTINEL).
SENTINEL = "ADVANCED-EDITION-CODE"
# The trees under src/advanced/ whose files ship in the advanced edition. Its tests do not.
SHIPPED = ("src", "skills")
# The advanced edition's places in its archive, and the one name its tree has in the
# repository. Nothing of the standard archive may lie in any of them.
PLACEMENTS = tuple("payload/app/%s/" % placed for _tree, placed in make_release.ADVANCED_TREES)
REPOSITORY_TREE = "payload/app/advanced/"
# The two entries the editions may differ in (f): each builds its own settings window, and the
# advanced manifest's display name carries the edition's word.
WINDOW = "payload/" + make_release.GUI_EXE
MANIFEST = "payload/app/.codex-plugin/plugin.json"
# Our own executables, which (d) reads. The runtime's are python.org's, and not ours to judge.
LAUNCHER = "payload/app/mcp/" + make_release.MCP_EXE
EXECUTABLES = (WINDOW, LAUNCHER)
# v0.6.27 (D18): the MCP launcher is car-bin's, built by cargo and linked with Rust's standard library, whose own
# messages carry plain lowercase words ("capacity overflow", "operation interrupted", "address in use"); (d) leaves
# those literals of the advanced window out of it (`plain_word`), as scripts/build/rust_edition_audit.py does for every Rust
# binary of the Rust payload. Reference archive fixtures check every window literal.
RUST_BUILT_EXECUTABLES = (LAUNCHER,)
# The edition machinery: the lines of the standard archive that have to spell an advanced name
# to tell one edition's installation from the other's. Keyed by the entry and the name, so an
# allowance for one is no allowance for another; tests/test_edition_audit.py holds this to the
# files the standard build actually ships, so an allowance nothing uses does not linger.
ALLOWED = {
    ("payload/app/src/codex_auto_resume/edition.py", PACKAGE):
        "the one module of core that looks for the package, by its name (tests/test_edition.py)",
    ("payload/app/scripts/bootstrap.ps1", PACKAGE):
        "tells which edition a tree is by whether the package is in it, as edition.py does, and "
        "which edition an archive is before it unpacks it (Test-Archive)",
    ("payload/app/scripts/bootstrap.ps1", SKILL):
        "refuses a standard archive that carries the advanced skill, which Codex would load from "
        "the plugin tree (Test-Archive)",
    ("install/install.ps1", PACKAGE):
        "tells which edition the payload it installs is, the same way",
}
# The same for our executables (d) and the setup programs (h), outside the archive they carry: the installer window
# (car-installer, v0.6.16) is in both, and tells which edition is installed - and in a setup program which one
# the archive is - by install.ps1's own rule, the package's folder (InstallerFlow.EditionOfSource).
INSTALLER_WINDOW = "the installer window tells which edition is installed by the package's folder (car-installer)"
EXECUTABLE_ALLOWED = {(WINDOW, PACKAGE): INSTALLER_WINDOW}
SETUP_ALLOWED = {PACKAGE: INSTALLER_WINDOW}
# Shorter names and plain words - `create`, `Registry`, `VALUES` - are English (or SQL) as often
# as they are code, and would be found in any text; the checks look for the ones that can only be
# ours (`distinctive`) everywhere, and a capitalised word only among code's identifiers
# (`one_word`).
MIN_LENGTH = 6
_WORD = rb"[A-Za-z0-9_]"


# --------------------------------------------------------------------------- the advanced tree
@dataclass(frozen=True)
class Inventory:
    """What the audit looks for: the advanced tree, as the standard archive must not hold it."""
    digests: frozenset          # SHA-256 of every shipped advanced file, in either line ending
    names: frozenset            # what no text entry may spell (c)
    words: frozenset            # (language, name): what no code entry may use as an identifier (c)
    window: frozenset           # what no executable of ours may hold (d)
    literals: frozenset         # the advanced window's string literals, also for (d)

    @classmethod
    def build(cls, advanced: dict, core_python=(), core_csharp=(), core_powershell=()) -> "Inventory":
        """From the shipped advanced files (repository path -> bytes) and the text of the core's
        Python, C# and PowerShell. A name the core uses too is the core's word, not a sign of the
        advanced edition, so it is left out; so is a literal the core's own contains."""
        core_words = set()
        for text in core_python:
            core_words |= python_words(text)
        core_cs, core_literals = set(), set()
        for text in core_csharp:
            words, literals = csharp(text)
            core_cs |= words
            core_literals |= literals
        core_ps = set()
        for text in core_powershell:
            core_ps |= powershell(text)
        digests, declared, cs_words, cs_literals = set(), set(), set(), set()
        for name, data in advanced.items():
            if not data.strip():
                continue                   # an empty file is every empty file
            for form in (data, data.replace(b"\r\n", b"\n"),
                         data.replace(b"\r\n", b"\n").replace(b"\n", b"\r\n")):
                digests.add(hashlib.sha256(form).hexdigest())
            path = Path(name)
            if path.suffix == ".py":
                declared |= python_declared(data.decode("utf-8"))
                # Its module's name, and its packages': `__init__` names none of them, and nor does `__main__` (v0.6.20,
                # the courier's), which every runnable Python module spells.
                declared |= {part for part in path.with_suffix("").parts
                             if part not in ("advanced", "src", "__init__", "__main__")}
            elif path.suffix == ".cs":
                words, literals = csharp(data.decode("utf-8"))
                cs_words |= words
                cs_literals |= literals
        # A name Python's own standard library gives a module is no sign of the advanced edition: the
        # bundled runtime spells it (python313.zip's _pyrepl/mypy.ini says `_overlapped`, which the advanced
        # IPC also names a helper; v0.6.16-beta.4's first release run stopped on it).
        declared -= set(getattr(sys, "stdlib_module_names", ()))
        strong = {PACKAGE, SKILL, SENTINEL}
        names = strong | {name for name in declared - core_words if distinctive(name)}
        # A one-word name is the core's own in the language whose core code uses it: `Verdict`
        # is a property of the bootstrap's, and in PowerShell it is no sign of anything.
        plain = {name for name in declared if one_word(name)}
        words = ({("python", name) for name in plain - core_words}
                 | {("csharp", name) for name in plain - core_cs}
                 | {("powershell", name) for name in plain - core_ps})
        window = strong | {name for name in cs_words - core_cs if distinctive(name)}
        literals = {literal for literal in cs_literals
                    if len(literal) >= MIN_LENGTH and literal not in core_cs
                    and not any(literal in other for other in core_literals)}
        return cls(frozenset(digests), frozenset(names), frozenset(words), frozenset(window),
                   frozenset(literals))


def distinctive(name: str) -> bool:
    """A name only code has: joined words - CamelCase, an underscore, a digit.

    One word with a capital or in capitals is not one. `Registry`, `Runtime` and `Verdict`
    begin sentences in the standard edition's documents and comments, and `VALUES` is in every
    SQL insert its store makes; the advanced tree declaring a class or a constant by such a word
    does not make every sentence that says it a leak. A file of the advanced tree carried across
    whole is still found by the sentinel it begins with and the joined names it declares, and
    such a word is looked for where a sentence is not: among the identifiers of code (`one_word`)."""
    if len(name) < MIN_LENGTH:
        return False
    joined = any(c.isupper() for c in name[1:]) and any(c.islower() for c in name)
    return joined or "_" in name or any(c.isdigit() for c in name)


def one_word(name: str) -> bool:
    """A name that is one word, capitalised or in capitals - `Verdict`, `FAMILIES`, `TABLES`.

    Too plain for (c) to look for in any text, and too much to let go: the advanced tree's
    vocabulary enums and its tables of standards, schema and probes are declared by such names,
    and one of them copied alone into core source had no joined name to be found by. It is
    looked for only as an identifier in code (`identifiers`), where a sentence does not reach -
    not in a comment, a docstring, a string or a document. Plain lowercase words are left out
    even there: `create` and `records` are every program's."""
    return len(name) >= MIN_LENGTH and not distinctive(name) and not name.islower()


def python_words(text: str) -> set:
    """Every identifier a Python module binds or uses."""
    words = set()
    for node in ast.walk(ast.parse(text)):
        if isinstance(node, ast.Name):
            words.add(node.id)
        elif isinstance(node, ast.Attribute):
            words.add(node.attr)
        elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            words.add(node.name)
        elif isinstance(node, ast.arg):
            words.add(node.arg)
        elif isinstance(node, ast.keyword) and node.arg:
            words.add(node.arg)
        elif isinstance(node, ast.alias):
            words.update(node.name.split("."))
            if node.asname:
                words.add(node.asname)
        elif isinstance(node, ast.ImportFrom) and node.module:
            words.update(node.module.split("."))
    return words


def python_declared(text: str) -> set:
    """What a Python module declares: every function and class, and every name assigned in
    the module's body or a class's."""
    tree = ast.parse(text)
    names = {node.name for node in ast.walk(tree)
             if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef))}
    scopes = [tree] + [node for node in ast.walk(tree) if isinstance(node, ast.ClassDef)]
    for scope in scopes:
        for statement in scope.body:
            if isinstance(statement, ast.Assign):
                targets = statement.targets
            elif isinstance(statement, ast.AnnAssign):
                targets = [statement.target]
            else:
                continue
            for target in targets:
                names |= {item.id for item in ast.walk(target) if isinstance(item, ast.Name)}
    return names


_CSHARP = re.compile(r"""
      (?P<comment>//[^\n]*|/\*.*?\*/)
    | (?P<verbatim>@"(?:[^"]|"")*")
    | (?P<string>"(?:\\.|[^"\\\n])*")
    | (?P<char>'(?:\\.|[^'\\\n])+')
    | (?P<word>[A-Za-z_][A-Za-z0-9_]*)
""", re.S | re.X)
_ESCAPES = {"n": "\n", "r": "\r", "t": "\t", "0": "\0", "\\": "\\", '"': '"', "'": "'"}


def csharp(text: str) -> tuple[set, set]:
    """A C# source's identifiers and string literals. Comments are neither, and what a string
    says is not an identifier."""
    words, literals = set(), set()
    for match in _CSHARP.finditer(text):
        kind, token = match.lastgroup, match.group()
        if kind == "word":
            words.add(token)
        elif kind == "string":
            literals.add(re.sub(r"\\(.)", lambda m: _ESCAPES.get(m.group(1), m.group(1)), token[1:-1]))
        elif kind == "verbatim":
            literals.add(token[2:-1].replace('""', '"'))
    return words, literals


_POWERSHELL = re.compile(r"""
      (?P<comment><\#.*?\#>|\#[^\n]*)
    | (?P<here>@"[ \t]*\r?\n.*?\r?\n"@|@'[ \t]*\r?\n.*?\r?\n'@)
    | (?P<string>"(?:`.|""|[^"`])*"|'(?:''|[^'])*')
    | (?P<word>[A-Za-z_][A-Za-z0-9_]*)
""", re.S | re.X)
_CODE = {".py": "python", ".pyw": "python", ".cs": "csharp", ".ps1": "powershell",
         ".psm1": "powershell", ".psd1": "powershell"}


def powershell(text: str) -> set:
    """A PowerShell script's identifiers - its variables, properties, commands and types - and
    none of what its comments and strings say."""
    return {match.group() for match in _POWERSHELL.finditer(text) if match.lastgroup == "word"}


def language(entry: str) -> str | None:
    """The language a code entry is written in, by its extension, or None for one that is not."""
    return _CODE.get(Path(entry).suffix.lower())


def identifiers(kind: str | None, content: str) -> set:
    """The identifiers a code entry in language `kind` uses - none of what its comments,
    strings and docstrings say - or nothing for an entry that is not code. Python that does not
    tokenize is read for every word in it, which finds more, never less."""
    if kind == "csharp":
        return csharp(content)[0]
    if kind == "powershell":
        return powershell(content)
    if kind == "python":
        try:
            return {token.string for token in tokenize.generate_tokens(io.StringIO(content).readline)
                    if token.type == tokenize.NAME}
        except (tokenize.TokenError, SyntaxError):
            return set(re.findall(r"[A-Za-z_][A-Za-z0-9_]*", content))
    return set()


def _git(root: Path, *arguments: str) -> bytes:
    done = subprocess.run(["git", "-C", str(root), *arguments], capture_output=True, timeout=300,
                          creationflags=NO_WINDOW)
    if done.returncode != 0:
        raise SystemExit("git %s failed: %s" % (arguments[0], done.stderr.decode("utf-8", "replace").strip()))
    return done.stdout


def tracked(root: Path, *trees: str) -> list:
    """Every tracked file under the trees, as git spells it. Loud: an audit of nothing proves
    nothing, and a listing that came back empty is not an advanced tree with nothing in it."""
    names = sorted(name for name in _git(root, "ls-files", "-z", "--", *trees).decode("utf-8").split("\0")
                   if name)
    for tree in trees:
        if not any(name == tree or name.startswith(tree.rstrip("/") + "/") for name in names):
            raise SystemExit("git lists nothing under %s" % tree)
    return names


def inventory(root: Path = ROOT, without=None) -> Inventory:
    """Use the complete native inventory unless called for its non-Rust inputs."""
    if without is None:
        import rust_edition_audit
        return rust_edition_audit.inventory(root)
    advanced = {name: (root / name).read_bytes()
                for name in tracked(root, *("src/advanced/" + tree for tree in SHIPPED if "src/advanced/" + tree not in without))}
    ours = [name for name in tracked(root, "src/codex_auto_resume", "src/auto_resume.py", "scripts", "src/setup/python")
            if not name.startswith("scripts/build/")]
    python = [(root / name).read_text(encoding="utf-8") for name in ours if name.endswith(".py")]
    scripts = [(root / name).read_text(encoding="utf-8-sig") for name in ours if name.endswith(".ps1")]
    return Inventory.build(advanced, python, [], scripts)


# --------------------------------------------------------------------------------- the checks
def entries(archive: Path) -> dict:
    """Every entry of a ZIP, by name, in the archive's order."""
    with zipfile.ZipFile(archive) as bundle:
        return {info.filename: bundle.read(info) for info in bundle.infolist() if not info.is_dir()}


def text(data: bytes) -> str | None:
    """The entry as text, or None for a binary: UTF-8 and no NUL."""
    if b"\0" in data:
        return None
    try:
        return data.decode("utf-8-sig")
    except UnicodeDecodeError:
        return None


def check_paths(standard: dict) -> list:
    """(a) Nothing of the standard archive where the advanced edition's files go."""
    found = []
    for name in standard:
        lowered = name.replace("\\", "/").lower()
        parts = set(lowered.split("/"))
        if (PACKAGE.lower() in parts or SKILL.lower() in parts or lowered.startswith((REPOSITORY_TREE, "payload/app/src/advanced/",
                                    "payload/app/src/rust/", "payload/app/src/gui/"))
                or any(lowered.startswith(place.lower()) for place in PLACEMENTS)):
            found.append("(a) %s lies where the advanced edition's files go" % name)
    return found


def check_digests(standard: dict, advanced: Inventory) -> list:
    """(b) No entry of the standard archive is a file of the advanced tree."""
    return ["(b) %s has the bytes of a file of the advanced tree" % name
            for name, data in standard.items() if hashlib.sha256(data).hexdigest() in advanced.digests]


def _spells(haystack: str, name: str) -> bool:
    if name not in haystack:
        return False
    if name in (PACKAGE, SKILL, SENTINEL):
        return True
    return re.search(r"(?<![A-Za-z0-9_])%s(?![A-Za-z0-9_])" % re.escape(name), haystack) is not None


def check_names(standard: dict, advanced: Inventory) -> tuple[list, set]:
    """(c) No text entry spells an advanced name, and no code entry uses one of its one-word
    names as an identifier, outside the edition machinery. Returns the findings and the
    allowances that were needed, so a caller can see none has gone stale."""
    found, used = [], set()
    for entry, data in standard.items():
        content = text(data)
        if content is None:
            continue
        kind = language(entry)
        wanted = {name for spoken, name in advanced.words if spoken == kind}
        used_here = identifiers(kind, content) & wanted if wanted else set()
        for name in sorted(advanced.names | used_here):
            if name in advanced.names and not _spells(content, name):
                continue
            if (entry, name) in ALLOWED:
                used.add((entry, name))
            else:
                found.append("(c) %s spells %s" % (entry, name))
    return found, used


def _holds(data: bytes, name: str, word: bool) -> bool:
    for encoding in ("utf-8", "utf-16-le"):
        needle = name.encode(encoding)
        if needle not in data:
            continue                       # nowhere at all, so nowhere as a word: the search is for the bytes that are there
        if not word:
            return True
        if encoding == "utf-8":
            pattern = rb"(?<!" + _WORD + rb")" + re.escape(needle) + rb"(?!" + _WORD + rb")"
        else:
            pattern = rb"(?<!" + _WORD + rb"\x00)" + re.escape(needle) + rb"(?!" + _WORD + rb"\x00)"
        if re.search(pattern, data):
            return True
    return False


def plain_word(literal: str) -> bool:
    """One plain lowercase word (`capacity`, `returned`): every Rust binary carries such words in the standard
    library's own messages ("capacity overflow"), as every program has `create` and `records` - the words
    one_word leaves out of (c) for that reason. The advanced window's other literals are still looked for."""
    return literal.isascii() and literal.isalpha() and literal.islower()


def check_executables(standard: dict, advanced: Inventory) -> list:
    """(d) Our executables in the standard archive hold no name and no literal of the advanced
    window: not as metadata (UTF-8) and not as a string or a resource (UTF-16); in the Rust-built launcher, no
    literal but the plain words Rust's standard library spells (`plain_word`)."""
    found = []
    for entry in EXECUTABLES:
        data = standard.get(entry)
        if data is None:
            found.append("(d) the standard archive has no %s to read" % entry)
            continue
        for name in sorted(advanced.window):
            if (entry, name) in EXECUTABLE_ALLOWED:
                continue
            if _holds(data, name, word=name not in (PACKAGE, SKILL, SENTINEL)):
                found.append("(d) %s holds %s" % (entry, name))
        for literal in sorted(advanced.literals):
            if entry in RUST_BUILT_EXECUTABLES and plain_word(literal):
                continue
            if _holds(data, literal, word=False):
                found.append("(d) %s holds the literal %r" % (entry, literal))
    return found


# Compiled Python is what a module of the package would be shipped as without its source. The
# runtime's own standard library is compiled (payload/runtime/python3XX.zip), and nothing else
# the standard archive ships is: make_release leaves every .pyc and .pyo of ours out.
RUNTIME = "payload/runtime/"
_BYTECODE = (".pyc", ".pyo")


def _unreadable_archive(data: bytes) -> bool:
    return data[:4] == b"PK\x03\x04"


def expand(standard: dict, depth: int = 3) -> dict:
    """Every entry, and every member of an entry that is itself a ZIP - a .zip, a .pyz, whatever
    it is named - as `entry/member`, down to `depth` archives deep.

    Where the standard archive holds a zipped copy of the package, stored or deflated, its files
    are in there as they are: (a) finds the package's name in a member's path, (b) its bytes,
    (c) and (g) what it spells. An entry that begins as a ZIP does and cannot be opened is kept
    as it is, and (g) says so: what cannot be read proves nothing."""
    found = dict(standard)
    if depth <= 0:
        return found
    for name, data in standard.items():
        try:
            if not zipfile.is_zipfile(io.BytesIO(data)):
                continue
            with zipfile.ZipFile(io.BytesIO(data)) as inner:
                members = {"%s/%s" % (name, info.filename): inner.read(info)
                           for info in inner.infolist() if not info.is_dir()}
        except Exception:                  # encrypted, a method zipfile lacks, or no ZIP at all
            continue
        found.update(expand(members, depth - 1))
    return found


def _compiled(name: str, data: bytes) -> bool:
    """A .pyc or .pyo by its name, or by its header: a magic number of Python 3 and CRLF."""
    if name.lower().endswith(_BYTECODE):
        return True
    return len(data) >= 16 and data[2:4] == b"\r\n" and 3000 <= int.from_bytes(data[:2], "little") < 4000


def check_binaries(standard: dict) -> list:
    """(g) What a binary entry holds: the package's, the skill's or the sentinel's name, as bytes
    in UTF-8 or UTF-16 - a .pyc keeps its module's path, a data file its text - and whether it is
    compiled Python outside the runtime, which a module of the package could be shipped as with
    no name of it left in. `standard` is `expand`ed first by the caller. Our two executables are
    (d)'s, which reads them for every name of the window."""
    found = []
    for name, data in standard.items():
        if name in EXECUTABLES or text(data) is not None:
            continue
        if _compiled(name, data) and not name.startswith(RUNTIME):
            found.append("(g) %s is compiled Python outside the runtime" % name)
            continue
        for strong in (PACKAGE, SKILL, SENTINEL):
            if _holds(data, strong, word=False):
                found.append("(g) %s holds %s" % (name, strong))
        if _unreadable_archive(data):
            try:
                with zipfile.ZipFile(io.BytesIO(data)) as inner:
                    readable = inner.testzip() is None
            except Exception:
                readable = False
            if not readable:
                found.append("(g) %s is an archive the audit cannot open" % name)
    return found


def check_rebuild(standard: Path, rebuilt: Path) -> list:
    """(e) The standard archive and the one built again without src/advanced/ are one file."""
    first, second = standard.read_bytes(), rebuilt.read_bytes()
    if first == second:
        return []
    found = ["(e) the standard archive is not the one built from `git archive HEAD` without src/advanced/ "
             "(%s, rebuilt %s)" % (hashlib.sha256(first).hexdigest(), hashlib.sha256(second).hexdigest())]
    ours, again = entries(standard), entries(rebuilt)
    for name in sorted(set(ours) | set(again)):
        if ours.get(name) != again.get(name):
            state = ("only in the archive" if name not in again else
                     "only in the rebuild" if name not in ours else "differs")
            found.append("(e)   %s: %s" % (name, state))
    return found


def check_superset(standard: dict, advanced: dict) -> list:
    """(f) The advanced archive is the standard one plus its own two places: every standard
    entry is there with the same bytes, but the window and the display name."""
    found = []
    for name, data in standard.items():
        if name not in advanced:
            found.append("(f) %s is missing from the advanced archive" % name)
        elif name == WINDOW:
            continue
        elif name == MANIFEST:
            found += _manifests(data, advanced[name])
        elif advanced[name] != data:
            found.append("(f) %s differs in the advanced archive" % name)
    for name in advanced:
        if name not in standard and not any(name.startswith(place) for place in PLACEMENTS):
            found.append("(f) the advanced archive adds %s outside its own places" % name)
    for name in make_release.REQUIRED_ADVANCED_FILES:
        if "payload/app/" + name not in advanced:
            found.append("(f) the advanced archive has no payload/app/%s" % name)
    return found


def _manifests(standard: bytes, advanced: bytes) -> list:
    """The one difference the manifests may have: the display name, with the edition's word."""
    try:
        ours, theirs = json.loads(standard), json.loads(advanced)
        name = ours["interface"]["displayName"]
        expected = "%s %s" % (name, make_release.ADVANCED_WORD)
    except (ValueError, KeyError, TypeError):
        return ["(f) the manifest cannot be read"]
    if theirs.get("interface", {}).get("displayName") != expected:
        return ["(f) the advanced manifest's display name is not %r" % expected]
    before, after = json.dumps(name).encode("utf-8"), json.dumps(expected).encode("utf-8")
    if standard.count(before) != 1 or standard.replace(before, after) != advanced:
        return ["(f) the manifests differ in more than the display name"]
    return []


# ------------------------------------------------------------------------------ the setup programs
def check_setups(standard_zip: bytes, advanced_zip: bytes, standard_setup: bytes, advanced_setup: bytes,
                 advanced: Inventory) -> list:
    """(h) Each setup program carries its own edition's archive, byte for byte, with that archive's
    SHA-256 beside it; and the standard one holds nothing of the advanced edition outside the archive
    it carries - whose bytes (a) to (g) have read already, as the standard archive."""
    found = []
    for label, image, archive in (("standard", standard_setup, standard_zip),
                                  ("advanced", advanced_setup, advanced_zip)):
        try:
            start, end = make_setup.carried_span(image)
        except ValueError as exc:
            found.append("(h) the %s setup program: %s" % (label, exc))
            continue
        if image[start:end] != archive:
            found.append("(h) the %s setup program does not carry the %s archive byte for byte" % (label, label))
        if hashlib.sha256(archive).hexdigest().encode("ascii") not in image[:start] + image[end:]:
            found.append("(h) the %s setup program does not hold the %s archive's SHA-256" % (label, label))
        if label != "standard":
            continue
        outside = image[:start] + image[end:]
        for name in sorted(advanced.window | {PACKAGE, SKILL, SENTINEL}):
            if name in SETUP_ALLOWED:
                continue
            if _holds(outside, name, word=name not in (PACKAGE, SKILL, SENTINEL)):
                found.append("(h) the standard setup program holds %s" % name)
        for literal in sorted(advanced.literals):
            if _holds(outside, literal, word=False):
                found.append("(h) the standard setup program holds the literal %r" % literal)
        if _holds(outside, hashlib.sha256(advanced_zip).hexdigest(), word=False):
            found.append("(h) the standard setup program holds the advanced archive's SHA-256")
    return found


def check_setup_rebuild(standard_setup: Path, rebuilt: Path) -> list:
    """(h) The standard setup program and the one built again around (e)'s rebuilt archive are one file."""
    if not rebuilt.is_file():
        return ["(h) the rebuild made no %s" % rebuilt.name]
    if standard_setup.read_bytes() != rebuilt.read_bytes():
        return ["(h) %s is not the one built again from `git archive HEAD` without src/advanced/" % standard_setup.name]
    return []


# ------------------------------------------------------------------------------- (e)'s rebuild
def _powershell() -> str:
    """pwsh where there is one, as the release workflow runs the build; Windows PowerShell
    otherwise. Either compiles the same bytes: the script hands csc the same arguments."""
    found = shutil.which("pwsh")
    if found:
        return found
    return str(Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32" / "WindowsPowerShell"
               / "v1.0" / "powershell.exe")


def rebuild_standard(root: Path, work: Path) -> Path:
    """The standard archive built again from the commit alone, with src/advanced/ deleted first.

    `git archive HEAD`, not the working tree, so nothing uncommitted and nothing untracked can
    stand in for what the commit holds. The runtime is the one the first build verified, taken
    from its cache only to save the download; make_release checks its digest again."""
    tree = work / "tree"
    with tarfile.open(fileobj=io.BytesIO(_git(root, "archive", "--format=tar", "HEAD"))) as exported:
        exported.extractall(tree, filter="data")
    shutil.rmtree(tree / "src" / "advanced")
    legacy = tree / "advanced"
    if legacy.exists():
        shutil.rmtree(legacy)
    if (tree / "src" / "advanced").exists():
        raise SystemExit("(e) src/advanced/ could not be deleted from the exported tree")
    cached = root / "build" / "cache" / make_release.PYTHON_ZIP
    if cached.is_file():
        (tree / "build" / "cache").mkdir(parents=True, exist_ok=True)
        shutil.copyfile(cached, tree / "build" / "cache" / make_release.PYTHON_ZIP)
    steps = (("make_release.py", [sys.executable, str(tree / "scripts" / "build" / "make_release.py"),
                                  "--rust", "--build", "--edition", "standard", "--output", str(work / "dist")]),)
    for step, command in steps:
        done = subprocess.run(command, capture_output=True, text=True, encoding="utf-8",
                              errors="replace", timeout=1800, creationflags=NO_WINDOW)
        if done.returncode != 0:
            raise SystemExit("(e) the rebuild's %s failed:\n%s"
                             % (step, (done.stderr or done.stdout)[-2000:]))
    manifest = json.loads((tree / ".codex-plugin" / "plugin.json").read_text(encoding="utf-8-sig"))
    return work / "dist" / make_release.archive_name("standard", str(manifest["version"]))


# -------------------------------------------------------------------------------------- main
def audit(standard: Path, advanced: Path, root: Path = ROOT, rebuild=rebuild_standard, setups=None) -> list:
    """Every finding, (a) to (h), as a sentence each. None means the standard archive holds
    nothing of the advanced edition, and the advanced one adds only its own. (h) reads the two
    setup programs when `setups` names them, standard first."""
    tree = inventory(root)
    ours, theirs = entries(standard), entries(advanced)
    opened = expand(ours)
    found = check_paths(opened) + check_digests(opened, tree)
    found += check_names(opened, tree)[0]
    found += check_executables(ours, tree)
    found += check_binaries(opened)
    with tempfile.TemporaryDirectory(prefix="edition-audit-") as work:
        rebuilt = rebuild(root, Path(work))
        found += check_rebuild(standard, rebuilt)
        if setups:
            found += check_setup_rebuild(setups[0], rebuilt.parent / setups[0].name)
    found += check_superset(ours, theirs)
    if setups:
        # The setup programs are the Rust ones around either kind of archive (v0.6.29), so they are read by its rule.
        import rust_edition_audit
        found += rust_edition_audit.check_setups(standard, advanced, setups, root, tree)
    return found


# v0.6.27 (gate check 2, DECISIONS.md "Gate check 2 and the tag's edited tests"): this file stays the release workflow's
# command, as v0.6.26's tests read release.yml. With --rust the line is the Rust payload's: the audit (a)-(h) over the
# Rust-shaped archives and setup programs, handed the rest of the line as it is (scripts/build/rust_edition_audit.py). Without
# --rust nothing here changed.
RUST = "--rust"


def rust(argv: list) -> int:
    """The Rust payload's step: scripts/build/rust_edition_audit.py's main, given `argv` without --rust."""
    here = str(Path(__file__).resolve().parent)
    if here not in sys.path:
        sys.path.insert(0, here)
    import rust_edition_audit
    return rust_edition_audit.main([each for each in argv if each != RUST])


def main(argv=None) -> int:
    argv = sys.argv[1:] if argv is None else list(argv)
    if RUST in argv:
        return rust(argv)
    parser = argparse.ArgumentParser(description="Prove the standard archive holds no advanced code.")
    parser.add_argument("--dist", default=str(make_release.OUT),
                        help="where make_release.py wrote both archives (default: build/dist)")
    args = parser.parse_args(argv)
    release = make_release.version()
    standard = Path(args.dist) / make_release.archive_name("standard", release)
    advanced = Path(args.dist) / make_release.archive_name("advanced", release)
    for archive in (standard, advanced):
        if not archive.is_file():
            raise SystemExit("missing %s - build both editions first" % archive)
    setups = tuple(Path(args.dist) / make_setup.setup_name(edition, release) for edition in make_setup.EDITIONS)
    for setup in setups:
        if not setup.is_file():
            raise SystemExit("missing %s - scripts/build/make_release.py builds it beside its archive" % setup)
    print("edition audit of %s and %s, and %s and %s" % (standard.name, advanced.name, setups[0].name,
                                                          setups[1].name))
    found = audit(standard, advanced, setups=setups)
    for line in found:
        print("  " + line)
    if found:
        print("the standard archive is not proven free of the advanced edition")
        return 1
    print("  (a)-(h) found nothing: the standard archive and setup program hold none of the advanced edition")
    return 0


if __name__ == "__main__":
    sys.exit(main())
