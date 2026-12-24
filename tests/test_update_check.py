r"""What the update check accepts as an answer to "is there a newer release?".

The check is the one place where a version number crosses from the network into a
download URL, so the question is not whether it works but what it refuses. It asks
github.com with HEAD - no body is transferred, so there is nothing to parse - and reads
the answer out of the URL the request ended at. Everything that matters is therefore in
how that URL is judged: a fork, a repository of the same owner with a different name, an
owner whose name merely starts with ours, a tag that is not a version, a host that is
allowed for downloads but does not answer for releases.

Reading the script would show the rules are written. These tests run them. The real
function definitions are lifted out of `scripts/bootstrap.ps1` by the PowerShell parser
and defined in a session where `Invoke-WebRequest` is a stub, so what is exercised is the
shipped code with the network replaced - and no test here reaches the internet.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
import watcherfiles
from download_standin import BRIDGE

ROOT = Path(__file__).resolve().parents[1]
BOOTSTRAP = ROOT / "scripts" / "bootstrap.ps1"
# Every whole run here carries ANTIGRAVITY_AUTO_RESUME_OUTSIDE=1: a run inside the Codex app or Claude would otherwise take the
# repair branch outside through WMI (scripts/bootstrap.ps1, the outside gate; v0.6.17), out of the test's reach.
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")

OWNER = "example-owner"
REPO = "antigravity-auto-resume"
TAG = "https://github.com/%s/%s/releases/tag/" % (OWNER, REPO)

# Each case is a final URL - where the request ended up after redirects - and what the
# resolver must make of it. `None` means it must refuse.
REDIRECTS = {
    "plain": (TAG + "v1.2.3", "1.2.3"),
    "two_digits": (TAG + "v0.10.0", "0.10.0"),
    "leading_zero": (TAG + "v0.06.0", "0.6.0"),
    "another_owner": ("https://github.com/someone-else/%s/releases/tag/v9.9.9" % REPO, None),
    "another_repo": ("https://github.com/%s/some-fork/releases/tag/v9.9.9" % OWNER, None),
    # The owner name is a prefix of this one. A `StartsWith` on the wrong string, or a
    # regex without an anchor, takes this for ours.
    "owner_prefix": ("https://github.com/%s-mirror/%s/releases/tag/v9.9.9" % (OWNER, REPO), None),
    "repo_prefix": ("https://github.com/%s/%s-fork/releases/tag/v9.9.9" % (OWNER, REPO), None),
    "foreign_host": ("https://example.invalid/%s/%s/releases/tag/v9.9.9" % (OWNER, REPO), None),
    # Allowed to serve a download, because a release asset redirects there. It does not
    # answer the question of which release is newest.
    "asset_host": ("https://objects.githubusercontent.com/%s/%s/releases/tag/v9.9.9"
                   % (OWNER, REPO), None),
    "not_https": ("http://github.com/%s/%s/releases/tag/v9.9.9" % (OWNER, REPO), None),
    "not_a_tag_page": ("https://github.com/%s/%s/releases" % (OWNER, REPO), None),
    "tag_is_not_a_version": (TAG + "nightly", None),
    "four_parts": (TAG + "v1.2.3.4", None),
    "prerelease_suffix": (TAG + "v1.2.3-rc1", None),
    # The two pre-releases this product plans are not answers either: `latest` never names one,
    # and an update offered one would install a build that was published as not the latest.
    "alpha_suffix": (TAG + "v1.2.3-alpha", None),
    "beta_suffix": (TAG + "v1.2.3-beta", None),
    "no_v": (TAG + "1.2.3", None),
    "trailing_slash": (TAG + "v1.2.3/", None),
    # Normalised by Uri before the path is read; it must not climb out either way.
    "traversal": ("https://github.com/%s/%s/releases/tag/../../../evil/repo/releases/tag/v9.9.9"
                  % (OWNER, REPO), None),
    "enormous": (TAG + "v1234567.0.0", None),
}

# Ordered pairs and the sign the comparison must give.
ORDERING = [
    ("1.2.3", "1.2.3", 0),
    ("0.10.0", "0.9.0", 1),
    ("0.9.0", "0.10.0", -1),
    ("1.0.0", "0.99.99", 1),
    ("0.6.0", "0.5.7", 1),
    ("0.5.7", "0.6.0", -1),
    ("0.6.1", "0.6.0", 1),
    ("10.0.0", "9.0.0", 1),
    # v0.6.9: a planned pre-release sits just before its own release and after the one before.
    ("0.6.9-alpha", "0.6.9", -1),
    ("0.6.9", "0.6.9-alpha", 1),
    ("0.6.9-alpha", "0.6.8", 1),
    ("0.6.9-alpha", "0.6.9-alpha", 0),
    # v0.6.11: a second planned pre-release sits between the first and the release.
    ("0.6.11-alpha", "0.6.11-beta", -1),
    ("0.6.11-beta", "0.6.11-alpha", 1),
    ("0.6.11-beta", "0.6.11", -1),
    ("0.6.11", "0.6.11-beta", 1),
    ("0.6.11-beta", "0.6.10", 1),
    ("0.6.11-beta", "0.6.11-beta", 0),
    ("0.6.12-alpha", "0.6.11-beta", 1),
    # A stage's later pre-releases, numbered from .2: after the stage's first, before the next
    # stage, and compared as numbers - .10 after .9, which text would put first.
    ("0.6.11-alpha", "0.6.11-alpha.2", -1),
    ("0.6.11-alpha.2", "0.6.11-beta", -1),
    ("0.6.11-beta", "0.6.11-beta.2", -1),
    ("0.6.11-beta.2", "0.6.11-beta", 1),
    ("0.6.11-beta.2", "0.6.11-beta.3", -1),
    ("0.6.11-beta.9", "0.6.11-beta.10", -1),
    ("0.6.11-beta.999", "0.6.11", -1),
    ("0.6.11", "0.6.11-beta.2", 1),
    ("0.6.11-beta.2", "0.6.10", 1),
    ("0.6.11-beta.2", "0.6.11-beta.2", 0),
    ("0.6.12-alpha", "0.6.11-beta.999", 1),
]

MALFORMED = ["1.2", "1.2.3.4", "v1.2.3", "1.2.3-rc1", "1.2.3-rc", "1.2.3-beta1", "1.2.3-Beta",
             "1.2.3-alpha-beta", "1.2.3-alpha1", "", "1.2.x", "1234567.0.0",
             "1.2.3-beta.1", "1.2.3-beta.0", "1.2.3-beta.02", "1.2.3-beta.1000", "1.2.3-beta.2.1",
             "1.2.3-beta.", "1.2.3-rc.2", "1.2.3-Beta.2"]

PROBE = r"""
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0

# The real functions, lifted out of the shipped script. Running the script itself would
# install something; this defines exactly the parts under test and nothing else.
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($env:CAR_BOOTSTRAP, [ref]$null, [ref]$errors)
if ($errors -and $errors.Count) { throw 'bootstrap.ps1 does not parse' }
$wanted = @('Get-FinalUri', 'Assert-TrustedHost', 'Get-VersionParts',
            'Compare-ProductVersion', 'Get-NewestPublishedVersion')
$found = @()
foreach ($node in $ast.FindAll({ param($n)
        $n -is [System.Management.Automation.Language.FunctionDefinitionAst] }, $true)) {
    if ($wanted -contains $node.Name) {
        $found += $node.Name
        Invoke-Expression $node.Extent.Text
    }
}
foreach ($name in $wanted) {
    if ($found -notcontains $name) { throw ('bootstrap.ps1 has no ' + $name) }
}

# The one constant those functions close over.
$allowedAst = $ast.FindAll({ param($n)
        $n -is [System.Management.Automation.Language.AssignmentStatementAst] -and
        $n.Left.Extent.Text -eq '$AllowedHosts' }, $true)
if (-not $allowedAst) { throw 'bootstrap.ps1 has no $AllowedHosts' }
Invoke-Expression $allowedAst[0].Extent.Text

$Release = [pscustomobject]@{
    owner  = $env:CAR_OWNER
    repo   = $env:CAR_REPO
    latest = 'https://github.com/' + $env:CAR_OWNER + '/' + $env:CAR_REPO + '/releases/latest'
}

# Where the network was. Every case says what the request ended up at, and nothing here
# opens a socket.
$script:NextFinal = $null
$script:Shape = 'five'
$script:Calls = 0
function Invoke-WebRequest {
    param([string]$Uri, [switch]$UseBasicParsing, [string]$Method,
          [int]$MaximumRedirection, [int]$TimeoutSec, [string]$OutFile, [switch]$PassThru)
    $script:Calls += 1
    $script:Method = $Method
    $script:Asked = $Uri
    if ($script:NextFinal -eq 'throw') { throw 'the network is not there' }
    $base = New-Object psobject
    if ($script:NextFinal) {
        if ($script:Shape -eq 'five') {
            $base | Add-Member -MemberType NoteProperty -Name ResponseUri -Value ([Uri]$script:NextFinal)
        } else {
            $message = New-Object psobject
            $message | Add-Member -MemberType NoteProperty -Name RequestUri -Value ([Uri]$script:NextFinal)
            $base | Add-Member -MemberType NoteProperty -Name RequestMessage -Value $message
        }
    }
    $response = New-Object psobject
    $response | Add-Member -MemberType NoteProperty -Name BaseResponse -Value $base
    return $response
}

$out = @{ redirects = @{}; ordering = @{}; malformed = @{}; probe = @{} }

foreach ($pair in (ConvertFrom-Json $env:CAR_REDIRECTS).PSObject.Properties) {
    $script:NextFinal = $pair.Value
    $script:Shape = 'five'
    try { $out.redirects[$pair.Name] = (Get-NewestPublishedVersion -Release $Release) }
    catch { $out.redirects[$pair.Name] = 'REFUSED' }
}

foreach ($row in (ConvertFrom-Json $env:CAR_ORDERING)) {
    try { $out.ordering[$row[0] + ' ' + $row[1]] = (Compare-ProductVersion -Left $row[0] -Right $row[1]) }
    catch { $out.ordering[$row[0] + ' ' + $row[1]] = 'REFUSED' }
}

foreach ($bad in (ConvertFrom-Json $env:CAR_MALFORMED)) {
    try { $null = Get-VersionParts $bad; $out.malformed[[string]$bad] = 'ACCEPTED' }
    catch { $out.malformed[[string]$bad] = 'REFUSED' }
}

# The request itself: no body, and the URL asked for is the constant, not a value.
$script:NextFinal = 'https://github.com/' + $env:CAR_OWNER + '/' + $env:CAR_REPO + '/releases/tag/v1.2.3'
$script:Calls = 0
$null = Get-NewestPublishedVersion -Release $Release
$out.probe['method'] = $script:Method
$out.probe['asked'] = $script:Asked
$out.probe['calls'] = $script:Calls

# PowerShell 7 reports the final URL under a different name; the resolver reads both.
$script:Shape = 'seven'
$out.probe['pwsh7'] = Get-NewestPublishedVersion -Release $Release

# A response that says nothing about where it came from is a refusal, not a guess.
$script:NextFinal = $null
$script:Shape = 'five'
try { $null = Get-NewestPublishedVersion -Release $Release; $out.probe['silent'] = 'ACCEPTED' }
catch { $out.probe['silent'] = 'REFUSED' }

# The same guard on its own, because every download goes through it and only the update
# check goes through the resolver above. A silent pass here would accept an archive from
# wherever a redirect chain happened to end.
function New-Response {
    param([string]$Final)
    $base = New-Object psobject
    if ($Final) { $base | Add-Member -MemberType NoteProperty -Name ResponseUri -Value ([Uri]$Final) }
    $response = New-Object psobject
    $response | Add-Member -MemberType NoteProperty -Name BaseResponse -Value $base
    return $response
}
$out.trust = @{}
$trust = @{
    'nothing'      = $null
    'foreign'      = 'https://example.invalid/x.zip'
    'plain_http'   = 'http://github.com/x.zip'
    'lookalike'    = 'https://github.com.example.invalid/x.zip'
    'subdomain'    = 'https://evil.github.com.invalid/x.zip'
    'github'       = 'https://github.com/x.zip'
    'objects'      = 'https://objects.githubusercontent.com/x.zip'
    'assets'       = 'https://release-assets.githubusercontent.com/x.zip'
}
foreach ($pair in $trust.GetEnumerator()) {
    try {
        Assert-TrustedHost -Response (New-Response -Final $pair.Value) -What 'The archive'
        $out.trust[$pair.Key] = 'ACCEPTED'
    } catch { $out.trust[$pair.Key] = 'REFUSED' }
}

# So is a release.json with nothing to ask.
try {
    $null = Get-NewestPublishedVersion -Release ([pscustomobject]@{ owner = 'x' })
    $out.probe['incomplete'] = 'ACCEPTED'
} catch { $out.probe['incomplete'] = 'REFUSED' }

$out | ConvertTo-Json -Depth 6 -Compress
"""


@unittest.skipUnless(POWERSHELL.is_file(), "the bootstrap is PowerShell on Windows")
class ResolverTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        environment = dict(
            os.environ,
            CAR_BOOTSTRAP=str(BOOTSTRAP),
            CAR_OWNER=OWNER,
            CAR_REPO=REPO,
            CAR_REDIRECTS=json.dumps({name: final for name, (final, _) in REDIRECTS.items()}),
            CAR_ORDERING=json.dumps([[left, right] for left, right, _ in ORDERING]),
            CAR_MALFORMED=json.dumps(MALFORMED),
        )
        result = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-Command", PROBE],
                                capture_output=True, encoding="locale", errors="replace", timeout=300, env=environment)
        cls.result = result
        cls.answer = json.loads(result.stdout) if result.returncode == 0 and result.stdout.strip() else {}

    def setUp(self):
        if not self.answer:
            self.fail("the probe did not run: " + (self.result.stderr or self.result.stdout)[-2000:])

    def test_a_tag_under_this_repository_is_read_as_its_three_numbers(self):
        for name, (_, expected) in sorted(REDIRECTS.items()):
            if expected is None:
                continue
            with self.subTest(name):
                self.assertEqual(self.answer["redirects"][name], expected)

    def test_everything_else_is_refused(self):
        """Each of these is a way an answer could come from somewhere that is not this
        project, or could be a version that is not a version."""
        for name, (_, expected) in sorted(REDIRECTS.items()):
            if expected is not None:
                continue
            with self.subTest(name):
                self.assertEqual(self.answer["redirects"][name], "REFUSED")

    def test_versions_are_ordered_as_numbers(self):
        for left, right, expected in ORDERING:
            with self.subTest("%s vs %s" % (left, right)):
                self.assertEqual(self.answer["ordering"]["%s %s" % (left, right)], expected)

    def test_a_version_that_is_not_one_is_refused(self):
        for bad in MALFORMED:
            with self.subTest(bad):
                self.assertEqual(self.answer["malformed"][str(bad)], "REFUSED")

    def test_it_asks_for_no_body_and_asks_only_the_constant(self):
        probe = self.answer["probe"]
        self.assertEqual(probe["method"], "Head", "a body that is never parsed is a body "
                                                  "that should not have been transferred")
        self.assertEqual(probe["asked"],
                         "https://github.com/%s/%s/releases/latest" % (OWNER, REPO))
        self.assertEqual(probe["calls"], 1, "one question, one request")

    def test_it_reads_the_final_url_on_powershell_7_too(self):
        self.assertEqual(self.answer["probe"]["pwsh7"], "1.2.3")

    def test_a_response_that_hides_where_it_came_from_is_refused(self):
        self.assertEqual(self.answer["probe"]["silent"], "REFUSED")

    def test_a_release_file_with_nothing_to_ask_is_refused(self):
        self.assertEqual(self.answer["probe"]["incomplete"], "REFUSED")

    def test_only_the_three_github_hosts_may_have_served_a_download(self):
        """`Assert-TrustedHost` guards every download, not only the update check, and a
        host that merely contains `github.com` is not one of them."""
        self.assertEqual(
            {name: verdict for name, verdict in sorted(self.answer["trust"].items())},
            {"assets": "ACCEPTED", "foreign": "REFUSED", "github": "ACCEPTED",
             "lookalike": "REFUSED", "nothing": "REFUSED", "objects": "ACCEPTED",
             "plain_http": "REFUSED", "subdomain": "REFUSED"})


@unittest.skipUnless(POWERSHELL.is_file(), "the bootstrap is PowerShell on Windows")
class EndToEndTests(unittest.TestCase):
    """The whole script, run, with nowhere to ask.

    The resolver tests above replace the network; these replace the answer. A copy of the
    plugin is pointed at a port nothing is listening on, which is what an offline machine,
    a blocked proxy and a GitHub outage all look like from here. What matters is that the
    script says so - a machine that could not ask must never be told it is up to date -
    and that it exits with a code of its own, distinct from the one for "current".
    """

    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        root = Path(cls.folder.name) / "plugin"
        (root / "scripts").mkdir(parents=True)
        (root / "plugin").mkdir(parents=True)
        shutil.copyfile(BOOTSTRAP, root / "scripts" / "bootstrap.ps1")
        shutil.copyfile(ROOT / "plugin" / "plugin.json",
                        root / "plugin" / "plugin.json")
        release = json.loads((ROOT / "scripts" / "release.json").read_text(encoding="utf-8"))
        # Refused at once, with no name to look up and no packet leaving the machine.
        release["latest"] = "https://127.0.0.1:1/releases/latest"
        release["releases"] = "https://127.0.0.1:1/releases/list"
        (root / "scripts" / "release.json").write_text(
            json.dumps(release, indent=2), encoding="utf-8")
        cls.script = root / "scripts" / "bootstrap.ps1"
        # An empty home, so the plugin's own version is the one it compares.
        cls.home = Path(cls.folder.name) / "home"
        cls.home.mkdir()

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def run_it(self, *arguments):
        """Both streams, always as text, and never None - a message that reads a stream
        which is not there hides the failure it was written to explain."""
        return subprocess.run(
            [str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
             "-File", str(self.script), *arguments],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300,
            # Decoded as UTF-8 rather than by the machine's locale: PowerShell's own error
            # messages are localised, and where they are not in the console's code page the
            # default reader raises inside its thread and hands back no output at all -
            # which reads as a product bug and is not one.
            text=True, encoding="utf-8", errors="replace",
            env=dict(os.environ, ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME=str(self.home), ANTIGRAVITY_AUTO_RESUME_OUTSIDE="1"))

    def test_a_machine_that_cannot_ask_is_told_so(self):
        result = self.run_it("-CheckOnly")
        self.assertEqual(result.returncode, 12, (result.stdout or "")[-1500:])
        self.assertIn("update: unavailable", result.stdout)
        self.assertNotIn("update: current", result.stdout)
        self.assertIn("This says nothing about whether an update exists", result.stdout)

    def test_it_installs_nothing_when_it_cannot_ask(self):
        result = self.run_it("-Update")
        self.assertEqual(result.returncode, 12, (result.stdout or "")[-1500:])
        self.assertIn("update: unavailable", result.stdout)
        self.assertEqual(sorted(p.name for p in self.home.iterdir()), [])

    def test_the_two_questions_are_not_asked_together(self):
        result = self.run_it("-CheckOnly", "-Update")
        self.assertEqual(result.returncode, 12)
        self.assertIn("not both", result.stdout)

    def test_a_local_file_is_not_an_update(self):
        result = self.run_it("-Update", "-ArchivePath", str(self.script))
        self.assertEqual(result.returncode, 12)
        self.assertIn("different questions", result.stdout)

    def test_asking_reaches_the_network_and_nothing_else(self):
        """It refuses before it writes: no working directory, no partial install."""
        before = sorted(p.name for p in Path(self.folder.name).iterdir())
        self.run_it("-CheckOnly")
        self.assertEqual(sorted(p.name for p in Path(self.folder.name).iterdir()), before)


@unittest.skipUnless(POWERSHELL.is_file(), "the bootstrap is PowerShell on Windows")
class NeverGoesBackwardsTests(unittest.TestCase):
    """An installation is replaced by an older one only on purpose.

    `-Update` leaves the machine ahead of the plugin tree it was started from: Codex's copy
    of the plugin is still whatever version it fetched, and the installation is now newer.
    The next ordinary run of this script then sees a version it does not have. Before this
    guard, that run downloaded it and installed it over the newer one - silently, under the
    name of setting the plugin up, which Codex may do on its own.

    The installation here is a directory laid out the way `Get-InstalledVersion` reads it,
    with no network reachable, so a run that decides to download fails loudly instead of
    quietly succeeding.
    """

    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        cls.root = Path(cls.folder.name) / "plugin"
        (cls.root / "scripts").mkdir(parents=True)
        (cls.root / "plugin").mkdir(parents=True)
        shutil.copyfile(BOOTSTRAP, cls.root / "scripts" / "bootstrap.ps1")
        cls.manifest = json.loads(
            (ROOT / "plugin" / "plugin.json").read_text(encoding="utf-8"))
        release = json.loads((ROOT / "scripts" / "release.json").read_text(encoding="utf-8"))
        # Nothing is listening, so any download attempt is an unmistakable failure.
        release["repository_configured"] = True
        release["owner"] = OWNER
        release["repo"] = REPO
        release["download"] = "https://127.0.0.1:1/releases/download/v{version}/"
        release["latest"] = "https://127.0.0.1:1/releases/latest"
        release["releases"] = "https://127.0.0.1:1/releases/list"
        (cls.root / "scripts" / "release.json").write_text(
            json.dumps(release, indent=2), encoding="utf-8")
        cls.script = cls.root / "scripts" / "bootstrap.ps1"

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def plugin_at(self, version):
        manifest = dict(self.manifest, version=version)
        (self.root / "plugin" / "plugin.json").write_text(
            json.dumps(manifest, indent=2), encoding="utf-8")

    def installation_at(self, version):
        """The three things `Get-InstalledVersion` looks at, and the files `Get-IncompleteWatcherFile` asks for."""
        home = Path(self.folder.name) / ("home-" + version)
        (home / "runtime").mkdir(parents=True, exist_ok=True)
        (home / "runtime" / "python.exe").write_bytes(b"not a real interpreter")
        (home / "app" / "plugin").mkdir(parents=True, exist_ok=True)
        (home / "app" / "plugin" / "plugin.json").write_text(
            json.dumps({"name": "antigravity-auto-resume", "version": version}), encoding="utf-8")
        watcherfiles.put(home)
        return home

    def run_it(self, home, *arguments):
        return subprocess.run(
            [str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
             "-File", str(self.script), *arguments],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300,
            text=True, encoding="utf-8", errors="replace",
            env=dict(os.environ, ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME=str(home), ANTIGRAVITY_AUTO_RESUME_OUTSIDE="1"))

    def test_a_newer_installation_is_not_replaced_by_an_older_plugin(self):
        self.plugin_at("0.5.7")
        result = self.run_it(self.installation_at("0.6.0"))
        self.assertIn("0.6.0 is installed", result.stdout)
        self.assertIn("newer than", result.stdout)
        self.assertNotIn("Downloading", result.stdout)

    def test_the_same_version_still_reads_as_already_installed(self):
        self.plugin_at("0.6.0")
        result = self.run_it(self.installation_at("0.6.0"))
        self.assertIn("already installed", result.stdout)
        self.assertNotIn("newer than", result.stdout)
        self.assertNotIn("Downloading", result.stdout)

    def test_an_older_installation_is_still_upgraded(self):
        """The guard must not stop the case it was never about."""
        self.plugin_at("0.6.0")
        result = self.run_it(self.installation_at("0.5.7"))
        self.assertIn("Downloading v0.6.0", result.stdout)
        self.assertNotIn("already installed", result.stdout)

    def test_force_still_installs_over_a_newer_one(self):
        """Going back is allowed; it just has to be asked for."""
        self.plugin_at("0.5.7")
        result = self.run_it(self.installation_at("0.6.0"), "-Force")
        self.assertIn("Downloading v0.5.7", result.stdout)

    def test_an_installation_whose_version_cannot_be_read_is_not_treated_as_newer(self):
        home = self.installation_at("0.6.0")
        (home / "app" / "plugin" / "plugin.json").write_text("{ not json",
                                                                    encoding="utf-8")
        self.plugin_at("0.6.0")
        result = self.run_it(home)
        self.assertIn("Downloading v0.6.0", result.stdout)


# The network as the two tests below see it: the update question is answered with a redirect to a
# tag, and every other request - a download - fails the way an offline machine does. Every
# request is written down. The plugin's addresses point at a port nothing listens on as well, in
# case the stub were ever bypassed.
STUBBED_RUN = BRIDGE + r"""
function global:Invoke-WebRequest {
    param([string]$Uri, [string]$OutFile, [switch]$UseBasicParsing, [switch]$PassThru,
          [int]$MaximumRedirection, [int]$TimeoutSec, [string]$Method)
    Add-Content -LiteralPath $env:CAR_REQUESTS -Value (([string]$Method) + ' ' + $Uri) -Encoding UTF8
    if ($Method -eq 'Head') {
        $base = New-Object psobject
        $base | Add-Member -MemberType NoteProperty -Name ResponseUri -Value ([Uri]$env:CAR_LATEST)
        $response = New-Object psobject
        $response | Add-Member -MemberType NoteProperty -Name BaseResponse -Value $base
        return $response
    }
    throw 'there is no network here'
}
$arguments = @{}
foreach ($name in (ConvertFrom-Json $env:CAR_SWITCHES)) { $arguments[[string]$name] = $true }
& $env:CAR_SCRIPT @arguments
exit $LASTEXITCODE
"""


@unittest.skipUnless(POWERSHELL.is_file(), "the bootstrap is PowerShell on Windows")
class UnknownInstalledVersionTests(unittest.TestCase):
    """An installation whose version this copy does not know is not "nothing installed".

    A bootstrap knows the version words of its own day and no later one. The published v0.6.10
    and v0.6.11-alpha bootstraps knew `-alpha` and not `-beta`, so with 0.6.11-beta installed
    their comparison threw, and the throw was read as "no installation": a plain run downloaded
    the older release and installed it over the beta, and `-CheckOnly` or `-Update` died with no
    `update:` line at all. Those copies are published and cannot change. This one must not do the
    same with whatever word comes after `-beta`: it refuses without -Force, downloads nothing, and
    an update check answers "unavailable" - the one answer that claims nothing.
    """

    PLUGIN = "1.2.3-beta"
    # Words this copy does not know, after a version it would otherwise call newer.
    UNKNOWN = ("1.2.4-gamma", "1.2.4-rc1", "1.2.4-Beta", "1.2.4-beta.1")

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        plugin = self.root / "plugin"
        (plugin / "scripts").mkdir(parents=True)
        (plugin / "plugin").mkdir()
        shutil.copyfile(BOOTSTRAP, plugin / "scripts" / "bootstrap.ps1")
        manifest = json.loads((ROOT / "plugin" / "plugin.json").read_text(encoding="utf-8"))
        (plugin / "plugin" / "plugin.json").write_text(
            json.dumps(dict(manifest, version=self.PLUGIN)), encoding="utf-8")
        release = json.loads((ROOT / "scripts" / "release.json").read_text(encoding="utf-8"))
        release["repository_configured"] = True
        release["owner"] = OWNER
        release["repo"] = REPO
        release["download"] = "https://127.0.0.1:1/releases/download/v{version}/"
        release["latest"] = "https://127.0.0.1:1/releases/latest"
        release["releases"] = "https://127.0.0.1:1/releases/list"
        (plugin / "scripts" / "release.json").write_text(json.dumps(release), encoding="utf-8")
        self.script = plugin / "scripts" / "bootstrap.ps1"
        self.temp = self.root / "temp"
        self.temp.mkdir()
        self.requests = self.root / "requests.txt"

    def installation(self, version, name="") -> Path:
        """What Get-InstalledVersion and Get-InstalledEdition read, and nothing else."""
        home = self.root / ("home-%s%s" % (version, name))
        (home / "runtime").mkdir(parents=True)
        (home / "runtime" / "python.exe").write_bytes(b"not a real interpreter")
        (home / "app" / "plugin").mkdir(parents=True)
        (home / "app" / "plugin" / "plugin.json").write_text(
            json.dumps({"name": "antigravity-auto-resume", "version": version}), encoding="utf-8")
        (home / "app" / "scripts").mkdir()
        (home / "app" / "src" / "antigravity_auto_resume").mkdir(parents=True)
        return home

    def run_it(self, home, *switches):
        self.requests.unlink(missing_ok=True)
        environment = dict(os.environ, ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME=str(home), ANTIGRAVITY_AUTO_RESUME_OUTSIDE="1",
                           TEMP=str(self.temp), TMP=str(self.temp), CAR_SCRIPT=str(self.script),
                           CAR_SWITCHES=json.dumps(list(switches)), CAR_REQUESTS=str(self.requests),
                           CAR_LATEST=TAG + "v1.2.5")
        done = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy",
                               "Bypass", "-Command", STUBBED_RUN],
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                              encoding="utf-8", errors="replace", timeout=300, env=environment)
        asked = []
        if self.requests.is_file():
            asked = [line.split(" ", 1)[0] for line in
                     self.requests.read_text(encoding="utf-8-sig").splitlines() if line.strip()]
        return done.returncode, done.stdout, asked

    def test_a_plain_run_does_not_replace_it(self):
        for version in self.UNKNOWN:
            with self.subTest(version):
                home = self.installation(version)
                before = sorted(str(path) for path in home.rglob("*"))
                code, output, asked = self.run_it(home, "NoStartup")
                self.assertEqual(code, 1, output[-1500:])
                self.assertEqual(asked, [], "it asked the network: " + output[-1500:])
                self.assertNotIn("Downloading", output)
                self.assertIn("cannot read", output)
                self.assertIn("Add -Force to install v%s over it" % self.PLUGIN, output)
                self.assertEqual(sorted(str(path) for path in home.rglob("*")), before)
                self.assertEqual(list(self.temp.glob("antigravity-auto-resume-*")), [])

    def test_force_still_replaces_it(self):
        """Going back is allowed; it has to be asked for - and so does replacing what it cannot read."""
        code, output, asked = self.run_it(self.installation(self.UNKNOWN[0]), "NoStartup", "Force")
        self.assertEqual(code, 1, "the stub network refuses the download: " + output[-1500:])
        self.assertIn("Downloading v%s" % self.PLUGIN, output)
        self.assertEqual(asked, [""])

    def test_an_update_check_answers_unavailable(self):
        """Not "current", not "available", and not an error with no answer: the settings window
        reads the `update:` line and the exit code, and both have to be there."""
        for switch in ("CheckOnly", "Update"):
            for version in self.UNKNOWN:
                with self.subTest(switch=switch, version=version):
                    code, output, asked = self.run_it(self.installation(version, "-" + switch), switch)
                    self.assertEqual(code, 12, output[-1500:])
                    self.assertIn("update: unavailable", output)
                    for wrong in ("update: current", "update: available", "update: newer-local"):
                        self.assertNotIn(wrong, output)
                    self.assertIn("This says nothing about whether an update exists", output)
                    self.assertEqual(asked, ["Head"], "only the question is asked: " + output[-1500:])

    def test_a_numbered_pre_release_is_not_an_unknown_word(self):
        """A stage's later pre-release, `-beta.2`, is read by this copy: an installation at one is
        compared, and the update check answers with it rather than "unavailable"."""
        code, output, asked = self.run_it(self.installation("1.2.4-beta.2", "-numbered"), "CheckOnly")
        self.assertEqual(code, 10, output[-1500:])
        self.assertIn("update: available 1.2.4-beta.2 1.2.5", output)
        self.assertNotIn("cannot read", output)
        # The question, and then the list of releases for a pre-release, which the stub cannot
        # answer: nothing is offered, and the answer above stands.
        self.assertEqual(asked, ["Head", "Get"], "only the two questions are asked: " + output[-1500:])
        self.assertNotIn("prerelease:", output)


class InstalledCopyCanAskTests(unittest.TestCase):
    """An installation carries the script that answers the update question.

    The window runs `<home>/app/scripts/bootstrap.ps1` with `<home>/app/scripts/release.json`
    beside it. Both arrive only because `scripts` is one of the trees the release packs, and
    nothing else in the suite would notice that changing: the feature would keep passing every
    test here and stop working on every installed machine, where the button would report a
    broken installation.
    """

    def setUp(self):
        import sys
        sys.path.insert(0, str(ROOT / "build"))
        import make_release
        self.release = make_release

    def test_the_release_packs_the_scripts_tree(self):
        self.assertIn("scripts", self.release.APP_TREES)

    def test_nothing_excludes_the_two_files_the_window_runs(self):
        for name in ("scripts/bootstrap.ps1", "scripts/release.json"):
            with self.subTest(name):
                path = Path(name)
                self.assertTrue((ROOT / path).is_file())
                self.assertTrue(self.release._wanted(path),
                                "the release builder would leave this out")

    def test_the_payload_root_is_the_two_files_the_installer_copies_by_name(self):
        """`make_release` writes them and the bootstrap refuses anything else there, so the
        two lists have to agree or every install rejects every release."""
        builder = (ROOT / "build" / "make_release.py").read_text(encoding="utf-8")
        self.assertIn('stage / "payload" / "antigravity-auto-resume.ico"', builder)
        self.assertIn('shutil.copyfile(source, stage / "payload" / GUI_EXE)', builder)
        # Not conditional: a build without the icon would produce a release nothing installs.
        self.assertIn("missing assets/antigravity-auto-resume.ico", builder)
        bootstrap = BOOTSTRAP.read_text(encoding="utf-8")
        self.assertIn("$rootFiles = @('AntigravityAutoResumeSettings.exe', 'antigravity-auto-resume.ico')",
                      bootstrap)



HASH_PROBE = r"""
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0

# The real function, lifted out of the shipped script, so this tests what installs run.
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($env:CAR_BOOTSTRAP, [ref]$null, [ref]$errors)
if ($errors -and $errors.Count) { throw 'bootstrap.ps1 does not parse' }
$found = $false
foreach ($node in $ast.FindAll({ param($n)
        $n -is [System.Management.Automation.Language.FunctionDefinitionAst] }, $true)) {
    if ($node.Name -eq 'Get-Sha256') { $found = $true; Invoke-Expression $node.Extent.Text }
}
if (-not $found) { throw 'bootstrap.ps1 has no Get-Sha256' }

# Whatever else this session can or cannot resolve, the digest has to come out.
if (Get-Command Get-FileHash -ErrorAction SilentlyContinue) {
    Remove-Item function:\Get-FileHash -ErrorAction SilentlyContinue
}
Write-Output (Get-Sha256 -Path $env:CAR_FILE)
"""


@unittest.skipUnless(POWERSHELL.is_file(), "the bootstrap is PowerShell on Windows")
class DigestTests(unittest.TestCase):
    """The number that decides whether anything is installed.

    A user pressed the Dashboard's update button on a published build: the archive
    downloaded, and then the verification step failed with "'Get-FileHash' is not
    recognized as a cmdlet". The script refused to install, which is the right end of a
    verification it could not perform - but the update was unusable, and the reason it
    gave named a cmdlet rather than anything a person could do something about.

    `build/make_gui.ps1` had already met the same thing under the release runner's
    module path and moved to the runtime's own SHA-256. The shipped script had not.
    """

    def digest_through_powershell(self, path: Path) -> str:
        done = subprocess.run(
            [str(POWERSHELL), "-NoProfile", "-NonInteractive", "-Command", HASH_PROBE],
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300,
            env=dict(os.environ, CAR_BOOTSTRAP=str(BOOTSTRAP), CAR_FILE=str(path)))
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        return done.stdout.strip().splitlines()[-1].strip()

    def test_it_agrees_with_a_known_sha256(self):
        with tempfile.TemporaryDirectory() as folder:
            sample = Path(folder) / "archive.zip"
            # Not text: the bug would hide behind an encoding that happened to round-trip.
            sample.write_bytes(bytes(range(256)) * 997)
            expected = hashlib.sha256(sample.read_bytes()).hexdigest()
            self.assertEqual(self.digest_through_powershell(sample), expected)

    def test_it_answers_for_an_empty_file_too(self):
        with tempfile.TemporaryDirectory() as folder:
            sample = Path(folder) / "empty.zip"
            sample.write_bytes(b"")
            self.assertEqual(self.digest_through_powershell(sample),
                             hashlib.sha256(b"").hexdigest())

    def test_it_is_lower_case_hex_because_the_pin_is_compared_as_text(self):
        with tempfile.TemporaryDirectory() as folder:
            sample = Path(folder) / "archive.zip"
            sample.write_bytes(b"antigravity-auto-resume")
            digest = self.digest_through_powershell(sample)
            self.assertRegex(digest, r"^[0-9a-f]{64}$")


if __name__ == "__main__":
    unittest.main()
