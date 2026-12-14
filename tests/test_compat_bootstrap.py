r"""The bootstrap's update check and the one fetch that may ride on it: the advanced edition's measurement data.

Runtime step 7b: the standard edition has no Codex Compatibility Registry, so its update check makes its one request -
which release is newest (and, for -CheckOnly, the list of releases) - and nothing for compatibility data; the second
request, `bootstrap.ps1 -Compatibility` and the validator they handed a download to (`controlcli compat-import`) are
gone. What is left of the refresh is the advanced edition's measurement data (`Update-AdvancedCompatibilityData`),
asked for only for an installation Get-Edition finds the advanced edition, on an update check that reached github.com:
one GET, one host, never parsed by PowerShell, under the check's own time.

The real function definitions are lifted out of `scripts/bootstrap.ps1` by the PowerShell
parser, as tests/test_update_check.py does, into a session where `Invoke-WebRequest` is a
stub that writes a canned body - so the shipped code runs and no test reaches the network. The
download is asked from a runspace of its own, with a deadline (Invoke-BoundedWebRequest), which
carries the stub over by its text alone: so the stub keeps what it was asked in a file.

The whole-script runs point the addresses at a port nothing listens on, in a scratch copy,
with a scratch home - never the real installation.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import guiscan
import unittest

ROOT = Path(__file__).resolve().parents[1]
BOOTSTRAP = ROOT / "scripts" / "bootstrap.ps1"
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")
ADVANCED_URL = ("https://raw.githubusercontent.com/songyb111-gachon/antigravity-auto-resume-windows/main/advanced/compat/"
                "codex_compat_advanced.json")

PROBE = r"""
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($env:CAR_BOOTSTRAP, [ref]$null, [ref]$errors)
if ($errors -and $errors.Count) { throw 'bootstrap.ps1 does not parse' }
$wanted = @('Step', 'Get-FinalUri', 'Assert-TrustedHost', 'Invoke-BoundedWebRequest', 'Get-Remote',
            'Update-AdvancedCompatibilityData', 'Get-Edition')
foreach ($node in $ast.FindAll({ param($n)
        $n -is [System.Management.Automation.Language.FunctionDefinitionAst] }, $true)) {
    if ($wanted -contains $node.Name) { Invoke-Expression $node.Extent.Text }
}
foreach ($name in @('$AllowedHosts', '$AdvancedCompatibilityUrl', '$CompatibilityHosts', '$CompatibilityMaxBytes')) {
    $found = $ast.FindAll({ param($n)
        $n -is [System.Management.Automation.Language.AssignmentStatementAst] -and
        $n.Left.Extent.Text -eq $name }, $true)
    if (-not $found) { throw ('bootstrap.ps1 has no ' + $name) }
    Invoke-Expression $found[0].Extent.Text
}

[IO.File]::WriteAllText($env:CAR_REQUESTS, '')
function Invoke-WebRequest {
    param([string]$Uri, [string]$OutFile, [switch]$UseBasicParsing, [switch]$PassThru,
          [int]$MaximumRedirection, [int]$TimeoutSec, [string]$Method)
    [IO.File]::AppendAllText($env:CAR_REQUESTS, (ConvertTo-Json -Compress @($Uri, $Method, $TimeoutSec)) + "`n")
    if ($env:CAR_MODE -eq 'throw') { throw 'the network is not there' }
    # A download that is still arriving long after it was given up on: half of it is written, then it waits.
    if ($env:CAR_MODE -eq 'slow') {
        [IO.File]::WriteAllBytes($OutFile, [byte[]](1, 2, 3))
        Start-Sleep -Seconds 120
    }
    [IO.File]::WriteAllBytes($OutFile, [IO.File]::ReadAllBytes($env:CAR_BODY))
    $base = New-Object psobject
    $base | Add-Member -MemberType NoteProperty -Name ResponseUri -Value ([Uri]$env:CAR_FINAL)
    $response = New-Object psobject
    $response | Add-Member -MemberType NoteProperty -Name BaseResponse -Value $base
    return $response
}

function Get-Workfolders {
    @(Get-ChildItem -LiteralPath ([IO.Path]::GetTempPath()) -Filter 'antigravity-auto-resume-compat-*' `
                    -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
}
$before = Get-Workfolders
$arguments = @{ Home_ = $env:CAR_HOME; Source = $env:CAR_SOURCE }
if ($env:CAR_TIMEOUT) { $arguments['TimeoutSec'] = [int]$env:CAR_TIMEOUT }
$clock = [Diagnostics.Stopwatch]::StartNew()
$answer = Update-AdvancedCompatibilityData @arguments
$seconds = $clock.Elapsed.TotalSeconds
$leftovers = @(Get-Workfolders | Where-Object { $before -notcontains $_ })
$requests = @([IO.File]::ReadAllLines($env:CAR_REQUESTS) | Where-Object { $_ })
@{ answer = $answer; requests = $requests; seconds = $seconds;
   url = $AdvancedCompatibilityUrl; hosts = $CompatibilityHosts; leftovers = $leftovers } |
    ConvertTo-Json -Depth 5 -Compress
"""


def make_advanced(source: Path) -> None:
    """The advanced edition as Get-Edition reads it: the package's folder, in its case, with its __init__.py."""
    package = source / "antigravity_auto_resume_advanced"
    package.mkdir(parents=True, exist_ok=True)
    (package / "__init__.py").write_text("", encoding="utf-8")


@unittest.skipUnless(POWERSHELL.is_file(), "the bootstrap is PowerShell on Windows")
class RefreshFunctionTests(unittest.TestCase):
    """The advanced edition's one fetch, as the update check runs it: what it asks, how long it waits, what it leaves."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.home = self.root / "home"
        (self.home / "config").mkdir(parents=True)
        self.source = self.home / "app" / "src"
        (self.source / "antigravity_auto_resume").mkdir(parents=True)
        make_advanced(self.source)
        self.body = self.root / "body.json"
        self.landed = self.home / "config" / "compat-advanced.download.json"

    def run_probe(self, body: bytes, *, final=ADVANCED_URL, mode="ok", timeout=None):
        self.body.write_bytes(body)
        environment = dict(os.environ, CAR_BOOTSTRAP=str(BOOTSTRAP), CAR_HOME=str(self.home),
                           CAR_SOURCE=str(self.source), CAR_BODY=str(self.body),
                           CAR_FINAL=final, CAR_MODE=mode, CAR_REQUESTS=str(self.root / "requests.txt"))
        environment.pop("PYTHONPATH", None)
        environment.pop("CAR_TIMEOUT", None)
        if timeout is not None:
            environment["CAR_TIMEOUT"] = str(timeout)
        done = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-Command", PROBE],
                              capture_output=True, text=True, encoding="utf-8", errors="replace",
                              timeout=300, env=environment, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.assertEqual(done.returncode, 0, done.stderr[-2000:] + done.stdout[-2000:])
        lines = done.stdout.strip().splitlines()
        result = json.loads(lines[-1])
        result["printed"] = "\n".join(lines[:-1])
        requests = result["requests"]
        result["requests"] = [json.loads(line) for line in ([requests] if isinstance(requests, str) else requests or [])]
        leftovers = result["leftovers"]
        result["leftovers"] = [leftovers] if isinstance(leftovers, str) else (leftovers or [])
        return result

    def test_one_get_to_the_one_constant(self):
        result = self.run_probe(b'{"sequence": 2}')
        self.assertEqual(result["url"], ADVANCED_URL)
        requests = result["requests"]
        if requests and isinstance(requests[0], str):
            requests = [requests]
        self.assertEqual(len(requests), 1)
        uri, method, timeout = requests[0]
        self.assertEqual(uri, ADVANCED_URL)
        self.assertIn(method, ("", None), "a plain GET: nothing is sent in a body")
        self.assertEqual(timeout, 60)
        self.assertIn(result["hosts"], ("raw.githubusercontent.com", ["raw.githubusercontent.com"]))
        self.assertEqual(result["answer"], "fetched")

    def test_no_network_is_an_answer_not_an_error(self):
        result = self.run_probe(b"", mode="throw")
        self.assertEqual(result["answer"], "unavailable")
        self.assertFalse(self.landed.exists())

    def test_the_download_does_not_outlive_the_refresh(self):
        result = self.run_probe(b'{"sequence": 2}')
        self.assertEqual(result["leftovers"], [])

    def test_it_says_which_host_it_asks_before_it_asks(self):
        """An update check used to contact raw.githubusercontent.com without a word, right
        after saying it was asking github.com and reading no page."""
        result = self.run_probe(b'{"sequence": 2}')
        self.assertEqual(result["answer"], "fetched")
        self.assertIn("raw.githubusercontent.com", result["printed"])
        self.assertIn("advanced edition's measurement data", result["printed"])

    def test_with_no_time_left_nothing_is_asked(self):
        result = self.run_probe(b'{"sequence": 2}', timeout=0)
        self.assertEqual(result["answer"], "unavailable")
        self.assertEqual(result["requests"], [])
        self.assertFalse(self.landed.exists())
        self.assertNotIn("Asking raw.githubusercontent.com", result["printed"],
                         "it does not claim to ask what it did not ask")

    def test_the_download_waits_only_as_long_as_it_was_given(self):
        result = self.run_probe(b'{"sequence": 2}', timeout=17)
        requests = result["requests"]
        if requests and isinstance(requests[0], str):
            requests = [requests]
        self.assertEqual([request[2] for request in requests], [17])
        self.assertEqual(result["answer"], "fetched")

    def test_a_download_still_arriving_at_its_deadline_is_given_up_and_leaves_nothing(self):
        """Under Windows PowerShell 5.1 -TimeoutSec bounds only the wait for a response to begin, and a body that
        arrives slowly is read for as long as it keeps coming - which made an update check "running" in the
        window. The time the refresh is given is a deadline for all of it."""
        result = self.run_probe(b'{"sequence": 2}', mode="slow", timeout=5)
        self.assertEqual(result["answer"], "unavailable")
        self.assertLess(result["seconds"], 15, "the refresh waited for the download")
        self.assertEqual(result["leftovers"], [])
        self.assertFalse(self.landed.exists())


TIMEOUT_PROBE = r"""
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($env:CAR_BOOTSTRAP, [ref]$null, [ref]$errors)
if ($errors -and $errors.Count) { throw 'bootstrap.ps1 does not parse' }
foreach ($node in $ast.FindAll({ param($n)
        $n -is [System.Management.Automation.Language.FunctionDefinitionAst] }, $true)) {
    if ($node.Name -eq 'Get-CompatibilityTimeout') { Invoke-Expression $node.Extent.Text }
}
$names = @('$CheckBudgetSeconds', '$LookupAllowanceSeconds', '$ValidatorAllowanceSeconds',
           '$CompatibilityCheckTimeoutMax', '$CompatibilityCheckTimeoutMin')
$constants = @{}
foreach ($name in $names) {
    $found = $ast.FindAll({ param($n)
        $n -is [System.Management.Automation.Language.AssignmentStatementAst] -and
        $n.Left.Extent.Text -eq $name }, $true)
    if (-not $found) { throw ('bootstrap.ps1 has no ' + $name) }
    Invoke-Expression $found[0].Extent.Text
    $constants[$name.Substring(1)] = (Get-Variable -Name $name.Substring(1)).Value
}
$given = @{}
foreach ($elapsed in 0..130) { $given[[string]$elapsed] = Get-CompatibilityTimeout -Elapsed $elapsed }
@{ constants = $constants; given = $given } | ConvertTo-Json -Depth 4 -Compress
"""


@unittest.skipUnless(POWERSHELL.is_file(), "the bootstrap is PowerShell on Windows")
class UpdateCheckTimeTests(unittest.TestCase):
    """The refresh that rides on an update check shares that check's time. The window waits
    a fixed time for -CheckOnly and calls anything slower "running", so the refresh must end
    well inside it - or not start - whatever the network does."""

    # The HEAD to github.com: the script's own -TimeoutSec for it.
    HEAD_TIMEOUT = 60

    @classmethod
    def setUpClass(cls):
        environment = dict(os.environ, CAR_BOOTSTRAP=str(BOOTSTRAP))
        done = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-Command",
                               TIMEOUT_PROBE],
                              capture_output=True, text=True, encoding="utf-8", errors="replace",
                              timeout=300, env=environment, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        if done.returncode != 0:
            raise AssertionError(done.stderr[-2000:] + done.stdout[-2000:])
        answer = json.loads(done.stdout.strip().splitlines()[-1])
        cls.constants = answer["constants"]
        cls.given = {int(elapsed): seconds for elapsed, seconds in answer["given"].items()}

    def window_seconds(self):
        text = guiscan.dashboard()
        match = re.search(r"CheckMilliseconds\s*=\s*(\d+)\s*;", text)
        self.assertIsNotNone(match, "the window's wait for -CheckOnly is no longer where this looks")
        return int(match.group(1)) / 1000

    def test_the_refresh_ends_inside_the_budget_whatever_it_is_given(self):
        c = self.constants
        for elapsed, seconds in self.given.items():
            with self.subTest(elapsed=elapsed):
                self.assertGreaterEqual(seconds, 0)
                self.assertLessEqual(seconds, c["CompatibilityCheckTimeoutMax"])
                if seconds:
                    self.assertGreaterEqual(seconds, c["CompatibilityCheckTimeoutMin"])
                    self.assertLessEqual(elapsed + seconds + c["LookupAllowanceSeconds"]
                                         + c["ValidatorAllowanceSeconds"], c["CheckBudgetSeconds"])

    def test_a_slow_answer_from_github_leaves_no_time_for_the_refresh(self):
        worst_head = self.HEAD_TIMEOUT + self.constants["LookupAllowanceSeconds"]
        self.assertEqual(self.given[worst_head], 0)
        self.assertEqual(self.given[0], self.constants["CompatibilityCheckTimeoutMax"])

    def test_the_budget_sits_well_inside_what_the_window_waits(self):
        # Ten seconds for PowerShell to start and read the script before its clock starts.
        self.assertLess(self.constants["CheckBudgetSeconds"] + 10, self.window_seconds())
        text = BOOTSTRAP.read_text(encoding="utf-8")
        head = text[text.index("function Get-NewestPublishedVersion"):text.index("function Get-Remote")]
        self.assertIn("-TimeoutSec %d" % self.HEAD_TIMEOUT, head,
                      "the HEAD's own timeout, which the worst case above assumes")


@unittest.skipUnless(POWERSHELL.is_file(), "the bootstrap is PowerShell on Windows")
class WholeScriptTests(unittest.TestCase):
    """The shipped script, run, from a scratch copy whose addresses go nowhere."""

    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        root = Path(cls.folder.name) / "plugin"
        (root / "scripts").mkdir(parents=True)
        (root / "plugin").mkdir(parents=True)
        text = BOOTSTRAP.read_text(encoding="utf-8")
        cls.assert_constant_present = ADVANCED_URL in text
        text = text.replace(ADVANCED_URL, "https://127.0.0.1:1/codex_compat_advanced.json")
        (root / "scripts" / "bootstrap.ps1").write_text(text, encoding="utf-8")
        shutil.copyfile(ROOT / "plugin" / "plugin.json", root / "plugin" / "plugin.json")
        release = json.loads((ROOT / "scripts" / "release.json").read_text(encoding="utf-8"))
        release["repository_configured"] = True
        release["latest"] = "https://127.0.0.1:1/releases/latest"
        release["releases"] = "https://127.0.0.1:1/releases/list"
        release["download"] = "https://127.0.0.1:1/releases/download/v{version}/"
        (root / "scripts" / "release.json").write_text(json.dumps(release), encoding="utf-8")
        cls.script = root / "scripts" / "bootstrap.ps1"

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def run_it(self, home, *arguments):
        return subprocess.run(
            [str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
             "-File", str(self.script), *arguments],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300, text=True,
            encoding="utf-8", errors="replace",
            env=dict(os.environ, ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME=str(home)),
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))

    def test_the_copy_really_replaced_the_address(self):
        self.assertTrue(self.assert_constant_present)
        self.assertNotIn("raw.githubusercontent.com/songyb111", self.script.read_text(encoding="utf-8"))

    def test_the_compatibility_switch_is_gone(self):
        """-Compatibility (v0.6.5) refreshed the Codex compatibility data and nothing else; there is none to refresh."""
        home = Path(self.folder.name) / "switch-home"
        home.mkdir(exist_ok=True)
        done = self.run_it(home, "-Compatibility")
        self.assertNotEqual(done.returncode, 0, done.stdout[-1500:])
        self.assertIn("NamedParameterNotFound", done.stdout, "PowerShell refuses a parameter the script does not have")
        self.assertNotIn("compatibility:", done.stdout, "no answer line: the script never ran past its parameters")
        self.assertEqual(sorted(p.name for p in home.iterdir()), [])

    def test_an_update_check_that_could_not_ask_does_not_refresh_either(self):
        home = Path(self.folder.name) / "check"
        home.mkdir(exist_ok=True)
        done = self.run_it(home, "-CheckOnly")
        self.assertEqual(done.returncode, 12)
        self.assertIn("update: unavailable", done.stdout)
        self.assertNotIn("compatibility:", done.stdout)


STUBBED_CHECK = r"""
$ErrorActionPreference = 'Stop'
# Every request the script makes lands here: the HEAD is answered with this repository's
# tag page, anything else with a small body. Nothing reaches a network.
function Invoke-WebRequest {
    param([string]$Uri, [string]$OutFile, [switch]$UseBasicParsing, [switch]$PassThru,
          [int]$MaximumRedirection, [int]$TimeoutSec, [string]$Method)
    Add-Content -LiteralPath $env:CAR_ASKED -Value ($Method + ' ' + $Uri + ' ' + $TimeoutSec)
    $final = $Uri
    if ($Method -eq 'Head') { $final = $env:CAR_TAG_URL }
    if ($OutFile) { Set-Content -LiteralPath $OutFile -Value '{}' }
    $base = New-Object psobject
    $base | Add-Member -MemberType NoteProperty -Name ResponseUri -Value ([Uri]$final)
    $response = New-Object psobject
    $response | Add-Member -MemberType NoteProperty -Name BaseResponse -Value $base
    return $response
}
# The bounded download's one door (Get-DownloadResponse, which the script defines only where none is): written down
# the same way, with the seconds the request was given, and refused as a port nothing listens on refuses it.
function Get-DownloadResponse {
    param($Request)
    Add-Content -LiteralPath $env:CAR_ASKED -Value ('Get ' + $Request.RequestUri.AbsoluteUri + ' ' + [int]($Request.Timeout / 1000))
    throw (New-Object Net.WebException('Unable to connect to the remote server', [Net.WebExceptionStatus]::ConnectFailure))
}
& $env:CAR_SCRIPT -CheckOnly
exit $LASTEXITCODE
"""


@unittest.skipUnless(POWERSHELL.is_file(), "the bootstrap is PowerShell on Windows")
class UpdateCheckWholeScriptTests(unittest.TestCase):
    """-CheckOnly, the whole script, after github.com has answered - the path the window's
    Check for updates takes. `Invoke-WebRequest` is a stub in the calling session, and the
    copy's addresses point at a port nothing listens on, so a stub that failed to take
    would fail the test rather than reach anything."""

    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        root = Path(cls.folder.name) / "plugin"
        (root / "scripts").mkdir(parents=True)
        (root / "plugin").mkdir(parents=True)
        text = BOOTSTRAP.read_text(encoding="utf-8").replace(ADVANCED_URL, "https://127.0.0.1:1/codex_compat_advanced.json")
        (root / "scripts" / "bootstrap.ps1").write_text(text, encoding="utf-8")
        cls.release = json.loads((ROOT / "scripts" / "release.json").read_text(encoding="utf-8"))
        release = dict(cls.release, repository_configured=True, latest="https://127.0.0.1:1/releases/latest",
                       download="https://127.0.0.1:1/releases/download/v{version}/",
                       releases="https://127.0.0.1:1/releases/list")
        (root / "scripts" / "release.json").write_text(json.dumps(release), encoding="utf-8")
        cls.script = root / "scripts" / "bootstrap.ps1"
        manifest = json.loads((ROOT / "plugin" / "plugin.json").read_text(encoding="utf-8-sig"))
        # The stub answers with this version as a published tag, and only vMAJOR.MINOR.PATCH is
        # ever accepted from the network - so the copy carries a released version's manifest even
        # while this checkout is a pre-release. What is under test is the answer, not the name.
        cls.version = manifest["version"].split("-")[0]
        manifest["version"] = cls.version
        (root / "plugin" / "plugin.json").write_text(json.dumps(manifest), encoding="utf-8")

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def check(self, home):
        asked = home.parent / (home.name + "-asked.txt")
        tag = "https://github.com/%s/%s/releases/tag/v%s" % (self.release["owner"], self.release["repo"],
                                                             self.version)
        done = subprocess.run(
            [str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
             "-Command", STUBBED_CHECK],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300, text=True,
            encoding="utf-8", errors="replace",
            env=dict(os.environ, ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME=str(home), CAR_SCRIPT=str(self.script),
                     CAR_ASKED=str(asked), CAR_TAG_URL=tag),
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        requests = asked.read_text(encoding="utf-8").split("\n") if asked.exists() else []
        return done, [line.split() for line in requests if line.strip()]

    def installation(self, name, *, advanced):
        home = Path(self.folder.name) / name
        (home / "runtime").mkdir(parents=True)
        (home / "runtime" / "python.exe").write_bytes(b"never started")
        source = home / "app" / "src"
        (source / "antigravity_auto_resume").mkdir(parents=True)
        (source / "antigravity_auto_resume" / "controlcli.py").write_text("raise SystemExit(3)\n", encoding="utf-8")
        (home / "config").mkdir()
        if advanced:
            make_advanced(source)
        return home

    def test_the_update_answer_comes_after_the_one_question_and_no_data_is_asked_for(self):
        home = Path(self.folder.name) / "not-installed"
        home.mkdir()
        done, requests = self.check(home)
        self.assertEqual(done.returncode, 0, done.stdout[-2000:])
        self.assertIn("update: current " + self.version, done.stdout)
        self.assertNotIn("compatibility", done.stdout.lower())
        # The question, then the list of releases for a pre-release (v0.6.11), which this stub answers with no list.
        self.assertEqual([request[:2] for request in requests],
                         [["Head", "https://127.0.0.1:1/releases/latest"],
                          ["Get", "https://127.0.0.1:1/releases/list"]])
        self.assertNotIn("prerelease:", done.stdout)

    def test_a_standard_installation_makes_one_request_for_the_release_and_none_for_data(self):
        home = self.installation("standard-installed", advanced=False)
        done, requests = self.check(home)
        self.assertEqual(done.returncode, 0, done.stdout[-2000:])
        self.assertIn("update: current " + self.version, done.stdout)
        self.assertNotIn("compatibility", done.stdout.lower())
        self.assertNotIn("raw.githubusercontent.com", done.stdout)
        self.assertEqual([request[:2] for request in requests],
                         [["Head", "https://127.0.0.1:1/releases/latest"],
                          ["Get", "https://127.0.0.1:1/releases/list"]],
                         "the release, then the list of releases for a pre-release; no second address")
        self.assertEqual(sorted(p.name for p in (home / "config").iterdir()), [], "nothing is kept")

    def test_an_advanced_installation_is_told_the_host_and_given_only_the_time_that_is_left(self):
        home = self.installation("advanced-installed", advanced=True)
        done, requests = self.check(home)
        self.assertEqual(done.returncode, 0, done.stdout[-2000:])
        self.assertIn("update: current " + self.version, done.stdout)
        self.assertIn("Asking raw.githubusercontent.com for the advanced edition's measurement data", done.stdout)
        self.assertNotIn("compatibility:", done.stdout, "its answer is no line of the check's")
        # The question, the data, and then the list of releases: the data keeps its place, and its share of the
        # check's time is taken before the list's.
        self.assertEqual(len(requests), 3, requests)
        method, uri, timeout = requests[1] if len(requests[1]) == 3 else [""] + requests[1]
        self.assertEqual(uri, "https://127.0.0.1:1/codex_compat_advanced.json")
        self.assertLessEqual(int(timeout), 30, "a share of the check's time, not the refresh's own 60 s")
        self.assertGreaterEqual(int(timeout), 5)
        self.assertEqual(requests[2][:2], ["Get", "https://127.0.0.1:1/releases/list"])
        self.assertEqual(sorted(p.name for p in (home / "config").iterdir()), [],
                         "nothing is kept from a host the script does not allow")


class ScriptTextTests(unittest.TestCase):
    TEXT = BOOTSTRAP.read_text(encoding="utf-8")

    def test_nothing_of_the_registry_refresh_is_left(self):
        for word in ("Update-CompatibilityData", "Get-CompatibilityExit", "ExitCompatibilityRefused", "$CompatibilityUrl",
                     "compat-import", "src/antigravity_auto_resume/data/codex_compat.json", "'compatibility: '",
                     "[switch]$Compatibility", "$Compatibility "):
            with self.subTest(word):
                self.assertNotIn(word, self.TEXT)

    def test_the_update_check_asks_the_advanced_data_after_github_answered_and_before_it_answers(self):
        check = self.TEXT[self.TEXT.index("if ($CheckOnly -or $Update) {"):]
        refresh = check.index("Update-AdvancedCompatibilityData -Home_ $installHome")
        self.assertLess(check.index("$order = Compare-ProductVersion"), refresh)
        self.assertLess(refresh, check.index("if ($order -lt 0)"))
        self.assertLess(check.index("exit $ExitUnavailable"), refresh,
                        "a check that could not ask github.com asks nothing else either")

    def test_the_update_check_gives_the_refresh_only_the_time_that_is_left(self):
        head = self.TEXT[:self.TEXT.index("$ErrorActionPreference = 'Stop'")]
        self.assertIn("$ScriptClock = [Diagnostics.Stopwatch]::StartNew()", head,
                      "the clock starts before anything else runs")
        check = self.TEXT[self.TEXT.index("if ($CheckOnly -or $Update) {"):]
        call = check[:check.index("if ($order -lt 0)")]
        self.assertIn("Get-CompatibilityTimeout -Elapsed $ScriptClock.Elapsed.TotalSeconds", call)
        self.assertRegex(call, r"Update-AdvancedCompatibilityData -Home_ \$installHome `\s+-TimeoutSec ")

    def test_the_host_is_named_where_the_fetch_is(self):
        refresh = self.TEXT[self.TEXT.index("function Update-AdvancedCompatibilityData"):
                            self.TEXT.index("function Test-Archive")]
        self.assertLess(refresh.index("Step 'Asking raw.githubusercontent.com"),
                        refresh.index("Get-Remote -Uri $AdvancedCompatibilityUrl"))

    def test_the_archive_download_keeps_its_three_hosts(self):
        self.assertIn("Get-Remote -Uri ($base + $name) -OutFile $zip -What 'The archive' -Count:$progressLines\n",
                      self.TEXT)
        self.assertRegex(self.TEXT, r"\[string\[\]\]\$Hosts = \$AllowedHosts")

    def test_nothing_is_piped_from_the_network_into_anything(self):
        refresh = self.TEXT[self.TEXT.index("function Update-AdvancedCompatibilityData"):
                            self.TEXT.index("function Test-Archive")]
        self.assertNotIn("Invoke-Expression", refresh)
        self.assertNotIn("iex", refresh.lower().split())
        self.assertNotIn("ConvertFrom-Json", refresh, "the download is never parsed here")


if __name__ == "__main__":
    unittest.main()
