"""Third-party notices for the native Windows distribution. Never search a user's profile."""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import tomllib

RUST = Path(__file__).resolve().parents[1]
SCRATCH = RUST / "target/scratch"
ENTRY = "payload/app/THIRD-PARTY-NOTICES.txt"
PLATFORM = "x86_64-pc-windows-msvc"
WORKSPACES = {
    "Cargo.toml": ("aar-bin", "aar-host", "antigravity-plugin"),
    "base/src/rust/Cargo.toml": ("car-installer",),
}
CHOICES = {
    "MIT": "MIT", "MIT OR Apache-2.0": "MIT", "Apache-2.0 OR MIT": "MIT",
    "Unlicense OR MIT": "MIT", "Zlib": "Zlib",
}


def cargo(command, *args):
    return subprocess.check_output(
        ["cargo", command, "--locked", "--offline", *args], cwd=RUST,
        creationflags=subprocess.CREATE_NO_WINDOW, stderr=subprocess.PIPE)


def packages():
    result = {}
    for manifest, roots in WORKSPACES.items():
        args = ("--manifest-path", manifest)
        graph = json.loads(cargo("metadata", *args, "--format-version", "1", "--filter-platform", PLATFORM))
        # Metadata unifies features across the entire workspace. Restrict it
        # to the selected targets' normal edges with Cargo's feature resolver.
        selected = [arg for root in roots for arg in ("-p", root)]
        lines = cargo("tree", *args, *selected, "--edges", "normal,no-proc-macro",
                      "--prefix", "none", "--format", "{p}").decode("utf8").splitlines()
        linked = {tuple(row.split()[:2]) for row in lines if row.strip()}
        if not set(roots) <= {name for name, _ in linked}:
            raise ValueError("missing release root")
        for row in graph["packages"]:
            name, version = row["name"], row["version"]
            key = name, "v" + version
            if key not in linked:
                continue
            linked.remove(key)
            if row["source"] is None:
                if not Path(row["manifest_path"]).is_relative_to(RUST):
                    raise ValueError("unexpected path dependency " + name)
                continue
            if row["source"] != "registry+https://github.com/rust-lang/crates.io-index":
                raise ValueError("unexpected registry for " + name)
            # Older Cargo manifests use a slash for OR.
            expression = (row["license"] or "").replace("/", " OR ")
            if expression not in CHOICES:
                raise ValueError("unreviewed license for " + name)
            if result.setdefault((name, version), expression) != expression:
                raise ValueError("conflicting licenses for " + name)
        if linked:
            raise ValueError(f"missing metadata for {sorted(linked)}")
    return result


def read(directory, filenames):
    sums = json.loads((directory / ".cargo-checksum.json").read_bytes())["files"]
    matches = [name for name in sums if name.lower() in filenames]
    if len(matches) != 1:
        raise ValueError("missing or ambiguous license for " + directory.name)
    [name] = matches
    data = (directory / name).read_bytes()
    if not data.strip() or hashlib.sha256(data).hexdigest() != sums[name]:
        raise ValueError("damaged license for " + directory.name)
    return data.decode("utf-8-sig").replace("\r\n", "\n").strip()


def render(crates, vendor):
    groups = {}

    def add(label, body):
        groups.setdefault(body, []).append(label)

    for (name, version), expression in sorted(crates.items()):
        choice = CHOICES[expression]
        files = {"license-mit"} if choice == "MIT" else {"license"}
        if expression == "MIT":
            files.update(("license", "license.md"))
        body = read(vendor / f"{name}-{version}", files)
        expected = "permission is hereby granted" if choice == "MIT" else "permission is granted to anyone"
        if expected not in " ".join(body.lower().split()):
            raise ValueError("unexpected license for " + name)
        add(f"{name} {version} | {expression} | {choice}", body)

    # The standard library uses the Rust project's MIT grant. Reuse its
    # text from the locked copy with that attribution, without reading rustup.
    [rust_grant] = [text for text in groups if text.startswith("Copyright (c) 2014 The Rust Project Developers\n")]
    channel = tomllib.loads((RUST / "rust-toolchain.toml").read_text("utf8"))["toolchain"]["channel"]
    add(f"Rust standard library {channel} | MIT OR Apache-2.0 | MIT", rust_grant)
    # unicode-ident supplies the license text only. It runs at compile time.
    [unicode] = vendor.glob("unicode-ident-*")
    add("Unicode 16.0.0 character and bidirectional tables | Unicode-3.0 | Unicode-3.0",
        read(unicode, {"license-unicode"}))
    lines = ["Third-party notices", "Component and version | SPDX | Selected license", "",
             "SQLite bundled by libsqlite3-sys is in the public domain."]
    for text, labels in groups.items():
        lines.extend(["", "=" * 72, *labels, "", text])
    return ("\n".join(lines) + "\n").replace("\n", "\r\n").encode("utf8")


def generate():
    crates = packages()
    # Cargo alone reads the offline registry. Inspect only its temporary,
    # checksummed export under the build folder.
    SCRATCH.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=SCRATCH) as temp:
        vendor = Path(temp) / "vendor"
        cargo("vendor", "--versioned-dirs", "--sync", "base/src/rust/Cargo.toml", str(vendor))
        return render(crates, vendor)
