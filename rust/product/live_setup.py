"""Exercise the Standard installers only on a clean GitHub-hosted Windows account."""
import argparse
from contextlib import closing
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
import time
import zipfile

SLUG = "antigravity-auto-resume"
NAME = "AntigravityAutoResume"
CURRENT = r"Software\Microsoft\Windows\CurrentVersion"
APPS = CURRENT + "\\Uninstall\\" + NAME
RUN = CURRENT + r"\Run"
PROTOCOL = "Software\\Classes\\" + SLUG
LINK = "Antigravity Auto Resume.lnk"
MENU = "Microsoft/Windows/Start Menu/Programs/" + LINK
EDIT = {"notifications": False, "reduce_motion": True}
LAYOUT = (7, 0x43410706)


def registry(key, value=None):
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as handle:
            return True if value is None else winreg.QueryValueEx(handle, value)[0]
    except FileNotFoundError:
        return None


def present(path):
    try:
        path.lstat()
        return True
    except FileNotFoundError:
        return False


def guard():
    env = os.environ
    if env.get("GITHUB_ACTIONS") != "true" or env.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise RuntimeError("requires a GitHub-hosted Actions runner")
    if sys.platform != "win32" or any(key.startswith(("ANTIGRAVITY_", "AAR_", "GEMINI_HOME", "CODEX_HOME"))
                                     for key in env):
        raise RuntimeError("requires Windows without product overrides")
    user, local, roaming = (Path(env[k]) for k in ("USERPROFILE", "LOCALAPPDATA", "APPDATA"))
    if not all(p.is_absolute() and p.is_dir() for p in (user, local, roaming)):
        raise RuntimeError("missing account folders")
    for path in (user / ("." + SLUG), local / "Programs/Antigravity", user / ".gemini", user / ".codex",
                 user / ".codex-auto-resume", roaming / MENU, user / "Desktop" / LINK):
        if present(path):
            raise RuntimeError("account already in use: " + path.name)
    for key, value in ((APPS, None), (APPS + "Advanced", None), (RUN, NAME), (PROTOCOL, None)):
        if registry(key, value) is not None:
            raise RuntimeError("account already registered")
    return user, local, roaming


def digest(file):
    with file.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read(file):
    return json.loads(file.read_bytes())


def pinned(file, release):
    pin = release["sha256"].get("0.1.4")
    return bool(pin and re.fullmatch("[0-9a-fA-F]{64}", pin) and pin.lower() == digest(file))


def query(store, sql):
    with closing(sqlite3.connect(store.as_uri() + "?mode=ro", uri=True, timeout=2)) as db:
        return db.execute(sql).fetchall()


def records(store):
    return query(store, "SELECT * FROM interruptions ORDER BY interruption_id")


def layout(store):
    return tuple(query(store, "PRAGMA " + name)[0][0] for name in ("user_version", "application_id"))


def events(store):
    return set(query(store, "SELECT * FROM events"))


def heartbeat(store):
    return query(store, "SELECT pid, session_id, last_tick_at FROM watcher_status WHERE singleton=1")[0]


def next_tick(previous, current):
    return current[:2] == previous[:2] and current[2] > previous[2]


def swapped(journal):
    row = read(journal)
    return row.get("copied") is True and bool(row.get("moved"))


def inventory(folder):
    return {p.relative_to(folder): digest(p) for p in folder.rglob("*") if p.is_file()}


def matches(plugin, source, native, home):
    binding = read(plugin / "sidecars/relay/sidecar.json")["env"]["ANTIGRAVITY_AUTO_RESUME_RELAY_HOME"]
    if Path(binding) != home:
        return False
    files = ("scripts/on_stop.exe", "mcp/run_mcp.exe", "sidecars/relay/relay.exe") if native else (
        "scripts/on_stop.py", "mcp/run_mcp.py", "sidecars/relay/run_relay.py")
    return (present(plugin / "scripts/on_stop.exe") == native
            and all(digest(plugin / f) == digest(source / f) for f in ("plugin.json", *files)))


def wait(test, seconds=90, interval=0.5):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        try:
            if test():
                return True
        except (FileNotFoundError, sqlite3.OperationalError, IndexError, json.JSONDecodeError):
            pass
        time.sleep(interval)
    return False


class Checks:
    def __init__(self, folder):
        self.folder, self.failed, self.halted = folder, False, False
        folder.mkdir(parents=True)

    def say(self, line):
        print(line, flush=True)
        with (self.folder / "checks.log").open("a", encoding="utf8") as f:
            print(line, file=f)

    def check(self, name, test, must=False):
        try:
            good = bool(test())
        except Exception as exc:
            good = False
            name += " (" + type(exc).__name__ + ")"
        self.failed |= not good
        self.halted |= must and not good
        self.say(("PASS " if good else "FAIL ") + name)
        return good

    def finish(self):
        """Stop where the next step has nothing to stand on. Any other failure fails the run at its end."""
        if self.halted:
            raise RuntimeError("step failed")


# Hold the launcher until its PID belongs to a private job. All descendants,
# including detached watchers, then have a bounded lifetime even after cmd exits.
LAUNCH = """import subprocess, sys
if sys.stdin.buffer.read(1) != b'!':
    sys.exit(125)
sys.exit(subprocess.call(sys.argv[1:], stdin=subprocess.DEVNULL, timeout=290,
                         creationflags=subprocess.CREATE_NO_WINDOW))
"""


class Trees:
    def __init__(self):
        k = self.k = ctypes.WinDLL("kernel32", use_last_error=True)
        for fn in (k.OpenProcess, k.CreateJobObjectW, k.CreateFileW):
            fn.restype = ctypes.c_void_p
        self.jobs = {}

    def attach(self, pid):
        k = self.k
        job = ctypes.c_void_p(k.CreateJobObjectW(None, None))
        if not job:
            raise ctypes.WinError(ctypes.get_last_error())
        if pid in self.jobs:
            k.CloseHandle(job)
            raise RuntimeError("launcher PID reused")
        self.jobs[pid] = job
        process = ctypes.c_void_p(k.OpenProcess(0x101, False, pid))  # SET_QUOTA | TERMINATE
        try:
            if not process or not k.AssignProcessToJobObject(job, process):
                raise ctypes.WinError(ctypes.get_last_error())
        finally:
            if process:
                k.CloseHandle(process)

    def alive(self, pid):
        k = self.k
        process = ctypes.c_void_p(k.OpenProcess(0x101000, False, pid))
        if not process:
            if ctypes.get_last_error() == 87:  # No such PID.
                return False
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            yes = ctypes.c_int()
            if k.WaitForSingleObject(process, 0) == 0:
                return False
            for job in self.jobs.values():
                if not k.IsProcessInJob(process, job, ctypes.byref(yes)):
                    raise ctypes.WinError(ctypes.get_last_error())
                if yes.value:
                    return True
            return False
        finally:
            k.CloseHandle(process)

    def stop(self, pid):
        job = self.jobs[pid]
        if not self.k.TerminateJobObject(job, 125):
            raise ctypes.WinError(ctypes.get_last_error())
        self.k.CloseHandle(job)
        del self.jobs[pid]
        return True

    def hold(self, file):
        handle = self.k.CreateFileW(str(file), 0x80000000, 0, None, 3, 0, None)
        if handle == ctypes.c_void_p(-1).value:
            raise ctypes.WinError(ctypes.get_last_error())
        return ctypes.c_void_p(handle)


class Road(Checks):
    def __init__(self, account, args):
        super().__init__(Path("target/live-setup"))
        user, local, roaming = account
        self.home = user / ("." + SLUG)
        self.desktop = local / "Programs/Antigravity"
        self.agy = local / "agy/bin/agy.exe"
        self.menu, self.link = roaming / MENU, user / "Desktop" / LINK
        self.plugin = user / ".gemini/config/plugins" / SLUG
        self.config = self.home / "config"
        self.settings, self.store = self.config / "settings.json", self.config / "state.sqlite"
        self.journal = self.home / ("." + SLUG + "-install-journal.json")
        self.work = Path("target/live-files").resolve()
        self.old, self.new = self.work / "old", self.work / "new"
        self.args, self.trees = args, Trees()
        self.history = set()
        self.previous, self.saved, self.startup = None, None, True

    def run(self, label, argv, cwd=None, *, cut=False, refusal=None):
        self.say("STEP " + label)
        log = self.work / (label + ".log")
        with log.open("xb") as stream:
            p = subprocess.Popen([sys.executable, "-I", "-B", "-c", LAUNCH, *argv], cwd=cwd,
                                 creationflags=subprocess.CREATE_NO_WINDOW, stdin=subprocess.PIPE,
                                 stdout=stream, stderr=subprocess.STDOUT)
            try:
                self.trees.attach(p.pid)
                p.stdin.write(b"!")
                p.stdin.close()
                if cut:
                    seen = wait(lambda: p.poll() is not None or swapped(self.journal), 240, 0.02)
                    live = seen and p.poll() is None
                    self.trees.stop(p.pid)
                    p.wait(timeout=15)
                    self.check("interrupted after file swap", lambda: live and swapped(self.journal), must=True)
                    return
                code = p.wait(timeout=300)
            except BaseException:
                if p.pid in self.trees.jobs:
                    self.trees.stop(p.pid)
                if p.poll() is None:
                    p.kill()
                p.wait(timeout=15)
                raise
        self.check(f"{label} exit {code}", lambda: code == (1 if refusal else 0))
        if refusal:
            self.check(label + " diagnostic", lambda: refusal in log.read_bytes())

    def install(self, label, folder, *args, **options):
        self.run(label, ["cmd.exe", "/d", "/c", "Install.cmd", "-Silent", *args], folder, **options)

    def bootstrap(self, label, app, *args, **options):
        self.run(label, ["powershell.exe", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                         "-File", app / "scripts/bootstrap.ps1", *args], **options)

    def control(self, command, changes):
        code = ("import sys;sys.path.insert(0,sys.argv[1]);"
                "from antigravity_auto_resume.controlcli import main;sys.exit(main(sys.argv[2:]))")
        self.run(command + str(self.startup), [self.home / "runtime/python.exe", "-X", "disable-remote-debug",
                 "-B", "-c", code, self.home / "app/src", "--home", self.home, command, json.dumps(changes)])

    def entries(self, installed):
        self.check("Apps entry", lambda: (registry(APPS, "InstallLocation") == str(self.home)
                                         and str(self.home) in registry(APPS, "UninstallString"))
                   if installed else registry(APPS) is None)
        self.check("sign-in choice", lambda: str(self.home) in registry(RUN, NAME)
                   if installed and self.startup else registry(RUN, NAME) is None)
        self.check("protocol handler", lambda: str(self.home) in registry(PROTOCOL + r"\shell\open\command", "")
                   if installed else registry(PROTOCOL) is None)
        for name, path in (("Start menu", self.menu), ("Desktop", self.link)):
            self.check(name + " shortcut", lambda: path.is_file() if installed else not present(path))

    def data(self):
        # No file means the defaults. The first change writes it.
        self.check("settings", lambda: not present(self.settings) if self.saved is None
                   else read(self.settings) == self.saved)
        self.check("store integrity", lambda: query(self.store, "PRAGMA integrity_check") == [("ok",)])
        self.check("no conversations", lambda: records(self.store) == [])
        self.check("previous event records retained", lambda: self.history <= events(self.store))

    def active(self, native=True, restart=True):
        self.entries(True)
        source = (self.new if native else self.old) / "payload/app"
        program = "bin/antigravity-auto-resume.exe" if native else "scripts/plugin_setup.py"
        self.check("ownership marker", lambda: (self.home / (".owned-by-" + SLUG)).is_file())
        self.check("installed program", lambda: digest(self.home / "app" / program) == digest(source / program),
                   must=True)
        self.check("plugin payload", lambda: matches(self.plugin, source / "antigravity-plugin", native, self.home))
        self.check("journal cleared", lambda: not present(self.journal))
        self.check("installation complete", lambda: not present(self.home / ("." + SLUG + "-installing")))
        self.data()

        def running():
            pid, session, tick = heartbeat(self.store)
            return (tick and session and self.trees.alive(pid)
                    and (not restart or not self.previous or session != self.previous[1]))

        if self.check("live watcher heartbeat", lambda: wait(running), must=True):
            self.previous = heartbeat(self.store)
        if native:
            self.check("watcher layout 7 and mark", lambda: wait(lambda: layout(self.store) == LAYOUT))
        self.finish()
        self.history = events(self.store)
        self.say(f"Retaining {len(self.history)} event records")

    def update(self, label):
        self.check("watcher running at launch", lambda: self.trees.alive(self.previous[0]))
        self.install(label, self.new)
        self.active()

    def repair(self):
        # Move the verified plugin away, never recursively delete a path.
        self.plugin.rename(self.home.parent / "removed-live-plugin")
        self.run("setup-repair", [self.args.setup, "-Silent"])
        self.active()
        self.plugin.rename(self.home.parent / "removed-bootstrap-plugin")
        self.bootstrap("repair", self.home / "app")
        self.active(restart=False)
        contents = digest(self.settings)
        paths = (self.plugin, self.home / "app", self.home / "runtime", self.home / "plugin-history")
        before = [inventory(p) for p in paths]
        handle = self.trees.hold(self.plugin / "scripts/on_stop.exe")
        try:
            self.bootstrap("held", self.home / "app", refusal=b"Close the program using the plugin files")
        finally:
            self.trees.k.CloseHandle(handle)
        self.check("settings bytes unchanged", lambda: digest(self.settings) == contents)
        for p, expected in zip(paths, before):
            self.check(p.name + " unchanged", lambda: inventory(p) == expected)
        self.check("same watcher", lambda: heartbeat(self.store)[:2] == self.previous[:2])
        self.active(restart=False)

    def remove(self, purge):
        self.run("purge" if purge else "keep", [self.args.setup, "-Silent", "-Uninstall",
                                               *(["-Purge"] if purge else [])])
        self.entries(False)
        self.check("ownership marker removed", lambda: not present(self.home / (".owned-by-" + SLUG)))
        self.check("watcher exited", lambda: wait(lambda: not self.trees.alive(self.previous[0])))
        for path in (self.plugin, self.home / "app", self.home / "runtime", self.home / "uninstall"):
            self.check(path.name + " removed", lambda: not present(path))
        if purge:
            # Edited plugin history is deliberately outside the core's purge list.
            self.check("empty home removed or only history left", lambda: not present(self.home)
                       or {p.name for p in self.home.iterdir()} == {"plugin-history"})
        else:
            self.data()
            self.check("sign-in kept", lambda: (self.config / "sign-in-left.txt").read_text().strip() == "on")
        self.finish()

    def exercise(self):
        release = Path(__file__).resolve().parents[2] / "scripts/release.json"
        self.check("no agy", lambda: shutil.which("agy") is None and not present(self.agy), must=True)
        self.finish()
        trusted = self.check("published Standard SHA-256", lambda: pinned(self.args.published, read(release)))
        self.work.mkdir()
        with zipfile.ZipFile(self.args.archive) as z:
            z.extractall(self.new)
        if trusted:
            with zipfile.ZipFile(self.args.published) as z:
                z.extractall(self.old)
        self.desktop.mkdir(parents=True)
        (self.plugin.parents[2] / "antigravity").mkdir(parents=True)
        desktop = self.desktop / "Antigravity.exe"
        fixture = Path("target/desktop-fixture/Antigravity.exe")
        if not trusted or not present(fixture):
            self.say("Unsigned desktop refusal only. The installation sequence cannot run.")
            desktop.write_bytes(b"unsigned desktop fixture")
            for folder in ((self.old, self.new) if trusted else (self.new,)):
                self.install(folder.name + "-unsigned", folder, refusal=b"The Antigravity desktop app was not found.")
                self.entries(False)
                self.check("no home claimed", lambda: not present(self.home))
                self.check("no plugin installed", lambda: not present(self.plugin))
            self.check("signed desktop supplied for live installation", lambda: False, must=True)
            self.finish()
        # Only a real signed desktop can exercise the rest. Never run the fixture.
        shutil.copyfile(fixture, desktop)
        self.install("published", self.old, "-DesktopShortcut")
        self.active(False)
        self.control("update", EDIT)
        for key, value in EDIT.items():
            self.check(key, lambda: read(self.settings)[key] is value)
        self.startup = False
        self.control("startup", {"enabled": False})
        self.entries(True)
        self.finish()
        self.saved = read(self.settings)
        for turn in (1, 2):
            if self.check(f"published tick {turn}",
                          lambda: wait(lambda: next_tick(self.previous, heartbeat(self.store)))):
                self.previous = heartbeat(self.store)
        self.finish()
        self.history = events(self.store)
        self.update("upgrade")
        self.update("repeat")
        self.repair()
        self.check("watcher running before cut", lambda: self.trees.alive(self.previous[0]))
        self.install("interrupted", self.new, cut=True)
        self.finish()
        self.install("recover", self.new)
        self.active()
        # The installed version's own road back: the old installer cannot see this watcher, and would leave none running.
        self.bootstrap("return", self.home / "app", "-Force", "-ArchivePath", self.args.published)
        self.active(False)
        self.startup = True
        self.control("startup", {"enabled": True})
        self.entries(True)
        self.finish()
        self.update("forward")
        self.logs()
        self.remove(False)
        # Keep removes the root ownership marker. Install again before a real purge.
        self.install("reinstall", self.new, "-DesktopShortcut")
        self.active()
        self.logs()
        self.remove(True)

    def logs(self):
        for folder in (self.work, self.home / "logs"):
            for path in folder.glob("*.log"):
                try:
                    body = path.read_bytes().decode("utf8", "replace")
                    for key in ("USERPROFILE", "LOCALAPPDATA", "APPDATA", "USERNAME"):
                        if value := os.environ.get(key):
                            body = re.sub(re.escape(value), "<account>", body, flags=re.I)
                    copy = self.folder / path.name
                    if not copy.exists() or copy.read_bytes() != body.encode("utf8"):
                        copy.write_bytes(body.encode("utf8"))
                        print("LOG", path.name, flush=True)
                        for line in body.splitlines():
                            print("|", line)
                except OSError:
                    self.check("read " + path.name, lambda: False)

    def execute(self):
        try:
            self.exercise()
        except Exception as exc:
            trace = exc.__traceback__
            while trace.tb_next and trace.tb_next.tb_frame.f_code.co_filename == __file__:
                trace = trace.tb_next
            line = trace.tb_lineno
            self.check(f"stopped at line {line} ({type(exc).__name__})", lambda: False)
        finally:
            for pid in list(self.trees.jobs):
                self.check(f"stop tree {pid}", lambda: self.trees.stop(pid))
            self.logs()
        return int(self.failed)


def main():
    try:
        account = guard()
    except (RuntimeError, KeyError, OSError) as exc:
        print("Live setup refused:", str(exc) if isinstance(exc, RuntimeError) else type(exc).__name__)
        return 1
    parser = argparse.ArgumentParser()
    for name in ("archive", "setup", "published"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    return Road(account, args).execute()


if __name__ == "__main__":
    sys.exit(main())
