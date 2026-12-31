"""Holds the Rust groundwork to what PLAN.md 1.1-1.3 and 2 say it is. Python standard library only; run from anywhere:

    python src/rust/tools/check_groundwork.py

It checks, and exits 1 with every finding if one fails:

* the two workspaces' shared files agree (rust-toolchain.toml, .cargo/config.toml, deny.toml, tools/rustflags.sh, the
  [profile.*] tables), because a config file and a profile belong to the workspace root they sit in;
* tools/rustflags.sh repeats every rustflag of the config (RUSTFLAGS replaces the config's list whole);
* nothing under src/rust/ names the advanced edition (D2: deleting src/advanced/ must change nothing the standard workspace
  reads): the names the Python product's edition audit looks for (scripts/build/edition_audit.py: the advanced package, the skill
  and the sentinel), a crate `car-adv*` and the path `src/advanced/`. The word "advanced" alone is not a name: the tier
  "advanced" of the compatibility vocabulary, the logbook's sentences and src/gui/Brand.cs's comment hold it, as the Python
  product's standard files do;
* `cargo metadata` shows exactly the crates of PLAN.md 1.2 and exactly the edges of EXPECTED below, both ways, in
  each workspace (cargo itself refuses a cycle; this refuses an edge nobody decided);
* the two Cargo.lock files give every crate they share the same version.

EXPECTED is test_stack.EDGES read as crates, minus the cuts C1-C6 of PLAN.md 1.3. A seat that fills a crate and
needs an edge changes EXPECTED in the same commit and says why; an edge is added only when the Python import it
stands for exists.
"""
from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
STD = ROOT / "src" / "rust"
ADV = ROOT / "src" / "advanced" / "rust"

# crate -> the crates it depends on, inside the standard workspace.
STANDARD = {
    "car-machine": set(),
    "car-words": {"car-machine"},                       # words -> machine
    "car-brand": set(),
    "car-config": {"car-machine"},                      # config -> machine (C2 cut config -> policy)
    "car-platform": {"car-machine"},                    # platform -> machine
    "car-policy": {"car-machine", "car-words"},         # C3/C4 cut policy -> codex, policy -> store
    "car-store": {"car-machine", "car-policy"},
    "car-codex": {"car-config", "car-machine", "car-platform", "car-policy"},
    "car-scheduler": {"car-machine", "car-policy"},
    # B17 (seat a1b17): the engine reaches Codex through its seam alone; its adapters over car-codex are car-watcher's
    "car-engine": {"car-machine", "car-policy", "car-scheduler", "car-words"},
    # seat appjoin: the engine for any app of the boundary car_machine::app; Codex keeps its own join in car-watcher
    "car-appjoin": {"car-engine", "car-machine", "car-platform", "car-scheduler"},
    # tray, popup and notifications are C#; what the watcher reads of them is car-surface (PLAN.md 1.5)
    "car-surface": {"car-brand", "car-machine", "car-platform", "car-policy", "car-words"},
    # v0.6.29 (seat winbase, step W0b): the parts the Rust windows are drawn with. Colours, corners and shadows are car-brand's,
    # drawing and measuring car-platform's `ui`, the languages and which of them are read from the right car-words'
    "car-ui": {"car-brand", "car-platform", "car-words"},
    # W4a uses machine JSON, catalog words and the shared Windows drawing stack, below car-window.
    "car-installer": {"car-brand", "car-machine", "car-platform", "car-ui", "car-words"},
    # W2a draws with car-ui and brand, reads wire with machine JSON, and uses platform peers and catalog words. The setup
    # window it shows over itself for an update or another version, and answers a handover and an uninstall with, is
    # car-installer's.
    "car-window": {"car-brand", "car-installer", "car-machine", "car-platform", "car-surface", "car-ui", "car-words"},
    # W3a draws the tray from surface and brand data. The core stays across the six-export DLL boundary.
    "car-tray": {"car-brand", "car-machine", "car-platform", "car-surface", "car-ui", "car-words"},
    # C5 cut control -> watcher, C6 cut control -> tray; control -> notifications is control -> car-surface
    "car-control": {"car-brand", "car-codex", "car-config", "car-machine", "car-platform", "car-policy",
                    "car-store", "car-surface", "car-words"},
    "car-watcher": {"car-codex", "car-config", "car-control", "car-engine", "car-machine", "car-platform",
                    "car-policy", "car-scheduler", "car-store", "car-surface", "car-words"},
    # the entry points sit above control and watcher (C5)
    # S8.2: the stub core's test-double forward and the setup program start their child through car-platform's starter
    # S5.2: the command line reads the config, the store, the settings, the words and the vocabulary and asks
    # car-platform for the registrations (cli.py and commands/* import config, store, settings, l10n, machine and
    # startup/shortcut/addremove); Integration 8: `activate` reads the notices' URIs with car-surface's notice_uris
    "car-bin": {"car-config", "car-control", "car-machine", "car-platform", "car-policy", "car-store", "car-surface",
                "car-watcher", "car-words"},
    # P6 step 0: the host contracts write their replies with car-machine's JSON and take an edition's plug (car-policy Guarded)
    "car-host": {"car-control", "car-machine", "car-policy", "car-watcher"},
    "car-legacy": {"car-platform"},
    # dev only: it writes its replies through car-machine's Python-compatible JSON writer (S0.2) instead of an inline copy;
    # S1.1: it calls the leaf crates it holds to the reference (src/leaves/), car-brand's edge added with car-brand's calls;
    # S1.2: it runs the store's calls through car-store, which replaced its state.rs stand-in;
    # Integration 2: it wires car-platform's link probe (the one `Path.is_symlink()`) into car-store's and car-config's `Links`;
    # S3.2: it runs car-codex's readers (src/codex.rs: `codex.script` and the `codex.*` cases of `leaves.batch`);
    # S4.1: it drives car-engine's engine and car-scheduler's watch (src/engine.rs: `engine.open`, `engine.step`);
    # S5.1a: it runs car-control's bridge over a scratch home (src/bridge.rs: `bridge.run`);
    # S6.0: it runs car-surface's models and decisions (src/surface.rs: `surface.batch`);
    # S5.2: car-core-stub (the CODEX_AR_CORE=rust shim's program) runs car-bin's roles and command line.
    # S6.1: it runs car-watcher's loop over a scripted world and its pieces (src/watcher.rs: `watcher.loop`, `watcher.batch`).
    # Seat R0: `bench host` calls car-host's six exports in-process, as car-host's own tests do (src/bench/host.rs).
    "car-harness": {"car-bin", "car-brand", "car-codex", "car-config", "car-control", "car-engine", "car-host",
                    "car-machine", "car-platform", "car-policy", "car-scheduler", "car-store", "car-surface", "car-watcher",
                    "car-words"},
}
# Exact direct edges. Only the composition crate takes the full set of standard libraries.
# Only the edition window needs car-ui and Direct2D.
LIBS = {name for name, deps in STANDARD.items()} - {"car-appjoin", "car-bin", "car-host", "car-legacy", "car-harness", "car-ui", "car-installer", "car-window", "car-tray"}
ADVANCED_RANK = {
    "car-adv-machine": 1, "car-adv-platform": 2, "car-adv-policy": 4, "car-adv-hook": 4, "car-adv-store": 5, "car-adv-codex": 6, "car-adv-courier": 6,
    "car-adv-control": 7, "car-adv": 8,
    "car-adv-bin": 9, "car-adv-host": 9, "car-adv-window": 9,
}
ADVANCED = {
    "car-adv": set(LIBS) | {"car-adv-machine", "car-adv-platform", "car-adv-policy", "car-adv-store",
                             "car-adv-codex", "car-adv-control", "car-adv-courier", "car-adv-hook"},
    "car-adv-machine": {"car-machine"},
    "car-adv-hook": {"car-adv-machine", "car-codex", "car-machine", "car-platform", "car-policy"},
    "car-adv-codex": {"car-adv-machine", "car-adv-platform", "car-adv-policy", "car-adv-store", "car-codex",
                     "car-config", "car-control", "car-machine", "car-platform", "car-policy", "car-store",
                     "car-surface"},
    "car-adv-control": {"car-adv-codex", "car-adv-courier", "car-adv-hook", "car-adv-machine", "car-adv-platform",
                        "car-adv-policy", "car-adv-store", "car-codex", "car-config", "car-control", "car-machine",
                        "car-platform", "car-policy", "car-store", "car-words"},
    "car-adv-courier": {"car-adv-machine", "car-adv-platform", "car-adv-policy", "car-adv-store", "car-codex",
                        "car-config", "car-machine", "car-platform", "car-words"},
    "car-adv-store": {"car-adv-machine", "car-adv-platform", "car-adv-policy", "car-config", "car-machine",
                     "car-platform", "car-policy", "car-store"},
    "car-adv-platform": {"car-adv-machine", "car-machine", "car-platform"},
    "car-adv-policy": {"car-adv-machine", "car-codex", "car-config", "car-machine",
                       "car-platform", "car-policy", "car-words"},
    # The edition window reads the bridge. No edge into the edition engine.
    "car-adv-window": {"car-window", "car-ui", "car-surface", "car-brand", "car-machine", "car-platform", "car-words"},
    # S6.2a: the Stop hook launcher (codex-auto-resume-hook) starts the core through car-platform's one starter.
    "car-adv-bin": {"car-adv", "car-bin", "car-platform"},
    # S6.2b: the advanced factory's plug is a `car_policy::plug::Plug` (plug.py's AdvancedPlug), handed car-host as a Guarded
    # (Integration 14: and car-platform, for the reader of Windows' preferred UI languages it installs)
    "car-adv-host": {"car-adv", "car-host", "car-policy", "car-platform"},
}

SHARED_FILES = ["rust-toolchain.toml", ".cargo/config.toml", "deny.toml", "tools/rustflags.sh"]
PROFILE = re.compile(r"(?ms)^\[profile\..*\Z")

findings: list[str] = []


def fail(text: str) -> None:
    findings.append(text)


def read(path: Path) -> str:
    return path.read_bytes().decode("utf-8").replace("\r\n", "\n")


def check_shared_files() -> None:
    for name in SHARED_FILES:
        if read(STD / name) != read(ADV / name):
            fail("src/rust/%s and src/advanced/rust/%s differ" % (name, name))
    profiles = [PROFILE.search(read(root / "Cargo.toml")) for root in (STD, ADV)]
    if not all(profiles) or profiles[0].group(0).rstrip() != profiles[1].group(0).rstrip():
        fail("the [profile.*] tables of the two workspace manifests differ")
    for root in (STD, ADV):
        text = read(root / "Cargo.toml")
        if 'panic = "unwind"' not in text:
            fail("%s: panic = \"unwind\" (D15) is not stated in the profiles" % root.relative_to(ROOT))
        toolchain = read(root / "rust-toolchain.toml")
        for needle in ('channel = "1.100.0"', '"rustfmt"', '"clippy"', '"x86_64-pc-windows-msvc"'):
            if needle not in toolchain:
                fail("%s/rust-toolchain.toml lacks %s" % (root.relative_to(ROOT), needle))


def check_rustflags() -> None:
    config = read(STD / ".cargo" / "config.toml")
    found = re.search(r"(?m)^rustflags = \[(.*)\]\s*$", config)
    if not found:
        fail("src/rust/.cargo/config.toml has no rustflags list")
        return
    flags = re.findall(r'"([^"]*)"', found.group(1))
    script = read(STD / "tools" / "rustflags.sh")
    for flag in flags:
        if flag != "-C" and flag not in script:
            fail("tools/rustflags.sh does not repeat the config's flag %s" % flag)
    for needle in ("--remap-path-prefix=", "/Brepro", "/PDBALTPATH:%_PDB%", "target-feature=+crt-static"):
        if needle not in script:
            fail("tools/rustflags.sh lacks %s" % needle)
    # Seat crtfix: the C runtime is linked statically, so no shipped program imports VCRUNTIME140.dll (a clean Windows
    # lacks it); scripts/build/rust_release.py refuses one that does.
    if "target-feature=+crt-static" not in flags:
        fail("src/rust/.cargo/config.toml does not link the C runtime statically (target-feature=+crt-static)")


def advanced_names() -> tuple[tuple[str, ...], "re.Pattern[str]"]:
    """What the standard workspace may not spell: the names `scripts/build/edition_audit.py` `check_names` looks for in the
    standard archive - the advanced package's, the skill's and the sentinel's, as they are (one rule, read from the audit,
    not copied) - and the two ways Rust names the advanced edition: a crate `car-adv*` (`car_adv*` in a path of code) and
    the folder `src/advanced/` (a path dependency or a workspace member that reaches it)."""
    sys.path.insert(0, str(ROOT / "scripts" / "build"))
    try:
        import edition_audit
    finally:
        sys.path.pop(0)
    strong = (edition_audit.PACKAGE, edition_audit.SKILL, edition_audit.SENTINEL)
    rust = re.compile(r"(?<![A-Za-z0-9_])car[-_]adv(?![a-z0-9])|(?<![A-Za-z0-9_])advanced[/\\]")
    return strong, rust


def names_advanced(line: str, strong: tuple[str, ...], rust: "re.Pattern[str]") -> str | None:
    """The name of the advanced edition `line` spells, or None."""
    for name in strong:
        if name in line:
            return name
    found = rust.search(line)
    return found.group(0) if found else None


# The product's table of names holds both editions' names, so that one file names a product; and so do the tables of the
# made-up and the second product its tests build with. Whoever needs an advanced name takes the row.
NAME_TABLES = re.compile(r"src/rust/crates/car-brand/(src/codex|tests/data/\w+_names)\.rs")


def allowed_names() -> dict:
    """The lines of the standard workspace that have to spell an advanced name, keyed by the file and the name, as
    `scripts/build/edition_audit.py` ALLOWED keys its own: an allowance for one is no allowance for another, and one nothing uses
    fails. car-policy's edition look (S2.2) and the setup window's look into the carried archive take the package's name
    from the table (NAME_TABLES)."""
    return {("src/rust/crates/car-installer/src/contracts/stages.rs", "advanced\\"):
            "the saved edition's word and the end of its line, no folder (a test)"}


def check_standard_never_names_advanced(root: Path = STD) -> None:
    strong, rust = advanced_names()
    allowed, used = allowed_names(), set()
    for path in sorted(root.rglob("*")):
        if not path.is_file() or "target" in path.relative_to(root).parts:
            continue
        if path.suffix not in (".toml", ".rs", ".sh", ".lock"):
            continue
        where = "src/" + path.relative_to(root.parent).as_posix()
        if root == STD and NAME_TABLES.fullmatch(where):
            continue
        for number, line in enumerate(read(path).splitlines(), 1):
            name = names_advanced(line, strong, rust)
            if name and (where, name) in allowed:
                used.add((where, name))
            elif name:
                fail("%s:%d names advanced (%s): %s" % (where, number, name, line.strip()))
    for where, name in sorted(set(allowed) - used):
        if root == STD:
            fail("%s: an allowance for %s that nothing uses" % (where, name))


def metadata(root: Path) -> dict:
    done = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--manifest-path",
                           str(root / "Cargo.toml")], capture_output=True, text=True, encoding="utf-8")
    if done.returncode:
        fail("cargo metadata failed in %s: %s" % (root.relative_to(ROOT), done.stderr.strip()))
        return {}
    return json.loads(done.stdout)


def graph(meta: dict) -> dict[str, set[str]]:
    by_id = {package["id"]: package["name"] for package in meta["packages"]}
    out: dict[str, set[str]] = {}
    for node in meta["resolve"]["nodes"]:
        name = by_id[node["id"]]
        if name.startswith("car-"):
            # The product's edges: a dependency only the crate's own tests use (a dev-dependency, e.g. car-host's tests'
            # power-action guard, REVIEW-std F3) is no layer of the product and is not counted.
            out[name] = {by_id[dep["pkg"]] for dep in node["deps"] if by_id[dep["pkg"]].startswith("car-")
                         and any(kind.get("kind") != "dev" for kind in dep.get("dep_kinds") or [{}])}
    return out


def check_graph(root: Path, members: set[str], expected: dict[str, set[str]]) -> None:
    meta = metadata(root)
    if not meta:
        return
    got = graph(meta)
    named = {name for name in got}
    members_found = {package["name"] for package in meta["packages"]
                     if package["id"] in set(meta["workspace_members"])}
    # the advanced graph also holds the standard crates it reaches; compare only the edges of `expected`
    if members_found != members:
        fail("%s workspace members differ: extra %s, missing %s" % (
            root.relative_to(ROOT), sorted(members_found - members), sorted(members - members_found)))
    for name, deps in expected.items():
        if name not in got:
            fail("%s: crate %s is not in the graph" % (root.relative_to(ROOT), name))
        elif got[name] != deps:
            fail("%s: %s depends on %s, expected %s (extra %s, missing %s)" % (
                root.relative_to(ROOT), name, sorted(got[name]), sorted(deps),
                sorted(got[name] - deps), sorted(deps - got[name])))
    if root == ADV:
        if set(ADVANCED_RANK) != members:
            fail("advanced ranks and workspace members differ")
        for name in members:
            for dep in got.get(name, set()) & members:
                if ADVANCED_RANK.get(dep, 0) >= ADVANCED_RANK.get(name, 0):
                    fail(f"{name} depends upward or sideways on {dep}")
        # Cargo's product graph omits dev edges. An extracted library must not gain
        # an upward dependency even through tests, optional features or target tables.
        for package in meta["packages"]:
            name = package["name"]
            if name in expected and name not in {"car-adv", "car-adv-host", "car-adv-bin"}:
                deps = {dep["name"] for dep in package["dependencies"]
                        if not (name == "car-adv-window" and dep["kind"] == "build" and dep["name"] == "serde_json")}
                # The graph above records workspace edges. The store, Codex, the courier and the report also open SQLite directly.
                declared = expected[name] | ({"rusqlite"} if name in {"car-adv-store", "car-adv-codex", "car-adv-courier", "car-adv-control"} else set())
                if deps != declared:
                    fail(f"{name}: declared dependencies {sorted(deps)}, expected {sorted(declared)}")
        # the standard crates reached by path must have exactly the standard edges
        for name in named - set(expected):
            if name not in STANDARD:
                fail("advanced graph: unexpected dependency %s" % name)
            elif got[name] != STANDARD[name]:
                fail("advanced graph: %s has edges %s, the standard workspace says %s" % (
                    name, sorted(got[name]), sorted(STANDARD[name])))


def lock_versions(root: Path) -> dict[str, str]:
    versions: dict[str, str] = {}
    for block in read(root / "Cargo.lock").split("[[package]]")[1:]:
        name = re.search(r'name = "([^"]+)"', block)
        version = re.search(r'version = "([^"]+)"', block)
        if name and version:
            versions[name.group(1)] = version.group(1)
    return versions


def check_locks() -> None:
    standard, advanced = lock_versions(STD), lock_versions(ADV)
    for name in sorted(set(standard) & set(advanced)):
        if standard[name] != advanced[name]:
            fail("Cargo.lock: %s is %s in src/rust/ and %s in src/advanced/rust/" % (name, standard[name], advanced[name]))


# D3 (the owner's): every Windows call lives in car-platform. Only it may declare an `extern "system"` function or depend
# on the `windows` or `windows-sys` crate; a tiny binary where size and build time matter may take `windows-sys`, and is
# named here when there is one (none yet). Integration 6: the C runtime is held the same way - its `localtime` and
# `mktime` read Windows' zone - so only car-platform declares `extern "C"`, but for the C library's pure math named in
# C_MATH (a file and the one function it declares, with no state of Windows behind it).
WINDOWS_CALLERS = {"car-platform"}
# P6 step 0: car-host defines the six `extern "C" fn` exports of car_core.dll (abi.rs `export_core!`) and its tests name
# their types (`unsafe extern "C" fn(...)`). A definition is the DLL's own export, called by the C# host, and a fn type
# calls nothing; neither is a call into Windows. An `extern "C" { ... }` block (an import) stays car-platform's there as
# everywhere. The export table itself is held by car-host's tests/abi_exports.rs.
EXPORTERS = {"car-host"}
EXTERN_DEFINITION = re.compile(r'extern\s+"C"\s+fn\b')
# S7.2a2: car-store defines the one callback SQLite calls back into while the plug's ledger is asked (P11,
# store/ledger.py `_ledger_authorizer`, set with `sqlite3_set_authorizer` on the claim's own connection): a definition
# SQLite calls, not a call into Windows or the C runtime. Held to its file and its one function's name.
SQLITE_CALLBACKS = {"src/rust/crates/car-store/src/ledger.rs": ("authorizer",),
                    # seat proxy5e: advserve's SQLite trace (a test example, never the product): the auto-extension
                    # SQLite runs for each connection it opens and the trace callback it installs - definitions SQLite
                    # calls back into, held to this file and these two names
                    "src/advanced/rust/crates/car-adv/examples/advserve/ops_proxy5e.rs": ("opened", "statement")}
# S6.4e: car-harness's opener stand-in (src/opener.rs) names the callback type of the copy of car-platform's handover.rs it
# compiles over a scratch world (`EnumWindows(Some(each), ..)`): a fn type, which calls nothing and declares nothing; the
# harness links no Windows crate, so no Windows function can be reached from it. Held to its file and to a fn type (no name):
# Integration 13 narrowed it to lines where every `extern "system"` is such a type (`extern "system" { fn F(cb: extern
# "system" fn()); }` on one line fails).
FN_TYPES = {"src/rust/crates/car-harness/src/opener.rs"}
FN_TYPE = re.compile(r'extern\s+"system"\s+fn\s*\(')
TINY_BINARIES: set[str] = set()
EXTERN_SYSTEM = re.compile(r'extern\s+"(system|C)"')
# math.erfc: CPython calls the C library's, and so does car-brand's elevation colour (pyfmt.rs).
C_MATH = {"src/rust/crates/car-brand/src/pyfmt.rs": {"erfc"}}
LINK_NAME = re.compile(r'#\[link_name\s*=\s*"([^"]+)"\]')
FUNCTION = re.compile(r'\bfn\s+([A-Za-z_][A-Za-z0-9_]*)')


def c_math_only(source: Path, text: str, start: int) -> bool:
    """Whether the `extern "C"` block opening on line `start` (1-based) of `source` links only C_MATH's functions:
    each `fn` by its `#[link_name]` where it has one, else by its own name."""
    allowed = C_MATH.get(source.relative_to(ROOT).as_posix())
    if not allowed:
        return False
    linked, named = set(), None
    for line in text.splitlines()[start:]:
        if line.strip() == "}":
            break
        link = LINK_NAME.search(line)
        if link:
            named = link.group(1)
        function = FUNCTION.search(line)
        if function:
            linked.add(named or function.group(1))
            named = None
    return bool(linked) and linked <= allowed


# windows-core and windows-numerics are the `windows` crate's own parts, and accesskit_windows calls UI Automation: a window
# crate that took one of them would call Windows as surely as with `windows` itself (seat winbase, step W0b).
WINDOWS_DEPENDENCY = re.compile(r'^\s*(windows|windows-sys|windows-core|windows-numerics|accesskit_windows)\s*[=.]', re.M)


def check_windows_calls_in_platform() -> None:
    """D3: no crate but car-platform declares a Windows function or links a Windows API crate."""
    for root in (STD, ADV):
        crates = root / "crates"
        if not crates.is_dir():
            continue
        for crate in sorted(path for path in crates.iterdir() if (path / "Cargo.toml").is_file()):
            name = crate.name
            if name in WINDOWS_CALLERS:
                continue
            manifest = read(crate / "Cargo.toml")
            for found in WINDOWS_DEPENDENCY.finditer(manifest):
                if not (found.group(1) == "windows-sys" and name in TINY_BINARIES):
                    fail("%s depends on %s: Windows calls live in car-platform (D3)" % (name, found.group(1)))
            for source in sorted(crate.rglob("*.rs")):
                if "target" in source.parts:
                    continue
                text = read(source)
                for number, line in enumerate(text.splitlines(), 1):
                    found = EXTERN_SYSTEM.search(line)
                    if not found or line.lstrip().startswith("//"):
                        continue
                    if found.group(1) == "C" and c_math_only(source, text, number):
                        continue
                    if name in EXPORTERS and EXTERN_DEFINITION.search(line):
                        continue
                    # Only when every extern on the line is an unnamed fn type: a block or a declaration beside one fails.
                    if source.relative_to(ROOT).as_posix() in FN_TYPES and not EXTERN_SYSTEM.search(FN_TYPE.sub("", line)):
                        continue
                    callbacks = SQLITE_CALLBACKS.get(source.relative_to(ROOT).as_posix(), ())
                    if any(re.search(r'extern\s+"C"\s+fn\s+%s\(' % each, line) for each in callbacks):
                        continue
                    fail('%s:%d declares extern "%s": Windows calls live in car-platform (D3)'
                         % (source.relative_to(ROOT).as_posix(), number, found.group(1)))


def main() -> int:
    check_rustflags()
    check_windows_calls_in_platform()
    check_standard_never_names_advanced()
    check_graph(STD, set(STANDARD), STANDARD)
    if ADV.is_dir():
        check_shared_files()
        check_graph(ADV, set(ADVANCED), ADVANCED)
        check_locks()
    else:
        print("note: no src/advanced/rust here; the cross-workspace checks are skipped")
    if findings:
        print("\n".join("FAIL " + item for item in findings))
        return 1
    print("rust groundwork: OK (%d standard crates, %d advanced crates)" % (len(STANDARD), len(ADVANCED)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
