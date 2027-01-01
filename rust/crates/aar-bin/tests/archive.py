"""Dry inputs for the extracted core. All product validation and staging stay in product_release."""
import ast
from pathlib import Path
import shutil
import sys
import tempfile
import types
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
        image[128 + 92] = 3 if entry in (rust.MCP_LAUNCHER, "payload/runtime/python.exe",
                                        "payload/" + release.BASE["exe_path"]) else 2
        (folder / Path(entry).name).write_bytes(image)
    return dict(bins=folder, legacy=folder, window=folder / Path(rust.WINDOW).name,
                host=folder / Path(rust.HOST).name, launcher=folder / Path(rust.MCP_LAUNCHER).name)


def dry(names):
    # release.table parses one flat literal table. Our rows come from two Rust
    # macros, so give the packer the compiler's expansion of that exact file.
    source = (RUST / "product/names.rs").resolve()
    original = release.table
    release.table = lambda file: names if Path(file).resolve() == source else original(file)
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
    names = dict(names, setup_part=stage.profile(bins, work / "profile")["setup_part"])
    assert release.selected() == names
    fixtures = types.ModuleType("test_rust_release")
    fixtures.stand_ins = stand_ins
    sys.modules[fixtures.__name__] = fixtures
    output = work / "dry"
    assert release.main(["--dry-run", "--output", str(output)]) == 0
    [archive] = output.glob("*.zip")
    with zipfile.ZipFile(archive) as contents:
        assert set(release.programs(names).values()).issubset(contents.namelist())
        assert {"payload/app/" + program for program in stage.PROGRAMS} <= set(contents.namelist())
        print(*contents.namelist(), sep="\n")
    print(archive.relative_to(RUST))


if __name__ == "__main__":
    dry(table())
