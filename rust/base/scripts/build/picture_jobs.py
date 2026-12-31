"""Build the file-only picture programs. Reading their inputs never runs Cargo."""
from __future__ import annotations

from functools import lru_cache
import hashlib
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
RUST = "src/rust"
ADVANCED = "src/advanced/rust"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def sources(program: str, root: Path = ROOT) -> list[str]:
    """One list per program, shared parts included once. No target, test or unrelated example trees."""
    names = {"scripts/build/picture_jobs.py", "scripts/build/rust_release.py"}

    def collect(name):
        path = root / "scripts" / "build" / (name + ".inputs")
        names.add(path.relative_to(root).as_posix())
        for line in path.read_text(encoding="utf-8").splitlines():
            item = line.partition("#")[0].strip()
            if not item:
                continue
            if item.startswith("@"):
                collect(item[1:])
            elif item.startswith("crate "):
                crate = root / item[6:]
                names.add(item[6:] + "/Cargo.toml")
                for file in (*crate.glob("*.rs"), *(crate / "src").rglob("*.rs")):
                    if file.stem != "tests" and "tests" not in file.relative_to(crate).parts:
                        names.add(file.relative_to(root).as_posix())
            elif "*" in item:
                files = list(root.glob(item))
                if not files:
                    raise FileNotFoundError(item)
                names.update(file.relative_to(root).as_posix() for file in files)
            else:
                names.add(item)

    collect(program)
    return sorted(names)


@lru_cache(maxsize=2048)
def _file_digest(reader, path: Path, modified: int, size: int) -> str:
    """A run often checks the same painter for dozens of plans and languages."""
    return reader(path)


def digest(program: str, root: Path = ROOT) -> str:
    import make_screenshots as shots
    value = hashlib.sha256()
    for name in sources(program, root):
        path = root / name
        stat = path.stat()
        content = _file_digest(shots.input_digest, path, stat.st_mtime_ns, stat.st_size)
        value.update(("%s\0%s\0" % (name, content)).encode("utf-8"))
    return value.hexdigest()


def _metaseed(workspace: Path, env: dict) -> None:
    """The advanced workspace reaches outside its root. Use tools/rustflags.sh's metadata wrapper."""
    source = workspace / "tools/metaseed.rs"
    seed = Path(env["CARGO_TARGET_DIR"]) / "car-metaseed/metaseed.exe"
    if not seed.is_file() or source.stat().st_mtime_ns > seed.stat().st_mtime_ns:
        seed.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["rustc", "--edition", "2024", "-O", "-C", "link-arg=/DEBUG:NONE",
                        "-o", str(seed), "tools/metaseed.rs"], cwd=workspace, env=env,
                       stdin=subprocess.DEVNULL, check=True, creationflags=NO_WINDOW)
    env.update(RUSTC_WRAPPER=str(seed), CAR_METASEED_ROOT=str(workspace.parent.parent))


CARGO = "cargo"


def build(crate: str, example: str, *options: str, root: Path = ROOT, advanced=False, binary=False) -> Path:
    """Build one program. A failed build must never leave an older executable in use."""
    import rust_release
    workspace = (root / (ADVANCED if advanced else RUST)).resolve()
    env = rust_release.release_environment(workspace, (root / "src").resolve())
    if advanced:
        env["CARGO_TARGET_DIR"] = str((root / RUST / "target").resolve())
        _metaseed(workspace, env)
    target = "--bin" if binary else "--example"
    command = [CARGO, "build", "--release", "--locked", "-p", crate, target, example, *options]
    done = subprocess.run(command, cwd=workspace, env=env, stdin=subprocess.DEVNULL, capture_output=True,
                          creationflags=NO_WINDOW)
    release = Path(env["CARGO_TARGET_DIR"]) / "release"
    exe = (release if binary else release / "examples") / (example + ".exe")
    if done.returncode or not exe.is_file():
        raw = done.stdout + done.stderr
        try:
            message = raw.decode("utf-8")
        except UnicodeDecodeError:
            message = raw.decode("mbcs" if os.name == "nt" else "latin-1", errors="replace")
        raise RuntimeError("the window did not compile (%s):\n%s" % (example, message))
    return exe
