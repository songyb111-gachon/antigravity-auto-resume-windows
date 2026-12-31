"""Input digests for stand-in executables used by the reference archive tests.

The release checks the actual Cargo dep-info in rust_release.check_cargo_built.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import sys

STAMP_SUFFIX = ".stamp"
KINDS = ("window", "host")
ICON = "assets/codex-auto-resume.ico"


class StaleBuild(Exception):
    """The executable is not the one this tree builds."""


def stamp_path(exe: Path) -> Path:
    return Path(exe).with_name(Path(exe).name + STAMP_SUFFIX)


def inputs(root: Path, edition: str, kind: str) -> list:
    """Include the shared workspace in both editions, and only the edition that uses the overlay."""
    if kind not in KINDS:
        raise ValueError(kind)
    files = ["scripts/build/rust_release.py", ICON]
    workspaces = ["src/rust"]
    if edition == "advanced" and kind == "window":
        workspaces.append("src/advanced/rust")
    for name in workspaces:
        workspace = root / name
        files.extend([name + "/Cargo.toml", name + "/Cargo.lock"])
        files.extend(p.relative_to(root).as_posix() for p in sorted((workspace / "crates").rglob("*"))
                     if p.is_file() and "tests" not in p.relative_to(workspace).parts)
    return files


def describe(root: Path, edition: str, kind: str) -> dict:
    """The stamp this tree would give an executable of that kind and edition."""
    root = Path(root)
    if kind == "host":
        edition = "standard"           # one file in both editions, built by the standard run only
    manifest = json.loads((root / ".codex-plugin" / "plugin.json").read_text(encoding="utf-8-sig"))
    digest = hashlib.sha256()
    # The version resource is a pure function of these three fields.
    for field in (manifest.get("version"), (manifest.get("author") or {}).get("name"),
                  (manifest.get("interface") or {}).get("displayName")):
        digest.update(("%s\0" % field).encode("utf-8"))
    digest.update(("%s\0%s\0" % (edition, kind)).encode("utf-8"))
    for name in inputs(root, edition, kind):
        path = root / name
        if not path.is_file():
            raise SystemExit("%s is missing: the executable cannot be stamped for this tree" % name)
        digest.update(name.encode("utf-8") + b"\0")
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    return {"version": str(manifest.get("version")), "sources": digest.hexdigest()}


def write(exe: Path, root: Path, edition: str, kind: str) -> dict:
    stamp = describe(root, edition, kind)
    stamp_path(exe).write_text(json.dumps(stamp, sort_keys=True) + "\n", encoding="utf-8", newline="\n")
    return stamp


def rebuild_command(edition: str, kind: str) -> str:
    workspace = "src/advanced/rust" if edition == "advanced" and kind == "window" else "src/rust"
    return "cargo build --release --locked --manifest-path %s/Cargo.toml" % workspace


def check(exe: Path, root: Path, edition: str, kind: str) -> None:
    """Raise StaleBuild, naming the executable and the command that rebuilds it, unless the stamp
    beside it is the one this tree gives."""
    exe = Path(exe)
    command = rebuild_command(edition, kind)
    where = "%s is stale" % exe
    try:
        recorded = json.loads(stamp_path(exe).read_text(encoding="utf-8"))
        if not isinstance(recorded, dict):
            raise ValueError("not an object")
    except FileNotFoundError:
        raise StaleBuild("%s: it has no build stamp (%s), so it is not known to match this tree - "
                         "run %s first" % (where, stamp_path(exe).name, command))
    except (OSError, ValueError) as exc:
        raise StaleBuild("%s: its build stamp %s cannot be read (%s) - run %s first"
                         % (where, stamp_path(exe).name, exc, command))
    now = describe(root, edition, kind)
    if recorded.get("version") != now["version"]:
        raise StaleBuild("%s: it was built for %s and this tree is %s - run %s first"
                         % (where, recorded.get("version"), now["version"], command))
    if recorded.get("sources") != now["sources"]:
        raise StaleBuild("%s: its sources, manifest or build scripts changed after it was built "
                         "(both are %s) - run %s first" % (where, now["version"], command))


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("action", choices=("write", "check"))
    parser.add_argument("exe")
    parser.add_argument("--root", required=True)
    parser.add_argument("--edition", choices=("standard", "advanced"), default="standard")
    parser.add_argument("--kind", choices=KINDS, required=True)
    args = parser.parse_args(argv)
    try:
        if args.action == "write":
            write(Path(args.exe), Path(args.root), args.edition, args.kind)
        else:
            check(Path(args.exe), Path(args.root), args.edition, args.kind)
    except StaleBuild as exc:
        print(exc, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
