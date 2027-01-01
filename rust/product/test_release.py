"""Offline Standard release gates. Inspect the files without loading a single product image."""
import argparse
from dataclasses import replace
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as xml
import zipfile

import notices

RUST = Path(__file__).resolve().parents[1]
ROOT = RUST.parent
TARGET = RUST / "target"
SCRATCH = TARGET / "scratch"
DIST = TARGET / "standard-release/dist"
sys.path.insert(0, str(ROOT / "build"))
import edition_audit as audit
import legacy_bootstraps as legacy
import make_release
import make_setup
import release_notes

# The three plugin programs join the archive after the shared builder checks its inputs.
sys.path.append(str(RUST / "base/scripts/build"))
from rust_release import NETWORK_DLLS

APP = "payload/app/"
PLUGIN = APP + "antigravity-plugin/"
CORE = APP + "bin/antigravity-auto-resume"
WINDOW = "payload/AntigravityAutoResumeSettings.exe"
LIBRARY = APP + "bin/aar_core.dll"
CONSOLE = {CORE + ".exe", APP + "mcp/antigravity-auto-resume-mcp.exe", "payload/runtime/python.exe"}
PROGRAMS = CONSOLE | {
    CORE + "-setup.exe", CORE + "-link.exe", LIBRARY, APP + "bin/AntigravityAutoResume.exe",
    WINDOW, "payload/runtime/pythonw.exe", PLUGIN + "scripts/on_stop.exe",
    PLUGIN + "mcp/run_mcp.exe", PLUGIN + "sidecars/relay/relay.exe",
}
# All four names are mandatory in v0.1.4 Test-Archive, even for a native handover.
MARKERS = {
    APP + "src/antigravity_auto_resume/mcpserver.py": b"# Compatibility marker for the native installer.\n",
    APP + "scripts/plugin_setup.py": b"# Compatibility marker for the native installer.\n",
    PLUGIN + "scripts/on_stop.py": b"# Compatibility marker for the native plugin.\r\n",
    PLUGIN + "sidecars/relay/run_relay.py": b"# Compatibility marker for the native plugin.\r\n",
}
ICON = "antigravity-auto-resume.ico"
FILES = PROGRAMS | MARKERS.keys() | {
    "Install.cmd", "Uninstall.cmd", "README.txt", "install/install.ps1", "setup-handover.json",
    "payload/" + ICON, APP + "assets/" + ICON, APP + ".mcp.json", APP + "LICENSE",
    APP + "plugin/plugin.json", APP + "scripts/bootstrap.ps1", APP + "scripts/release.json", notices.ENTRY,
    APP + "skills/antigravity-auto-resume/SKILL.md", PLUGIN + "plugin.json", PLUGIN + "hooks.json",
    PLUGIN + "mcp_config.json", PLUGIN + "sidecars/relay/sidecar.json",
}


def git(root, *args):
    return subprocess.check_output(["git", "--no-optional-locks", *args], cwd=root, timeout=60,
                                   creationflags=subprocess.CREATE_NO_WINDOW)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def rebuild(folder):
    """Use the working sources, including uncommitted changes, but no Advanced tree or build output."""
    require(folder.parent == TARGET and not folder.exists(), "choose a fresh folder under rust/target")
    require(shutil.disk_usage(TARGET).free >= 15 * 1024**3, "less than 15 GiB free")
    folder.mkdir()
    inputs = ("rust/Cargo.toml", "rust/Cargo.lock", "rust/.cargo", "rust/rust-toolchain.toml",
              "rust/base/src/rust", "rust/base/src/setup", "rust/base/scripts/build",
              "rust/base/scripts/bootstrap.ps1", "rust/crates", "rust/product",
              "LICENSE", "assets/" + ICON, "plugin/plugin.json", "scripts/release.json",
              "skills/antigravity-auto-resume", "antigravity-plugin",
              "src/antigravity_auto_resume/data/antigravity_compat.json")
    names = git(ROOT, "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *inputs)
    for name in names.decode().split("\0"):
        if not name or Path(name).name == "AGENTS.md" or (
                name.startswith("antigravity-plugin/") and name.endswith(".py")):
            continue
        if name.startswith("rust/base/scripts/build/") and not name.endswith((".py", "plugin-mcp.json")):
            continue
        path = folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / name, path)
    subprocess.run([sys.executable, "-B", "product/release.py"], cwd=folder / "rust", check=True,
                   creationflags=subprocess.CREATE_NO_WINDOW)


class Image:
    """Follow PE32+ section RVAs and numbered resources, including DLL manifest ordinal 2."""
    def __init__(self, data, name):
        self.data = data
        pe = self.number(60)
        require(data[:2] == b"MZ" and data[pe:pe+6] == b"PE\0\0\x64\x86", name)
        self.opt = pe + 24
        require(self.number(self.opt, "H") == 0x20b, "expected PE32+")
        dll = bool(self.number(pe + 22, "H") & 0x2000)
        require(dll == (name == LIBRARY), "wrong DLL flag " + name)
        if not dll:
            require(self.number(self.opt + 68, "H") == (3 if name in CONSOLE else 2), "subsystem " + name)
        start = self.opt + self.number(pe + 20, "H")
        self.sections = [struct.unpack_from("<III", data, start + i * 40 + 12)
                         for i in range(self.number(pe + 6, "H"))]
        self.root, self.size = self.directory(2)

    def number(self, at, kind="I"):
        return struct.unpack_from("<" + kind, self.data, at)[0]

    def offset(self, rva, size):
        for base, length, raw in self.sections:
            if 0 <= rva - base <= length - size and raw + length <= len(self.data):
                return raw + rva - base
        raise ValueError("unmapped PE data")

    def directory(self, index):
        rva, size = struct.unpack_from("<II", self.data, self.opt + 112 + index * 8)
        return (self.offset(rva, size), size) if size else (0, 0)

    def resource(self, kind, ordinal):
        pos = self.root
        for level, key in enumerate((kind, ordinal, 0)):
            named, count = struct.unpack_from("<HH", self.data, pos + 12)
            require(not named and pos + 16 + 8 * count <= self.root + self.size, "resource table")
            table = dict(struct.iter_unpack("<II", self.data[pos+16:pos+16+8*count]))
            require(len(table) == count and key in table and bool(table[key] >> 31) == (level < 2),
                    f"missing or ambiguous resource {kind}/{ordinal}")
            if level == 2 or (level == 1 and kind == 10):
                require(count == 1, "extra resource or language")
            pos = self.root + (table[key] & 0x7fffffff)
        rva, size = struct.unpack_from("<II", self.data, pos)
        start = self.offset(rva, size)
        require(size and self.root <= start and start + size <= self.root + self.size, "resource bounds")
        return self.data[start:start+size]

    def imports(self):
        for index, stride, field in [(1, 20, 12), (13, 32, 4)]:
            start, size = self.directory(index)
            for at in range(start, start + size, stride):
                rva = self.number(at + field)
                if not rva:
                    break
                pos = self.offset(rva, 1)
                yield self.data[pos:self.data.index(b"\0", pos)].lower()


def policy(body):
    doc = xml.fromstring(body)
    return (doc.findtext(".//{*}dpiAware"), doc.findtext(".//{*}dpiAwareness"),
            doc.find(".//{*}requestedExecutionLevel").attrib)


def private(data, folder, publisher):
    lower = data.lower()
    # The public publisher can contain a local account's spelling. Keep the
    # path scan intact, excluding only that longer public name for this check.
    account = os.environ["USERNAME"].lower()
    for codec in ("utf8", "utf-16-le"):
        text = lower
        if publisher.lower() != account:
            text = text.replace(publisher.lower().encode(codec), b"\0")
        require(account.encode(codec) not in text, "local account")
    # The default CI checkout has the public repository's basename.
    # Always search for complete paths, including slash-separated spellings.
    public = json.loads((ROOT / "scripts/release.json").read_bytes())["repo"]
    paths = [str(folder), str(ROOT), "C:\\Users\\", "D:\\Users\\"]
    if ROOT.name.casefold() != public.casefold():
        paths.append(ROOT.name)
    for word in paths:
        for codec in ("utf8", "utf-16-le"):
            require(word.lower().encode(codec) not in lower and
                    word.lower().replace("\\", "/").encode(codec) not in lower, "local path or account")


def no_network(name, imports):
    for lib in imports:
        require(lib.decode("ascii").lower() not in NETWORK_DLLS, "network import " + name)


def image(name, data, manifest, ico, expected, folder):
    private(data, folder, manifest["author"]["name"])
    # The shared core checks other products' markers. Our publisher must
    # never include their installation recipes in the Standard release.
    for marker in ("claude-plugin", "claude-auto-resume.exe", "codex-auto-resume.exe",
                   "codex-auto-resume-windows", "auto-resume-relay@auto-resume"):
        for encoding in ("utf8", "utf-16-le"):
            require(marker.encode(encoding) not in data, "foreign publisher in " + name)
    pe = Image(data, name)
    imports = list(pe.imports())
    no_network(name, imports)
    require(imports and not any(re.match(rb"(vcruntime|msvcp|python)[0-9]", lib) for lib in imports),
            "runtime import " + name)
    require(policy(pe.resource(24, 2 if name == LIBRARY else 1)) == expected, "DPI or UAC " + name)
    info = pe.resource(16, 1)
    version = manifest["version"]
    major, minor, patch = legacy.order(version)[:3]
    high, low = (major << 16) | minor, patch << 16
    fixed = struct.unpack_from("<10I", info, 40)
    require(fixed[:6] == (0xFEEF04BD, 0x10000, high, low, high, low) and
            fixed[9] == (2 if name == LIBRARY else 1), "fixed version or file type " + name)
    for value in (manifest["author"]["name"], manifest["interface"]["displayName"], version,
                  version.split("-")[0] + ".0", Path(name).name):
        require((value + "\0").encode("utf-16-le") in info, "version resource " + name)
    group = pe.resource(14, 1)
    count = int.from_bytes(ico[4:6], "little")
    require(count and group[:6] == ico[:6] and len(group) == 6 + 14 * count, "icon count")
    for i in range(count):
        a, b = 6 + 16*i, 6 + 14*i
        size, at = struct.unpack_from("<II", ico, a + 8)
        key = int.from_bytes(group[b+12:b+14], "little")
        require(group[b:b+12] == ico[a:a+12] and pe.resource(3, key) == ico[at:at+size], "icon " + name)
    return pe


def files_of(archive):
    with zipfile.ZipFile(archive) as z:
        names = z.namelist()
        require(len(names) == len(set(names)) and set(names) == FILES, "unexpected or missing ZIP entries")
        files = {name: z.read(name) for name in names}
    require(all(files.values()), "empty entry")
    require(all(files[k] == v for k, v in MARKERS.items()), "active Python entry")
    return files


def launchers(files, carrier):
    # Check the packaged names against the actual callers as well as the ZIP
    # inventory. The plugin JSON templates are rendered at installation time.
    mcp = APP + "mcp/antigravity-auto-resume-mcp.exe"
    command = json.loads(files[APP + ".mcp.json"])["mcpServers"]["antigravity-auto-resume"]
    require(command["command"] == "./" + mcp.removeprefix(APP) and command["args"] == [], "MCP command")
    host = APP + "bin/AntigravityAutoResume.exe"
    cli = CORE + ".exe"
    targets = {
        CORE + "-setup.exe": [WINDOW],
        CORE + "-link.exe": [cli],
        host: [LIBRARY],
        WINDOW: [cli],
        mcp: [cli],
        PLUGIN + "mcp/run_mcp.exe": [cli],
        cli: [PLUGIN + item for item in ("scripts/on_stop.exe", "sidecars/relay/relay.exe", "mcp/run_mcp.exe")],
        "payload/runtime/python.exe": [cli, host],
        "payload/runtime/pythonw.exe": [cli, host],
    }
    require(b"Install.cmd" in carrier, "setup entry")
    for caller, children in targets.items():
        for child in children:
            require(child in files and Path(child).name.encode() in files[caller], caller + " lost " + child)
    module = re.compile(rb"""pythonw?(?:\d+(?:\.\d+)?)?(?:\.exe)?["']?[ \t]+-m\b""")
    for name, data in [*files.items(), ("carrier", carrier)]:
        lower = data.lower()
        wide = "python".encode("utf-16-le")
        require(not module.search(lower) and not any(
            module.match(lower[m.start():m.start()+160:2]) for m in re.finditer(wide, lower)
        ), "interpreter invocation in " + name)


def sidecar(path):
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    require(Path(str(path) + ".sha256").read_bytes() == f"{digest}  {path.name}\n".encode(), "wrong sidecar")
    return digest


def inspect(dist, manifest):
    version = manifest["version"]
    archive = dist / make_release.archive_name("standard", version)
    setup = dist / make_setup.setup_name("standard", version)
    digest = sidecar(archive)
    sidecar(setup)
    files = files_of(archive)
    require(files[notices.ENTRY] == notices.generate(), "missing or stale third-party notices")
    for path in (APP + "plugin/plugin.json", PLUGIN + "plugin.json"):
        row = json.loads(files[path])
        require(row["version"] == version and row["name"] == manifest["name"], "wrong plugin")
    require(json.loads(files["setup-handover.json"]) == dict(
        format=manifest["name"] + "/setup-handover/1", version=version, edition="standard",
        setup=CORE + "-setup.exe"), "wrong handover")
    ico = git(ROOT, "show", "v0.1.4:assets/" + ICON)
    require(ico == files["payload/" + ICON] == files[APP + "assets/" + ICON], "published icon")
    settings = policy(git(ROOT, "show", "v0.1.4:gui/app.manifest"))
    installer = policy(git(ROOT, "show", "v0.1.4:build/setup/setup.manifest"))
    for name in sorted(PROGRAMS):
        original = "mcp.exe" if name.endswith("/run_mcp.exe") else Path(name).name
        require(files[name] == (dist.parent / "release" / original).read_bytes(), "changed program " + name)
        image(name, files[name], manifest, ico, settings, dist.parent)
    data = setup.read_bytes()
    require(data == (dist.parent / "release/car-setup-carrier.exe").read_bytes(), "changed carrier")
    pe = image(setup.name, data, manifest, ico, installer, dist.parent)
    carried = pe.resource(10, 101)
    require(carried == archive.read_bytes() and data.count(carried) == 1, "wrong embedded ZIP")
    outside = data.replace(carried, b"")
    launchers(files, outside)
    require(digest.encode() in outside and archive.name.encode() in outside, "missing ZIP identity")
    print(f"{len(files)} entries, {len(PROGRAMS) + 1} PE images, both sidecars and embedded ZIP verified",
          flush=True)
    return archive, files, outside


def held(data, words):
    # Like the core's held_literals, search complete runs once per encoding.
    ascii_runs = b"\0".join(re.findall(rb"[\t\r\n -~]{6,}", data))
    wide = b"\0".join(run[::2] for run in re.findall(rb"(?:[\t\r\n -~]\0){6,}", data))
    text = ascii_runs + b"\0" + wide
    for word in words:
        if re.fullmatch(r"[\t\r\n -~]{6,}", word):
            if word.encode() in text:
                yield word
        elif audit._holds(data, word, False):
            yield word


def declarations():
    # Count a shared spelling only where the release's own Cargo inputs
    # declare it. Never open dependency sources from a developer's cache.
    paths = set()
    for record in (DIST.parent / "release").glob("*.d"):
        rule = record.read_text("utf8").partition(": ")[2]
        for raw in re.findall(r"(?:\\ |[^ \r\n])+", rule):
            path = Path(os.path.abspath(raw.replace("\\ ", " ")))
            if path.is_relative_to(ROOT):
                require(not path.is_relative_to(ROOT / "advanced") and path.suffix != ".py",
                        "Advanced or Python dependency in " + record.name)
                if path.suffix in (".rs", ".json", ".js", ".css") and "tests" not in path.parts:
                    paths.add(path)
    require(paths, "missing cargo records")
    return b"\0".join(p.read_bytes() for p in paths)


def edition(files, outside):
    audit._git = git
    inventory = audit.inventory()
    require(inventory.digests and inventory.names and inventory.window, "empty Advanced inventory")
    expanded = audit.expand(files)
    findings = audit.check_paths(expanded) + audit.check_digests(expanded, inventory)
    # Preserve the published identifier checks but skip impossible matches
    # before running thousands of word-boundary expressions on the scripts.
    text = b"\0".join(data for data in expanded.values() if b"\0" not in data)
    names = {name for name in inventory.names if name.encode() in text}
    findings += audit.check_names(expanded, replace(inventory, names=names))[0]
    findings += audit.check_binaries({k: v for k, v in expanded.items() if k not in PROGRAMS})
    # These are edition tests and the catalog of published plugin digests.
    # The Advanced skill's contents must never accompany its path.
    programs = {name: files[name] for name in PROGRAMS}
    programs["carrier"] = outside
    templates = [ROOT / "antigravity-plugin" / name for name in
                 ("scripts/on_stop.py", "sidecars/relay/run_relay.py", "mcp/run_mcp.py")]
    # The Rust standard library spells ordinary lowercase words (capacity,
    # returned). Use the shared Rust audit's plain_word rule.
    literals = {s for s in inventory.literals if not (s.isascii() and s.isalpha() and s.islower())}
    sources = declarations()
    for name, data in programs.items():
        for path in templates:
            require(path.read_bytes().replace(b"\r\n", b"\n") not in data.replace(b"\r\n", b"\n"),
                    "Python template in " + name)
        # The bundled SQLite binding's error formatter has this exact pair of
        # placeholders. Any other "Error code" remains visible to the audit.
        if name in (CORE + ".exe", LIBRARY) and b"libsqlite3-sys-0.40.0\\src\\error.rs" in data:
            data = data.replace(b"\x0bError code \xc0\x02: \xc0", b"\0", 1)
        matches = set(held(data, inventory.window | literals))
        for word in matches & inventory.window:
            # car-installer/src/look.rs:56 checks the same package marker as
            # v0.1.4. Bound each permitted spelling, including the core catalog.
            if word in (audit.PACKAGE, audit.SKILL):
                allowed = {CORE + ".exe": 2}
                if word == audit.PACKAGE:
                    allowed.update({LIBRARY: 1, "carrier": 1})
                if (data.count(word.encode()) <= allowed.get(name, 0)
                        and word.encode("utf-16-le") not in data):
                    continue
            if word in (audit.PACKAGE, audit.SKILL, audit.SENTINEL) or (
                    audit._holds(data, word, True) and word.encode() not in sources):
                findings.append(name + " holds " + word)
        for literal in matches & literals:
            if literal.encode() not in sources:
                findings.append(name + " holds the literal " + repr(literal))
    require(not findings, "\n".join(findings))
    print("Standard passed the Advanced source, path, digest and literal checks", flush=True)


def bootstraps(archive, version, before):
    # Select tags independently of the artifact version. No update is simulated
    # and no release bytes change to include the current published reader.
    legacy._git = git
    tags = legacy.published(ROOT, before)
    required = {"v0.1.0-alpha", "v0.1.0-beta", *(f"v0.1.{i}" for i in range(5))}
    require(required <= set(tags) and not legacy.is_shallow(ROOT) and legacy.order(before) >= legacy.order(version),
            "missing published readers")
    with tempfile.TemporaryDirectory(dir=SCRATCH) as work:
        cases = []
        for index, tag in enumerate(tags):
            reader = legacy.lift(ROOT, tag)
            script = Path(work) / f"{index}.ps1"
            release = script.with_suffix(".json")
            script.write_bytes(reader.script)
            release.write_bytes(reader.release)
            cases.append(dict(index=index, edition="standard", version=version, script=str(script),
                              release=str(release), archive=str(archive)))
        casefile = Path(work) / "cases.json"
        casefile.write_bytes(json.dumps(cases).encode())
        # Use just the published probe. Its wrapper checks the system executable
        # on disk and the build environment need only allow launching PowerShell.
        output = subprocess.check_output(
            ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", legacy.PROBE],
            env=dict(os.environ, CAR_CASES=str(casefile)), timeout=120, creationflags=subprocess.CREATE_NO_WINDOW)
    answers = json.loads(output)
    require(len(answers) == len(tags), "missing bootstrap answers")
    for index, answer in enumerate(answers):
        require(answer["index"] == index and answer["stage"] == "accepted" and answer["name"] == archive.name,
                tags[index] + " refused the archive")
    print(f"{len(tags)} published bootstraps through {tags[-1]} named and accepted {archive.name}", flush=True)


def compare(first, second, files):
    require(second.resolve() != first.resolve(), "need two different builds")
    [archive] = first.glob("*.zip")
    other = files_of(second / archive.name)
    changed = [name for name in files if files[name] != other[name]]
    require(not changed, "different entries " + ", ".join(changed))
    names = {file.name for file in first.iterdir()}
    require(len(names) == 4 and names == {file.name for file in second.iterdir()}, "different release sets")
    for name in names:
        require((first / name).read_bytes() == (second / name).read_bytes(), "different " + name)
    print("12 payload programs, ZIP, setup and both sidecars are byte-identical", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rebuild", type=Path, help="fresh source folder under rust/target")
    parser.add_argument("--compare", type=Path, help="dist from an independent build")
    parser.add_argument("--before", help="exclusive upper bound for published tags")
    parser.add_argument("--ref", default=os.environ.get("GITHUB_REF"))
    args = parser.parse_args()
    manifest = json.loads((ROOT / "plugin/plugin.json").read_bytes())
    version = manifest["version"]
    if args.rebuild:
        rebuild(args.rebuild.resolve())
        return
    require(legacy.TAG.fullmatch("v" + version) and args.ref == "refs/tags/v" + version, "version or tag mismatch")
    archive, files, outside = inspect(DIST, manifest)
    if args.compare:
        compare(DIST, args.compare, files)
    edition(files, outside)
    bootstraps(archive, version, args.before or version)
    text = release_notes.CHANGELOG.read_text("utf8")
    require(release_notes.notes(text, version) and release_notes.release_title(text, version), "notes or title")
    print("Release notes and title passed the published checks")


if __name__ == "__main__":
    main()
