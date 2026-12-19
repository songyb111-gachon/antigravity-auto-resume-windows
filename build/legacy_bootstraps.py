"""Prove that every bootstrap already installed on people's machines takes this release.

An installation updates itself with the copy of scripts/bootstrap.ps1 it was installed with,
never with this one: the settings window runs <home>\\app\\scripts\\bootstrap.ps1
(gui/DashboardMaintenance.cs). That copy names the archive it downloads from its own
scripts/release.json and checks what arrives with its own Test-Archive, and neither can be
changed any more. So a release that renamed the standard archive, dropped an entry an old
Test-Archive requires, or added one it refuses would be a release every installed copy stops
updating to - and no test of this tree's bootstrap would notice, because this tree's bootstrap
is not the one that runs.

For every tag from v0.1.0, this app's first release (FIRST), up to the version being built, this
takes out of git - no network, and nothing of the working tree - that tag's own

  * statement that names the archive, run against that tag's release.json for this version:
    it has to be the name the build wrote;
  * Test-Archive, run on the archive the build wrote: it has to accept it.

A tag whose release.json knows the advanced edition (every one of this app's) is held to the
advanced archive the same way, with its Test-Archive asked for that edition: an advanced installation
updates within its edition. With --standard-only - a release that carries the standard edition alone,
as the maintainer decided for the first ones on 2026-12-13, while no advanced edition of this app has
been published and no advanced installation exists to update - each is held to the standard archive
alone.

The first release has no bootstrap before it: building a version of FIRST's line - v0.1.0 or one of
its pre-releases - in a full checkout with no tag before it, there is nothing to check, and this says
so. Any other version with no tag before it is a checkout without its tags, and fails.

Run in the release build job after the archives are built, with the tags fetched:

    python build/legacy_bootstraps.py [--standard-only] [--dist build/dist]

The old code runs in Windows PowerShell 5.1, which is what the settings window starts it with.
tests/test_legacy_bootstraps.py runs the same checks on archives made for the purpose.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import make_release  # noqa: E402

NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)     # no console window under a parent with none
# This app's first release, whose bootstrap is the first that fetches an archive of it: 0.1.0 starts
# its own version line (plans/DECISIONS.md, 2026-12-08). Codex Auto Resume, whose v0.6.26 this app
# began from, counted from its v0.5.2; none of its tags is this app's, and none is in this repository.
FIRST = (0, 1, 0)
# How this project tags a release: vMAJOR.MINOR.PATCH, or a pre-release with -alpha or -beta
# after it (v0.6.9-alpha, v0.6.11-beta) - the two words scripts/bootstrap.ps1 accepts - and a
# stage's later pre-releases numbered from 2 to 999 with no leading zero (v0.6.11-beta.2), the
# plain word being its first. In ASCII digits as it takes them: \d would take any script's.
# Anything else is not a release of ours. Always applied with fullmatch (tests/test_version_rule.py).
TAG = re.compile(r"v([0-9]+)\.([0-9]+)\.([0-9]+)(?:-(alpha|beta)(?:\.([2-9]|[1-9][0-9]{1,2}))?)?")
# Where each stage sorts among its version's builds: alpha, then beta, then the release.
STAGES = {"alpha": 0, "beta": 1, None: 2}
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")

# Each case is one tag's bootstrap asked about one edition's archive. Every function the script
# defines is defined - definitions only, nothing of the script runs - in a scope of its own, so
# one tag's functions never answer for another's. The naming statement is found by what it is
# rather than by its line, and run the way the script runs it: with its own release.json read as
# its Read-Json reads it, and the version under both names a bootstrap has given it ($version to
# v0.5.7, $target from v0.6.0). From v0.6.11 it also reads the edition the run settled on.
PROBE = r"""
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0
$answers = @()
foreach ($case in (ConvertFrom-Json (Get-Content -LiteralPath $env:CAR_CASES -Raw -Encoding UTF8))) {
    $answers += & {
        param($case)
        $answer = [ordered]@{ index = $case.index; edition = $case.edition; stage = 'parse'
                              name = $null; error = $null }
        try {
            $errors = $null
            $ast = [System.Management.Automation.Language.Parser]::ParseFile($case.script, [ref]$null, [ref]$errors)
            if ($errors -and $errors.Count) { throw 'its bootstrap.ps1 does not parse' }
            foreach ($node in $ast.FindAll({ param($n)
                    $n -is [System.Management.Automation.Language.FunctionDefinitionAst] }, $true)) {
                Invoke-Expression $node.Extent.Text
            }
            $answer.stage = 'name'
            $naming = @($ast.FindAll({ param($n)
                    $n -is [System.Management.Automation.Language.AssignmentStatementAst] -and
                    $n.Left.Extent.Text -eq '$name' -and $n.Right.Extent.Text -like '*{version}*' }, $true))
            if ($naming.Count -ne 1) {
                throw ('it has ' + $naming.Count + ' statements that name the archive, not one')
            }
            $release = Get-Content -LiteralPath $case.release -Raw -Encoding UTF8 | ConvertFrom-Json
            $version = $case.version
            $target = $case.version
            $targetEdition = $case.edition
            Invoke-Expression $naming[0].Extent.Text
            $answer.name = $name
            $answer.stage = 'contents'
            if ($case.edition -eq 'standard') { Test-Archive -Zip $case.archive -Version $case.version }
            else { Test-Archive -Zip $case.archive -Version $case.version -Edition $case.edition }
            $answer.stage = 'accepted'
        } catch {
            $answer.error = [string]$_.Exception.Message
        }
        [pscustomobject]$answer
    } $case
}
ConvertTo-Json -InputObject @($answers) -Depth 4 -Compress
"""


# Each case is one tag's bootstrap asked whether it can read an installed version: its own
# Get-VersionParts, defined in a scope of its own, run on the version. A bootstrap with none - v0.5.x
# - compares no versions at all.
READS = r"""
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0
$answers = @()
foreach ($case in (ConvertFrom-Json (Get-Content -LiteralPath $env:CAR_CASES -Raw -Encoding UTF8))) {
    $answers += & {
        param($case)
        $errors = $null
        $ast = [System.Management.Automation.Language.Parser]::ParseFile($case.script, [ref]$null, [ref]$errors)
        if ($errors -and $errors.Count) { return 'unparsed' }
        $found = @($ast.FindAll({ param($n)
                $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and
                $n.Name -eq 'Get-VersionParts' }, $true))
        if (-not $found.Count) { return 'unguarded' }
        Invoke-Expression $found[0].Extent.Text
        try { $null = Get-VersionParts $case.version; return 'reads' } catch { return 'refuses' }
    } $case
}
ConvertTo-Json -InputObject @($answers) -Compress
"""


@dataclass(frozen=True)
class Bootstrap:
    """One bootstrap as it was published: its tag, and the two files that decide what it takes."""
    tag: str
    script: bytes
    release: bytes

    def knows_advanced(self) -> bool:
        return "advanced" in json.loads(self.release.decode("utf-8-sig"))


def order(version: str) -> tuple:
    """A version as something to sort by: 0.6.11-alpha before 0.6.11-alpha.2 before 0.6.11-beta
    before 0.6.11-beta.2 before 0.6.11, and 0.6.10 after 0.6.9. A stage's plain word is its 1."""
    match = TAG.fullmatch("v" + version)
    if not match:
        raise ValueError("not a version this product uses: %s" % version)
    major, minor, patch, stage, number = match.groups()
    return (int(major), int(minor), int(patch), STAGES[stage],
            int(number) if number else (0 if stage is None else 1))


def _git(root: Path, *arguments: str) -> bytes:
    done = subprocess.run(["git", "-C", str(root), *arguments], capture_output=True, timeout=120,
                          creationflags=NO_WINDOW)
    if done.returncode != 0:
        raise SystemExit("git %s failed: %s" % (" ".join(arguments),
                                               done.stderr.decode("utf-8", "replace").strip()))
    return done.stdout


def published(root: Path, before: str) -> list[str]:
    """Every tag from v0.5.2 up to, and not including, the version `before`, oldest first.

    A pre-release counts: people install them, and their bootstraps update like any other."""
    tags = _git(root, "tag", "--list", "v*").decode("utf-8").split()
    limit = order(before)
    chosen = [tag for tag in tags if TAG.fullmatch(tag)
              and order(tag[1:])[:3] >= FIRST and order(tag[1:]) < limit]
    return sorted(chosen, key=lambda tag: order(tag[1:]))


def lift(root: Path, tag: str) -> Bootstrap:
    """The tag's bootstrap and release.json, from git and nowhere else."""
    return Bootstrap(tag, _git(root, "show", tag + ":scripts/bootstrap.ps1"),
                     _git(root, "show", tag + ":scripts/release.json"))


def check(bootstraps, version: str, standard: Path, advanced: Path | None = None,
          standard_only: bool = False) -> list:
    """Every finding, as a sentence. None means each bootstrap given names the archive the build
    wrote and accepts it - the advanced one too, for a bootstrap that knows that edition, unless
    `standard_only` says the release carries no advanced edition (then none may be given)."""
    if standard_only and advanced is not None:
        raise ValueError("a release of the standard edition alone has no advanced archive to check")
    if not POWERSHELL.is_file():
        raise SystemExit("the published bootstraps are Windows PowerShell; %s is missing" % POWERSHELL)
    wanted = {"standard": (standard, make_release.archive_name("standard", version))}
    if advanced is not None:
        wanted["advanced"] = (advanced, make_release.archive_name("advanced", version))
    found, cases = [], []
    with tempfile.TemporaryDirectory(prefix="legacy-bootstraps-") as work:
        for index, bootstrap in enumerate(bootstraps):
            folder = Path(work) / str(index)
            folder.mkdir()
            (folder / "bootstrap.ps1").write_bytes(bootstrap.script)
            (folder / "release.json").write_bytes(bootstrap.release)
            editions = ["standard"]
            if bootstrap.knows_advanced() and not standard_only:
                if advanced is None:
                    found.append("%s updates advanced installations, and no advanced archive was "
                                 "given to check it with" % bootstrap.tag)
                else:
                    editions.append("advanced")
            for edition in editions:
                cases.append({"index": index, "edition": edition, "version": version,
                              "script": str(folder / "bootstrap.ps1"),
                              "release": str(folder / "release.json"),
                              "archive": str(wanted[edition][0])})
        if not cases:
            return found
        (Path(work) / "cases.json").write_text(json.dumps(cases), encoding="utf-8")
        done = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-Command", PROBE],
                              capture_output=True, text=True, encoding="utf-8", errors="replace",
                              timeout=900, creationflags=NO_WINDOW, env=dict(os.environ, CAR_CASES=str(Path(work) / "cases.json")))
    if done.returncode != 0 or not done.stdout.strip():
        raise SystemExit("the published bootstraps could not be run:\n%s"
                         % (done.stderr or done.stdout)[-2000:])
    answers = json.loads(done.stdout)
    if len(answers) != len(cases):
        raise SystemExit("asked about %d cases and heard about %d" % (len(cases), len(answers)))
    for answer in answers:
        tag = bootstraps[answer["index"]].tag
        edition = answer["edition"]
        archive, name = wanted[edition]
        if answer["stage"] in ("parse", "name"):
            found.append("%s cannot name the %s archive: %s" % (tag, edition, answer["error"]))
            continue
        if answer["name"] != name:
            found.append("%s would download %s, and the build wrote %s" % (tag, answer["name"], name))
        if answer["stage"] != "accepted":
            found.append("%s refuses %s: %s" % (tag, archive.name, answer["error"]))
    return found


def first_release(version: str, tags, shallow: bool) -> bool:
    """Whether building `version` with `tags` (the published ones before it) has no bootstrap to check
    because none was ever published: a version of FIRST's line, no tag before it, and a checkout that
    is not shallow - a shallow one may simply have left the tags behind."""
    return not tags and not shallow and order(version)[:3] == FIRST


def is_shallow(root: Path) -> bool:
    return _git(root, "rev-parse", "--is-shallow-repository").decode("utf-8").strip().lower() == "true"


def readers(bootstraps, version: str) -> dict:
    """What each bootstrap makes of an installation at `version`, by tag: "reads", "refuses", or
    "unguarded" for one with no Get-VersionParts (v0.5.x), which compares no versions at all.

    One that refuses cannot tell the installation from none. Run from a plugin copy Codex still
    holds, it installs its own, older release over it (the published v0.6.10 and v0.6.11-alpha
    over 0.6.11-beta; every copy published before the numbered pre-releases over 0.6.11-beta.2),
    and with -CheckOnly or -Update it stops with no answer. It cannot be changed, so the release
    that introduces such a version says so (tests/test_legacy_bootstraps.py).
    """
    if not POWERSHELL.is_file():
        raise SystemExit("the published bootstraps are Windows PowerShell; %s is missing" % POWERSHELL)
    bootstraps = list(bootstraps)
    if not bootstraps:
        return {}
    with tempfile.TemporaryDirectory(prefix="legacy-readers-") as work:
        cases = []
        for index, bootstrap in enumerate(bootstraps):
            script = Path(work) / ("%d.ps1" % index)
            script.write_bytes(bootstrap.script)
            cases.append({"script": str(script), "version": version})
        (Path(work) / "cases.json").write_text(json.dumps(cases), encoding="utf-8")
        done = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-Command", READS],
                              capture_output=True, text=True, encoding="utf-8", errors="replace",
                              timeout=900, creationflags=NO_WINDOW, env=dict(os.environ, CAR_CASES=str(Path(work) / "cases.json")))
    if done.returncode != 0 or not done.stdout.strip():
        raise SystemExit("the published bootstraps could not be run:\n%s" % (done.stderr or done.stdout)[-2000:])
    answers = json.loads(done.stdout)
    if not isinstance(answers, list) or len(answers) != len(bootstraps):
        raise SystemExit("asked %d bootstraps and heard about %s" % (len(bootstraps), answers))
    return {bootstrap.tag: answer for bootstrap, answer in zip(bootstraps, answers)}


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Prove every published bootstrap takes this release.")
    parser.add_argument("--dist", default=str(make_release.OUT),
                        help="where make_release.py wrote the archives (default: build/dist)")
    parser.add_argument("--standard-only", action="store_true",
                        help="hold every bootstrap to the standard archive alone, for a release that "
                             "carries no advanced edition")
    args = parser.parse_args(argv)
    release = make_release.version()
    standard = Path(args.dist) / make_release.archive_name("standard", release)
    if not standard.is_file():
        raise SystemExit("missing %s - build the standard edition first" % standard)
    advanced = Path(args.dist) / make_release.archive_name("advanced", release)
    tags = published(ROOT, release)
    if not tags:
        if first_release(release, tags, is_shallow(ROOT)):
            print("v%s is this app's first release: no bootstrap was published before it, so there is "
                  "none to check" % release)
            return 0
        # A check over no bootstraps would pass, and prove nothing.
        raise SystemExit("no tag from v%d.%d.%d on is in this checkout; fetch the tags (fetch-depth: 0)" % FIRST)
    print("the published bootstraps of %s to %s, on v%s" % (tags[0], tags[-1], release))
    bootstraps = [lift(ROOT, tag) for tag in tags]
    found = check(bootstraps, release, standard,
                  None if args.standard_only or not advanced.is_file() else advanced,
                  standard_only=args.standard_only)
    for line in found:
        print("  " + line)
    if found:
        print("an installed copy would not update to this release")
        return 1
    print("  all %d take %s" % (len(tags), standard.name))
    if not args.standard_only and advanced.is_file():
        count = sum(bootstrap.knows_advanced() for bootstrap in bootstraps)
        print("  all %d edition-aware bootstraps take %s" % (count, advanced.name))
    return 0


if __name__ == "__main__":
    sys.exit(main())
