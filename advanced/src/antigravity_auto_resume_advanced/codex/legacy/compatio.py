# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Codex Compatibility Registry: its files, its local checks, the views a reader may see, and the evaluator.

v0.6.26's `compatio` front for the advanced edition, which still arms its Codex capabilities by the registry
(arming.py, engine/goal.py). Nothing runs the watcher's evaluator or the cache's import any more: the standard
edition's watcher reads Antigravity and its bridge takes no registry document. So nothing writes
`compatibility.json` or `compat-cache.json` now, `reader_view` answers what a reader of a missing or stale report
gets - UNKNOWN for every capability - and `live_view` checks the Codex on this machine, as it always did. The
evaluator and the import stay, with their tests, for the day the advanced edition drives Codex again. Every name
below reads as `compatio.X` did.
"""
from __future__ import annotations

from .compat.files import (BUNDLED, REFRESH_ANSWERS, REFRESH_EXIT, REFRESH_TIMEOUT_SECONDS,
                           _read_capped, _signature, _stamp, bundled_verified_versions,
                           load_bundled, path_digest, product_version, write_json_atomic)  # noqa: F401
from .compat.cache import (_cache_empty, _coerce, _columns, _newest, _sources_of, data_in_force,
                           engine_word, import_document, judge_cache, read_cache)  # noqa: F401
from .compat.probes import (_candidate_paths, _engine_part, api_checks, discover,
                            engine_from_backend, engine_from_discovery, source_checks)  # noqa: F401
from .compat.views import (_binding_holds, assemble, live_report, live_view, read_report,
                           read_view, reader_view)  # noqa: F401
from .compat.evaluator import (Evaluator, run_refresh)  # noqa: F401
