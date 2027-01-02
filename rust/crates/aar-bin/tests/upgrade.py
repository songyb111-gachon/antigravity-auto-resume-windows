"""From rust with the normal build environment. Only isolated installer file operations run."""
import argparse
from contextlib import closing
from functools import lru_cache
from unittest.mock import patch
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
import time
import zipfile

from archive import RUST, SCRATCH, dry, functions, powershell, prepare, release, stage, table, tagged
from copy_steps import files, span
from programs import FIXTURE, MARK, SLUG

sys.path.insert(0, str(RUST.parent / "scripts"))
sys.path.insert(0, str(RUST.parent / "advanced/src"))
from harness import probe
import plugin_setup as old
from antigravity_auto_resume import chosen_runtime, settings
from antigravity_auto_resume.store import Store


def put(file, data):
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_bytes(data)


def inventory(root):
    return {file.relative_to(root).as_posix(): file.read_bytes()
            for file in root.rglob("*") if file.is_file()}


def legacy(root, edition):
    """Tagged installer and plugin, inert runtime, window and MCP fixtures."""
    tree = root / "legacy"
    payload = tree / "payload"
    app = payload / "app"
    for name in ("python.exe", "pythonw.exe", "python3.dll", "python314.dll", "python314._pth",
                 "python314.zip", "sqlite3.dll", "vcruntime140.dll", "vcruntime140_1.dll"):
        put(payload / "runtime" / name, b"old runtime")
    for name in ("AntigravityAutoResumeSettings.exe", "antigravity-auto-resume.ico",
                 "app/mcp/antigravity-auto-resume-mcp.exe"):
        put(payload / name, b"old file")
    for path in ("install/install.ps1", "Install.cmd"):
        put(tree / path, tagged("build/" + path if "/" in path else "build/install/" + path))
    put(app / ".mcp.json", tagged("build/plugin-mcp.json"))
    for name in ("plugin/plugin.json", "scripts/plugin_setup.py", "scripts/watcher_launcher.py",
                 "scripts/bootstrap.ps1", "scripts/release.json", "src/antigravity_auto_resume/__init__.py",
                 "src/antigravity_auto_resume/mcpserver.py", old.PLUGIN_SKILL,
                 *("antigravity-plugin/" + p for p in old.PLUGIN_FILES if p != old.PLUGIN_SKILL)):
        put(app / name, tagged(name).replace(b"\r\n", b"\n").replace(b"\n", b"\r\n"))
    if edition == "advanced":
        for name in ("src/antigravity_auto_resume_advanced/__init__.py", old.ADVANCED_PLUGIN_SKILL):
            put(app / name, tagged("advanced/" + name).replace(b"\r\n", b"\n").replace(b"\n", b"\r\n"))
        path = app / "antigravity-plugin/plugin.json"
        row = json.loads(path.read_bytes())
        row["displayName"] += " Advanced"
        path.write_text(json.dumps(row, indent=2) + "\n", encoding="utf8")
    record = json.loads(tagged("scripts/release.json"))
    name = (record["advanced"] if edition == "advanced" else record)["archive"].format(version="0.1.4")
    return release.make_release.write_archive(tree, root / name)


def plugin(root, action, force=False):
    home = root / "installed product"
    old.PLUGIN_ROOT = (root / "legacy/payload" if action == "check" else home) / "app"
    os.environ[old.ENV_RUNTIME_HOME] = str(home)
    os.environ["ANTIGRAVITY_HOME"] = str(root / "desktop/antigravity")
    assert old.runtime_home() == home
    # The published relay consults edition.name() with its import-time source directory.
    name = old.edition.name
    with patch.object(old.edition, "name", lambda src=old.PLUGIN_ROOT / "src": name(src)):
        assert old.cmd_antigravity_plugin(argparse.Namespace(action=action, force=force)) == 0
    if action == "install":
        old.install_launcher(home, "local")


def data(home, advanced):
    shutil.copyfile(FIXTURE / MARK, home / MARK)
    for src, dst in (("home-config", "config"), ("home-logs", "logs"), ("relay", "relay")):
        shutil.copytree(FIXTURE / src, home / dst, ignore=shutil.ignore_patterns("*.sql", *([] if advanced else ["advanced"])))
    if advanced:
        put(home / "runtimes/chosen.json", b'{"version":"3.14.1"}')
        for file in chosen_runtime.required("3.14.1"):
            put(home / "runtimes/3.14.1" / file, b"chosen")
    put(home / "logs/auto-resume.log", b"synthetic history\r\n")
    for name in ["state"] + (["advanced/advanced"] if advanced else []):
        sql = (FIXTURE / f"home-config/{name}.sql").read_text("utf8")
        with closing(sqlite3.connect(home / f"config/{name}.sqlite")) as db:
            db.executescript(sql.replace("-- PRAGMA ", "PRAGMA "))


def snapshot(home):
    # Rust adds only a derived open-reservation index. Compare all the published tables and rows.
    result = {}
    for name in ("config", "relay", "logs", "runtimes"):
        for key, body in inventory(home / name).items():
            if key.endswith(".sqlite"):
                with closing(sqlite3.connect((home / name / key).as_uri() + "?mode=ro", uri=True)) as db:
                    assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
                    body = (db.execute("PRAGMA user_version").fetchone(),
                            db.execute("PRAGMA application_id").fetchone(), tuple(line for line in db.iterdump()
                            if not line.startswith(('CREATE TABLE sqlite5_one_open_reservation (',
                                                    'INSERT INTO "sqlite5_one_open_reservation" VALUES('))))
            result[name + "/" + key] = body
    return result


def reader(home):
    config = home / "config"
    with Store(config, clock=lambda: 1767000400.) as store:
        records = store.all_records()
        assert {"waiting_reset", "recovered"} <= {r["state"] for r in records}
        assert all(store.get(r["interruption_id"]) == r for r in records)
    extra = None
    if home.parent.name == "advanced":
        from antigravity_auto_resume.config import Paths
        from antigravity_auto_resume_advanced.state import AdvancedState

        paths = Paths(home)
        file = paths.advanced_dir / "advanced.sqlite"
        with closing(sqlite3.connect(file.as_uri() + "?mode=ro", uri=True)) as db:
            threads = db.execute("SELECT DISTINCT thread_id FROM records").fetchall()
            choices = db.execute("SELECT capability FROM options UNION SELECT capability FROM wordings").fetchall()
        with closing(AdvancedState(paths, clock=lambda: 1767000400.)) as state:
            extra = ([state.records_on(t) for t, in threads], state.journal(), state.prompts(pending=None),
                     [(state.options(c), state.wordings(c)) for c, in choices])
            assert [len(items) for items in extra] == [1, 6, 2, 3] and all(extra[0])
    return records, settings.read(config / "settings.json"), extra


@lru_cache
def worker_exe(action):
    args = ["-p", "aar-product", "--test", "joined"] if action == "read" else ["-p", "aar-setup", "--lib"]
    result = subprocess.check_output(["cargo", "test", "--offline", "-j", "5", *args,
                                      "--no-run", "--message-format=json"], cwd=RUST, timeout=900,
                                     creationflags=subprocess.CREATE_NO_WINDOW)
    [exe] = [Path(row["executable"]) for row in map(json.loads, result.splitlines())
             if row.get("executable") and row.get("profile", {}).get("test")]
    assert exe.resolve().is_relative_to(RUST / "target")
    return exe


def worker(root, action, publication=""):
    read = action == "read"
    test = "published::upgrade_reader" if read else "tests::published::upgrade_plugin"
    env = dict(os.environ, AAR_UPGRADE_TEST=str(root), AAR_UPGRADE_ACTION=action, AAR_UPGRADE_ID=publication, AAR_UPGRADE_EDITION=root.name)
    result = subprocess.run([worker_exe("read" if read else "plugin"), "--ignored", "--exact", test],
                                  env=env, cwd=root, timeout=60, capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW)
    assert result.returncode == 0 and b"1 passed" in result.stdout, (result.stdout, result.stderr)


def downgrade(root, archive):
    source = (root / "native/payload/app/scripts/bootstrap.ps1").read_text("utf8")
    lines = list(functions(source, "Test-Archive", "Read-SetupHandover", "Get-VersionVerdict", "Get-VersionTable",
                            "Compare-ProductVersion", "Get-VersionParts",
                           "Get-SinceValue", "Get-EditionRelease", "Get-PinnedDigest", "Get-StateForm", "Assert-ProductState"))
    lines += re.findall(r"^\$(?:PickFloor|EditionsSince|PolicySince|State\w+|Advanced\w+) = (?:'0\.1\..*|@\(\,.*|\d+)$",
                        source, re.M)
    lines += [f"$targetEdition = '{root.name}'", f"$name = '{archive.name}'",
              "function Check-Edition($installHome) {",
              span(source, "    if ((Compare-ProductVersion $target $PickFloor)", "    if ($handover) {"), "}",
              "function Switches {", span(source, "    $arguments = @{}", "    # The saved accounts go only"),
              "    return $arguments\n}", (stage.PRODUCT / "setup/tests/return.ps1").read_text("utf8")]
    # An empty or mis-cased Python entry cannot replace the native MCP launcher.
    entry = "payload/app/antigravity-plugin/mcp/run_mcp.py"
    with zipfile.ZipFile(archive) as good:
        assert good.read(entry)
        for defect in ("empty", "case"):
            with zipfile.ZipFile(root / (defect + ".zip"), "w") as bad:
                for name in good.namelist():
                    if name != entry:
                        bad.writestr(name, good.read(name))
                    elif defect == "case":
                        bad.writestr(name.upper(), good.read(name))
                    else:
                        bad.writestr(name, b"")
    powershell(root, "\n".join(lines))
    force = json.loads((root / "arguments.json").read_bytes())["Force"]
    # The compiled publisher uses the checkout version. Check the release bump separately.
    templates = root / "legacy/payload/app/antigravity-plugin"
    newer = root / "newer"
    manifest = json.loads((templates / "plugin.json").read_bytes())
    put(newer / "plugin.json", json.dumps({**manifest, "version": "0.1.5"}).encode())
    try:
        old.plugin_templates(templates, newer, force=False)
    except ValueError as error:
        assert "Pass -Force" in str(error)
    else:
        raise AssertionError("Unconfirmed plugin downgrade")
    old.plugin_templates(templates, newer, force=force)
    return force


def installed(root, native, interrupted=False):
    home = root / "installed product"
    tree = root / ("native" if native else "legacy")
    for name in ("app", "runtime"):
        assert inventory(home / name) == inventory(tree / "payload" / name), name
    for name in ("AntigravityAutoResumeSettings.exe", "antigravity-auto-resume.ico"):
        assert (home / name).read_bytes() == (tree / "payload" / name).read_bytes()
    assert (home / "uninstall/install.ps1").read_bytes() == (tree / "install/install.ps1").read_bytes()
    if root.name == "advanced":
        assert chosen_runtime.chosen(home) == "3.14.1", "Lost the user-selected runtime"
    assert (home / "watcher-launcher.py").exists() != native
    if not interrupted:
        assert not any(home.glob("*.old-*")) and not any(home.rglob("*.migrating"))
    assert not (home / f".{SLUG}-install-journal.json").exists()
    assert not (home / f".{SLUG}-installing").exists()


def cuts(root, before, original):
    home = root / "installed product"
    target = root / "desktop/config/plugins" / SLUG
    # Each new PowerShell invocation knows nothing of the previous one's variables.
    for native in (True, False):
        files(root, True, "cut")
        journal = json.loads((home / f".{SLUG}-install-journal.json").read_text("utf-8-sig"))
        assert journal["copied"] is False
        assert len(list(home.glob("*.old-*"))) == 2
        assert len(inventory(home / "app")) == 2  # tag and first copied file
        files(root, native, "recover")
        for name in ("app", "runtime"):
            result = inventory(home / name)
            result.pop(f".{SLUG}-installing", None)
            assert result == inventory(root / "legacy/payload" / name)
        assert snapshot(home) == before and inventory(target) == original
    files(root, True, "copy", worker)
    assert inventory(target) != original
    files(root, True, "undo", worker)
    installed(root, False)
    assert inventory(target) == original and snapshot(home) == before
    print(root.name, "both copy recoveries and publication rollback passed", flush=True)


def exercise(work, names, bins, args):
    edition = args.edition
    archive = dry(work, names, bins, edition, release.version_of(names))
    root = work / "install" / edition  # Both checkout ZIPs still have the same release name.
    with zipfile.ZipFile(archive) as z:
        z.extractall(root / "native")
    previous = legacy(root, edition)
    home = root / "installed product"
    target = root / "desktop/config/plugins" / SLUG
    shutil.copytree(root / "legacy/payload", home)
    put(home / "uninstall/install.ps1", (root / "legacy/install/install.ps1").read_bytes())
    data(home, edition == "advanced")
    plugin(root, "install")
    before = snapshot(home)
    readings = reader(home)
    for key, text in {"run-name": old.startup.VALUE_NAME, "apps-key": old.addremove.key_path(edition),
                      "python-run": old.watcher_command(home),
                      "python-remove": old.addremove.uninstall_command(home)}.items():
        put(root / key, text.encode())
    original = inventory(target)
    force = downgrade(root, previous)
    print(edition, "0.1.4 pick passed", flush=True)

    installed(root, False)
    worker(root, "check")
    if args.cuts:
        cuts(root, before, original)
        return
    files(root, True, "copy", worker)
    if args.resume:
        live = inventory(target)
        if args.resume == "legacy":
            plugin(root, "check", force)
            # 0.1.4 names what it moves aside by the second. A person's second try is never in the same one.
            while any(time.strftime("%Y%m%d%H%M%S") in p.name for p in home.glob("*.old-*")):
                time.sleep(0.05)
            files(root, False, "copy")
            plugin(root, "install", force)
            files(root, False, "finish")
            installed(root, False, interrupted=True)
            assert original == inventory(target)
            assert reader(home) == readings
        else:
            worker(root, "check")
            files(root, True, "copy", worker)
            assert [line.split()[0] for line in (root / "actions").read_text().splitlines()] == ["restore", "publish"]
            files(root, True, "finish")
            # The retry moved the interrupted native trees aside *after* its sweep.
            # Only that pair may remain, and the next update must sweep it.
            installed(root, True, interrupted=True)
            aside = list(home.glob("*.old-*"))
            assert not any(home.rglob("*.migrating"))
            assert len(aside) == 2 and all(p.name.endswith("-new") for p in aside)
            for old_tree in aside:
                name = old_tree.name.split(".")[0]
                copy = inventory(old_tree)
                copy.pop(f".{SLUG}-installing", None)
                assert copy == inventory(root / "native/payload" / name)
            files(root, True, "copy", worker)
            files(root, True, "finish")
            installed(root, True)
            assert live == inventory(target)
        after = snapshot(home)
        if args.resume == "legacy":
            aside = sorted(p.name for p in home.glob("*.old-*"))
            assert len(aside) == 2, aside
            assert len(list(home.rglob("*.migrating"))) == (4 if edition == "advanced" else 3)
        if args.resume == "legacy" and edition == "advanced":
            # The published script cannot retire a newer installer's private backups.
            for key, value in before.items():
                if key.startswith("config/advanced/"):
                    assert after.pop(key.replace("advanced/", "advanced.migrating/")) == value
        if args.resume == "native" and edition == "advanced":
            # The second run first puts 0.1.4 back. What the cut run left of the advanced settings stays beside them.
            [left] = {found[0] for key in after if (found := re.match(r"config/advanced\.rust-\d{14}/", key))}
            for key, value in before.items():
                if key.startswith("config/advanced/"):
                    assert after.pop(key.replace("config/advanced/", left)) == value
        assert after == before
        print(edition, args.resume, "restart after swap passed,", len(list(home.glob("*.old-*"))),
              "aside trees,", len(list(home.rglob("*.migrating"))), "backups", flush=True)
        return
    files(root, True, "finish")
    installed(root, True)
    assert snapshot(home) == before
    worker(root, "read")
    assert snapshot(home) == before
    bind = probe(work, "bind", "car_store")
    subprocess.run([bind], cwd=root, timeout=60, check=True, creationflags=subprocess.CREATE_NO_WINDOW)
    before = snapshot(home)
    assert before["config/state.sqlite"][:2] == ((7,), (0x43410706,))
    assert reader(home) == readings
    force = downgrade(root, previous)
    worker(root, "check")
    files(root, True, "copy", worker)
    files(root, True, "finish")
    installed(root, True)
    assert snapshot(home) == before and reader(home) == readings
    print(edition, "marked watcher store updated and readable", flush=True)
    assert old.startup.belongs_to((root / "native-run").read_text("utf8"), home)
    assert old.addremove.owned({"InstallLocation": str(home),
                                "UninstallString": (root / "native-remove").read_text("utf8")}, home)
    plugin(root, "check", force)
    files(root, False, "copy")
    plugin(root, "install", force)
    files(root, False, "finish")
    installed(root, False)
    assert inventory(target) == original
    assert reader(home) == readings and snapshot(home) == before
    print(edition, len(readings[0]), "records and settings round-tripped", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("edition", choices=["standard", "advanced"])
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--cuts", action="store_true")
    mode.add_argument("--resume", choices=["native", "legacy"])
    args = parser.parse_args()
    assert tagged("scripts/plugin_setup.py") == Path(old.__file__).read_bytes().replace(b"\r\n", b"\n")
    exercise(*prepare(table()), args)
