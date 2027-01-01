"""Build the native Standard ZIP and setup on Windows. Run from rust with python -B."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import types

sys.path.insert(0, str(Path(__file__).resolve().parent / "setup"))
import stage
import notices

RUST, BASE = stage.RUST, stage.BASE
TARGET = RUST / "target"
SCRATCH = TARGET / "scratch"
sys.path.insert(0, str(BASE / "scripts/build"))
# The core export omits the source tokenizer. Its table reader needs only
# apply_names.ROW and meaning, neither of which calls the tokenizer.
sys.modules.setdefault("rustscan", types.ModuleType("rustscan"))
import product_release as pack
import rust_release as native
import legacy_bootstraps


def space():
    if shutil.disk_usage(RUST).free < 15 * 1024**3:
        raise SystemExit("Less than 15 GiB free on the build volume")


def environment(target):
    env = os.environ.copy()
    for key in ("CARGO_HOME", "RUSTUP_HOME"):
        if not env.get(key):
            env[key] = str(Path.home() / ("." + key.split("_")[0].lower()))
    for key in list(env):
        if key.startswith(("CAR_SETUP_", "AAR_SETUP_")):
            del env[key]
    for key in ("USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "CODEX_HOME",
                "GEMINI_HOME", "ANTIGRAVITY_HOME", "ANTIGRAVITY_AUTO_RESUME_HOME",
                "ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME"):
        folder = SCRATCH / key
        folder.mkdir(exist_ok=True, parents=True)
        env[key] = str(folder)
    import tomllib
    config = tomllib.loads((RUST / ".cargo/config.toml").read_text("utf8"))
    flags = config["target"]["x86_64-pc-windows-msvc"]["rustflags"]
    flags += ["--cfg", "car_product_file", "-C", "link-arg=/DEBUG:NONE"]
    # Preserve spaces in paths. Last matching prefix wins, so map the target last.
    paths = [(RUST.parent, "/repo"), (RUST, "/build"), (env["CARGO_HOME"], "/cargo"),
             (env["RUSTUP_HOME"], "/rustup"), (target, "/target")]
    flags += [f"--remap-path-prefix={path}={alias}" for path, alias in paths]
    env.update(CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags), CARGO_TARGET_DIR=str(target),
               CARGO_NET_OFFLINE="true", CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0",
               CAR_PRODUCT_NAMES=str(stage.PRODUCT / "names.rs"), HOST_SIGNED_TEST_EXE="C:/Windows/explorer.exe",
               ANTIGRAVITY_REFERENCE=str(RUST.parent))
    return env


def cargo(target, *args, **settings):
    space()
    env = environment(target)
    env.update(settings)
    subprocess.run(["cargo", "build", "--release", "--locked", "--offline", "-j", "3", *args],
                   cwd=RUST, env=env, stdin=subprocess.DEVNULL, check=True,
                   creationflags=subprocess.CREATE_NO_WINDOW)
    space()
    return target / "release"


def programs(target):
    return cargo(target, "-p", "aar-bin", "-p", "aar-host", "-p", "antigravity-plugin",
                 AAR_STANDARD_RELEASE="1")


def check_forward(n, installed, data):
    # panel_names.rs enumerates the whole table, including the three inert
    # test names. Only the CLI may retain this exact run between its neighbours.
    if native.STUB_CORE in data:
        raise ValueError("stub program in " + installed)
    if installed == "payload/" + n["exe_path"]:
        keys = ("env_updating_page", "env_test_core", "env_test_core_script",
                "env_test_core_exe", "env_codex_app_server_ws_url")
        block = "".join(n[key] for key in keys).encode()
        data = data.replace(block, b"", 1)
    if n["env_test_core"].encode() in data:
        raise ValueError("test forward in " + installed)


def build_archive(bins, work, n, version):
    profile = stage.profile(bins, work / "profile")
    # Only the packer's repository check uses this address. Standard neither
    # reads the Advanced tree nor changes the compiled unsupported endpoint.
    if n["advanced_url"] == "https://example.invalid/unsupported":
        n = dict(n, advanced_url=n["compat_url"].split("/main/")[0] +
                 "/main/advanced/compat/codex_compat_advanced.json")
    n = dict(n, setup_part=profile["setup_part"])
    # The extracted core expects its original Cargo names and asset layout.
    # Keep these aliases private. The product stage assigns the installed names.
    inputs = work / "inputs"
    inputs.mkdir()
    for original, installed in pack.programs(n).items():
        shutil.copyfile(bins / Path(installed).name, inputs / Path(original).name)
    for folder, name, source in [
        ("assets", pack.BASE["icon"], pack.BIN / n["build_icon"]),
        ("scripts/build", "plugin-mcp.json", BASE / "scripts/build/plugin-mcp.json"),
        ("scripts", "release.json", RUST.parent / "scripts/release.json"),
        ("", "LICENSE", RUST.parent / "LICENSE"),
    ]:
        dest = work / folder / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)
    tree = work / "stage"
    old = pack.ROOT, native.ROOT
    try:
        pack.ROOT = native.ROOT = work
        # Follow stage_product through its public steps. Its final substring
        # check cannot distinguish the product table from a live test forward.
        pack.validate(n)
        source = work / "collected"
        source.mkdir()
        native.collect_binaries(source, "standard", inputs, inputs)
        native.collect_window(source, "standard", bins / n["settings"], bins / n["mcp_exe"],
                              inputs, bins / n["host"])
        native.refuse_proof_builds(source)
        native.refuse_foreign_imports(source, "standard")
        tree.mkdir()
        for cargo_name, installed in pack.programs(n).items():
            program = source / cargo_name
            check_forward(n, installed, program.read_bytes())
            native.copy(program, tree, installed)
        pack.assets(n, tree, version, dry=False)
        with (tree / notices.ENTRY).open('xb') as notice:
            notice.write(notices.generate())
    finally:
        pack.ROOT, native.ROOT = old
    archive = stage.finish(tree)
    if archive != n["archive"].replace("{version}", version):
        raise ValueError("unexpected archive name")
    return pack.make_release.write_archive(tree, work / "dist" / archive)


def carrier(target, archive, n, version):
    data = archive.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    setup = archive.parent / pack.setup_name(n, version)
    values = dict(archive_path=str(archive), archive_name=archive.name, archive_length=str(len(data)),
                  archive_sha256=digest, version=version, filename=setup.name, edition="Standard")
    settings = {n["env_car_setup_" + key]: value for key, value in values.items()}
    bins = cargo(target, "--manifest-path", BASE / "src/rust/Cargo.toml",
                 "-p", "car-installer", "--bin", "car-setup-carrier", **settings)
    image = (bins / "car-setup-carrier.exe").read_bytes()
    pe = native.WindowImage(image)
    manifest = BASE / "src/rust/crates/car-installer/setup.manifest"
    pe.check(setup.name, n["name"] + " setup (Standard edition)", version,
             pack.manifest(manifest, n), pack.BIN / n["build_icon"])
    start, end = pe.resource(10, 101)
    outside = image[:start] + image[end:]
    if image[start:end] != data or data != archive.read_bytes():
        raise ValueError("embedded ZIP differs")
    if digest.encode() not in outside or archive.name.encode() not in outside:
        raise ValueError("missing ZIP name or digest")
    if native.PROOF_REGISTRY in outside or native.foreign_imports(image):
        raise ValueError("unexpected carrier build or imports")
    # Direct startup imports can be checked offline without opening System32.
    for name in native.imports(image, (native.AT_START,)):
        if name not in native.KNOWN_EVERYWHERE and not name.startswith("api-ms-win-core-"):
            raise ValueError("unexpected startup import " + name)
    setup.write_bytes(image)
    return setup


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--edition", choices=("standard", "advanced"), default="standard")
    parser.add_argument("--target-dir", type=Path, default=TARGET / "standard-release")
    args = parser.parse_args()
    if args.edition == "advanced":
        parser.error("Advanced programs are not in this branch yet")
    target = args.target_dir.resolve()
    if target.parent != TARGET or target.name.lower() in ("scratch", "debug", "release"):
        parser.error("choose a separate build directory directly under rust/target")
    n = stage.names()
    version = pack.version_of(n)
    legacy_bootstraps.order(version)
    bins = programs(target)
    with tempfile.TemporaryDirectory(dir=target) as temp:
        archive = build_archive(bins, Path(temp), n, version)
        setup = carrier(target, archive, n, version)
        for file in (archive, setup):
            digest = pack.make_release.write_sidecar(file)
            print(f"{file.name} {file.stat().st_size} bytes {digest}")
        dist = target / "dist"
        dist.mkdir(exist_ok=True)
        for file in archive.parent.iterdir():
            file.replace(dist / file.name)


if __name__ == "__main__":
    main()
