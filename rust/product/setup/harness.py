"""Link scratch probes to the very libraries used in the product tests."""
import itertools
import json
import os
from pathlib import Path
import subprocess

import stage


def probe(work, name, *crates):
    assert work.resolve().is_relative_to(stage.RUST / "target/scratch")
    package = "aar-bin" if name in ("model", "answers") else "aar-setup"
    result = subprocess.check_output(
        ["cargo", "test", "--locked", "--offline", "-j", "3", "-p", package, "--lib",
         "--no-run", "--message-format=json"], cwd=stage.RUST, timeout=900,
        creationflags=subprocess.CREATE_NO_WINDOW)
    libs = {}
    args = []
    paths = set()
    native = []
    for row in map(json.loads, result.splitlines()):
        if row["reason"] == "compiler-artifact":
            for path in row["filenames"]:
                if path.endswith((".rlib", ".dll")):
                    paths.add(Path(path).parent)
                    libs.setdefault(row["target"]["name"], []).append(path)
        if row["reason"] == "build-script-executed":
            for path in row["linked_paths"]:
                if path.startswith("native="):
                    native.extend(["-L", path])
    exe = work / (name + ".exe")
    for path in sorted(paths):
        args.extend(["-L", f"dependency={path}"])
    # A build script may need a library with other features than the product does. Cargo then names both, in no promised
    # order, and only one of them is the library the others were built with: take the set that fits together.
    errors = []
    for chosen in itertools.product(*(libs[key] for key in crates)):
        outside = [part for key, path in zip(crates, chosen) for part in ("--extern", f"{key}={path}")]
        # Cargo may give every library its own directory. Keep the compiler
        # search path off the Windows command line in that layout.
        response = work / f"{name}.args"
        response.write_text("\n".join(args + outside), encoding="utf8")
        result = subprocess.run(
            ["rustc", "--edition=2024", *os.environ["RUSTFLAGS"].split(), *native, "@" + str(response),
             stage.PRODUCT / f"setup/tests/{name}.rs", "-o", exe], cwd=stage.RUST,
            capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW, timeout=120)
        if not result.returncode:
            return exe
        errors.append(result.stderr.decode(errors="replace"))
    raise AssertionError("\n".join(errors))
