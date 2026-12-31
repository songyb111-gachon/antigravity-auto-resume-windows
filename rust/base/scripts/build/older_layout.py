"""Resolve repository paths on either side of the source and build moves."""

import subprocess


# Specific paths precede the directory prefixes that contain them.
PAIRS = (
    ("advanced/compat", "advanced/compat"),
    ("build/setup", "src/setup/window"),
    ("build/install", "src/setup/python"),
    ("build/rust_install", "src/setup/rust"),
    ("build", "scripts/build"),
    ("rust/GROUNDWORK.md", "docs/rust/GROUNDWORK.md"),
    ("rust/LEDGER-DIFFS-REVIEW.md", "docs/rust/LEDGER-DIFFS-REVIEW.md"),
    ("rust/MQR-RUNBOOK.md", "docs/rust/MQR-RUNBOOK.md"),
    ("rust/PYWORD-AUDIT.md", "docs/rust/PYWORD-AUDIT.md"),
    ("rust/RELEASE-TESTS.md", "docs/rust/RELEASE-TESTS.md"),
    ("advanced", "src/advanced"),
    ("gui", "src/gui"),
    ("rust", "src/rust"),
)
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def _translate(name, pairs):
    for source, destination in pairs:
        if name == source or name.startswith(source + "/"):
            return destination + name[len(source):]
    return name


def old_path(name):
    """Return the original spelling of a repository path."""
    return _translate(name, ((new, old) for old, new in PAIRS))


def new_path(name):
    """Return the current spelling of a repository path."""
    return _translate(name, PAIRS)


def revision_path(root, revision, path, *, missing_ok=False):
    """Find the file or tree in a Git revision. With missing_ok, leave a missing path to the caller."""
    original = old_path(path)
    candidates = dict.fromkeys((path, original, new_path(original)))
    found = [name for name in candidates if subprocess.run(
        ["git", "-C", str(root), "cat-file", "-e", revision + ":" + name],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        creationflags=NO_WINDOW, timeout=60).returncode == 0]
    if len(found) == 1:
        return found[0]
    if not found and missing_ok:
        return path
    raise ValueError(f"{revision}:{path}: expected one source location, found {found}")
