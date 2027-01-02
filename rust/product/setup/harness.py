"""Link scratch probes to the very libraries used in the product tests."""
import json
import os
from pathlib import Path
import subprocess

import stage


def probe(work, name, *crates):
    assert work.resolve().is_relative_to(stage.RUST / "target/scratch")
    package = "aar-bin" if name == "model" else "aar-setup"
    result = subprocess.check_output(
        ["cargo", "test", "--locked", "--offline", "-j", "5", "-p", package, "--lib",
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
                    libs[row["target"]["name"]] = Path(path)
        if row["reason"] == "build-script-executed":
            for path in row["linked_paths"]:
                if path.startswith("native="):
                    native.extend(["-L", path])
    exe = work / (name + ".exe")
    for path in sorted(paths):
        args.extend(["-L", f"dependency={path}"])
    for key in crates:
        args.extend(["--extern", f"{key}={libs[key]}"])
    # Cargo may give every library its own directory. Keep the compiler
    # search path off the Windows command line in that layout.
    response = work / f"{name}.args"
    response.write_text("\n".join(args), encoding="utf8")
    result = subprocess.run(
        ["rustc", "--edition=2024", *os.environ["RUSTFLAGS"].split(), *native, "@" + str(response),
         stage.PRODUCT / f"setup/tests/{name}.rs", "-o", exe], cwd=stage.RUST,
        capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW, timeout=120)
    if result.returncode:
        raise AssertionError(result.stderr.decode(errors="replace"))
    return exe
