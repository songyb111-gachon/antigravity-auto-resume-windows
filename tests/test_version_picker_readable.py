r"""Install another version... and the state's readable-from mark (v0.6.18, store/schema.py READABLE_FROM).

The picker keeps the state as it is (`kept`) for a target that reads it: one on this version's own
schema, as before - and one from $StateMarkSince on whose schema is $StateReadableFrom or later,
which reads a later state so marked as its own. A version before $StateMarkSince knows no mark and
reads its own schema alone, so a later schema is never `kept` for it; schemas 4 and 3 are converted
first, as before. Today the two rules agree (schema 5, readable from 5); a later schema marked
readable from 5 is played here by giving the lifted verdict that version's table.

This app's own history (scripts/bootstrap.ps1) is one schema from its first release on, and a store that reads the mark
from then on too: OWN holds it there. The rules for older schemas and a mark read only from some version on run against
tests/test_version_picker.py's stand-in history (STAND_IN), written over the shipped one in a scratch copy.

Get-VersionVerdict is lifted out of scripts/bootstrap.ps1 by the PowerShell parser, as
tests/test_version_picker.py lifts it, and run with no network and no registry.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

_HERE = str(Path(__file__).resolve().parent)
for entry in (str(Path(_HERE).parent / "src"), _HERE):
    if entry not in sys.path:
        sys.path.insert(0, entry)

from antigravity_auto_resume.store.schema import READABLE_FROM, SCHEMA_VERSION  # noqa: E402
from test_version_picker import BOOTSTRAP, POWERSHELL, RELEASE, ROOT, row, stand_in_copy  # noqa: E402

LIFT = r"""
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($env:CAR_BOOTSTRAP, [ref]$null, [ref]$errors)
if ($errors -and $errors.Count) { throw 'bootstrap.ps1 does not parse' }
$wanted = @('Get-VersionParts', 'Compare-ProductVersion', 'Format-UnreadVersion', 'Get-PrereleaseVersion',
            'Get-SinceValue', 'Get-PinnedDigest', 'Get-EditionRelease', 'Get-VersionVerdict')
foreach ($node in $ast.FindAll({ param($n)
        $n -is [System.Management.Automation.Language.FunctionDefinitionAst] }, $true)) {
    if ($wanted -contains $node.Name) { Invoke-Expression $node.Extent.Text }
}
$constants = [ordered]@{}
foreach ($name in @('$PickFloor', '$EditionsSince', '$AdvancedSince', '$PolicySince', '$StateSchemaSince', '$StateReadableFrom',
                    '$StateMarkSince', '$AdvancedStateSince', '$PickNewerPrereleases', '$PickOlderPrereleases')) {
    $found = $ast.FindAll({ param($n)
        $n -is [System.Management.Automation.Language.AssignmentStatementAst] -and $n.Left.Extent.Text -eq $name }, $true)
    if (-not $found) { throw ('bootstrap.ps1 has no ' + $name) }
    Invoke-Expression $found[0].Extent.Text
    $constants[$name.Substring(1)] = (Get-Variable -Name $name.Substring(1)).Value
}
$cases = Get-Content -LiteralPath $env:CAR_CASES -Raw -Encoding UTF8 | ConvertFrom-Json
$Release = Get-Content -LiteralPath $env:CAR_RELEASE -Raw -Encoding UTF8 | ConvertFrom-Json
$today = $StateSchemaSince
$verdicts = @(foreach ($case in $cases) {
    # A later version's own table, newest row first, played over this one's.
    $StateSchemaSince = $today
    if ($case.later) { $StateSchemaSince = @(,@([string]$case.later[0], [int]$case.later[1])) + $today }
    $StateReadableFrom = [int]$case.readable_from
    $listed = [pscustomobject]@{ Version = $case.entry.version; Prerelease = $case.entry.prerelease;
                                 Assets = @($case.entry.assets) }
    $row = Get-VersionVerdict -Entry $listed -Edition $case.edition -Installed $case.installed `
                              -InstalledEdition $case.installed_edition -Release $Release -Policy ([bool]$case.policy) `
                              -Offer $case.offer -Latest $case.latest
    if ($null -eq $row) { 'omitted' } else { $row.Answer + ' ' + $row.Detail }
})
ConvertTo-Json -InputObject ([ordered]@{ constants = $constants; verdicts = $verdicts }) -Depth 6 -Compress
"""

INSTALLED, LATER = "0.6.27", "0.6.28"


def case(version, expected, *, later=None, readable_from=READABLE_FROM, installed=INSTALLED, latest=INSTALLED):
    made, answer = row(version, expected, installed=installed, latest=latest)
    return dict(made, later=later, readable_from=readable_from), answer


# Today: schema 6, readable from 5 - targets from v0.6.18 keep the state, pre-0.6.18 schema 5/4/3 convert first.
TODAY = [case("0.6.18", "offered older,release,kept"), case("0.6.17", "offered older,release,convert3"),
         case("0.6.16", "offered older,release,convert3"),
         case("0.6.16-beta.4", "offered older,prerelease,convert3"), case("0.6.15", "offered older,release,convert3"),
         case("0.6.15-beta", "offered older,prerelease,convert3"), case("0.6.14", "offered older,release,convert3"),
         case("0.6.10", "offered older,release,convert3")]
# A later schema 7 marked readable from 5: kept for a target that reads the mark, converted for 5/4/3 before it.
READABLE = [case(version, expected, later=[LATER, 7], installed=LATER, latest=LATER) for version, expected in (
    ("0.6.27", "offered older,release,kept"), ("0.6.18", "offered older,release,kept"),
    ("0.6.17", "offered older,release,convert3"), ("0.6.16", "offered older,release,convert3"),
    ("0.6.15", "offered older,release,convert3"), ("0.6.10", "offered older,release,convert3"))]
# A later schema 7 readable from 7 alone: schema-6 targets cannot read or convert it (`omitted`).
UNREADABLE = [case(version, expected, later=[LATER, 7], readable_from=7, installed=LATER, latest=LATER)
              for version, expected in (("0.6.27", "omitted"), ("0.6.18", "offered older,release,convert3"),
                                        ("0.6.15", "offered older,release,convert3"))]
CASES = TODAY + READABLE + UNREADABLE

# This app's own: every version from 0.1.0 on is on schema 6 and reads the mark, so a later schema marked readable from 5
# is kept for each of them, and one readable from 7 alone for none (a schema-6 state cannot be converted for it).
OWN_TODAY = [case(version, expected, installed="0.2.0", latest="0.2.0") for version, expected in (
    ("0.1.0", "offered older,release,kept"), ("0.1.5", "offered older,release,kept"), ("0.0.9", "omitted"))]
OWN_READABLE = [case(version, expected, later=["0.3.0", 7], installed="0.3.0", latest="0.3.0") for version, expected in (
    ("0.2.0", "offered older,release,kept"), ("0.1.0", "offered older,release,kept"))]
OWN_UNREADABLE = [case(version, expected, later=["0.3.0", 7], readable_from=7, installed="0.3.0", latest="0.3.0")
                  for version, expected in (("0.2.0", "omitted"), ("0.1.0", "omitted"))]
OWN = OWN_TODAY + OWN_READABLE + OWN_UNREADABLE


def lift(bootstrap: Path, cases: list, work: Path):
    """The verdicts of `cases`, and the constants, as the script at `bootstrap` gives them; None where it did not run."""
    (work / "cases.json").write_text(json.dumps([made for made, _ in cases]), encoding="utf-8")
    done = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-Command", LIFT],
                          capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600,
                          creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                          env=dict(os.environ, CAR_BOOTSTRAP=str(bootstrap), CAR_CASES=str(work / "cases.json"),
                                   CAR_RELEASE=str(work / "release.json")))
    return done, (json.loads(done.stdout) if done.returncode == 0 and done.stdout.strip() else None)


@unittest.skipUnless(POWERSHELL.is_file(), "the bootstrap is PowerShell on Windows")
class ReadableFromTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        folder = tempfile.TemporaryDirectory()
        cls.folder = folder
        work = Path(folder.name)
        (work / "release.json").write_text(json.dumps(RELEASE), encoding="utf-8")
        cls.done, cls.answer = lift(stand_in_copy(work / "bootstrap.ps1"), CASES, work)
        cls.own_done, cls.own = lift(BOOTSTRAP, OWN, work)

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def setUp(self):
        for done, answer in ((self.done, self.answer), (self.own_done, self.own)):
            if answer is None:
                self.fail("the probe did not run: " + (done.stderr or done.stdout)[-3000:])

    def test_the_mark_the_picker_reads_is_the_stores(self):
        c = self.own["constants"]
        self.assertEqual(c["StateReadableFrom"], READABLE_FROM)
        self.assertLessEqual(c["StateReadableFrom"], SCHEMA_VERSION)
        self.assertEqual(c["StateSchemaSince"][0][1], SCHEMA_VERSION)
        # This app's store reads the mark from its first release, 0.1.0: it began from v0.6.26's code, whose store has
        # read it since v0.6.18 (the stand-in's $StateMarkSince).
        self.assertEqual(c["StateMarkSince"], "0.1.0")
        self.assertEqual(self.answer["constants"]["StateMarkSince"], "0.6.18")

    def verdicts(self, cases):
        within, answer = (OWN, self.own) if cases[0] in OWN else (CASES, self.answer)
        start = within.index(cases[0])
        return dict(zip([made["entry"]["version"] for made, _ in cases],
                        answer["verdicts"][start:start + len(cases)]))

    def expected(self, cases):
        return {made["entry"]["version"]: answer for made, answer in cases}

    def test_today_schema_5_is_kept_and_4_or_3_converted_as_before(self):
        self.assertEqual(self.verdicts(TODAY), self.expected(TODAY))

    def test_a_later_schema_marked_readable_is_kept_only_where_the_mark_is_read(self):
        self.assertEqual(self.verdicts(READABLE), self.expected(READABLE))

    def test_a_later_schema_not_marked_readable_is_kept_nowhere_older(self):
        self.assertEqual(self.verdicts(UNREADABLE), self.expected(UNREADABLE))

    def test_this_apps_own_versions_keep_the_state_and_read_the_mark(self):
        for cases in (OWN_TODAY, OWN_READABLE, OWN_UNREADABLE):
            with self.subTest(cases[0][0]["entry"]["version"], later=cases[0][0]["later"]):
                self.assertEqual(self.verdicts(cases), self.expected(cases))


if __name__ == "__main__":
    unittest.main()
