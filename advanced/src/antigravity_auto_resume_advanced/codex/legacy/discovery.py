# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Where Codex keeps its home and its official `codex.exe`, and which build to drive.

v0.6.26's `discovery.codex_home` and `discovery.discover_codex_exe`, for the advanced edition: the standard edition reads
Antigravity and finds no Codex. `ENV_CODEX_EXE` is the standard edition's agy variable, as step 2 of the runtime
switch left it (config.ENV_AGY_EXE), so no Codex variable is read for a build to drive.
"""
from __future__ import annotations

import os
from pathlib import Path
import re

from antigravity_auto_resume.config import ENV_AGY_EXE, ConfigError

ENV_CODEX_EXE = ENV_AGY_EXE


def codex_home() -> Path:
    value = os.environ.get("CODEX_HOME")
    if value:
        return Path(value).expanduser().resolve()
    profile = os.environ.get("USERPROFILE") or str(Path.home())
    return (Path(profile) / ".codex").resolve()


def codex_bin_dir() -> Path:
    local = os.environ.get("LOCALAPPDATA")
    if not local:
        raise ConfigError("LOCALAPPDATA is not set; cannot locate the official Codex binary")
    return Path(local) / "OpenAI" / "Codex" / "bin"


def candidate_codex_exes() -> list[Path]:
    bin_dir = codex_bin_dir()
    if not bin_dir.is_dir():
        return []
    found = []
    for child in sorted(bin_dir.iterdir()):
        if child.is_dir() and not child.is_symlink() and re.fullmatch(r"[0-9a-f]+", child.name):
            exe = child / "codex.exe"
            if exe.is_file() and not exe.is_symlink():
                found.append(exe.resolve())
    return found


def _served(usable: list, running) -> Path | None:
    """Of the builds in `usable`, the one the ChatGPT app main runs as its Codex server, when that
    is exactly one of them; None when it is none or several, or `running` cannot answer."""
    if running is None:
        return None
    try:
        served = {os.path.normcase(str(path)) for path in running()}
    except Exception:
        return None
    chosen = [path for path in usable if os.path.normcase(str(path)) in served]
    return chosen[0] if len(chosen) == 1 else None


def _passing(candidates, compatible):
    """The candidates that pass ``compatible``, and the reason codes of those that do not."""
    usable, failed = [], set()
    for candidate in candidates:
        try:
            compatible(candidate)
        except Exception as exc:
            # Only a reason code is kept - `AdapterError` carries nothing else - and anything
            # that is not shaped like one is not repeated.
            reason = str(exc)
            failed.add(reason if re.fullmatch(r"[a-z_]{1,48}", reason) else "check_failed")
            continue
        usable.append(candidate)
    return usable, failed


def discover_codex_exe(explicit: str | os.PathLike | None, compatible, running=None, ask_app=False,
                       ask_app_if_none=False) -> Path:
    """Return exactly one official codex.exe that passes ``compatible(path)``.

    ``compatible`` must raise on an unsupported binary. Ambiguity fails closed.

    v0.6.13: an update can leave the old build beside the new one, both passing. Where several
    pass and ``running`` is given - a callable returning the image paths the ChatGPT app main runs
    as its codex.exe children (codex/pairing.py, app_engines) - the one of them the app runs is
    driven, if exactly one is; anything else, the question failing included, is the refusal it
    always was. A path that is named (the argument or the environment) is never second-guessed:
    `running` is not asked.

    v0.6.21 (#58): the app can run its engine from its own package, signed by OpenAI, rather than
    from bin. Where ``ask_app`` says the app was seen serving from another engine (runtime/app.py,
    engine_moved), or where no build in bin passes and ``ask_app_if_none`` is given - by the watcher,
    never by a per-call reader, which starts no process where bin is empty, as it never has -
    ``running`` is asked once more for the engines the app runs - only official ones (pairing.official_engine), never a search of the disk - and those
    not in bin are candidates too, each checked as every candidate is. Where a build in bin passes
    and nothing was seen, nothing more is asked.
    """
    chosen = explicit or os.environ.get(ENV_CODEX_EXE)
    if chosen:
        path = Path(chosen).expanduser().resolve()
        if not path.is_file():
            raise ConfigError("Configured codex.exe does not exist")
        compatible(path)
        return path
    candidates = candidate_codex_exes()
    usable, failed = _passing(candidates, compatible)
    if running is not None and (ask_app or (ask_app_if_none and not usable)):
        try:
            served = [str(path) for path in running()]
        except Exception:
            served = []
        known = {os.path.normcase(str(path)) for path in candidates}
        extra = [Path(path) for path in served if os.path.normcase(path) not in known]
        more, why = _passing(extra, compatible)
        candidates, usable, failed = candidates + extra, usable + more, failed | why
        running = lambda: served  # noqa: E731 - the one answer, not a second process list
    if not candidates:
        raise ConfigError("No official Codex desktop engine found under %LOCALAPPDATA%\\OpenAI\\Codex\\bin, "
                          "and the ChatGPT app runs none signed by OpenAI")
    if len(usable) > 1:
        served = _served(usable, running)
        if served is not None:
            return served
        raise ConfigError("%d official codex.exe builds pass the engine checks, so which one "
                          "to drive is ambiguous; pass --codex-exe explicitly" % len(usable))
    if not usable:
        # The check that failed, not a version pin: no version has been required to match
        # since v0.2.0, and the registry that replaced the pin never requires one either.
        raise ConfigError("No official codex.exe passed the engine checks (%s); the official "
                          "location or OpenAI's signature, `codex --version` and `codex queue` offering "
                          "--thread and --message are required" % ", ".join(sorted(failed)))
    return usable[0]
