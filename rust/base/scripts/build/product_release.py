"""Standard Rust distribution, selected by CAR_PRODUCT_NAMES.

python scripts/build/rust_release.py --dry-run [--output DIR]
uses inert PE fixtures, never builds, signs, installs or publishes. The live
sister build uses --build [--setup] and the same mapping of Cargo outputs.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import zipfile

import make_release
import rust_release as rust

ROOT = rust.ROOT
RUST = ROOT / "src/rust"
BIN = RUST / "crates/car-bin"
DEFAULT = RUST / "crates/car-brand/src/codex.rs"
sys.path.insert(0, str(RUST / "tools"))
sys.path.insert(0, str(ROOT / "src/setup/rust"))

import apply_names  # noqa: E402
import product_scripts  # noqa: E402
import setup_parts  # noqa: E402


def table(path):
    text = Path(path).read_text(encoding="utf-8")
    rows = apply_names.ROW.findall(text)
    result = {field: apply_names.meaning(value) for field, _, value in rows}
    if len(result) != len(rows) or any(const != key.upper() for key, const, _ in rows):
        raise ValueError("invalid or duplicate name")
    return result


BASE = table(DEFAULT)


def selected():
    path = os.environ.get("CAR_PRODUCT_NAMES")
    return table(path) if path else BASE


def version_of(n):
    return str(json.loads((BIN / n["build_manifest"]).read_bytes())["version"])


def setup_name(n, version):
    return f"{n['windows']}-Setup-v{version}.exe"


def release(n):
    owner, repo = n["repo"].split("/")
    if n["project"] != f"https://github.com/{owner}/{repo}":
        raise ValueError("project and repo disagree")
    out = dict(owner=owner, repo=repo, sha256={})
    for key in ("archive", "download", "latest", "releases", "release_pages"):
        out[key] = n[key]
    # Only a release record for this exact repository and archive may supply pins.
    # Never carry the other product's release history or advanced edition across.
    record = json.loads((ROOT / "scripts/release.json").read_bytes())
    if (record["owner"], record["repo"]) == (owner, repo):
        if record["archive"] != n["archive"] or record["download"] != n["download"]:
            raise ValueError("release metadata and product table disagree on the archive")
        pins = record["sha256"]
        if not isinstance(pins, dict) or not all(re.fullmatch("[0-9a-fA-F]{64}", v) for v in pins.values()):
            raise ValueError("invalid archive digest")
        out["sha256"] = pins
    for key, prefix in {
        "download": "https://github.com/", "latest": "https://github.com/",
        "releases": "https://api.github.com/repos/", "release_pages": "https://api.github.com/repos/",
        "compat_url": "https://raw.githubusercontent.com/", "advanced_url": "https://raw.githubusercontent.com/",
    }.items():
        url = n[key]
        if (not url.startswith(prefix + n["repo"] + "/") or ".." in url or
                not re.fullmatch(r"https://[a-zA-Z0-9_./?&={}-]+", url)):
            raise ValueError(f"wrong repository: {key}")
    return out


def mcp(n):
    declaration = json.loads((ROOT / "scripts/build/plugin-mcp.json").read_bytes())
    server = declaration["mcpServers"].pop(BASE["slug"])
    server["command"] = "./mcp/" + n["mcp_exe"]
    declaration["mcpServers"][n["slug"]] = server
    return declaration


def metadata(n, version):
    # Setup, Apps and the updater read these fields even without a plugin.
    return {"name": n["slug"], "version": version, "author": {"name": n["publisher"]},
            "interface": {"displayName": n["name"]}}


def programs(n):
    return {
        "payload/" + BASE["exe_path"]: "payload/" + n["exe_path"],
        rust.SETUP: n["setup_path"],
        "payload/app/bin/" + BASE["library"]: "payload/app/bin/" + n["library"],
        rust.LINK: "payload/app/bin/" + n["link"],
        rust.HOST: "payload/app/bin/" + n["host"],
        rust.WINDOW: "payload/" + n["settings"],
        rust.MCP_LAUNCHER: "payload/" + n["mcp_path"],
        **{entry: entry for entry in rust.LEGACY_BINARIES.values()},
    }


def validate(n):
    missing = BASE.keys() - n.keys()
    if missing:
        raise ValueError(f"incomplete names: {sorted(missing)}")
    if n["id"] != "codex":
        for key in ("build_manifest", "build_icon"):
            if (BIN / n[key]).resolve() == (BIN / BASE[key]).resolve():
                raise ValueError("a port must supply its own " + key)
        data = json.loads((BIN / n["build_manifest"]).read_bytes())
        if (data["name"] != n["slug"] or data["author"]["name"] != n["publisher"] or
                data["interface"]["displayName"] != n["name"]):
            raise ValueError("build manifest disagrees with the product table")
    for key in ("slug", "windows", "marketplace", "package", "plugin_dir", "plugin_file", "icon",
                "setup", "host", "settings", "link", "mcp_exe", "library", "launcher", "install_root"):
        if not re.fullmatch(r"[.]?[a-zA-Z0-9_-]+(?:[.][a-zA-Z0-9_-]+)*", n[key]):
            raise ValueError(f"invalid name: {key}")
    for key, expected in {
        "owner_marker": ".owned-by-" + n["slug"], "plugin_file": "plugin.json",
        "launcher": n["slug"] + ".exe", "host": n["windows"] + ".exe",
        "settings": n["settings_stem"] + ".exe", "link": n["link_stem"] + ".exe",
        "setup": n["setup_stem"] + ".exe", "mcp_exe": n["mcp"] + ".exe",
        "exe_path": "app/bin/" + n["launcher"], "setup_path": "payload/app/bin/" + n["setup"],
        "mcp_path": "app/mcp/" + n["mcp_exe"], "mcp_config": "app/.mcp.json",
        "manifest": n["plugin_dir"] + "\\" + n["plugin_file"],
        "manifest_path": n["manifest"].replace("\\", "/"), "payload_manifest": "payload/app/" + n["manifest_path"],
        "setup_prefix": "\\" + n["slug"] + "-", "home_locks": "{local}\\" + n["slug"] + "\\homes",
    }.items():
        if n[key] != expected:
            raise ValueError(f"{key} must be {expected}")
    if len(set(entry.casefold() for entry in programs(n).values())) != len(programs(n)):
        raise ValueError("two programs have the same Windows path")
    if not re.fullmatch(r"[\w.-]+\{version\}[\w.-]*\.zip", n["archive"]):
        raise ValueError("bad archive name")
    if n != BASE:
        # Kernel objects can collide even across roles (e.g. the other product's stop and our wake).
        # Include the value names below shared registry keys, not the shared keys themselves.
        fields = """slug windows marketplace mcp pipe install_mutex mutex stop wake demo close_event
                    aumid_key protocol_key command_key policy_path aumid settings_aumid
                    app_manifest_host app_manifest_setup tray_class window_class host_class
                    forms_class beside_class access_class install_root home_locks shortcut setup_temp
                    setup_log uninstall_temp archive_name archive repo project guide releases release_pages
                    latest download compat_url advanced_url chat_link mcp_uri env_home env_plugin_home
                    env_progress_lines env_updating_dashboard""".split()
        fields.extend(key for key in BASE if key.startswith(("env_setup_", "env_codex_ar_uninstall_")))

        def canonical(name):
            return name.replace("/", "\\").rstrip(" .").casefold()

        reserved = {canonical(BASE[key]): key for key in fields}
        for key in fields:
            other = reserved.get(canonical(n[key]))
            if other:
                raise ValueError(f"{key} shares the default product's {other}")
    release(n)


def encoded(data):
    return (json.dumps(data, indent=2, ensure_ascii=False) + "\n").encode("utf-8")


def check_codex(stage, version):
    """Fail on drift between the published files and the table, without reserializing them."""
    app = stage / "payload/app"
    n = BASE
    manifest = json.loads((stage / n["payload_manifest"]).read_bytes())
    market = json.loads((app / ".agents/plugins/marketplace.json").read_bytes())
    data = json.loads((app / "scripts/release.json").read_bytes())
    expected = release(n)
    expected.pop("sha256")
    for key, value in expected.items():
        if data.get(key) != value:
            raise ValueError("release.json disagrees on " + key)
    if (manifest["name"] != n["slug"] or manifest["version"] != version or
            manifest["interface"]["displayName"] != n["name"] or manifest["repository"] != n["project"] or
            manifest["author"]["name"] != n["publisher"] or manifest["mcpServers"] != "./.mcp.json" or
            market["name"] != n["marketplace"] or market["plugins"][0]["name"] != n["slug"] or
            json.loads((stage / "payload" / n["mcp_config"]).read_bytes()) != mcp(n)):
        raise ValueError("release manifests disagree with the product table")
    for entry in programs(n).values():
        if not (stage / entry).is_file():
            raise ValueError(f"missing {entry}")


def plugin_files(n, stage, version):
    """A second product for the Codex app owns a distinct marketplace and skill."""
    app = "payload/app/"
    market = json.loads((ROOT / ".agents/plugins/marketplace.json").read_bytes())
    market["name"] = n["marketplace"]
    market["interface"]["displayName"] = n["name"] + " (Windows)"
    market["plugins"][0]["name"] = n["slug"]
    rust.write(stage, app + ".agents/plugins/marketplace.json", encoded(market))
    plugin = metadata(n, version)
    plugin.update(description=n["name"] + " for Windows", homepage=n["project"], repository=n["project"],
                  skills="./skills/", mcpServers="./.mcp.json")
    rust.write(stage, n["payload_manifest"], encoded(plugin))
    skill = (f"---\nname: {n['slug']}\ndescription: Manage {n['name']} on Windows.\n---\n\n"
             f"Use {n['tool_open_settings']} for settings. Use the exact interruption ID from "
             f"{n['tool_list_pending']} for a pending recovery. Never infer it from a title or recency.\n")
    rust.write(stage, app + "skills/" + n["slug"] + "/SKILL.md", skill.encode("utf-8"))


def assets(n, stage, version, dry):
    app = "payload/app/"
    icon = BIN / n["build_icon"]
    for prefix in ("payload/", app + "assets/"):
        rust.copy(icon, stage, prefix + n["icon"])
    for entry, body in product_scripts.scripts(BASE, n):
        rust.write(stage, entry, body)
    rust.write(stage, app + "scripts/release.json", encoded(release(n)))
    rust.write(stage, "payload/" + n["mcp_config"], encoded(mcp(n)))
    rust.write(stage, n["payload_manifest"], encoded(metadata(n, version)))
    rust.write(stage, rust.MARKER, encoded({"format": n["slug"] + "/setup-handover/1",
                                           "version": version, "edition": "standard", "setup": n["setup_path"]}))
    rust.copy(ROOT / "LICENSE", stage, app + "LICENSE")
    if n["id"] == "codex":
        plugin_files(n, stage, version)
    # The compatibility entry and Test-Archive still require these paths.
    for entry in ("src/" + n["package"] + "/mcpserver.py", "scripts/plugin_setup.py"):
        rust.write(stage, app + entry, b"# Compatibility marker for the native installer.\n")
    note = (f"{n['name']} for Windows\r\n\r\nRun Install.cmd to install or repair this version.\r\n"
            f"Open {n['name']} from the Start menu to change settings.\r\n"
            "Run Uninstall.cmd to remove it.\r\n"
            f"Use app\\mcp\\{n['mcp_exe']} for MCP over standard input and output.\r\n")
    rust.write(stage, "README.txt", note.encode("utf-8"))
    for entry, body in setup_parts.payload(n, dry):
        if (stage / entry).exists():
            raise ValueError(f"port payload shadows a product file: {entry}")
        rust.write(stage, entry, body)


def stage_product(n, stage, version, inputs, dry=False):
    validate(n)
    if n == BASE:
        rust.stage_edition(stage, "standard", version, **inputs)
        check_codex(stage, version)
        return
    stage.mkdir()
    # Check the original Cargo files with the same import, subsystem and proof-build
    # rules before assigning the installation names. Never stage a Codex app tree.
    with tempfile.TemporaryDirectory(dir=stage.parent) as work:
        source = Path(work)
        rust.collect_binaries(source, "standard", inputs["bins"], inputs["legacy"])
        rust.collect_window(source, "standard", inputs["window"], inputs["launcher"], inputs["legacy"], inputs["host"])
        rust.refuse_proof_builds(source)
        rust.refuse_foreign_imports(source, "standard")
        for cargo, target in programs(n).items():
            path = source / cargo
            if n["env_test_core"].encode() in path.read_bytes():
                raise ValueError(f"test forward in {target}")
            rust.copy(path, stage, target)
    assets(n, stage, version, dry)


def manifest(source, n):
    return source.read_bytes().replace(("name=\"" + BASE["windows"] + ".").encode(),
                                       ("name=\"" + n["windows"] + ".").encode())


def live(n, version):
    """Only freshly built Cargo outputs are eligible. Bind their identity to the requested table."""
    if n["id"] != "codex" and n["words"] == BASE["words"]:
        raise ValueError("a port must supply its own setup and MCP words")
    if selected() != n:
        raise ValueError("the build and archive select different products")
    packages = ("car-bin", "car-host", "car-tray", "car-window", "car-legacy", "car-installer")
    rust.standard_build(RUST, "--offline", "-j", "3", *(item for p in packages for item in ("-p", p)))
    folder = rust.built("standard")
    for entry in programs(n):
        path = folder / Path(entry).name
        rust.check_cargo_built(path, RUST)
        image = path.read_bytes()
        for value in (n["name"], n["publisher"], version, Path(programs(n)[entry]).name):
            if (value + "\0").encode("utf-16-le") not in image:
                raise ValueError(f"{path} lacks {value}")
    for entry, title, file in ((rust.WINDOW, "settings_title", "app.manifest"),
                               (rust.HOST, "host_title", "host.manifest")):
        image = (folder / Path(entry).name).read_bytes()
        rust.WindowImage(image).check(Path(programs(n)[entry]).name, n[title], version,
                                      manifest(BIN / file, n), BIN / n["build_icon"])
    return dict(bins=folder, legacy=folder, window=folder / Path(rust.WINDOW).name,
                launcher=folder / Path(rust.MCP_LAUNCHER).name, host=folder / Path(rust.HOST).name)


def pack(path, output, dry, setup=False):
    import legacy_bootstraps
    n = table(path)
    validate(n)
    spec = setup_parts.profile(n)
    if not dry and spec and spec[1].get("dry_only"):
        raise ValueError("the selected profile is a dry build fixture")
    version = version_of(n)
    legacy_bootstraps.order(version)
    archive = n["archive"].replace("{version}", version)
    output.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=output) as folder:
        work = Path(folder)
        if dry:
            from test_rust_release import stand_ins
            inputs = stand_ins(work / "stand-ins", "standard")
        else:
            inputs = live(n, version)
        stage = work / "stage"
        stage_product(n, stage, version, inputs, dry)
        candidate = make_release.write_archive(stage, work / archive)
        with zipfile.ZipFile(candidate) as z:
            entries = z.namelist()
            if len(entries) != len({name.casefold() for name in entries}):
                raise ValueError("duplicate Windows path")
            for entry in programs(n).values():
                if not z.getinfo(entry).file_size or z.read(entry) != (stage / entry).read_bytes():
                    raise ValueError(f"missing or changed native file: {entry}")
        target = output / archive
        candidate.replace(target)
    make_release.write_sidecar(target)
    if setup and not dry:
        import make_setup
        make_release.write_sidecar(make_setup.build(target, output, "standard", version))
    return target, setup_name(n, version)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--edition", choices=["standard"], default="standard")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--version", help="must match the native programs")
    parser.add_argument("--setup", action="store_true")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--dry-run", action="store_true")
    mode.add_argument("--build", action="store_true")
    args = parser.parse_args(argv)
    path = Path(os.environ.get("CAR_PRODUCT_NAMES", DEFAULT)).resolve(strict=True)
    if args.version and args.version != version_of(table(path)):
        parser.error("requested version does not match the product manifest")
    if not args.dry_run:
        os.environ["CAR_PRODUCT_NAMES"] = str(path)
    out = args.output or (rust.OUT / "dry-run" if args.dry_run else rust.OUT)
    archive, setup = pack(path, out, args.dry_run, args.setup)
    with zipfile.ZipFile(archive) as z:
        print(f"{archive.name} ({len(z.namelist())} files)")
    print(f"Setup name: {setup}")
    return 0
