"""The one-file installers: CodexAutoResume-Setup-v<version>.exe and CodexAutoResume-Advanced-Setup-v<version>.exe.

    python scripts/build/make_setup.py [--edition standard|advanced] [--dist build/dist]
    python scripts/build/make_setup.py --check [--edition ...] [--dist ...]

The Rust car-installer carrier links the unmodified ZIP as neutral RT_RCDATA 101 and verifies
the compiled length and digest before unpacking and running Install.cmd. The published program
and its sidecar can be checked without running it. --check relinks from the ZIP beside it.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import legacy_bootstraps  # noqa: E402  (the version rule, `order`)

NATIVE_MANIFEST = "src/rust/crates/car-installer/setup.manifest"
ICON = "assets/codex-auto-resume.ico"
EDITIONS = ("standard", "advanced")
# Each edition's file name, beside its archive's (scripts/release.json holds those). The release workflow
# spells both in its publish job, and tests/test_setup.py holds it to these.
NAMES = {"standard": "CodexAutoResume-Setup-v{version}.exe",
         "advanced": "CodexAutoResume-Advanced-Setup-v{version}.exe"}
WORDS = {"standard": "Standard", "advanced": "Advanced"}


def setup_name(edition: str, version: str) -> str:
    if "CAR_PRODUCT_NAMES" in os.environ:
        import product_release
        names = product_release.selected()
        if names != product_release.BASE:
            if edition != "standard":
                raise ValueError("a sister product selects the standard build")
            return product_release.setup_name(names, version)
    return NAMES[edition].replace("{version}", version)


def _literal(text: str) -> str:
    """A C# string literal: JSON's escapes are all C#'s too, and it writes nothing but ASCII."""
    return json.dumps(text, ensure_ascii=True)


def version_source(edition: str, version: str, root: Path = ROOT) -> str:
    """Retain the historical version metadata for compatibility checks."""
    source = ".codex-plugin/plugin.json"
    if "CAR_PRODUCT_NAMES" in os.environ:
        import product_release
        names = product_release.selected()
        manifest = product_release.metadata(names, version)
        if names != product_release.BASE:
            source = "CAR_PRODUCT_NAMES"
    else:
        manifest = json.loads((root / source).read_text(encoding="utf-8-sig"))
    numeric = "%d.%d.%d" % legacy_bootstraps.order(version)[:3]
    publisher = str(manifest["author"]["name"])
    product = str(manifest["interface"]["displayName"])
    description = "%s setup (%s edition)" % (product, WORDS[edition])
    return "\r\n".join([
        f"// Made by scripts/build/make_setup.py from {source}. Do not edit.",
        "using System.Reflection;",
        "using System.Runtime.Versioning;",
        "[assembly: AssemblyTitle(%s)]" % _literal(description),
        "[assembly: AssemblyDescription(%s)]" % _literal(description),
        "[assembly: AssemblyProduct(%s)]" % _literal(product),
        "[assembly: AssemblyCompany(%s)]" % _literal(publisher),
        "[assembly: AssemblyCopyright(%s)]" % _literal("Copyright (c) %s. MIT License." % publisher),
        '[assembly: AssemblyVersion("%s.0")]' % numeric,
        '[assembly: AssemblyFileVersion("%s.0")]' % numeric,
        "[assembly: AssemblyInformationalVersion(%s)]" % _literal(version),
        # .NET Framework 4.8's behaviour rather than 4.0's, which it gives a program that names no target.
        '[assembly: TargetFramework(".NETFramework,Version=v4.8", FrameworkDisplayName = ".NET Framework 4.8")]',
        "",
    ])


def build(archive: Path, out: Path, edition: str, version: str, root: Path = ROOT) -> Path:
    """Build the native carrier around this exact ZIP. Cargo tracks the constants as well as the resource."""
    import rust_release

    if edition not in EDITIONS:
        raise SystemExit("no edition named %s" % edition)
    legacy_bootstraps.order(version)
    archive, out = Path(archive).resolve(), Path(out)
    data = archive.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    exe = out / setup_name(edition, version)
    workspace = root.resolve() / "src" / "rust"
    built = rust_release.standard_build(
        workspace, "-p", "car-installer", "--bin", "car-setup-carrier",
        CAR_SETUP_ARCHIVE_PATH=str(archive), CAR_SETUP_ARCHIVE_NAME=archive.name,
        CAR_SETUP_ARCHIVE_LENGTH=str(len(data)), CAR_SETUP_ARCHIVE_SHA256=digest,
        CAR_SETUP_EDITION=WORDS[edition], CAR_SETUP_FILENAME=exe.name, CAR_SETUP_VERSION=version)
    image = (built / "car-setup-carrier.exe").read_bytes()
    try:
        pe = rust_release.WindowImage(image)
        product, manifest, icon = "Codex Auto Resume", root / NATIVE_MANIFEST, root / ICON
        if "CAR_PRODUCT_NAMES" in os.environ:
            import product_release
            names = product_release.selected()
            product = names["name"]
            manifest = product_release.manifest(manifest, names)
            icon = product_release.BIN / names["build_icon"]
        pe.check(exe.name, "%s setup (%s edition)" % (product, WORDS[edition]), version, manifest, icon)
        start, end = pe.resource(10, 101)
        if image[start:end] != data or archive.read_bytes() != data:
            raise ValueError("the embedded archive differs from %s" % archive)
        outside = image[:start] + image[end:]
        if digest.encode("ascii") not in outside or archive.name.encode("utf-8") not in outside:
            raise ValueError("missing the archive name or SHA-256")
        if rust_release.PROOF_REGISTRY in outside:
            raise ValueError("a proof-registry build")
        imports = rust_release.foreign_imports(image)
        if imports:
            raise ValueError("imports what a setup program may not: " + ", ".join(imports))
        beside = rust_release.searched_first(image)
        if beside:
            raise ValueError("Windows would look beside it, before its first line, for " + ", ".join(beside))
    except ValueError as exc:
        raise SystemExit("%s: %s" % (exe.name, exc)) from None
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out) as work:
        candidate = Path(work) / exe.name
        candidate.write_bytes(image)
        candidate.replace(exe)
    return exe


def carried_span(image: bytes) -> tuple:
    """Exactly one language-neutral RT_RCDATA, ordinal 101. Exclude alignment and any signature."""
    import rust_release
    try:
        return rust_release.WindowImage(image).resource(10, 101)
    except ValueError as exc:
        raise ValueError("not a setup program this can read: %s" % exc) from None


def carried(image: bytes) -> bytes:
    """The archive a setup program carries, read from its bytes (carried_span)."""
    start, end = carried_span(image)
    return image[start:end]


def check(dist: Path, edition: str, version: str, archive_name: str) -> list:
    """What is wrong with the edition's setup program in `dist`, as sentences; none when it carries the
    archive beside it byte for byte, its sidecar is its digest, and building it again gives the same file."""
    archive, exe = dist / archive_name, dist / setup_name(edition, version)
    for needed in (archive, exe, Path(str(exe) + ".sha256")):
        if not needed.is_file():
            return ["missing %s" % needed]
    found = []
    image = exe.read_bytes()
    try:
        if carried(image) != archive.read_bytes():
            found.append("%s does not carry %s byte for byte" % (exe.name, archive.name))
    except ValueError as exc:
        found.append("%s: %s" % (exe.name, exc))
    recorded = Path(str(exe) + ".sha256").read_bytes()
    if recorded != ("%s  %s\n" % (hashlib.sha256(image).hexdigest(), exe.name)).encode("utf-8"):
        found.append("the checksum beside %s is not its digest" % exe.name)
    with tempfile.TemporaryDirectory(prefix="setup-again-") as again:
        # A distinct resource path forces a new link even after a just-completed build.
        copy = Path(again) / archive.name
        copy.write_bytes(archive.read_bytes())
        if build(copy, Path(again), edition, version).read_bytes() != image:
            found.append("%s differs from a second build of the same archive" % exe.name)
    return found


def main(argv=None) -> int:
    import make_release
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--edition", choices=EDITIONS, default="standard")
    parser.add_argument("--dist", default=str(make_release.OUT),
                        help="where make_release.py wrote the archive (default: build/dist)")
    parser.add_argument("--check", action="store_true",
                        help="build again and compare, rather than build")
    args = parser.parse_args(argv)
    version = make_release.version()
    dist = Path(args.dist)
    archive_name = make_release.archive_name(args.edition, version)
    if args.check:
        found = check(dist, args.edition, version, archive_name)
        for line in found:
            print("  " + line)
        if found:
            return 1
        print("%s carries %s byte for byte and is reproducible" % (setup_name(args.edition, version), archive_name))
        return 0
    if not (dist / archive_name).is_file():
        raise SystemExit("missing %s - run scripts/build/make_release.py --rust --edition %s --output build/dist first"
                         % (dist / archive_name, args.edition))
    exe = build(dist / archive_name, dist, args.edition, version)
    print("%s  %s" % (make_release.write_sidecar(exe), exe))
    return 0


if __name__ == "__main__":
    sys.exit(main())
