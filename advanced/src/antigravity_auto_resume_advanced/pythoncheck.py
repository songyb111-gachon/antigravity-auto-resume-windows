# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Run by a Python not yet in use, as the last check before it is (control/pythons.py, python_choice): can it import every
module of this edition?

Started as a script, `python.exe -I -B -X disable-remote-debug pythoncheck.py <folder>...`, so it needs nothing of the
product to start and leaves no bytecode behind. As build/runtime_check.py does for the bundled runtime, it imports every
module under the folders it is given, and an audit hook holds the imports to doing nothing: a module that starts a program,
writes to the registry or opens a connection merely by being imported fails the check. Exit 0 only where all of them did
import; the names of those that did not go to stdout. Out without the interpreter's shutdown, so no exit handler runs.
"""
from __future__ import annotations

import importlib
import os
from pathlib import Path
import sys

# Modules used by the offered capabilities and their entry points. Unported
# source remains in the repository for adapter tests and is never imported here.
ADVANCED_PACKAGE = "antigravity_auto_resume_advanced"
ADVANCED_MODULES = (
    "arming",
    "control",
    "control.asked",
    "control.courier",
    "control.codexstart",
    "control.conversations",
    "control.earlycheck",
    "control.follow",
    "control.fleet",
    "control.powertasks",
    "control.prompts",
    "control.pythons",
    "control.resets",
    "control.remote",
    "control.sendnow",
    "courier",
    "courier.__main__",
    "courier.address",
    "courier.api",
    "courier.page",
    "courier.resident",
    "courier.telegram",
    "courier.channels",
    "courier.http",
    "courier.keep",
    "courier.launch",
    "courier.outbox",
    "courier.pythonorg",
    "credentials",
    "engine",
    "engine.capacity",
    "engine.cli_sessions",
    "engine.cli_process",
    "engine.cli_backend",
    "engine.earlyreset",
    "engine.fleet",
    "engine.hookclaims",
    "engine.limits",
    "engine.messages",
    "engine.meter",
    "engine.models",
    "engine.analytics",
    "engine.tokens",
    "control.analytics",
    "control.models",
    "engine.pause",
    "engine.poolresets",
    "engine.poolswitch",
    "engine.push",
    "engine.remote",
    "engine.powertasks",
    "engine.queued",
    "engine.resetsend",
    "engine.wake",
    "engine.supervise",
    "engine.updatecheck",
    "engine.windowcount",
    "engine.wrapwords",
    "hook",
    "hook.format",
    "hook.handler",
    "images",
    "ledger",
    "measured",
    "ownreport",
    "ownreport.evidence",
    "ownreport.reading",
    "pairs",
    "plug",
    "policy",
    "pythoncheck",
    "registry",
    "report",
    "report.document",
    "report.flow",
    "report.github",
    "runtime",
    "standards",
    "state",
    "state.account",
    "state.analytics",
    "state.arming",
    "state.chat",
    "state.choices",
    "state.continuations",
    "state.journal",
    "state.meter",
    "state.opens",
    "state.poolswitch",
    "state.prompts",
    "state.records",
    "state.resets",
    "state.restarts",
    "state.runs",
    "state.schema",
    "state.session",
    "state.spend",
    "state.steers",
    "statement",
    "surfaces",
    "vocabulary",
    "watchlog",
    "win",
    "win.job",
    "win.stopflag",
    "win.waketimer",
)

FORBIDDEN = frozenset(("subprocess.Popen", "os.system", "os.exec", "os.spawn", "os.posix_spawn", "os.startfile",
                       "os.startfile/2", "socket.connect", "winreg.CreateKey", "winreg.DeleteKey", "winreg.DeleteValue",
                       "winreg.SetValue", "winreg.SaveKey"))


def no_effects(event, _arguments):
    if event == 'import' and _arguments[0].startswith(ADVANCED_PACKAGE + '.codex'):
        raise RuntimeError('legacy adapter import')
    if event in FORBIDDEN:
        raise RuntimeError("importing a module tried %s" % event)


def module_names(folder: Path) -> list:
    names = []
    if (folder / ADVANCED_PACKAGE).is_dir():
        names.extend([ADVANCED_PACKAGE] + [ADVANCED_PACKAGE + "." + name for name in ADVANCED_MODULES])
    for path in sorted(folder.rglob("*.py")):
        parts = list(path.relative_to(folder).with_suffix("").parts)
        if parts[0] == ADVANCED_PACKAGE:
            continue
        if parts[-1] == "__init__":
            parts.pop()
        if parts:
            names.append(".".join(parts))
    return names


def failures(names) -> list:
    found = []
    for name in names:
        try:
            importlib.import_module(name)
        except BaseException as exc:                # a SystemExit at import is as much a failure as an ImportError
            found.append("%s: %s" % (name, type(exc).__name__))
    if any(name.startswith(ADVANCED_PACKAGE + ".codex") for name in sys.modules):
        found.append("legacy adapter import")
    return found


def main(argv) -> None:
    folders = [Path(each) for each in argv[1:]]
    sys.addaudithook(no_effects)
    sys.path[:0] = [str(folder) for folder in folders]
    names = [name for folder in folders for name in module_names(folder)]
    found = failures(names) if names else ["nothing to import"]
    for line in found:
        print(line)
    sys.stdout.flush()
    os._exit(1 if found else 0)


if __name__ == "__main__":
    main(sys.argv)
