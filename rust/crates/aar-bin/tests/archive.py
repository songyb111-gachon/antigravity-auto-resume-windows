"""Build both dry archives with the core packer and check them with the published updater."""
import ast
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

from images import BASE, RUST, SCRATCH, release, rust, table

sys.path.insert(0, str(RUST / "product/setup"))
import stage


def stand_ins(folder, edition):
    """The nested workspace omits test_rust_release. Headers have no code or entry point."""
    assert edition == "standard"
    folder.mkdir()
    for entry in release.programs(release.BASE):
        image = bytearray(512)
        image[:2] = b"MZ"
        image[60] = 128
        image[128:132] = b"PE\0\0"
        image[128 + 22] = 2  # Resolve-SetupProgram requires IMAGE_FILE_EXECUTABLE_IMAGE.
        image[128 + 92] = 3 if entry in (rust.MCP_LAUNCHER, "payload/runtime/python.exe",
                                        "payload/" + release.BASE["exe_path"]) else 2
        (folder / Path(entry).name).write_bytes(image)
    return dict(bins=folder, legacy=folder, window=folder / Path(rust.WINDOW).name,
                host=folder / Path(rust.HOST).name, launcher=folder / Path(rust.MCP_LAUNCHER).name)


def prepare(names):
    # The extracted core has no scripts/release.json. Use this product's release
    # record with the core's own MCP template and license.
    work = Path(tempfile.mkdtemp(dir=SCRATCH))
    (work / "scripts/build").mkdir(parents=True)
    for tree, entry in [(BASE, "LICENSE"), (BASE, "scripts/build/plugin-mcp.json"),
                        (RUST.parent, "scripts/release.json")]:
        shutil.copyfile(tree / entry, work / entry)
    release.ROOT = work
    rust.ROOT = work
    # The pre-staging collector needs a source icon under the original name.
    (work / "assets").mkdir()
    shutil.copyfile(release.BIN / names["build_icon"], work / "assets" / release.BASE["icon"])
    # The native table reserves an unsupported address. The packer requires
    # the published advanced data address even for a standard dry archive.
    if names["advanced_url"] == "https://example.invalid/unsupported":
        path = RUST.parent / "advanced/src/antigravity_auto_resume_advanced/compatdata.py"
        tree = ast.parse(path.read_text("utf8"))
        [suffix] = [ast.literal_eval(stmt.value) for stmt in tree.body if isinstance(stmt, ast.Assign)
                    and any(getattr(target, "id", "") == "REPOSITORY_PATH" for target in stmt.targets)]
        names = dict(names, advanced_url=names["compat_url"].split("/main/")[0] + "/main/" + suffix)
        print("Using the published Advanced repository path for the archive only.")
    # The plugin's files are gathered by our own stage, here around stand-ins for its three programs.
    bins = work / "plugin-bins"
    bins.mkdir()
    for program in stage.PROGRAMS.values():
        (bins / program).write_bytes(b"MZ")
    return work, names, bins


def dry(work, names, bins, edition, version):
    advanced = edition == "advanced"
    folder = work / edition
    folder.mkdir()
    profile = stage.profile(bins, folder / "profile", advanced)
    selected = dict(names, setup_part=profile["setup_part"])
    # Simulate the release bump only in this private dry profile. The compiled
    # plugin still uses the checkout's manifest, tested separately at that version.
    manifest = folder / "profile/antigravity-plugin/plugin.json"
    raw = manifest.read_bytes()
    old = json.loads(raw)["version"]
    assert old == release.version_of(names)
    manifest.write_bytes(raw.replace(json.dumps(old).encode(), json.dumps(version).encode()))
    tree = folder / "stage"
    release.stage_product(selected, tree, version, stand_ins(folder / "inputs", "standard"), dry=True)
    name = stage.finish(tree, advanced)
    archive = release.make_release.write_archive(tree, folder / name)
    release.make_release.write_sidecar(archive)
    with zipfile.ZipFile(archive) as contents:
        entries = contents.namelist()
        assert len(entries) == len(set(s.casefold() for s in entries))
        for program in [*release.programs(selected).values(), *("payload/app/" + p for p in stage.PROGRAMS)]:
            assert contents.read(program) == (tree / program).read_bytes() != b""
        assert all(contents.getinfo(p).file_size for p in entries)
    return archive


def tagged(path):
    return subprocess.check_output(["git", "--no-optional-locks", "show", "v0.1.4:" + path],
                                   cwd=RUST.parent, timeout=60, creationflags=subprocess.CREATE_NO_WINDOW)


def functions(source, *names):
    # Top-level functions end at column zero in both scripts. Never source a whole installer.
    for name in names:
        [body] = re.findall(r"^function " + re.escape(name) + r"(?:\([^()\n]*\))? \{.*?^\}", source, re.M | re.S)
        yield body


def powershell(work, body):
    from test_stage import run
    path = work / "test.ps1"
    path.write_bytes(("$ErrorActionPreference = 'Stop'\nSet-StrictMode -Version Latest\n" + body)
                     .replace("\r\n", "\n").replace("\n", "\r\n").encode())
    run(work, "powershell.exe", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", path)


def published(archive, edition, version):
    source = tagged("scripts/bootstrap.ps1").decode("utf-8-sig")
    checks = list(functions(source, "Test-Archive", "Read-SetupHandover", "Resolve-SetupProgram",
                            "Get-Edition", "Resolve-Edition", "Get-VersionParts", "Compare-ProductVersion",
                            "Get-Sha256", "Get-EditionRelease", "Get-PinnedDigest"))
    folder = archive.parent
    (folder / "release.json").write_bytes(tagged("scripts/release.json"))
    # Ask the published checker itself about each omission and each empty required file.
    required = re.findall("'([^']+)'", checks[0].split("$required = @(")[1].split(")")[0])
    other = ["payload/antigravity-auto-resume.ico"]
    if edition == "advanced":
        other.append("payload/app/src/antigravity_auto_resume_advanced/__init__.py")
    with zipfile.ZipFile(archive) as z:
        original = {name: z.read(name) for name in z.namelist()}
    commands = []

    def refuse(files, why):
        name = f"bad{len(commands)}.zip"
        with zipfile.ZipFile(folder / name, "w") as bad:
            for key, data in files.items():
                bad.writestr(key, data)
        commands.append(f"Refused '{name}' '{why}'")

    for name in required + other:
        refuse({k: v for k, v in original.items() if k != name}, name)
    for name in required:
        refuse({**original, name: b""}, "empty file: " + name)
    manifest = "payload/app/plugin/plugin.json"
    for key, why in [("version", "archive is version"), ("name", "different product")]:
        refuse({**original, manifest: json.dumps({**json.loads(original[manifest]), key: "wrong"})}, why)
    refuse({**original, "payload/stray": b"x"}, "unexpected file")
    refuse({**original, "../escape": b"x"}, "unsafe path")
    if edition == "standard":
        refuse({**original, "payload/app/src/./antigravity_auto_resume_advanced/__init__.py": b"x"},
               "holds the advanced edition")
    hand = json.loads(original["setup-handover.json"])
    assert hand["setup"] == "payload/app/bin/antigravity-auto-resume-setup.exe"
    with zipfile.ZipFile(folder / "no-setup.zip", "w") as bad:
        for key, data in original.items():
            if key != hand["setup"]:
                bad.writestr(key, data)
    checksum = source[source.index("        $recorded = ((Get-Content -LiteralPath $sidecar"):
                      source.index("        Ok 'SHA-256 matches the checksum published")]
    harness = (stage.PRODUCT / "setup/tests/published.ps1").read_text("utf8")
    powershell(folder, "\n".join([*checks, f"$edition = '{edition}'", f"$version = '{version}'",
                                  "function Digest {\n" + checksum + "}", harness, *commands]))
    print(f"{archive.name} taken, {len(commands)} broken archives refused", flush=True)


def reject_forward(work, names):
    # The MCP panel used to retain this entire block of test names. Even
    # that exact sequence must now fail the shared packer's own check.
    inputs = stand_ins(work / "forward", "standard")
    program = inputs["bins"] / Path(release.BASE["exe_path"]).name
    keys = ("env_updating_page", "env_test_core", "env_test_core_script",
            "env_test_core_exe", "env_codex_app_server_ws_url")
    with program.open("ab") as handle:
        handle.write("".join(names[key] for key in keys).encode())
    try:
        release.stage_product(names, work / "rejected", "0.1.5", inputs, dry=True)
    except ValueError as error:
        assert str(error) == "test forward in payload/" + names["exe_path"], error
        return
    raise AssertionError("test forward accepted")


if __name__ == "__main__":
    work, names, bins = prepare(table())
    reject_forward(work, names)
    for edition in ("standard", "advanced"):
        published(dry(work, names, bins, edition, "0.1.5"), edition, "0.1.5")
