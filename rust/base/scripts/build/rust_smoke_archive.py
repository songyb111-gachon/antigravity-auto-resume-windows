r"""Smoke-test a Rust-shaped archive's own bytes (v0.6.27 on), without installing anything on this machine.

scripts/build/smoke_archive.py hands an archive here when it is Rust-shaped (`rust_shaped`: the core
payload/app/bin/codex-auto-resume.exe and setup-handover.json at the root, no payload/app/src/auto_resume.py), so the
one command a release's verification runs - `python scripts/build/smoke_archive.py <zip> <version>` - smokes either kind:

    python scripts/build/smoke_archive.py build\dist\rust\CodexAutoResume-v0.6.27-alpha-win-x64.zip 0.6.27-alpha

For just the archive, PE and document checks, use rust_smoke_archive.py --inspect ZIP VERSION.
This mode starts no product and reads no machine registrations.

* the version: the manifest declares the expected version (as before), and every program of ours in the payload -
  the window, the MCP launcher and, new with the Rust payload, the core, its setup and link programs, the watcher host,
  car_core.dll, car-legacy's python.exe and pythonw.exe and (advanced) the measuring helper - carries a version
  resource with that version and the publisher (v0.6.26 checked the window and the launcher, the two it had);
* each program's subsystem: the core, the MCP launcher and car-legacy's python.exe are console programs, the window,
  the host, the setup and link programs, pythonw.exe and the helper windowless (GUI subsystem: no console of their own);
* the core answers in a scratch home, as the bundled interpreter's entry point did: its help, `status`, `pending`,
  `compat --live --json` (the bundled compatibility data validates and verifies nothing without evidence - v0.6.26's
  check) and `doctor`; no answer of any command may say a part is "not ported" or "not wired";
* the bridge answers `status` with the archive's version and edition; the MCP launcher, started as Codex starts it,
  answers the MCP handshake (initialize, tools/list) through the core and ends when its input closes;
* the link program runs a core command windowless and ends with the core's code (with the launch guard alone lifted
  for it; under the guard it starts nothing and the guard records the core it would have started);
* the watcher host starts the watcher of the scratch home (its single-instance mutex is that home's), puts no
  visible window on any screen while it runs (the scratch settings turn the icon, the cards and the toasts off), and
  ends with 0 when `codex-auto-resume.exe stop` asks it to; no console window opens during the link's or the host's run;
* the README the archive carries links only to what the archive carries or to GitHub at the release's tag, and
  the CHANGELOG it carries is this release's entry; Install.cmd, Uninstall.cmd and README.txt are at its root.

What it does NOT run: `install`, `uninstall`, `setup` or `activate`. In a Rust archive they write the user-wide
registrations (the Run value, the notification identity, the link handler, the Apps entry) through car-platform over
the real HKEY_CURRENT_USER, and a scratch home does not redirect that (src/rust/crates/car-bin/src/lib.rs: the installer
proofs use the stub core for this reason). smoke_archive.py could remap HKEY_CURRENT_USER because the archive's own
interpreter ran its bootstrap in-process; a Rust program cannot be remapped from outside, and the product's entry
points never call car-platform's CAR_NO_REAL_REGISTRY private hive (only the test stub does). Those writers are proved
by tests/test_rust_install.py's installer proofs (a registry stand-in, rust.yml's package job) and by the live
acceptance (docs/LIVE_ACCEPTANCE.md). The commands this run does start only read the registry.

Nothing reaches this machine's own state: every child runs in a workspace under %TEMP% - the profile, APPDATA,
LOCALAPPDATA (where no engine is), CODEX_HOME, TEMP, the product's Desktop and the home are folders of the workspace,
every CODEX_AUTO_RESUME_* and CAR_* variable of the calling shell is dropped, and every guard the Rust programs know is
set: CAR_NO_REAL_ENGINE (no engine or app of this PC is found, listed or started), CAR_NO_REAL_IPC (the Desktop's pipe
is refused), CAR_NO_REAL_POWER, LAUNCH, PROCESSES, SECRETS, NETWORK and TOAST, CAR_NO_REAL_REGISTRY (a folder of the
workspace), and CODEX_AUTO_RESUME_CODEX_EXE names a codex.exe that does not exist. Every child is started with
CREATE_NO_WINDOW, and only the processes this run started are ever stopped. And the run checks itself as
smoke_archive.py does: this machine's registrations - the same ones, plus the two Apps entries - are read, read only,
before and after, however the run ended, and any difference fails it.
"""
from __future__ import annotations

import ctypes
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import traceback
import zipfile

SELF = Path(__file__).resolve()
ROOT = SELF.parents[2]
if str(SELF.parent) not in sys.path:
    sys.path.insert(0, str(SELF.parent))

import smoke_archive as base  # noqa: E402

# smoke_archive's own tripwire, held here: _conclude points smoke_archive.conclude at this file's machine_state.
_BASE_MACHINE_STATE = base.machine_state

CORE = "payload/app/bin/codex-auto-resume.exe"
MARKER = "setup-handover.json"
SCRIPT = "payload/app/src/auto_resume.py"
MANIFEST = "payload/app/.codex-plugin/plugin.json"
LAUNCHERS = ("Install.cmd", "Uninstall.cmd", "README.txt")
README = "payload/app/README.md"
CHANGELOG = "payload/app/docs/CHANGELOG.md"
REPOSITORY_URL = "https://github.com/songyb111-gachon/codex-auto-resume-windows"
PUBLISHER = "songyb111-gachon"
PRODUCT = "Codex Auto Resume"

CONSOLE, GUI = 3, 2
# Every program of ours in the payload: its subsystem (IMAGE_SUBSYSTEM_WINDOWS_CUI / _GUI) and what it is. A program
# whose subsystem is GUI opens no console window of its own wherever it is started.
PROGRAMS = {
    "payload/CodexAutoResumeSettings.exe": (GUI, "the window"),
    "payload/app/mcp/codex-auto-resume-mcp.exe": (CONSOLE, "the MCP launcher"),
    CORE: (CONSOLE, "the core"),
    "payload/app/bin/codex-auto-resume-setup.exe": (GUI, "the setup program"),
    "payload/app/bin/codex-auto-resume-link.exe": (GUI, "the link program"),
    "payload/app/bin/CodexAutoResume.exe": (GUI, "the watcher host"),
    "payload/app/bin/car_core.dll": (GUI, "the core the host loads"),
    "payload/runtime/python.exe": (CONSOLE, "car-legacy (python.exe)"),
    "payload/runtime/pythonw.exe": (GUI, "car-legacy (pythonw.exe)"),
}
ADVANCED_PROGRAMS = {"payload/app/bin/codex-auto-resume-measure.exe": (GUI, "the measuring helper")}

# The guards the Rust programs read (car-platform realengine/ipc_pipe and the corefix guards), all set for every child.
SWITCHES = ("CAR_NO_REAL_ENGINE", "CAR_NO_REAL_POWER", "CAR_NO_REAL_LAUNCH", "CAR_NO_REAL_PROCESSES",
            "CAR_NO_REAL_SECRETS", "CAR_NO_REAL_NETWORK", "CAR_NO_REAL_TOAST", "CAR_NO_REAL_IPC")
REGISTRY_GUARD = "CAR_NO_REAL_REGISTRY"
CODEX_EXE = "CODEX_AUTO_RESUME_CODEX_EXE"
# Folders every child's per-user variables name; each must lie inside the workspace.
REDIRECTED = base.REDIRECTED + ("TEMP", "TMP", REGISTRY_GUARD, CODEX_EXE)
# The settings the scratch home starts with: no icon, no card, no toast - the host's run shows nothing.
QUIET_SETTINGS = {"show_tray": False, "notification_card": False, "notifications": False}
# Words an answer of a part that is not there yet carries (car-bin seam.rs, car-control host.rs).
NOT_THERE = re.compile(r"not[ _]ported|not wired", re.IGNORECASE)
APPS_ROOT = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
APPS_KEYS = ("CodexAutoResume", "CodexAutoResumeAdvanced")
CONSOLE_CLASSES = ("ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS")
NO_WINDOW = 0x08000000
HOST_START_SECONDS = 60
HOST_STOP_SECONDS = 30


def rust_shaped(names) -> bool:
    """A Rust-shaped archive, by what it holds (never by its version): the core and the handover marker, no entry
    script of the Python payload. `names` is the archive's member names (or a path to the archive)."""
    if isinstance(names, (str, os.PathLike)):
        try:
            with zipfile.ZipFile(names) as bundle:
                names = bundle.namelist()
        except (OSError, zipfile.BadZipFile, ValueError):
            return False
    names = set(names)
    return CORE in names and MARKER in names and SCRIPT not in names


# ------------------------------------------------------------------ what the run reads of this machine
def machine_state() -> dict:
    """smoke_archive's tripwire, and the two Apps entries a Rust setup writes: read only."""
    import winreg
    state = _BASE_MACHINE_STATE()
    for name in APPS_KEYS:
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, APPS_ROOT + "\\" + name, 0, winreg.KEY_READ) as key:
                found = {}
                for value in ("DisplayVersion", "InstallLocation", "UninstallString"):
                    try:
                        found[value] = winreg.QueryValueEx(key, value)[0]
                    except FileNotFoundError:
                        pass
                state["Apps entry " + name] = found
        except FileNotFoundError:
            state["Apps entry " + name] = None
    return state


def environment(workspace, base_env) -> dict:
    """The environment every program of the archive runs in: smoke_archive's redirected folders, TEMP too, no
    variable of the calling shell's for Codex Auto Resume or for the guards, and every guard set."""
    workspace = Path(workspace)
    kept = {name: value for name, value in base.child_environment(workspace, base_env).items()
            if not name.upper().startswith("CAR_")}
    kept.update({name: "1" for name in SWITCHES})
    kept[REGISTRY_GUARD] = str(workspace / "registry")
    kept[CODEX_EXE] = str(workspace / "no-codex" / "codex.exe")
    kept["TEMP"] = kept["TMP"] = str(workspace / "temp")
    return kept


# The one guard a child may be started without, and only the link program (Integration 16): seat guardfix's
# CAR_NO_REAL_LAUNCH refuses every start that outlives its caller's own start - the link handler's core among them - so
# the link is run under it (refused and recorded, nothing started) and once more with it lifted alone (the archive's
# own core, started by the link, answers `status` in the scratch home under every other guard).
LIFTABLE = "CAR_NO_REAL_LAUNCH"
LINK_PROGRAM = "codex-auto-resume-link.exe"


def environment_problems(env, workspace, lifted=()) -> list:
    """Why `env` may not be handed to a program of the archive; empty when it may. `lifted` names the guards this
    child runs without (LIFTABLE alone; `Run.program` allows it to the link program alone)."""
    problems = []
    for name in REDIRECTED:
        value = env.get(name)
        if not value or not base._inside(value, workspace):
            problems.append("%s is not inside %s" % (name, workspace))
    for name in lifted:
        if name != LIFTABLE:
            problems.append("%s may not be lifted" % name)
        elif env.get(name):
            problems.append("%s is lifted but set" % name)
    for name in SWITCHES:
        if name not in lifted and not env.get(name):
            problems.append("%s is not set" % name)
    if Path(env.get(CODEX_EXE) or "").exists():
        problems.append("%s names a file that exists" % CODEX_EXE)
    return problems


def write_runtime_record(home: Path) -> None:
    """`runtime.json` as car-bin's setup (install_launcher) writes it for an installation that is not Codex's plugin
    copy: the host's launcher will not start a watcher without it ("cannot read runtime.json; not starting")."""
    record = {"mode": "local", "plugin_name": "codex-auto-resume", "plugin_root": str(home / "app"), "home": str(home)}
    (home / "runtime.json").write_text(json.dumps(record, indent=2), encoding="utf-8")


# ------------------------------------------------------------------ the programs' images
def subsystem(path) -> tuple:
    """(subsystem, is a DLL) from the PE header."""
    data = Path(path).read_bytes()[:4096]
    if data[:2] != b"MZ":
        raise ValueError("not a Windows program")
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe:pe + 4] != b"PE\0\0":
        raise ValueError("no PE header")
    characteristics = struct.unpack_from("<H", data, pe + 22)[0]
    return struct.unpack_from("<H", data, pe + 24 + 68)[0], bool(characteristics & 0x2000)


def version_resources(paths) -> dict:
    """{path: (FileVersion, ProductVersion, ProductName, CompanyName)} as Windows' own reader gives them."""
    system_root = os.environ.get("SystemRoot", r"C:\Windows")
    powershell = Path(system_root) / "System32" / "WindowsPowerShell" / "v1.0" / "powershell.exe"
    script = ("$ErrorActionPreference='Stop'\n"
              "foreach ($p in ($env:CAR_PROGRAMS -split '\\|')) {\n"
              "  $i = [Diagnostics.FileVersionInfo]::GetVersionInfo($p)\n"
              "  Write-Output ($p + '|' + $i.FileVersion + '|' + $i.ProductVersion + '|' + $i.ProductName + '|'"
              " + $i.CompanyName)\n"
              "}\n")
    done = subprocess.run([str(powershell), "-NoProfile", "-NonInteractive", "-Command", script],
                          env=dict(os.environ, CAR_PROGRAMS="|".join(str(p) for p in paths)),
                          capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120,
                          stdin=subprocess.DEVNULL, creationflags=NO_WINDOW)
    found = {}
    for line in done.stdout.splitlines():
        parts = line.strip().split("|")
        if len(parts) == 5:
            found[os.path.normcase(parts[0])] = tuple(parts[1:])
    return found


def version_problem(fields, expected) -> str | None:
    """Why a program's version resource is not this release's, or None. The fields are the tag's for the window and
    the launcher (v0.6.26's check): file version MAJOR.MINOR.PATCH.0, product version as the manifest writes it."""
    if not fields or not any(fields):
        return "no version resource"
    file_version, product_version, product, company = fields
    want = expected.split("-")[0] + ".0"
    problems = []
    if file_version != want:
        problems.append("file version %r, not %r" % (file_version, want))
    if product_version != expected:
        problems.append("product version %r, not %r" % (product_version, expected))
    if product != PRODUCT:
        problems.append("product %r" % product)
    if company != PUBLISHER:
        problems.append("publisher %r" % company)
    return "; ".join(problems) or None


# ------------------------------------------------------------------ the screen, read only
def _user32():
    from ctypes import wintypes
    user32 = ctypes.WinDLL("user32")
    user32.EnumWindows.argtypes = [ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM), wintypes.LPARAM]
    user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    user32.IsWindowVisible.argtypes = [wintypes.HWND]
    user32.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
    user32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
    return user32


def visible_windows() -> dict:
    """{hwnd: (pid, class, title)} of every visible top-level window, read only."""
    from ctypes import wintypes
    user32 = _user32()
    found = {}

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(hwnd, _):
        if user32.IsWindowVisible(hwnd):
            pid = wintypes.DWORD()
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
            cls, title = ctypes.create_unicode_buffer(256), ctypes.create_unicode_buffer(256)
            user32.GetClassNameW(hwnd, cls, 256)
            user32.GetWindowTextW(hwnd, title, 256)
            found[int(hwnd or 0)] = (pid.value, cls.value, title.value)
        return True

    user32.EnumWindows(each, 0)
    return found


def new_windows(before, now, pids) -> list:
    """The windows in `now` not in `before` that a run put up: one of `pids`' own, or a console window."""
    return ["%s (pid %d, %r)" % (cls, pid, title) for hwnd, (pid, cls, title) in sorted(now.items())
            if hwnd not in before and (pid in pids or cls in CONSOLE_CLASSES)]


# ------------------------------------------------------------------ the documents
LINK = re.compile(r"""(?:\]\(\s*<?|\b(?:src|href)\s*=\s*["']|^\[[^\]\n]+\]:[ \t]*)([^)\s"'>]+)""", re.MULTILINE)


def link_problems(text, folder, carried, release, tree=None) -> list:
    """Each link of a document the archive carries that leads nowhere: a relative one whose target the archive does
    not carry (`carried`: member names, `folder`: the document's folder in the archive), or one into the repository
    that is not at this release's tag (`tree`: the repository's root, where its path must exist)."""
    problems = []
    prefix = REPOSITORY_URL + "/"
    for target in LINK.findall(text):
        if target.startswith("#") or target.startswith("mailto:"):
            continue
        if target.startswith(prefix):
            rest = target[len(prefix):]
            match = re.match(r"(blob|raw|tree)/([^/]+)/([^#?]+)", rest)
            if not match:
                continue
            if not match.group(2).startswith("v"):
                continue  # a branch (the repository's README names main's pages; the whole changelog's page)
            if match.group(2) != "v" + release:
                problems.append("%s is not at the tag v%s" % (target, release))
            elif tree is not None and not (Path(tree) / match.group(3)).exists():
                problems.append("%s names %s, which the tree does not have" % (target, match.group(3)))
            continue
        if re.match(r"[A-Za-z][A-Za-z0-9+.-]*:", target):
            continue
        path = re.match(r"([^#?]*)", target).group(1)
        if not path:
            continue
        joined = os.path.normpath(os.path.join(folder, path)).replace("\\", "/")
        if joined not in carried and not any(name.startswith(joined + "/") for name in carried):
            problems.append("%s leads nowhere in the archive" % target)
    return problems


def changelog_problem(text, release) -> str | None:
    headings = re.findall(r"(?m)^## v(\S+)", text)
    if headings != [release]:
        return "its entries are %s, not this release's alone (v%s)" % (headings, release)
    return None


# ------------------------------------------------------------------ the run
class Run:
    def __init__(self, workspace: Path, expected: str):
        self.workspace = workspace
        self.expected = expected
        self.failures = []
        self.started = []  # every process this run started: the only ones it may stop

    def check(self, name, ok, detail=""):
        print("%-72s %s" % (name, "ok" if ok else "FAILED"))
        if not ok:
            self.failures.append("%s: %s" % (name, str(detail)[-900:]))
        return ok

    def program(self, argv, env, *, stdin=b"", timeout=120, lifted=()):
        if lifted and Path(argv[0]).name != LINK_PROGRAM:
            raise RuntimeError("refused to start %s without %s: only the link program is" % (argv[0], ", ".join(lifted)))
        problems = environment_problems(env, self.workspace, lifted)
        if problems:
            raise RuntimeError("refused to start %s: %s" % (argv[0], "; ".join(problems)))
        done = subprocess.run([str(a) for a in argv], env=env, input=stdin, capture_output=True, timeout=timeout,
                              creationflags=NO_WINDOW, cwd=str(self.workspace))
        out = done.stdout.decode("utf-8", "replace") + done.stderr.decode("utf-8", "replace")
        return done.returncode, done.stdout.decode("utf-8", "replace"), out

    def stop_started(self):
        for process in self.started:
            if process.poll() is None:
                process.kill()
                try:
                    process.wait(10)
                except subprocess.TimeoutExpired:
                    pass


def inspect_archive(archive: Path, run: Run):
    """Static archive and PE checks. No product, registry, watcher or Codex access."""
    workspace, expected, check = run.workspace, run.expected, run.check
    with zipfile.ZipFile(archive) as bundle:
        names = bundle.namelist()
        bundle.extractall(workspace / "unpacked")
    unpacked = workspace / "unpacked"
    payload = unpacked / "payload"
    check("the archive is Rust-shaped (the core and setup-handover.json, no auto_resume.py)", rust_shaped(names))
    manifest = json.loads((unpacked / MANIFEST).read_text(encoding="utf-8-sig"))
    check("the manifest declares the expected version", manifest.get("version") == expected,
          "manifest says %s" % manifest.get("version"))
    marker = json.loads((unpacked / MARKER).read_text(encoding="utf-8"))
    edition = marker.get("edition")
    check("the handover marker names this version and an edition",
          marker.get("version") == expected and edition in ("standard", "advanced"), json.dumps(marker))
    for name in LAUNCHERS:
        check("%s is at the archive's root" % name, name in names)
    programs = dict(PROGRAMS, **(ADVANCED_PROGRAMS if edition == "advanced" else {}))
    if edition == "standard":
        for name in ADVANCED_PROGRAMS:
            check("the standard archive carries no %s" % name, name not in names)
    missing = [name for name in programs if name not in names]
    check("every program of ours is in the payload", not missing, ", ".join(missing))
    present = [name for name in programs if name in names]
    wrong = []
    for name in present:
        want, what = programs[name]
        try:
            kind, dll = subsystem(unpacked / name)
        except (OSError, ValueError) as exc:
            wrong.append("%s: %s" % (name, exc))
            continue
        if kind != want or dll != name.endswith(".dll"):
            wrong.append("%s (%s): subsystem %d%s, wanted %d" % (name, what, kind, " DLL" if dll else "", want))
    check("each program's subsystem (windowless ones open no console)", not wrong, "; ".join(wrong))
    resources = version_resources([unpacked / name for name in present])
    unversioned = []
    for name in present:
        problem = version_problem(resources.get(os.path.normcase(str(unpacked / name))), expected)
        if problem:
            unversioned.append("%s: %s" % (name, problem))
    check("every program carries this version and the publisher", not unversioned, "; ".join(unversioned))
    carried = set(names)
    readme = (unpacked / README).read_text(encoding="utf-8")
    tree = ROOT if (ROOT / ".git").exists() else None
    problems = link_problems(readme, "payload/app", carried, expected, tree)
    check("the README links only to what the archive carries or to the tag", not problems, "; ".join(problems))
    changelog = (unpacked / CHANGELOG).read_text(encoding="utf-8")
    problem = changelog_problem(changelog, expected)
    problems = link_problems(changelog, "payload/app/docs", carried, expected, tree)
    check("the CHANGELOG is this release's entry and its links lead somewhere", problem is None and not problems,
          "; ".join(filter(None, [problem] + problems)))
    return unpacked, payload, edition, present, resources


def main(argv=None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    if len(argv) == 3 and argv[0] == "--inspect":
        with tempfile.TemporaryDirectory(prefix="car-smoke-inspect-") as scratch:
            run = Run(Path(scratch), argv[2])
            inspect_archive(Path(argv[1]), run)
            for failure in run.failures:
                print("FAILED " + failure)
            return 1 if run.failures else 0
    if len(argv) != 2 or argv[0].startswith("--"):
        raise SystemExit("usage: rust_smoke_archive.py [--inspect] ARCHIVE VERSION")
    archive, expected = Path(argv[0]), argv[1]
    before = machine_state()
    workspace = Path(tempfile.mkdtemp(prefix="car-smoke-rust-"))
    run = Run(workspace, expected)
    check = run.check
    try:
        unpacked, payload, edition, present, resources = inspect_archive(archive, run)
        # The scratch installation: the payload's contents at the home, as an install puts them; the record `setup`
        # writes beside them (runtime.json, which the host's launcher reads first - its file part only, none of setup's
        # registrations); and quiet settings.
        home = workspace / "home"
        shutil.copytree(payload, home)
        write_runtime_record(home)
        (home / "config").mkdir(parents=True, exist_ok=True)
        (home / "config" / "settings.json").write_text(json.dumps(QUIET_SETTINGS), encoding="utf-8")
        env = environment(workspace, os.environ)
        for name in ("USERPROFILE", "APPDATA", "LOCALAPPDATA", "CODEX_HOME", base.DESKTOP_ENV, "TEMP",
                     REGISTRY_GUARD):
            Path(env[name]).mkdir(parents=True, exist_ok=True)
        check("every child's environment stays in the workspace, every guard set",
              not environment_problems(env, workspace), "; ".join(environment_problems(env, workspace)))
        # Both parsers refuse an unknown switch before contacting a peer or loading the core.
        for program in (home / "CodexAutoResumeSettings.exe", home / "app/bin/CodexAutoResume.exe"):
            code, _, both = run.program([program, "--unknown-release-probe"], env)
            check(program.name + " refuses an unknown switch before startup", code == 2, "exit %s %s" % (code, both))
        core = home / "app" / "bin" / "codex-auto-resume.exe"
        said = []

        def cli(*words, **kwargs):
            code, out, both = run.program([core] + list(words), env, **kwargs)
            said.append(("codex-auto-resume.exe " + " ".join(map(str, words)), both))
            return code, out, both

        code, out, both = cli("-h")
        check("the core answers its help", code == 0 and "usage:" in out, both)
        code, out, both = cli("--home", home, "--quiet", "status")
        check("status reads the scratch home", code == 0 and re.search(r"(?m)^watcher\s+: not running", out), both)
        code, out, both = cli("--home", home, "pending")
        check("pending answers", code == 0, both)
        code, out, both = cli("--home", home, "--quiet", "compat", "--live", "--json")
        try:
            view = json.loads(out[out.index("{"):])
        except ValueError:
            view = {}
        capabilities = view.get("capabilities") or {}
        check("the core accepts the bundled compatibility data",
              code == 0 and (view.get("data") or {}).get("bundled") == "ok", both)
        check("the bundled compatibility data verifies nothing without evidence",
              bool(capabilities) and all(c.get("state") != "VERIFIED" for c in capabilities.values()), both)
        code, out, both = cli("--home", home, "doctor")
        check("doctor answers (no engine here)", code in (0, 1) and "codex.exe" in out, both)
        code, out, both = cli("bridge", "--home", home, "status")
        try:
            answer = json.loads(out)
        except ValueError:
            answer = {}
        status = answer.get("status") or {}
        check("the bridge answers status with this version and edition",
              code == 0 and answer.get("ok") is True and status.get("version") == expected
              and status.get("edition") == edition and status.get("watcher_running") is False, both)

        launcher = home / "app" / "mcp" / "codex-auto-resume-mcp.exe"
        requests = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize",
             "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                        "clientInfo": {"name": "car-smoke", "version": "0"}}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
        ]
        stdin = "".join(json.dumps(r) + "\n" for r in requests).encode("utf-8")
        code, out, both = run.program([launcher], dict(env, CODEX_AUTO_RESUME_PLUGIN_HOME=str(home)), stdin=stdin)
        said.append(("codex-auto-resume-mcp.exe", both))
        replies = {}
        for line in out.splitlines():
            try:
                reply = json.loads(line)
            except ValueError:
                continue
            if isinstance(reply, dict) and "id" in reply:
                replies[reply["id"]] = reply
        info = ((replies.get(1) or {}).get("result") or {}).get("serverInfo") or {}
        tools = ((replies.get(2) or {}).get("result") or {}).get("tools") or []
        check("the MCP launcher answers the handshake through the core and ends with its input",
              code == 0 and bool(info.get("name")) and bool(tools), both)

        link = home / "app" / "bin" / "codex-auto-resume-link.exe"
        screen = visible_windows()
        record = workspace / "launches.txt"
        guarded = dict(env, **{LIFTABLE: str(record)})
        code, _, both = run.program([link, "--home", home, "--quiet", "status"], guarded)
        recorded = record.read_text(encoding="utf-8", errors="replace") if record.exists() else ""
        check("the link program under the launch guard starts nothing and says the core it would start",
              code != 0 and recorded.startswith("start\t") and "codex-auto-resume.exe" in recorded
              and "status" in recorded, "code %s; recorded %r; %s" % (code, recorded, both))
        lifted = {name: value for name, value in env.items() if name != LIFTABLE}
        code, _, both = run.program([link, "--home", home, "--quiet", "status"], lifted, lifted=(LIFTABLE,))
        put_up = new_windows(screen, visible_windows(), set())
        check("the link program runs a core command windowless and ends with its code", code == 0, both)
        check("no console window opened during the link's run", not put_up, "; ".join(put_up))

        host = home / "app" / "bin" / "CodexAutoResume.exe"
        problems = environment_problems(env, workspace)
        if problems:
            raise RuntimeError("refused to start the host: " + "; ".join(problems))
        screen = visible_windows()
        process = subprocess.Popen([str(host), "--home", str(home), "run"], env=env, cwd=str(workspace),
                                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                   creationflags=NO_WINDOW)
        run.started.append(process)
        running, put_up, deadline = False, [], time.monotonic() + HOST_START_SECONDS
        while time.monotonic() < deadline and process.poll() is None:
            put_up += [w for w in new_windows(screen, visible_windows(), {process.pid}) if w not in put_up]
            code, out, _ = run.program([core, "bridge", "--home", home, "status"], env)
            try:
                running = json.loads(out)["status"]["watcher_running"] is True
            except (ValueError, KeyError, TypeError):
                running = False
            if running:
                break
            time.sleep(0.5)
        check("the watcher host starts the scratch home's watcher", running,
              "exit code %s; log: %s" % (process.poll(), _log_tail(home)))
        for _ in range(6):  # a few looks while it runs
            put_up += [w for w in new_windows(screen, visible_windows(), {process.pid}) if w not in put_up]
            time.sleep(0.5)
        code, out, both = cli("--home", home, "stop")
        try:
            ended = process.wait(HOST_STOP_SECONDS)
        except subprocess.TimeoutExpired:
            ended = None
        put_up += [w for w in new_windows(screen, visible_windows(), {process.pid}) if w not in put_up]
        check("the host ends with 0 when stop asks it to", ended == 0 and code == 0,
              "stop said %r (code %s); host exit %s; log: %s" % (out.strip(), code, ended, _log_tail(home)))
        check("the host put no window on the screen and no console opened", not put_up, "; ".join(put_up))

        quoted = ["%s: %s" % (what, line.strip()) for what, both in said for line in both.splitlines()
                  if NOT_THERE.search(line)]
        check("no answer says a part is not ported or not wired", not quoted, "; ".join(quoted))
        print()
        for name in present:
            fields = resources.get(os.path.normcase(str(unpacked / name)))
            print("version resource: %-48s %s" % (name, "|".join(fields) if fields and any(fields) else "(none)"))
    except Exception:
        run.failures.append("the run stopped on an unexpected error, before its remaining checks:\n%s"
                            % traceback.format_exc().rstrip())
    except BaseException as interruption:
        run.failures.append("the run was interrupted (%s) before its remaining checks" % type(interruption).__name__)
        raise
    finally:
        run.stop_started()
        _conclude(before, run.failures, workspace)
    return 1 if run.failures else 0


def _log_tail(home, lines=6) -> str:
    """The last lines of the watcher's log and of the host's start trace (launcher.log, errors.log), for a failure."""
    said = []
    for name in ("auto-resume.log", "launcher.log", "errors.log"):
        for folder in (Path(home) / "logs", Path(home)):
            try:
                text = (folder / name).read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue
            said.append("%s: %s" % (name, " | ".join(text.splitlines()[-lines:])))
            break
    return "; ".join(said) or "(no log)"



def _conclude(before, failures, workspace):
    """smoke_archive.conclude over this run's tripwire (machine_state above)."""
    original = base.machine_state
    base.machine_state = machine_state
    try:
        for _ in range(20):  # a host that has just ended may hold its log for a moment
            shutil.rmtree(workspace, ignore_errors=True)
            if not workspace.exists():
                break
            time.sleep(0.5)
        base.conclude(before, failures, workspace)
    finally:
        base.machine_state = original


if __name__ == "__main__":
    sys.exit(main())
