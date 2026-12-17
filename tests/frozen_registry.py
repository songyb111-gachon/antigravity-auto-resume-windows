"""The registry data that tests of behaviour, and the documentation's pictures, run against.

Since the runtime switch the Codex Compatibility Registry is the advanced edition's alone (its
codex/legacy/compat/, with the live documents in codex/legacy/data/): `frozen()` freezes that one where the
advanced package can be imported, and freezes nothing in a standard run, which has no registry to read.
What follows is v0.6.26's account, with its paths as they were.

`src/antigravity_auto_resume/data/codex_compat.json` on main is live data: it changes whenever
compatibility data is published, between releases, and a refresh serves it to installations as
soon as it is merged. What the product does with a given document must not move with it - a
publication that verified one more Codex version would otherwise turn the suite red and mark every
picture stale. So those tests and `build/make_screenshots.py` read `fixtures/codex_compat_frozen.json`
instead: v0.6.6's bundled document, byte for byte. The live file is held to its own rules by
`tests/test_compat.py:BundledBaselineTests`, which still reads it.

The same goes for what others report (v0.6.10): `data/reported.json` changes whenever a report is
filed, so the same readers get `fixtures/reported_frozen.json` - sample counts for the Codex version
the pictures describe, so the Diagnostics card is photographed with its Reported row filled in. The
live file is held to the filed reports by `tests/test_reported_data.py`, which still reads it.

What the standard edition shows of other people's reports (compat/reported.py, `data/reported.json`, keyed by the
Desktop's own version) is held the same way, by `fixtures/reported_frozen_desktop.json`: sample counts for the
Desktop version the pictures describe.

The Antigravity Desktop compatibility data (compat/desktopdata.py, the maintainer's word of 2026-12-14) is live data
in the same way, in both editions: `src/antigravity_auto_resume/data/antigravity_compat.json` moves whenever data is
published. So the same readers get `fixtures/antigravity_compat_frozen.json`, its first publication, byte for byte;
the live file is held to its own rules by `tests/test_desktop_compat.py:BundledDataTests`, which still reads it.
"""
from __future__ import annotations

from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch

FROZEN = Path(__file__).resolve().parent / "fixtures" / "codex_compat_frozen.json"
DESKTOP = Path(__file__).resolve().parent / "fixtures" / "antigravity_compat_frozen.json"
REPORTED = Path(__file__).resolve().parent / "fixtures" / "reported_frozen.json"
# The same for the standard edition's own counts (compat/reported.py, bare Desktop versions): the sample for the
# Desktop the pictures describe.
REPORTED_DESKTOP = Path(__file__).resolve().parent / "fixtures" / "reported_frozen_desktop.json"


@contextmanager
def frozen():
    """Every read of the bundled document gets the frozen one, including the adapter's cached
    list of verified versions, which is read again on the way in and put back on the way out -
    and every read of the bundled Desktop compatibility data, in either edition, the frozen Desktop data."""
    from antigravity_auto_resume.compat import desktopdata, reported

    # What others report of a Desktop version is the standard edition's own file, held still the same way.
    with patch.object(desktopdata, "BUNDLED_DESKTOP_DATA", DESKTOP), patch.object(reported, "BUNDLED", REPORTED_DESKTOP):
        with _frozen_registry() as frozen_document:
            yield frozen_document


@contextmanager
def _frozen_registry():
    try:
        from antigravity_auto_resume_advanced.codex.legacy import compatio
        # The cache is `codex/transport.py`'s; `windows` is the front, and setting a
        # name on a front reaches nothing.
        from antigravity_auto_resume_advanced.codex.legacy import transport
        # Two places look `load_bundled` up since v0.6.10-alpha: compat/files.py, through which
        # every part of the registry calls it, and the compatio front, through which the pictures
        # and the tests read it. Both are replaced, or half the product reads the live data.
        from antigravity_auto_resume_advanced.codex.legacy.compat import files, reported
    except ImportError:              # a standard run: no registry, nothing to freeze
        yield FROZEN
        return
    real = compatio.load_bundled

    def load_bundled(path=None, **options):
        return real(FROZEN if path is None or Path(path) == compatio.BUNDLED else path, **options)

    cached = transport._VERIFIED
    transport._VERIFIED = None
    try:
        # Reported's counts are read through `reported.BUNDLED` by their one reader, and nowhere else.
        with patch.object(compatio, "load_bundled", load_bundled), \
                patch.object(files, "load_bundled", load_bundled), \
                patch.object(reported, "BUNDLED", REPORTED):
            yield FROZEN
    finally:
        transport._VERIFIED = cached


_held = []


def hold():
    """For a module's setUpModule: the frozen document until `release()`."""
    manager = frozen()
    manager.__enter__()
    _held.append(manager)


def release():
    while _held:
        _held.pop().__exit__(None, None, None)
