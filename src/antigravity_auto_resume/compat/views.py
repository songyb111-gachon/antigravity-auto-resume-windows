"""A live report on request, and the view a reader - the window, the panel - may see.
"""
from __future__ import annotations

import itertools
import os
from pathlib import Path
import time

from .. import config
from .. import compat
from .. import codex as codex_source
from . import files, probes, reported
from .files import (_read_capped, _signature, path_digest, product_version)
from .cache import (_sources_of, read_cache)
from .probes import (_candidate_paths, discover, engine_from_backend, engine_from_discovery)

SERVER_CHECK = "app_server_matched"


# ------------------------------------------------------------------------------ the report
def assemble(*, engine_checks, engine, other_checks, bundled, bundled_state, cache,
             product, now, acting=None) -> dict:
    checks = dict(other_checks)
    checks.update(engine_checks)
    capabilities = compat.evaluate(checks, version=engine.get("version"),
                                   sources=_sources_of(bundled, cache))
    in_force = cache.get("state") in compat.RESTRICTING_STATES
    data = {"bundled": bundled_state,
            "bundled_sequence": bundled["sequence"] if bundled else None,
            "cache": cache.get("state", "absent"), "cache_sequence": cache.get("sequence"),
            "cache_origin": cache.get("origin"), "fetched_at": cache.get("fetched_at"),
            "source": "cache" if in_force else "bundled" if bundled else "none",
            "expired": cache.get("state") == "expired"}
    engine = {key: engine.get(key) for key in ("found", "version", "signature", "path_digest",
                                               "candidates")}
    return compat.build_report(checked_at=now, product=product, engine=engine, data=data,
                               checks=checks, capabilities=capabilities, acting=acting)


def _watchers_server_check(paths, now) -> str:
    """#58's follow-up: what the watcher's own report last found of the app's server, for a live check, which asks the app
    nothing (a per-call reader starts no process for it) and so would say "not checked" over a server the watcher could
    not match. Not checked where the report cannot be used, or is too old to be relied on."""
    report, _status = read_report(paths, now=now)
    if report is None or now - report["checked_at"] > compat.REPORT_MAX_AGE:
        return compat.UNAVAILABLE
    return report["checks"][SERVER_CHECK]


def live_report(paths, codex_home, *, backend=None, discovery=None, explicit=None,
                source=None, now=None) -> dict:
    """A fresh evaluation for a reader with no watcher to ask. Never written anywhere:
    the report file has one writer, and it is the watcher."""
    now = time.time() if now is None else now
    product = product_version()
    if backend is None and discovery is None:
        backend, discovery = discover(codex_home, explicit)
    if backend is not None:
        engine_checks, engine = engine_from_backend(backend)
    else:
        engine_checks, engine = engine_from_discovery(discovery,
                                                      candidates=len(_candidate_paths(explicit)))
    if engine_checks.get(SERVER_CHECK, compat.UNAVAILABLE) == compat.UNAVAILABLE:
        engine_checks = dict(engine_checks, **{SERVER_CHECK: _watchers_server_check(paths, now)})
    if source is None:
        source = codex_source.LocalSource(codex_home)
    bundled, bundled_state = files.load_bundled(product=product, now=now)
    cache = read_cache(paths.compat_cache_file, bundled=bundled, product=product, now=now)
    return assemble(engine_checks=engine_checks, engine=engine,
                    other_checks={**probes.source_checks(source), **probes.api_checks()},
                    bundled=bundled, bundled_state=bundled_state, cache=cache,
                    product=product, now=now)


def live_view(*args, **kwargs) -> dict:
    view = compat.view_of(live_report(*args, **kwargs))
    view["live"] = True
    view["reported"] = reported_for(view)
    return view


def reported_for(view) -> dict:
    """What other people's filed reports add up to for the Codex version a view names, for a
    person to read beside that version (docs/ROADMAP.md, "Compatibility reports from others").

    Always every key, so each reply carries the same shape. The counts are for the exact version
    of a usable view that found an engine, and nothing else: a view that cannot be used vouches
    for no version, so it is `unavailable`, as it is with no engine found. Attached here, to what
    a reader is shown, and never to the watcher's report, which decides nothing about it either:
    the watcher never computes Reported. Nor is it in `compat.mcp_view`, the summary a model
    reads, which stays codes only."""
    engine = view.get("engine") if isinstance(view.get("engine"), dict) else {}
    if view.get("status") != "ok" or not engine.get("found"):
        answer = reported.lookup(None)
    else:
        answer = reported.lookup(engine.get("version"))
    return dict(answer, state=str(answer["state"]))


def read_report(paths, *, now=None):
    """(report or None, status). Validated on read: byte cap, hardened parse, key allowlist,
    closed vocabulary - a report that fails any of it is `invalid`, not rendered."""
    path = Path(paths.compat_report_file)
    if not path.exists():
        return None, "absent"
    try:
        value = compat.decode(_read_capped(path, compat.MAX_REPORT_BYTES), compat.MAX_REPORT_BYTES)
    except compat.DocumentError:
        return None, "invalid"
    report = compat.validate_report(value, now=time.time() if now is None else now)
    return (report, "ok") if report is not None else (None, "invalid")


def _binding_holds(report, explicit=None) -> bool:
    engine = report["engine"]
    if engine["found"]:
        if not engine["path_digest"] or engine["signature"] is None:
            return False
        # v0.6.21 (#58): the engine the watcher drives can be the app's, outside bin and signed by OpenAI; the app
        # is asked only where no candidate in bin is the report's. v0.6.26 final (live acceptance R2b): and before the
        # app, the engines of its package on disk, so the report on the app's engine stays bound while that very file
        # is there, whether or not the app runs now - with the app closed every capability read UNKNOWN.
        for candidate in itertools.chain(_candidate_paths(explicit), probes._package_engines(),
                                         probes._served_engines()):
            if path_digest(candidate) == engine["path_digest"]:
                return _signature(candidate) == engine["signature"]
        return False
    # Nothing was found when the report was made; if something is there now, the report
    # no longer describes this machine.
    return len(_candidate_paths(explicit)) == (engine.get("candidates") or 0)


def read_view(paths, *, now=None, explicit=None) -> dict:
    """The report as every front end shows it: validated, still bound to the engine on disk,
    and fresh - or UNKNOWN for every capability, with the reason it could not be used."""
    now = time.time() if now is None else now
    report, status = read_report(paths, now=now)
    if report is None:
        view = compat.unusable_view(status)
    elif now - report["checked_at"] > compat.REPORT_MAX_AGE:
        view = compat.unusable_view("stale", data=report["data"], checked_at=report["checked_at"],
                                    engine=report["engine"])
    elif not _binding_holds(report, explicit):
        view = compat.unusable_view("engine_changed", data=report["data"],
                                    checked_at=report["checked_at"], engine=report["engine"])
    else:
        view = compat.view_of(report)
    view["live"] = False
    view["reported"] = reported_for(view)
    return view


def reader_view(paths, *, now=None, settings=None) -> dict:
    """`read_view` with the engine a reader should bind against: the one the settings name,
    or the environment, or discovery."""
    explicit = None
    try:
        explicit = (settings or {}).get("codex_exe") or os.environ.get(config.ENV_CODEX_EXE) or None
    except AttributeError:
        explicit = None
    return read_view(paths, now=now, explicit=explicit)


# ------------------------------------------------------------------------------ the watcher


def desktop_view(paths, home: Path | None, *, private: bool = True, relay_state=None) -> dict:
    """Facts about this Desktop setup, without a registry verdict or an executable start.

    `relay_state` is a (state, identity) the caller already read - the CLI's through its App, so the
    relay is read once and the same way as the watcher reads it; None reads it here."""
    from ..antigravity import quota, relay

    state, identity = relay.relay_status(home=paths.home) if relay_state is None else relay_state
    version = probes.desktop_version()
    view = {"home_found": home is not None and home.is_dir(),
            "relay": state, "relay_reachable": state == "on",
            "app": "Antigravity" if version is not None else None,
            "version": version, "agy_found": quota.agy_path() is not None}
    if private:
        view.update(home=str(home) if home is not None else None,
                    identity=list(identity) if identity is not None else None)
    return view
