r"""Scan what a release is about to publish with Windows Defender, and fail unless Defender said it found nothing.

    python scripts/build/defender_scan.py --dist build/dist [--version 9.9.9]

Nothing we build is signed, so a heuristic is the likeliest thing to stop an installation (issue #80; PLAN risk 8). This
runs in the release's build job before the archives are kept for the publish job, and in rust.yml's package job on dev. It
scans both editions' archives, as files and unpacked, and both setup programs, with

    MpCmdRun.exe -Scan -ScanType 3 -File <path> -DisableRemediation

-DisableRemediation, by MpCmdRun's own help: nothing found is removed, archives are scanned, and file exclusions are
ignored - which GitHub's Windows image needs, as it excludes the whole of C:\ and D:\
(actions/runner-images images/windows/scripts/build/Configure-WindowsDefender.ps1).

Never a silent pass. It fails (exit 1) and says which where:
* a detection: the file's name, as Defender gives it;
* a file that was unpacked is no longer there after the scan: something on the machine took it away;
* no scanner, its service off, signatures older than MAX_AGE days after one try at an update, an error of the scanner, or
  an answer that is not its own "found no threats" - an exit code of 0 alone is not enough.

What it does not say: that another security program, or Defender with its cloud and behaviour checks on, will not stop a
file. This is a look at the files with one scanner's signatures.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT / "scripts" / "build") not in sys.path:
    sys.path.insert(0, str(ROOT / "scripts" / "build"))

import make_setup  # noqa: E402
import rust_release  # noqa: E402

NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
MAX_AGE = 7          # days: signatures older than this are out of date, and a scan with them says little
SCAN_SECONDS = 1800
CLEAN = "found no threats"
STATUS = ("$ErrorActionPreference = 'Stop'; Get-MpComputerStatus | Select-Object AMServiceEnabled, AntivirusEnabled, "
          "AMRunningMode, AntivirusSignatureAge, AntivirusSignatureVersion | ConvertTo-Json -Compress")


class ScanFailed(Exception):
    """The scan did not say that a file is clean; the message says why."""


def find_scanner() -> list:
    """MpCmdRun.exe as a command: the newest platform's, else the one Windows came with."""
    platforms = Path(os.environ.get("ProgramData", r"C:\ProgramData")) / "Microsoft" / "Windows Defender" / "Platform"
    found = [path for path in platforms.glob("*/MpCmdRun.exe") if re.match(r"\d", path.parent.name)]
    found.sort(key=lambda path: [int(part) for part in re.findall(r"\d+", path.parent.name)])
    inbox = Path(os.environ.get("ProgramFiles", r"C:\Program Files")) / "Windows Defender" / "MpCmdRun.exe"
    for path in found[::-1] + [inbox]:
        if path.is_file():
            return [str(path)]
    raise ScanFailed("Windows Defender's scanner (MpCmdRun.exe) is not on this machine, so nothing was scanned.")


def run(command: list, seconds: int) -> tuple:
    """(exit code, everything printed) of a console program; a ScanFailed where it cannot start or does not end."""
    try:
        done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                              encoding="utf-8", errors="replace", timeout=seconds, creationflags=NO_WINDOW)
    except subprocess.TimeoutExpired:
        raise ScanFailed("%s did not end within %d seconds." % (Path(command[0]).name, seconds))
    except OSError as error:
        raise ScanFailed("%s could not be started: %s" % (Path(command[0]).name, error))
    return done.returncode, done.stdout


def defender_status() -> dict:
    """What Defender says of itself (Get-MpComputerStatus)."""
    code, said = run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", STATUS], 300)
    try:
        return json.loads(said.strip().splitlines()[-1]) if code == 0 else _no_status(code, said)
    except (ValueError, IndexError):
        return _no_status(code, said)


def _no_status(code: int, said: str) -> dict:
    raise ScanFailed("Windows Defender does not answer (Get-MpComputerStatus, exit code %d), so nothing was scanned: %s"
                     % (code, said.strip()[-600:]))


def ready(scanner: list, status) -> str:
    """One line saying what scans; a ScanFailed where Defender is off or its signatures are out of date after one update."""
    now = status()
    for name in ("AMServiceEnabled", "AntivirusEnabled"):
        if now.get(name) is not True:
            raise ScanFailed("Windows Defender is off on this machine (%s is %r), so nothing was scanned." % (name, now.get(name)))
    updated = ""
    if not _age(now) <= 1:
        code, said = run(scanner + ["-SignatureUpdate"], 900)
        updated = " (updated now, exit code %d)" % code
        now = status()
        if not _age(now) <= MAX_AGE:
            raise ScanFailed("Windows Defender's signatures are out of date (%s days old, at most %d), and the update did not "
                             "bring newer ones (exit code %d): %s" % (now.get("AntivirusSignatureAge"), MAX_AGE, code,
                                                                     said.strip()[-600:]))
    return "Windows Defender, %s mode, signatures %s, %s days old%s" % (
        now.get("AMRunningMode"), now.get("AntivirusSignatureVersion"), now.get("AntivirusSignatureAge"), updated)


def _age(status: dict) -> float:
    age = status.get("AntivirusSignatureAge")
    return age if isinstance(age, int) and not isinstance(age, bool) and age >= 0 else float("inf")


def detections(said: str) -> list:
    """[(the threat's name, the file)] MpCmdRun listed: `Threat : <name>` and `<kind> : <path>` lines under it."""
    found, threat = [], "a threat"
    for line in said.splitlines():
        name, colon, value = line.partition(":")
        name, value = name.strip().lower(), value.strip()
        if not colon or not value:
            continue
        if name in ("threat", "threat name"):
            threat = value
        elif name in ("file", "containerfile", "webfile"):
            found.append((threat, value))
    return found


def scan(scanner: list, path: Path) -> None:
    """`path` (a file or a folder) scanned; a ScanFailed unless the scanner said it found no threats in it.

    The scanner is always handed the full path: the Defender service does the scan, and its working directory is not ours,
    so a relative path ends in 0x80508023 and exit code 2 (dev run 50645020388)."""
    code, said = run(scanner + ["-Scan", "-ScanType", "3", "-File", os.path.abspath(path), "-DisableRemediation"], SCAN_SECONDS)
    found = detections(said)
    if found:
        raise ScanFailed("Windows Defender names a file of this release:\n"
                         + "\n".join("  %s: %s" % (file, threat) for threat, file in found))
    if code != 0 or CLEAN not in said:
        raise ScanFailed("The scan of %s did not say it is clean (exit code %d):\n%s" % (path, code, said.strip()[-2000:]))


def check(dist: Path, version: str, scanner: list | None = None, status=defender_status, say=print) -> None:
    """Every file a release of `version` publishes from `dist`; a ScanFailed names the first that does not pass."""
    archives = [dist / rust_release.archive_name(edition, version) for edition in rust_release.EDITIONS]
    setups = [dist / make_setup.setup_name(edition, version) for edition in make_setup.EDITIONS]
    for path in archives + setups:
        if not path.is_file():
            raise ScanFailed("%s is not in %s, so it cannot be scanned." % (path.name, dist))
    scanner = scanner or find_scanner()
    say(ready(scanner, status))
    for path in archives + setups:
        scan(scanner, path)
        say("%s: no threats" % path.name)
    for path in archives:
        with tempfile.TemporaryDirectory(prefix="car-scan-") as folder:
            with zipfile.ZipFile(path) as bundle:
                names = [name for name in bundle.namelist() if not name.endswith("/")]
                bundle.extractall(folder)
            scan(scanner, Path(folder))
            gone = [name for name in names if not (Path(folder) / name).is_file()]
            if gone:
                raise ScanFailed("Something on this machine took away what %s unpacked:\n%s"
                                 % (path.name, "\n".join("  " + name for name in gone)))
        say("%s, unpacked: no threats in %d files" % (path.name, len(names)))


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--dist", type=Path, required=True)
    parser.add_argument("--version", help="the release's version; the manifest's when left out")
    args = parser.parse_args(argv)
    version = args.version or json.loads((ROOT / ".codex-plugin" / "plugin.json").read_text(encoding="utf-8"))["version"]
    try:
        check(args.dist, version)
    except ScanFailed as failed:
        # One line for the runner's own error box, then the whole of it.
        print("::error::Defender scan: " + str(failed).replace("\r", "").replace("\n", "%0A"), flush=True)
        print(failed, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
