# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The registry's files: the bundled baseline, the product version, and atomic writes.
"""
from __future__ import annotations

from pathlib import Path
import re

from antigravity_auto_resume import config
from antigravity_auto_resume.jsonfile import path_digest, write_json_atomic  # noqa: F401  (the registry's names)
from .. import compat  # this package


BUNDLED = Path(__file__).resolve().parent.parent / "data" / "codex_compat.json"
REFRESH_TIMEOUT_SECONDS = 150
# What `bootstrap.ps1 -Compatibility` answers with, beside its one `compatibility:` line.
REFRESH_EXIT = {"refreshed": 0, "unavailable": 12, "refused": 13}
REFRESH_ANSWERS = ("refreshed", "refused", "unavailable", "incomplete", "failed")
# This product's own version, and the release it belongs to: MAJOR.MINOR.PATCH in ASCII digits,
# then -alpha, -beta or nothing, then .2 to .999 after a word if it is a stage's later pre-release
# (product_version). It only cuts the release out of this installation's own plugin.json, so it is wider than the rule
# for a version offered from outside (domain/ids.PRODUCT_RELEASE; tests/test_rule_copies.py).
RELEASE_VERSION = re.compile(r"([0-9]{1,6}\.[0-9]{1,6}\.[0-9]{1,6})(?:-(?:alpha|beta)(?:\.(?:[2-9]|[1-9][0-9]{1,2}))?)?")


# ------------------------------------------------------------------------------ helpers
def _read_capped(path: Path, limit: int) -> bytes:
    """The file's bytes, refusing a link or anything over `limit` before reading it."""
    path = Path(path)
    try:
        if path.is_symlink() or not path.is_file():
            raise compat.DocumentError("unreadable")
        if path.stat().st_size > limit:
            raise compat.DocumentError("too_large")
        data = path.read_bytes()
    except OSError:
        raise compat.DocumentError("unreadable") from None
    if len(data) > limit:
        raise compat.DocumentError("too_large")
    return data


def _stamp(path: Path):
    try:
        status = Path(path).stat()
    except OSError:
        return None
    return (status.st_size, status.st_mtime_ns)


def _signature(path):
    stamp = _stamp(path)
    return list(stamp) if stamp else None


def product_version() -> str:
    """This product's version as the registry reads one: MAJOR.MINOR.PATCH, or "unknown".

    A planned pre-release (0.6.9-alpha, 0.6.11-beta, 0.6.11-beta.2) answers as its release: the
    registry's documents name releases, and a pre-release that read as "unknown" would skip their
    min_product guard. Only those two suffixes, numbered from .2 to .999 or not: anything else is
    not a version this product uses.
    The rule is the one every check of this product's version applies (tests/test_version_rule.py):
    ASCII digits, and nothing around the version - no space, no line break.
    """
    found = RELEASE_VERSION.fullmatch(config.version())
    return found.group(1) if found else "unknown"


# ------------------------------------------------------------------------------ bundled
def load_bundled(path: Path = BUNDLED, *, product=None, now=None):
    """(document or None, one of compat.BUNDLED_STATES).

    A missing file is `missing`, not a failure: the bundled data can only ever restrict or
    label, so without it every capability falls back to the local checks alone - which is
    what the product did before the registry existed.
    """
    if not Path(path).is_file():
        return None, "missing"
    try:
        document = compat.parse_document(_read_capped(path, compat.MAX_DOCUMENT_BYTES))
    except compat.DocumentError:
        return None, "rejected"
    standing = compat.document_standing(document, product=product or product_version(),
                                        now=now, role="bundled")
    return (document, "ok") if standing == "ok" else (None, "rejected")


def bundled_verified_versions() -> tuple:
    document, state = load_bundled()
    return compat.verified_versions(document) if state == "ok" else ()


# ------------------------------------------------------------------------------ the cache
