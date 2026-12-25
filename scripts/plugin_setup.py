"""Setup and control for Antigravity Auto Resume.

This is a front end, not a second engine. It picks a runtime home that survives
plugin updates, then calls the ordinary command-line interface. Detection,
scheduling, duplicate protection and submission all stay in the existing core.
"""
from __future__ import annotations

import argparse
import contextlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

PLUGIN_ROOT = Path(__file__).resolve().parents[1]
PLUGIN_NAME = "antigravity-auto-resume"
LAUNCHER_NAME = "watcher-launcher.py"
RUNTIME_CONFIG = "runtime.json"
ICON_NAME = "antigravity-auto-resume.ico"
ENV_RUNTIME_HOME = "ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME"
# What the installer tells setup about the call it is making, as environment variables set for that one call and
# never as arguments: the installer may be a newer version than the setup it runs (the bootstrap's check-over runs
# the INSTALLED plugin_setup.py), and an older one rejects an argument it does not know - so `setup` would not run
# at all - while it ignores a variable it does not read.
ENV_WILL_LOOK_AGAIN = "ANTIGRAVITY_AUTO_RESUME_SETUP_WILL_LOOK_AGAIN"   # "1": the caller looks at the watcher again after setup
ENV_SAYS_LEFT_STOPPED = "ANTIGRAVITY_AUTO_RESUME_SETUP_SAYS_LEFT_STOPPED"  # "1": the caller reads EXIT_LEFT_STOPPED (v0.6.23)
ENV_SAYS_STARTED_AGAIN = "ANTIGRAVITY_AUTO_RESUME_SETUP_SAYS_STARTED_AGAIN"  # "1": the caller reads EXIT_STARTED_AGAIN (v0.6.24)
ENV_ENGLISH = "ANTIGRAVITY_AUTO_RESUME_SETUP_ENGLISH"                   # "1": the caller's log is English: say watcher-running so
RUNTIME_DIR_NAME = ".antigravity-auto-resume"
# The directory names the installer creates under the root - and therefore the ones
# it would destroy if it ever ran against a directory that merely contained them.
OCCUPIED_NAMES = ("app", "runtime", "config", "logs", "runtimes", "uninstall", "accounts",
                  RUNTIME_CONFIG, LAUNCHER_NAME, ICON_NAME, "antigravityautoresumesettings.exe",
                  ".antigravity-auto-resume-install-journal.json")
MIN_PYTHON = (3, 13)
CHECK = "✓"
EXIT_OK = 0
EXIT_ERROR = 1
# desktop-shortcut make: a shortcut with this name that is not ours is on the Desktop. It stays, and none was made.
EXIT_DESKTOP_TAKEN = 3
# Everything asked for was done, but the watcher could not be confirmed running.
# Distinct from both, because the caller has to be able to tell the difference:
# an installer that treats it as failure rolls back a good install, and one that
# treats it as success says "Installed and running." about a watcher nobody saw.
EXIT_UNCONFIRMED = 2
# Everything asked for was done, and the watcher, which was not running before this update, was left stopped
# (--watcher-was-stopped, where it would not run at the next sign-in either). A success, and a different one: the
# installer's last word and the setup window's Finish page say that nothing is being watched until it is started
# (v0.6.23 acceptance G1: both said "Nothing else to do"). Only for a caller that asks for it (ENV_SAYS_LEFT_STOPPED):
# every other caller - an older install.ps1, the bootstrap's own calls - hears EXIT_OK, as it always has.
EXIT_LEFT_STOPPED = 4
# v0.6.24 (the owner, 2026-11-14): everything was done, and the watcher, which was not running before this update
# because it had ended unexpectedly in this sign-in - a crash, an end from outside, the memory guard's; never a person's
# stop, a restart, a shutdown or a sign-out (ended_by_itself) - was started again and seen running. A success, said apart so the installer's last word can say why a stopped watcher runs now. Only for a
# caller that asks for it (ENV_SAYS_STARTED_AGAIN); every other caller hears EXIT_OK.
EXIT_STARTED_AGAIN = 5

sys.path.insert(0, str(PLUGIN_ROOT / "src"))
from antigravity_auto_resume import addremove, config, control, edition, l10n, shortcut, startup # noqa: E402
from antigravity_auto_resume.app import App                        # noqa: E402
from antigravity_auto_resume.commands.base import PROGRESS_LINES, progress  # noqa: E402
from antigravity_auto_resume.commands.install import make_desktop_shortcut  # noqa: E402
from antigravity_auto_resume.compat import probes                  # noqa: E402

# Setup's own steps, counted for the setup window's bar while the installer runs it (progress): the launcher, the
# state, recovery switched on, the sign-in start, the link handler, the entry in Add or remove programs, the watcher.
SETUP_STEPS = 7
# How long setup waits for the watcher it started to take its mutex, while the process it started is alive: the same
# wait as the Dashboard's Start watcher (the owner, 2026-11-10; until then that one waited 6 seconds). Measured
# on the advanced edition (v0.6.22 acceptance, launcher.log): from the launcher's start to its supervised child's
# start 10 to 15 seconds - the launcher imports the engine, asks the plug whether to supervise (P13, with a fresh
# check of Codex) - and then the child imports the engine again and takes its mutex, 12 to 20 seconds in all.
# 45 seconds is more than twice the slowest of those, for a cold disk or a scan of fresh files. The wait ends the
# moment the mutex is held, or the process ends (control.await_watcher): only a watcher that is alive and not yet
# seen takes the whole of it. Where a choice of Python is recorded, the launcher asks first: control.start_timeout adds
# that question's time (v0.6.23).
WATCHER_WAIT = control.WATCHER_START_TIMEOUT
PLUGIN_SKILL = "skills/antigravity-auto-resume/SKILL.md"
ADVANCED_PLUGIN_SKILL = "skills/antigravity-auto-resume-advanced/SKILL.md"
PLUGIN_FILES = ("plugin.json", "hooks.json", "scripts/on_stop.py",
                "sidecars/relay/sidecar.json", "sidecars/relay/run_relay.py",
                "mcp_config.json", "mcp/run_mcp.py", PLUGIN_SKILL)
PLUGIN_VERSION = re.compile(r"([0-9]{1,6})\.([0-9]{1,6})\.([0-9]{1,6})(?:-(alpha|beta)(?:\.([2-9]|[1-9][0-9]{1,2}))?)?")


def plugin_version(value) -> tuple[int, ...]:
    """The same release order as bootstrap.ps1's Compare-ProductVersion."""
    match = PLUGIN_VERSION.fullmatch(value) if isinstance(value, str) else None
    if match is None:
        raise ValueError("The Antigravity plugin manifest has an unrecognized version")
    major, minor, patch, stage, number = match.groups()
    return int(major), int(minor), int(patch), ("alpha", "beta", None).index(stage), int(number or 1)


def plugin_manifest(folder: Path) -> dict:
    manifest = folder / "plugin.json"
    if config.is_link(manifest) or not manifest.is_file():
        return {}
    try:
        row = json.loads(manifest.read_text(encoding="utf-8-sig"))
    except (ValueError, RecursionError):
        return {}
    return row if isinstance(row, dict) else {}


def plugin_destination(root: Path) -> Path:
    # A link in any of these app-owned directories could redirect setup outside the plugin store.
    for directory in (root.parent.parent, root.parent, root):
        if config.is_link(directory) or (directory.exists() and not directory.is_dir()):
            raise ValueError("The Antigravity plugin store contains a link or a non-directory")
    return root / PLUGIN_NAME


def installed_plugin_manifest(target: Path) -> dict | None:
    if config.is_link(target) or target.exists():
        row = plugin_manifest(target) if not config.is_link(target) and target.is_dir() else {}
        if row.get("name") != PLUGIN_NAME:
            raise ValueError("The Antigravity plugin path is occupied by a folder or file this installer does not own")
        return row
    return None


def plugin_files(templates: Path) -> tuple:
    if edition.name(templates.parent / "src") == edition.Edition.ADVANCED:
        return PLUGIN_FILES + (ADVANCED_PLUGIN_SKILL,)
    return PLUGIN_FILES


def plugin_source(templates: Path, name: str) -> Path:
    """Where a file of the plugin comes from. The skill is the app's own (skills/), which the payload has always carried."""
    return (templates.parent if name in (PLUGIN_SKILL, ADVANCED_PLUGIN_SKILL) else templates) / name


def plugin_templates(templates: Path, target: Path, *, force: bool) -> None:
    for name in plugin_files(templates):
        file, root = plugin_source(templates, name), templates.parent
        if not file.is_file() or any(config.is_link(path) for path in (file, *file.parents) if root in path.parents):
            raise ValueError(f"The payload is missing a regular Antigravity plugin file: {name}")
    incoming = plugin_manifest(templates)
    if incoming.get("name") != PLUGIN_NAME:
        raise ValueError("The payload's Antigravity plugin manifest names a different plugin")
    new_version = plugin_version(incoming.get("version"))
    current = installed_plugin_manifest(target)
    if current is not None and not force:
        if new_version < plugin_version(current.get("version")):
            raise ValueError("A newer Antigravity plugin is installed. Pass -Force to replace it with this version")


def discard_plugin_work(work: Path) -> None:
    try:
        shutil.rmtree(work)
    except OSError:
        print(f"Could not clear temporary Antigravity plugin files at {work}")


def install_antigravity_plugin(templates: Path, target: Path, rendered: dict, *, force: bool) -> None:
    progress("plugin", 1, 3)
    target.parent.mkdir(parents=True, exist_ok=True)
    # The app discovers immediate children with a manifest. Keep both copies one level deeper
    # until publication so it can only discover a complete plugin under its real name.
    work = Path(tempfile.mkdtemp(prefix=f".{PLUGIN_NAME}-", dir=target.parent))
    staged, previous = work / "new", work / "previous"
    keep_previous = False
    try:
        for name in plugin_files(templates):
            path = staged / name
            path.parent.mkdir(parents=True, exist_ok=True)
            if name in rendered:
                path.write_text(json.dumps(rendered[name], indent=2, allow_nan=False) + "\n", encoding="utf-8")
            else:
                shutil.copyfile(plugin_source(templates, name), path)
        progress("plugin", 2, 3)
        # Check ownership again after staging. A folder added while we were copying is never taken over.
        plugin_templates(templates, target, force=force)
        if installed_plugin_manifest(target) is not None:
            move_installed_plugin(target, previous)
        try:
            staged.rename(target)
        except OSError:
            if previous.exists():
                try:
                    previous.rename(target)
                except OSError as exc:
                    keep_previous = True
                    raise OSError(f"The previous Antigravity plugin could not be restored and was kept at {previous}") from exc
            raise
    finally:
        if not keep_previous:
            discard_plugin_work(work)
    print("Antigravity plugin installed")
    progress("plugin", 3, 3)


def move_installed_plugin(target: Path, destination: Path) -> None:
    try:
        target.rename(destination)
    except OSError as exc:
        # A sidecar working in the plugin folder can prevent Windows from renaming it.
        if getattr(exc, "winerror", None) not in (5, 32, 33):
            raise
        raise OSError("Close Antigravity to release the plugin files, then run setup again") from exc


def remove_antigravity_plugin(target: Path, antigravity_home: Path) -> None:
    try:
        current = installed_plugin_manifest(target)
    except ValueError as exc:
        print(f"{exc}. It was left in place.")
        return
    if current is not None:
        work = Path(tempfile.mkdtemp(prefix=f".{PLUGIN_NAME}-", dir=target.parent))
        try:
            move_installed_plugin(target, work / "removed")
        finally:
            discard_plugin_work(work)
        print("Antigravity plugin removed")
    else:
        print("The Antigravity plugin is not installed; nothing to remove")
    # Antigravity owns everything in sidecar_data. Its Remove can leave an empty directory.
    data = antigravity_home / "sidecar_data" / PLUGIN_NAME
    if not any(config.is_link(path) for path in (data, data.parent, antigravity_home)):
        try:
            data.rmdir()
        except OSError:
            pass


def cmd_antigravity_plugin(args) -> int:
    from antigravity_auto_resume.antigravity import paths

    try:
        target = plugin_destination(paths.plugins_root())
        if args.action == "remove":
            remove_antigravity_plugin(target, paths.default_home())
        else:
            from antigravity_auto_resume.antigravity.relay import render_plugin_commands

            templates = PLUGIN_ROOT / "antigravity-plugin"
            plugin_templates(templates, target, force=args.force)
            rendered = render_plugin_commands(templates, target, home=runtime_home())
            if args.action == "install":
                install_antigravity_plugin(templates, target, rendered, force=args.force)
    except (OSError, ValueError, KeyError, TypeError) as exc:
        print(f"Could not {args.action} the Antigravity plugin: {exc}")
        return EXIT_ERROR
    return EXIT_OK


def words(key: str) -> str:
    """One of the plugin's sentences: in English where the caller's log is English (ENV_ENGLISH, set by the installer around
    every call it relays), otherwise in the language this process speaks. Not a preference set once: each `_cli` call
    builds an App that adopts the stored language again (v0.6.26, the setup window's log)."""
    return l10n.text("msg." + key, "en") if os.environ.get(ENV_ENGLISH) == "1" else l10n.message(key)


def say(key: str) -> None:
    print(words(key))


def bullet() -> str:
    """A check mark, unless this console cannot encode one.

    Windows consoles often default to a legacy code page. Crashing setup over a
    decorative glyph would be absurd, so fall back to plain ASCII.
    """
    encoding = getattr(sys.stdout, "encoding", None) or "ascii"
    try:
        CHECK.encode(encoding)
    except (LookupError, UnicodeError):
        return "-"
    return CHECK


def runtime_home() -> Path:
    """The product's fixed location outside Antigravity's plugin store.

    Pending interruptions, settings and logs live here, so updating or removing the
    plugin never destroys state the watcher still needs.

    Deliberately NOT under %LOCALAPPDATA%. Setup may be run from a packaged (MSIX) host,
    and Windows silently redirects that host's AppData writes into its own private
    LocalCache: the environment variable still reads as the normal path while the files
    land inside another application's sandbox. The user profile root is not redirected.
    """
    override = os.environ.get(ENV_RUNTIME_HOME)
    if override:
        return Path(override).expanduser().resolve()
    profile = os.environ.get("USERPROFILE") or str(Path.home())
    return (Path(profile) / RUNTIME_DIR_NAME).resolve()


def bundled_python(home: Path, windowless: bool = True) -> Path | None:
    """The interpreter the installer deploys, if this machine has one.

    This is what makes every route end at the same product. Whichever front end runs
    setup - the installer, the Codex skill, a command line - the watcher, the autostart
    entry and the notification handler all end up pointing at this one interpreter,
    rather than at whatever interpreter happened to be running the setup.

    `windowless` asks for pythonw.exe and nothing else. It used to fall back to python.exe,
    which is a console program: Windows starts the Run value and the protocol handler
    plainly, so each would have opened a console window, the watcher's for the whole session.
    """
    name = "pythonw.exe" if windowless else "python.exe"
    executable = home / "runtime" / name
    return executable if executable.is_file() else None


def installed(home: Path) -> bool:
    """A complete installation: the bundled runtime and the application beside it.

    Both interpreters: python.exe runs setup and the bridges, and the watcher runs under
    pythonw.exe or not at all. A runtime without pythonw.exe is a damaged one, and setup
    says so - with the command that installs it again - rather than set up a watcher that
    opens a console window."""
    return (bundled_python(home, windowless=False) is not None
            and bundled_python(home) is not None
            and (home / "app" / "src" / "antigravity_auto_resume").is_dir())


def python_for_watcher(home: Path | None = None) -> Path:
    """pythonw.exe: the bundled one, or for a home with no runtime, the one beside this
    interpreter. Raises startup.StartupError where there is none: python.exe is never the
    answer (startup.python_launcher). startup.watcher_python's answer, which the Dashboard's
    Start at sign-in writes too, so the two writers of the Run value cannot disagree."""
    return startup.watcher_python(home)


def _cli(home: Path, argv: list[str]) -> int:
    from antigravity_auto_resume.cli import main as cli_main
    return cli_main(["--home", str(home)] + argv)


def _cli_silent(home: Path, argv: list[str]) -> int:
    """Run a core command for its effect only.

    Setup composes several core commands; their individual progress lines would
    contradict each other ("no watcher is running" before one is started) and would
    mix untranslated text into a localized summary.
    """
    with contextlib.redirect_stdout(io.StringIO()):
        return _cli(home, argv)


def install_launcher(home: Path, mode: str) -> Path:
    """Copy the stable launcher and record how to find the engine again later."""
    home.mkdir(parents=True, exist_ok=True)
    launcher = home / LAUNCHER_NAME
    shutil.copyfile(PLUGIN_ROOT / "scripts" / "watcher_launcher.py", launcher)
    # The icon must outlive the versioned plugin directory, because Windows resolves it
    # when it draws a toast rather than when the notification is registered.
    icon = PLUGIN_ROOT / "assets" / ICON_NAME
    if icon.is_file():
        shutil.copyfile(icon, home / ICON_NAME)
    payload = {"mode": mode, "plugin_name": PLUGIN_NAME, "plugin_root": str(PLUGIN_ROOT), "home": str(home)}
    (home / RUNTIME_CONFIG).write_text(json.dumps(payload, indent=2, allow_nan=False), encoding="utf-8")
    # Claim the root, so that later on something can prove this directory is ours before
    # deleting the program files in it. The installer asks with `verify-home`.
    config.Paths(home).claim_home()
    return launcher


def installed_as_plugin() -> bool:
    # An installed copy of the control files may be elsewhere than the product home.
    return "plugins" in PLUGIN_ROOT.parts and "cache" in PLUGIN_ROOT.parts


def watcher_command(home: Path) -> str:
    return startup.command_line(home / LAUNCHER_NAME, None, launcher=python_for_watcher(home))


def notification_command(home: Path) -> str:
    """The notification button also goes through the stable launcher.

    Registering the plugin's own path here would break on the next update, because the
    plugin lives in a directory named after its version.
    """
    argv = [str(python_for_watcher(home)), *startup.NO_REMOTE_DEBUG, str(home / LAUNCHER_NAME), "activate"]
    return " ".join(startup.quote_argument(argument) for argument in argv) + ' "%1"'


def start_watcher(home: Path) -> str:
    """Launch the watcher detached, so it outlives this command and the Codex UI.

    Returns the state the watcher is actually in - "running", "already-running",
    "exited", "unconfirmed", or "not-started" when there is no pythonw.exe to run it under -
    rather than whether a process was created. Setup prints
    a line about the watcher immediately afterwards, and it used to print the one that
    says it is running no matter what happened next.
    """
    app = App(config.Paths(home), console=False, enable_logging=False)
    # `is True`, not `is not False`. The probe has three answers, and None means it could
    # not tell - which this rounded up to "a watcher is already running", so setup printed
    # "the watcher is running" without having launched one or looked at one. That is the
    # exact overclaim the rest of this release removes.
    #
    # Falling through on None is safe: `App.run` refuses a busy mutex, so a second watcher
    # cannot start beside a live one, and the launch is reported by `await_watcher`, which
    # returns "unconfirmed" for a probe that stays unavailable.
    if app.watcher_running() is True:
        return "already-running"
    try:
        interpreter = python_for_watcher(home)
    except startup.StartupError:
        # No pythonw.exe to run it under. Nothing is started rather than a console one, and
        # the caller reports a watcher it could not confirm, which is the truth.
        return "not-started"
    flags = 0
    if os.name == "nt":
        # Safe only because the interpreter is pythonw.exe, a GUI program: see python_for_watcher.
        flags = getattr(subprocess, "DETACHED_PROCESS", 0) | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    # Never the setup window's request for progress lines: the watcher lives on long after the window has gone.
    environment = {name: value for name, value in os.environ.items() if name != PROGRESS_LINES}
    process = subprocess.Popen([str(interpreter), *startup.NO_REMOTE_DEBUG, str(home / LAUNCHER_NAME), "run"],
                               cwd=str(home), close_fds=True, creationflags=flags, env=environment,
                               stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    # v0.6.23: counted as the Dashboard's Start counts it - where a choice of Python is recorded, the launcher's question
    # before its child comes on top (control.start_timeout), so a healthy start under that Python is not reported unconfirmed.
    return control.await_watcher(app.watcher_running, process, timeout=control.start_timeout(home, WATCHER_WAIT))["state"]


def watcher_seen(home: Path):
    """The watcher's single-instance mutex, looked at once, now: True / False / None (the probe could not tell)."""
    return App(config.Paths(home), console=False, enable_logging=False).watcher_running()


def ended_by_itself(home: Path) -> bool:
    """Whether the watcher that is not running now ended in this sign-in of this start of Windows, unasked (v0.6.24).

    The heartbeat it wrote says how it ended (store watcher_status): every tick writes RUNNING, a watcher whose stop
    event was signalled - Stop watcher on the Dashboard or in the Codex panel, the tray's Stop, `antigravity-auto-resume
    stop` - writes CLEAN as it exits, and the memory guard writes MEMORY_GUARD. A watcher ended from outside writes
    nothing: measured on this product's own PC (2026-11-12/13), a fast-startup shutdown logged the session off and
    ended the watcher with no stop line. An end with a restart, a shutdown or a sign-out is expected, not a fault (the
    owner, 2026-11-14: a restart is meant to end it), and keeps the v0.6.16 rule; only an end nobody caused while this sign-in
    went on - a crash, an end from outside with no stop written, the memory guard's - is one by itself.

    One rule with the Dashboard's: control/watcher.how_it_ended reads RUNNING left in this sign-in of this start of
    Windows as UNEXPECTED, and anything from an earlier sign-in or start as nothing. The memory guard's end it reads
    whenever it was; asked again as a heartbeat left RUNNING, it is one by itself only where it too was in this sign-in
    and start. CLEAN, no heartbeat, or one that cannot be read: False, and the watcher is left as it was. Read on a
    connection of its own, as the launcher reads it (watcher_launcher._ended_cleanly)."""
    try:
        from antigravity_auto_resume.control.watcher import how_it_ended
        from antigravity_auto_resume.domain.vocabulary import WatcherEnd
        from antigravity_auto_resume.store import Store
        from antigravity_auto_resume.win import ownprocess
        state_dir = config.Paths(home).state_dir
        if not (Path(state_dir) / "state.sqlite").is_file():
            return False
        store = Store(state_dir, check=False)
        try:
            status = store.watcher_status()
        finally:
            store.close()
        if not isinstance(status, dict) or status.get("end_mark") not in (WatcherEnd.RUNNING, WatcherEnd.MEMORY_GUARD):
            return False
        ended, _at = how_it_ended(dict(status, end_mark=WatcherEnd.RUNNING.value), False,
                                  ownprocess.sign_in(), ownprocess.booted_at())
    except Exception:                               # noqa: BLE001 - a fact not known is no end by itself
        return False
    return ended == WatcherEnd.UNEXPECTED


def looked_again(home: Path, started: str) -> str:
    """What `start_watcher` answered, with one more look where it could not confirm a watcher that is still starting.

    `start_watcher` waits WATCHER_WAIT and no longer, which is a promise to the person waiting. A watcher that
    takes its mutex in the instant after that wait ended - on a busy PC, right after an update has written every
    file fresh (the v0.6.17 live acceptance: 6 to 9 seconds from its launcher's start, then the v0.6.22 one, 10 to
    15 seconds before the supervised child) - would be reported as not confirmed, and the installer would then say
    nothing was being watched. So the answer is looked at once more, without waiting again, before any word about
    the watcher is said: only "unconfirmed", the launched process still alive and not yet seen. One that exited
    stays exited, and a probe that cannot tell stays unconfirmed - never rounded up to running."""
    if started == "unconfirmed" and watcher_seen(home) is True:
        return "running"
    return started


def conflicting_autostart(home: Path) -> str | None:
    """A different installation registered for autostart, if any.

    Two watchers with separate state could each resume the same interruption, so
    setup refuses rather than creating the second one.
    """
    try:
        current = startup.current_value()
    except startup.StartupError:
        return None
    # Ownership, not string equality: the same installation registers a different
    # command after a Python upgrade, and that must not look like a second install.
    if not current or startup.belongs_to(current, home):
        return None
    return current


def bootstrap_command() -> str:
    """How to turn this plugin into an installation, as a runnable command line."""
    script = PLUGIN_ROOT / "scripts" / "bootstrap.ps1"
    return 'powershell -NoProfile -ExecutionPolicy Bypass -File "%s"' % script


def cmd_setup(args) -> int:
    home = runtime_home()
    # A plugin on its own is a source tree. It has no Python runtime, no settings window
    # and no MCP launcher, because those are a runtime and two compiled binaries that do
    # not belong in a source repository - and Codex has no install hook that could put
    # them there. Setting up a watcher anyway would produce a second, lesser installation
    # pointing at whatever interpreter happened to run this: a different Python, no
    # settings window, no panel. One product, one installation, so this stops and says
    # what to run instead.
    if not installed(home):
        say("not_installed")
        print()
        print("  " + bootstrap_command())
        print()
        say("not_installed_hint")
        return EXIT_ERROR
    if sys.version_info < MIN_PYTHON:
        say("python_missing")
        return EXIT_ERROR
    conflict = conflicting_autostart(home)
    if conflict and not args.replace_existing:
        say("conflict")
        print("  %s" % conflict)
        return EXIT_ERROR
    if getattr(args, "repair_antigravity_plugin", False):
        code = cmd_antigravity_plugin(argparse.Namespace(action="install", force=False))
        if code != EXIT_OK:
            return code
    install_launcher(home, "plugin" if installed_as_plugin() else "local")
    progress("setup", 1, SETUP_STEPS)
    # Both are reported when they fail. Ignoring them is how a setup that never prepared
    # the state, or never switched recovery on, used to end with "set up and running".
    # An edition change is the installer's to report and the new edition's to act on
    # (`install --edition-from`); setup only carries it across.
    prepare = ["--quiet", "install"]
    if getattr(args, "edition_from", None):
        prepare += ["--edition-from", args.edition_from]
    incomplete = (_cli_silent(home, prepare) != EXIT_OK)
    if incomplete and getattr(args, "edition_from", None) == edition.Edition.STANDARD:
        # The advanced features kept from before may still be armed: nothing is registered, and no
        # watcher started, to run them. The command has already said why.
        say("setup_incomplete")
        print("state: %s" % home)
        return EXIT_ERROR
    progress("setup", 2, SETUP_STEPS)
    # A repair must not undo a decision the user made. Turning recovery back on, or
    # adding a sign-in entry they removed, would do exactly that under the name of fixing
    # something - so --keep-state leaves the pause switch alone and only re-registers an
    # autostart that is already this installation's, which also repairs a stale path.
    keep_state = getattr(args, "keep_state", False)
    if not keep_state:
        incomplete |= (_cli_silent(home, ["--quiet", "enable"]) != EXIT_OK)
    progress("setup", 3, SETUP_STEPS)
    # The same ownership check the settings window uses, so "ours" means one thing.
    register_startup = (not args.no_startup
                        and (not keep_state or control.Control(config.Paths(home)).startup_enabled()))
    if register_startup:
        startup.install(watcher_command(home))
    progress("setup", 4, SETUP_STEPS)
    # `install` above registered the protocol against the plugin's own versioned path;
    # replace it with the stable launcher so an update cannot orphan the button.
    try:
        startup.install_protocol(notification_command(home))
    except startup.StartupError:
        pass
    progress("setup", 5, SETUP_STEPS)
    # The entry in Add or remove programs, where the installer has kept an uninstaller for it to name.
    try:
        addremove.register(home, edition.name().value, config.version(),
                           addremove.display_name(config.PROJECT_ROOT / config.PLUGIN_MANIFEST))
    except startup.StartupError:
        pass
    progress("setup", 6, SETUP_STEPS)
    # v0.6.16: an update starts again what it stopped, and nothing the person had turned off. The installer says
    # --watcher-was-stopped when no watcher of this installation ran before it; the watcher is then started only
    # where it would run at the next sign-in anyway. A first installation, and every other repair, starts it as before.
    # v0.6.24 (the owner, 2026-11-14): and where it ended by itself rather than being stopped (ended_by_itself) - the
    # person never turned that one off, so it is started again, and said so.
    was_stopped = keep_state and getattr(args, "watcher_was_stopped", False)
    started_again = was_stopped and ended_by_itself(home)
    left_stopped = (was_stopped and not started_again
                    and not control.Control(config.Paths(home)).startup_enabled())
    started = "left-stopped" if left_stopped else start_watcher(home)
    progress("setup", 7, SETUP_STEPS)
    say("ready_title")
    print()
    say("ready_defaults")
    for key in ("ready_b1", "ready_b2", "ready_b3", "ready_b4"):
        print("  " + bullet() + " " + words(key))
    print()
    started = looked_again(home, started)
    confirmed = started in ("running", "already-running")
    # A caller that looks at the watcher again after this (the installer, after its health check) has not heard a
    # verdict yet: "not confirmed yet" is the true word mid-log, and its own last word is the verdict (v0.6.17, the
    # live acceptance's second round). A setup run alone, from Codex, has no later look, so its word stays final.
    unconfirmed_word = "setup_unconfirmed_yet" if os.environ.get(ENV_WILL_LOOK_AGAIN) == "1" else "setup_unconfirmed"
    if incomplete:
        say("setup_incomplete")
    else:
        say("setup_started_again" if confirmed and started_again else "setup_done" if confirmed
            else "setup_left_stopped" if left_stopped else unconfirmed_word)
    if register_startup:
        say("setup_autostart")
    print()
    print("state: %s" % home)
    if incomplete:
        return EXIT_ERROR
    if confirmed:
        return EXIT_STARTED_AGAIN if started_again and os.environ.get(ENV_SAYS_STARTED_AGAIN) == "1" else EXIT_OK
    if left_stopped:
        return EXIT_LEFT_STOPPED if os.environ.get(ENV_SAYS_LEFT_STOPPED) == "1" else EXIT_OK
    return EXIT_UNCONFIRMED


def cmd_enable(args) -> int:
    home = runtime_home()
    code = _cli_silent(home, ["--quiet", "enable"])
    if code != EXIT_OK:
        return code
    # `start_watcher` blocks (up to WATCHER_WAIT, and only while the watcher is alive and unseen) to learn the answer; throwing it away
    # and then printing "Auto resume is on." says the thing is on when nothing is
    # watching. `_cli_silent` also swallows the engine's own warning about this.
    started = looked_again(home, start_watcher(home))
    say("enabled")
    if started not in ("running", "already-running"):
        say("setup_unconfirmed")
        return EXIT_UNCONFIRMED
    return EXIT_OK


def cmd_disable(args) -> int:
    code = _cli_silent(runtime_home(), ["--quiet", "disable"])
    if code == EXIT_OK:
        say("disabled")
    return code


def cmd_cancel(args) -> int:
    code = _cli(runtime_home(), ["--quiet", "cancel", args.thread_id])
    if code == EXIT_OK:
        say("cancelled")
    return code


def cmd_status(args) -> int:
    home = runtime_home()
    app = App(config.Paths(home), console=False, enable_logging=False)
    running = app.watcher_running()
    say({True: "watcher_running", False: "watcher_stopped", None: "watcher_unknown"}[running])
    conflict = conflicting_autostart(home)
    if conflict:
        say("conflict_other")
        print("  %s" % conflict)
    print()
    return _cli(home, ["--quiet", "status"])


def cmd_watcher_running(args) -> int:
    """Whether this installation's watcher runs now, by its mutex, for the installer's last word: 0 when it does,
    EXIT_ERROR (1) when it provably does not (the mutex was free when asked), EXIT_UNCONFIRMED (2) only when the probe
    cannot tell. One line, the words `status` says first. The bootstrap reads 1 alone as stopped
    (Test-CurrentWatcherStopped), so a failed version pick never starts a watcher the person had stopped; v0.6.26
    answered 2 for both of the last two (the maintainer, 2026-12-11, taken from Codex Auto Resume's v0.6.27 line).

    The installer asks it after its health check, where setup could not confirm the watcher it started
    (build/install/install.ps1, scripts/bootstrap.ps1): a watcher that took the mutex after setup's wait ended is
    running, and the last word says so rather than contradicting the health check printed above it."""
    running = watcher_seen(runtime_home())
    if os.environ.get(ENV_ENGLISH) == "1":
        # The installer's log is English, and this line is the one place a localized sentence landed in it (v0.6.17,
        # the live acceptance: "워처: 실행 중" on a Korean PC). `watcher_seen` has just built the App, which adopted the
        # Interface language the person stored - and an explicit choice outranks the environment's override
        # (l10n.resolve), so the line is asked for in English by name, for this one process. What the Dashboard's
        # Diagnostics shows is another process, and is untouched.
        l10n.set_preference("en")
    say({True: "watcher_running", False: "watcher_stopped", None: "watcher_unknown"}[running])
    return {True: EXIT_OK, False: EXIT_ERROR}.get(running, EXIT_UNCONFIRMED)


def cmd_pending(args) -> int:
    home = runtime_home()
    app = App(config.Paths(home), console=False, enable_logging=False)
    with app.open_store() as store:
        rows = store.pending()
    if not rows:
        say("no_pending")
        return EXIT_OK
    return _cli(home, ["--quiet", "pending"])


def cmd_verify_home(args) -> int:
    """Prove the installation root belongs to us, for the PowerShell installer.

    The installer can delete `app/`, `runtime/` and, on request, `config/` and `logs/` -
    under a root an environment variable can point anywhere. It had no way to tell an
    installation from a directory that merely contained folders with those names, so it
    asks here rather than growing a second, subtly different ownership rule of its own.

    Prints the canonical root on success, so the caller confines every target it deletes
    to exactly the path this check passed on rather than to the string it started with.
    Exit code is the answer; the text is for a human reading a transcript.
    """
    home = runtime_home()
    paths = config.Paths(home)
    if not paths.owns_home():
        print("not-owned")
        print(str(home))
        return EXIT_ERROR
    print("owned")
    print(str(paths.home))
    return EXIT_OK


def cmd_find_desktop(args) -> int:
    """Whether the Antigravity desktop app is on this PC, for the installer's first check: 0 and where it was found, or
    EXIT_ERROR. Found as the watcher finds it (compat/probes.py): a running Antigravity.exe signed by Google, whatever
    folder it runs from, else the one in its default folder. Nothing is started.

    An app installed in another folder and closed is not found that way, and a first installation then asks for it to be
    opened. An update cannot ask that - an open Antigravity runs this product's plugin, which an update needs closed -
    so over an installation of ours the app's own data folder is enough."""
    found = probes.find_desktop()
    if found.path is None:
        try:
            running = [path for path in probes.running_desktops() if probes.signed_desktop(path)]
        except Exception:
            running = []
        if running:                     # two copies run: no one version to read, but the app is here
            found = probes.DesktopFound(Path(running[0]), probes.RUNNING)
    if found.path is not None:
        print(found.source)
        return EXIT_OK
    from antigravity_auto_resume.antigravity.paths import resolve_home
    home = resolve_home()
    if config.Paths(runtime_home()).owns_home() and home is not None and home.is_dir():
        print("data_folder")
        return EXIT_OK
    print(probes.NONE)
    return EXIT_ERROR


def _left_uninstaller(folder: Path) -> bool:
    """Whether `folder` is the `uninstall` folder an uninstall of ours could not take with it:
    the kept script and nothing else, or nothing. It must not refuse the next installation,
    whose proof of ownership that uninstall already removed."""
    if folder.name.rstrip(". ").casefold() != "uninstall" or config.is_link(folder) or not folder.is_dir():
        return False
    try:
        return all(child.name.casefold() in ("install.ps1", "install.ps1.writing") for child in folder.iterdir())
    except OSError:
        return False


def cmd_claim_home(args) -> int:
    """The same question as `verify-home`, asked before the first install rather than after.

    The install path destroys three things under a root an environment variable can point
    anywhere: it sweeps `*.old-*`, moves `app/` and `runtime/` aside, and deletes the
    copies it moved. `verify-home` cannot gate that, because the first install of all
    happens into a directory that is not ours yet - and never would be, if a check that
    only recognises existing installations were allowed to refuse it.

    So the install-side question is the other half: is there anything of ours here?

    * Provably ours already - an upgrade. Nothing more to decide.
    * Nothing of ours here at all - then there is nothing to destroy, and the directory is
      claimed *now*, before a single file is written. A marker written afterwards would
      authorise the deletions backwards, which is not authorisation.
    * Anything else - a directory that already holds `app`, `runtime`, `config`, `logs` or
      a set-aside copy, with no proof any of it is ours - is refused. That is exactly the
      shape the uninstaller refuses, and installing into it would delete the same files
      the uninstaller declines to touch.

    Claiming first also survives an interrupted install: a run that dies between the claim
    and the first copy leaves a marker in an otherwise untouched directory, so the retry
    is an upgrade rather than a refusal.

    Prints the canonical root, so the caller confines what it deletes to the path that
    passed rather than to the string it started from.
    """
    home = runtime_home()
    paths = config.Paths(home)
    owned = paths.owns_home()
    if owned:
        evidence = ("runtime.json", "config/settings.json", "config/state.sqlite",
                    ".antigravity-auto-resume-install-journal.json", ".antigravity-auto-resume-installing",
                    ".antigravity-auto-resume-removing", "AntigravityAutoResumeSettings.exe",
                    "uninstall/install.ps1", "app/src/antigravity_auto_resume/__init__.py",
                    "app/scripts/plugin_setup.py")
        if (paths.owns(paths.state_dir) or not paths.owns(paths.home)
                or any((home / name).is_file() for name in evidence)):
            print("owned")
            print(str(paths.home))
            return EXIT_OK
    try:
        occupied = []
        for entry in home.iterdir():
            name = entry.name.rstrip(". ").casefold()
            if name not in OCCUPIED_NAMES and ".old-" not in name:
                continue
            if _left_uninstaller(entry):
                continue
            # An early interrupted claim may leave empty program directories, but a marker alone
            # does not prove that someone's files in them came from an installation.
            if owned and entry.is_dir() and not config.is_link(entry) and not any(entry.iterdir()):
                continue
            occupied.append(entry.name)
        occupied.sort()
    except FileNotFoundError:
        occupied = []
    except OSError:
        print("not-owned")
        print(str(home))
        return EXIT_ERROR
    if occupied or not paths.claim_home():
        print("not-owned")
        print(str(home))
        for name in occupied:
            print(name)
        return EXIT_ERROR
    print("owned" if owned else "claimed")
    print(str(paths.home))
    return EXIT_OK


def cmd_uninstall(args) -> int:
    home = runtime_home()
    # Keeping settings and pending recoveries is the default here: the installer offers a
    # separate purge for the other case, and losing a queued recovery to an ordinary
    # uninstall is not something a user would expect or forgive.
    # The watcher's log too ("Keep settings and history"): the core uninstall deletes auto-resume.log and errors.log
    # unless --keep-logs, so the v0.6.17 acceptance's keep-data uninstall and reinstall left auto-resume.log starting
    # at the reinstall while launcher.log and antigravity-start.log, which it never names, kept their lines.
    flags = [] if getattr(args, "purge", False) else ["--keep-state", "--keep-logs"]
    code = _cli(home, ["--quiet", "uninstall"] + flags)
    if code != EXIT_OK:
        return code
    paths = config.Paths(home)
    for name in (LAUNCHER_NAME, RUNTIME_CONFIG):
        path = home / name
        try:
            if path.is_file() and not path.is_symlink() and paths.confined(path):
                path.unlink()
        except OSError:
            pass
    try:
        if home.is_dir() and not any(home.iterdir()):
            home.rmdir()
    except OSError:
        pass
    say("uninstalled")
    return EXIT_OK


def cmd_remove_entry(args) -> int:
    """Take this installation's entry in Add or remove programs and the uninstaller kept for it away. What a
    hand-over to a version that knows neither runs first, so it leaves neither behind."""
    home = runtime_home()
    try:
        removed = addremove.unregister(home)
    except startup.StartupError as exc:
        print("entry: failed %s" % exc)
        return EXIT_ERROR
    kept = addremove.remove_kept(home)
    print("entry: removed" if removed or kept else "entry: none")
    return EXIT_OK


def cmd_desktop_shortcut(args) -> int:
    """The setup window's box, or the installer's -DesktopShortcut and -NoDesktopShortcut: make this installation's
    shortcut on the Desktop, or remove it. The installer says what became of it; nothing else depends on it."""
    paths = config.Paths(runtime_home())
    try:
        if args.action == "make":
            make_desktop_shortcut(paths)
        else:
            shortcut.uninstall_desktop(paths.home)
    except shortcut.DesktopTaken as exc:
        print(str(exc))
        return EXIT_DESKTOP_TAKEN
    except shortcut.ShortcutError as exc:
        print(str(exc))
        return EXIT_ERROR
    return EXIT_OK


def cmd_enter_edition(args) -> int:
    """Tell the new edition's plug which edition it replaces, before any of its files are in place.

    No registration is written, no watcher is started and no note is taken away: `setup` follows
    and does those. Refused where the home is not provably ours."""
    from antigravity_auto_resume.commands.base import CliError
    from antigravity_auto_resume.commands.install import tell_edition_changed

    home = runtime_home()
    paths = config.Paths(home)
    if not paths.owns_home():
        print("error: %s is not this program's" % home, file=sys.stderr)
        return EXIT_ERROR
    try:
        current, _changed = tell_edition_changed(paths, edition.Edition(args.previous))
    except CliError as exc:
        print("error: %s" % exc, file=sys.stderr)
        return EXIT_ERROR
    print("entered: %s" % current)
    return EXIT_OK


def cmd_downgrade_state(args) -> int:
    """For Install another version... (the bootstrap's -Pick): the state converted for an older
    release, the watcher asked to stop and waited for first, and one line saying what was done
    (cli downgrade-state --stop-watcher)."""
    argv = ["--quiet", "downgrade-state", "--to", str(args.to)]
    if args.stop_watcher:
        argv.append("--stop-watcher")
    return _cli(runtime_home(), argv)


def passthrough(name: str):
    def run(args) -> int:
        extra = ["-n", str(args.lines)] if name == "logs" else []
        return _cli(runtime_home(), ["--quiet", name] + extra)
    return run


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="plugin_setup", description="Setup and control commands for Antigravity Auto Resume.")
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("setup", help="prepare the runtime, enable auto resume and start the watcher")
    p.add_argument("--no-startup", action="store_true", help="do not register Windows sign-in autostart")
    p.add_argument("--replace-existing", action="store_true", help="take over an autostart registered by another installation")
    p.add_argument("--keep-state", action="store_true",
                   help="repair registrations only; never change the pause state or add a "
                        "sign-in autostart that is not already there")
    p.add_argument("--repair-antigravity-plugin", action="store_true",
                   help="replace the Antigravity plugin before repairing the watcher")
    p.add_argument("--edition-from", choices=edition.EDITIONS, metavar="EDITION",
                   help="the edition the installer replaced (standard or advanced)")
    p.add_argument("--watcher-was-stopped", action="store_true",
                   help="with --keep-state: no watcher ran before the update, so it is started only where it "
                        "runs at sign-in")
    sub.add_parser("status")
    sub.add_parser("pending")
    sub.add_parser("enable")
    sub.add_parser("disable")
    p = sub.add_parser("cancel")
    p.add_argument("thread_id")
    sub.add_parser("stop")
    sub.add_parser("doctor")
    sub.add_parser("watcher-running", help="exit 0 only if this installation's watcher holds its mutex now")
    sub.add_parser("verify-home", help="exit 0 only if the install root is provably ours")
    sub.add_parser("find-desktop", help="exit 0 only if the Antigravity desktop app is found on this PC")
    sub.add_parser("claim-home",
                   help="exit 0 only if the install root is ours or holds nothing of ours")
    p = sub.add_parser("enter-edition",
                       help="tell the new edition's plug which edition it replaces before files are copied")
    p.add_argument("previous", choices=edition.EDITIONS, metavar="EDITION")
    p = sub.add_parser("antigravity-plugin", help="manage the local Antigravity plugin folder")
    p.add_argument("action", choices=["check", "install", "remove"])
    p.add_argument("--force", action="store_true", help="allow replacing a newer plugin version")
    p = sub.add_parser("uninstall", help="remove the watcher, autostart and registrations")
    p.add_argument("--purge", action="store_true",
                   help="also delete settings, pending recoveries and logs")
    sub.add_parser("remove-entry", help="remove the Add or remove programs entry and the uninstaller kept for it")
    p = sub.add_parser("desktop-shortcut", help="make or remove this installation's shortcut on the Desktop")
    p.add_argument("action", choices=["make", "remove"])
    p = sub.add_parser("logs")
    p.add_argument("-n", "--lines", type=int, default=30)
    p = sub.add_parser("downgrade-state", help="convert the state for an older release")
    p.add_argument("--to", type=int, required=True, choices=[3, 4, 5],
                   help="the schema to write: 5, what v0.6.15-beta to v0.6.26 read, 4, what "
                        "v0.6.11-beta to v0.6.14 read, or 3, what v0.6.0 to v0.6.11-alpha read")
    p.add_argument("--stop-watcher", action="store_true",
                   help="ask a running watcher to stop and wait for it, at most a minute")
    return parser


COMMANDS = {
    "setup": cmd_setup, "status": cmd_status, "pending": cmd_pending, "enable": cmd_enable,
    "disable": cmd_disable, "cancel": cmd_cancel, "uninstall": cmd_uninstall,
    "verify-home": cmd_verify_home, "watcher-running": cmd_watcher_running,
    "find-desktop": cmd_find_desktop, "claim-home": cmd_claim_home, "enter-edition": cmd_enter_edition,
    "downgrade-state": cmd_downgrade_state, "remove-entry": cmd_remove_entry,
    "antigravity-plugin": cmd_antigravity_plugin,
    "desktop-shortcut": cmd_desktop_shortcut,
    "stop": passthrough("stop"), "doctor": passthrough("doctor"), "logs": passthrough("logs"),
}


def main(argv=None) -> int:
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8")     # Korean output must survive a cp949 console.
        except (AttributeError, OSError):
            pass
    args = build_parser().parse_args(argv)
    return COMMANDS[args.command](args)


if __name__ == "__main__":
    # Remote debugging off (PEP 768) where whatever ran this did not say so: a published bootstrap runs setup as it
    # always has. What the product starts itself passes startup.NO_REMOTE_DEBUG, and this then does nothing.
    again = startup.again_without_remote_debug(__file__)
    sys.exit(main() if again is None else again)
