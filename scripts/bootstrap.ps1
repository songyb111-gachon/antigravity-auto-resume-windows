<#
    Fetch and install a verified Antigravity Auto Resume release.

    The release carries the bundled runtime, Dashboard and Antigravity plugin templates.
    Its installer renders and publishes the plugin locally.

    What it will fetch
      * Exactly one URL shape, built from constants in scripts/release.json and a
        version this script chose. An ordinary run fetches the version in the plugin's
        own manifest and nothing else. -Update fetches the version it read out of a
        redirect under this exact repository, as three integers. -Version fetches a
        pre-release the update check would offer, which is how a person's yes to that offer
        reaches it, and what was typed never reaches the URL as typed: only a pre-release in
        this product's own grammar is accepted, and it is rebuilt from its integers and one of
        two words. -Pick fetches a version the list of releases offers, rebuilt the same way.
      * Over HTTPS, with TLS 1.2 at minimum, from github.com - and the final response
        URI has to be one of the three hosts in $AllowedHosts below, because a release
        download redirects to GitHub's object storage and nowhere else. The archive and
        its checksum hold every address they are redirected to to the same rule before it
        is asked, and their answer before a byte of it is written (Open-Download).

    What it verifies, before anything is executed
      * SHA-256. Against the digest pinned in scripts/release.json when there is one,
        and otherwise against the .sha256 published beside the archive. The pinned case
        is the strong one; the sidecar case is trust-on-first-use over TLS to GitHub.
        There is a third case, and it is the reason this paragraph is longer than it
        looks like it should be: a file handed to -ArchivePath has no sidecar to fetch,
        so with no pinned digest for that version nothing is compared at all and only
        the contents checks below stand behind it. This script prints which of the
        three it did rather than letting a reader assume the strongest one.
      * That the archive is a coherent build of this exact product and version: the
        files the release is defined to contain are all present, and the manifest
        inside it declares the same version as the plugin doing the fetching.
      * That no entry escapes the extraction directory.
      A failure at any point deletes what was downloaded and stops. Nothing is executed
      from an archive that did not pass.

    What it never does
      No administrator rights, no change to any Windows security setting, no execution
      policy change beyond this one process, nothing piped from the network into a
      shell, and no code from the archive is run before the archive has been verified.

    Asking whether there is a newer release
      -CheckOnly asks and answers. -Update asks, and installs the answer when it is
      newer. Neither happens unless a person asks for it: nothing here polls, and a
      watcher nobody has asked makes no request to github.com at all.

      The question is answered without parsing anything github.com sends. The request
      is a HEAD to the releases/latest URL in scripts/release.json, so no body is
      transferred, and the answer is read out of the URL the request ended at: the path
      has to begin with the exact owner and repository this product is published from,
      and what follows has to be a tag named vMAJOR.MINOR.PATCH. The version is rebuilt
      from those three integers, so the only thing that crosses from the network into a
      download URL is arithmetic.

      An update is refused unless it is strictly newer, compared as numbers and never as
      text. A local build ahead of everything published is reported as that and left
      alone. Everything an ordinary install verifies - the checksum, the contents, the
      version inside the archive - is verified for an update too, and it goes through the
      same installer, which keeps the state and the decisions already on the machine.

    Offering a pre-release
      releases/latest never names a pre-release, so -CheckOnly asks one more question once
      github.com has answered the first: one GET to GitHub's list of this repository's
      releases (`releases` in scripts/release.json, api.github.com, unauthenticated, the
      ten newest). It looks for the newest one that is published, not a draft, marked a
      pre-release, tagged vMAJOR.MINOR.PATCH-alpha or -beta with a stage's number, and
      newer than both the installed version and the newest release. It says so on a line
      of its own, `prerelease: v<version>`, and nothing else in the answer changes: a list
      that cannot be read, is too large or is malformed offers nothing, and the `update:`
      line and the exit code are the ones the first question gave. A redirect is not
      followed, so this request goes to api.github.com and nowhere else.

      Nothing installs a pre-release unless a person says yes to it: the settings window
      asks, and its yes runs -Version with the version offered. -Version asks both questions
      again first, because a release may have been published while the question was open, and
      installs only what the check would still offer: a pre-release the list names as
      published, newer than what is installed and newer than the newest release, over an
      installation, in its edition and keeping its state. A release newer than it is answered
      as the check answers it, `update: available`, and nothing is downloaded. A pre-release
      is never pinned, so it is verified against the .sha256 published beside it.

      Both of the check's later requests - this list and the compatibility data - are given a
      deadline of wall-clock time, not only -TimeoutSec: under Windows PowerShell 5.1 that
      bounds the wait for a response to begin, and a body that arrives slowly is read for as
      long as it keeps coming (Invoke-BoundedWebRequest).

    Listing the versions a person may pick
      -Versions is what the Dashboard's Install another version... asks when a person presses it,
      and at no other time. It reads the same list of this repository's releases through the one
      other address api.github.com is allowed for (`release_pages` in scripts/release.json): the
      same host and path, one page of thirty at a time, at most twenty pages, whose page number is
      the one thing put into it. Each page is checked as the update check's page is (Read-ReleasesPage),
      and a page that cannot be read, or a twentieth as full as the rest, lists nothing at all:
      `versions: unavailable`, exit 12. It downloads nothing, installs nothing and does not refresh
      the compatibility data.

      -Pick installs one row of it, the version and edition a person confirmed, and asks for the
      list again first: a row no longer offered as it was shown installs nothing (`pick: refused
      changed`). -Force comes exactly with an older row or one of the other edition and is refused
      with any other. The archive is fetched, checked and unpacked as every install's is; only then,
      under the install lock, is the state converted for a version on schema 3 - the installed
      version's own downgrade-state, which asks the watcher to stop and waits for it a minute, and
      never kills it - and only then does the archive's installer run. Each answer is a `pick:` line.

      Each version, in each edition, is offered or refused with its reason on a line of its own:
      nothing older than v0.6.2, no archive or no checksum to check it by, an edition change to an
      installer older than editions, a policy an administrator set that the version would stop
      applying (the policy key is read, never written), and - while I12 says so - a pre-release the
      update check would not offer. The list's versions are rebuilt from their integers like every
      other version here (Get-ChosenVersion), and only the names of the assets are read.

    Which edition it installs
      There are two, and an installation is one or the other: the advanced edition is the
      standard one plus one package in app\src. Nothing is stamped anywhere to say which; the
      package being there is the fact, for the product and for this script alike. A run
      installs the edition -Edition names; without it, the edition already installed, so a
      repair or an update never leaves it; with nothing installed, this plugin tree's own -
      the standard edition for a checkout, whose tree has no advanced package.
      The edition only ever chooses between the two constant archive names in release.json.

      Moving between editions is a reinstall, never an update. -Update refuses -Edition. A run
      that would replace one edition with the other needs -Edition and -Force: without -Force
      it downloads nothing and exits 14; with both, it says what the change keeps and changes
      before it fetches anything, and tells the installer the change was asked for. An archive
      of the other edition is refused like an archive of another version.

    Refreshing the Antigravity Desktop compatibility data
      At exactly two moments: -Compatibility (the Diagnostics page's refresh button), and
      an update check that reached github.com (-CheckOnly or -Update), in either edition.
      The standard watcher never asks. The advanced edition can opt in to running the
      same -CheckOnly once a week while idle.

      One GET to one constant URL with no query string - the data file on the main branch of
      this repository, at raw.githubusercontent.com and at no other host. Nothing about this
      machine is in the request; in particular the local Desktop version is not, which is
      why the whole file is fetched and matched locally. The body lands in a temporary file
      this script deletes, and it is never parsed or run here: it is handed to the
      installation's own Python validator (`controlcli compat-import`), which is the only
      thing that writes it anywhere, and refuses anything malformed, older than what is
      already in force, or of a format this version does not read. The data can only ever
      restrict what the watcher does. A refresh that fails leaves everything as it was, and
      it never changes what the update check answers.

      It says so before it asks: the host is named on the output, update check or not, so a
      second address is never contacted silently. And when it rides on an update check it
      gets only what is left of the time the settings window waits for that check
      ($CheckBudgetSeconds below), as a deadline its download cannot overrun however slowly
      the bytes arrive, so it can make the check neither late nor "running" - with too little
      left it is not attempted, and the data already in force still applies.

    Run: powershell -ExecutionPolicy Bypass -File scripts/bootstrap.ps1
         Add -Force to reinstall a version that is already present.
         Add -ArchivePath <zip> to install a file you already have. It is checked
         against the pinned digest when this version has one; otherwise only the
         contents checks apply, because there is no sidecar to fetch for a local file.
         Add -CheckOnly to ask whether a newer release exists and install nothing.
         Add -Update to install one if there is.
         Add -Version <pre-release> to install the pre-release -CheckOnly offered.
         Add -AskFirst, with -Update or -Version, to stop once the download is verified: the folder of
         its changelog on a `notes:` line, then `ask: install v<version>`, and a line on the input -
         `install` to go on, anything else to install nothing (the Dashboard's update, v0.6.16).
         Add -Compatibility to refresh the Antigravity Desktop compatibility data and nothing else.
         Add -Versions to list the versions the Dashboard may install instead, and install nothing.
         Add -Pick <version> -Edition <edition> to install one of them (with -Force when it is older
         or of the other edition).
         Add -Edition Standard or -Edition Advanced to choose the edition; over the other
         edition, add -Force as well, which is what replacing it takes.
#>
[CmdletBinding()]
param(
    [switch]$Force,
    [switch]$NoStartup,
    [string]$ArchivePath,
    [switch]$CheckOnly,
    [switch]$Update,
    [switch]$Compatibility,
    # A closed word, not a value: it only chooses which of two constant archive names is
    # fetched, and nothing of what was typed reaches a URL.
    [ValidateSet('Standard', 'Advanced')]
    [string]$Edition,
    # The pre-release a person said yes to when the update check offered it. Never spliced as
    # typed: Get-PrereleaseVersion accepts a pre-release in this product's grammar alone and
    # rebuilds it from its integers and one of two words.
    [string]$Version,
    # Lists every version a person may pick in the Dashboard's Install another version..., and why
    # each of the others cannot be. It installs nothing and takes no value.
    [switch]$Versions,
    # The version a person picked there and confirmed, with -Edition the edition of its row and -Force
    # exactly when that row is older or of the other edition. Never spliced as typed: Get-ChosenVersion
    # rebuilds it from its integers, and it is installed only if the list still offers it.
    [string]$Pick,
    # The Dashboard's update (v0.6.16): it shows what is new in the verified download before anything is installed,
    # and the person says whether to go on. Only a line on the input that is exactly `install` goes on.
    [switch]$AskFirst
)

# Started before anything else runs, so an update check can tell how much of its caller's
# patience is left for the compatibility refresh that rides on it ($CheckBudgetSeconds).
$ScriptClock = [Diagnostics.Stopwatch]::StartNew()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0
# Text in and out as UTF-8: the installed setup's lines are UTF-8, PowerShell 5.1 would decode them by the
# console's code page (949 on a Korean Windows: broken characters, issue #33), and the Dashboard and
# compat/desktopdata.py read this script's output as UTF-8. A process with no console to set is no failure.
try { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false } catch { }

$PluginRoot = Split-Path -Parent $PSScriptRoot
$AllowedHosts = @('github.com', 'objects.githubusercontent.com', 'release-assets.githubusercontent.com')

# The Antigravity Desktop compatibility data's one address: a constant, with no query string
# and nothing about this machine in it. It is the bundled data file, as it stands on main,
# where every change is a reviewed commit the tests validated before it could be served. Its
# host is allowed for this fetch alone - the archive's list above does not grow. The advanced
# edition's measurement data (below) is fetched from the same host under the same cap.
$CompatibilityUrl = 'https://raw.githubusercontent.com/songyb111-gachon/antigravity-auto-resume-windows/main/src/antigravity_auto_resume/data/antigravity_compat.json'
$CompatibilityHosts = @('raw.githubusercontent.com')
# The validator's own cap (compat/desktopdata.py DESKTOP_DATA_MAX_BYTES). A larger download is
# refused before Python is started.
$CompatibilityMaxBytes = 262144

# The refresh that rides on an update check shares that check's time. The settings window
# waits 120 s for -CheckOnly (gui/DashboardMaintenance.cs, CheckMilliseconds) and calls anything slower
# "running", and the update answer is printed after the refresh - so the refresh must be
# over, or never started, well inside that, whatever the network does. The HEAD to
# github.com alone can take its 60 s plus a name lookup, which -TimeoutSec does not count.
# The refresh gets what is left of $CheckBudgetSeconds after allowing for a lookup of its
# own and the validator's start, at most $CompatibilityCheckTimeoutMax, and is not attempted
# when that is under $CompatibilityCheckTimeoutMin. -Compatibility alone keeps 60 s.
$CheckBudgetSeconds = 90
$LookupAllowanceSeconds = 15
$ValidatorAllowanceSeconds = 10
$CompatibilityCheckTimeoutMax = 30
$CompatibilityCheckTimeoutMin = 5

# The update check's question about pre-releases: GitHub's list of this repository's releases,
# on its API host, which is allowed for that list alone - the update check's one page of it and the
# picker's pages of it (-Versions, below), and nothing else; the archive's list above does not
# grow. The list is the one body this script parses, so a larger one is refused before it is,
# and a malformed one offers nothing. It shares the check's time too, after the refresh, so it
# can make the check neither late nor "running": what is left of $CheckBudgetSeconds after a
# name lookup, at most $ReleasesTimeoutMax, and not attempted under $ReleasesTimeoutMin - a
# deadline for the whole request, body and all (Invoke-BoundedWebRequest). -Version, which the
# window waits far longer for, gives the same request $ReleasesVersionTimeout.
$ReleasesHosts = @('api.github.com')
# 32 MiB (the owner, 2026-11-23, v0.6.26; it was 2 MiB, then 8 MiB from v0.6.23): above the largest page GitHub can
# send, so a growing list or long notes can no longer reach it. That page is thirty releases, each with a body at
# GitHub's limit of 125,000 characters, every one of them a control character JSON writes as six (\u0001), a name
# of 1,024 such characters, sixteen files (twice what a release of this product carries) with names and labels of
# 255, and every author, uploader and URL field: about 24.6 million characters, 23.5 MiB
# (tests/test_release_pages_large.py builds it), which Windows PowerShell 5.1's ConvertFrom-Json reads in about a
# second. 32 MiB is over a third more than that.
# An installed copy keeps the bound of the bootstrap.ps1 it was installed with until it is updated: for those the only
# relief is keeping the release notes short.
$ReleasesMaxChars = 33554432
$ReleasesTimeoutMax = 15
$ReleasesTimeoutMin = 5
$ReleasesVersionTimeout = 60
# GitHub #41: when api.github.com refused the list because this network's share of its unauthenticated requests ran out
# (60 an hour, which a VPN or a shared connection spends for everyone behind it), when that share comes back - the
# X-RateLimit-Reset it sent, in Unix seconds, or 'unknown' - so the `releases:` line can name the limit rather than a
# list that "could not be read" (Write-ReleasesUnread). $null for every other failure. Set by Invoke-BoundedWebRequest.
$RateLimitReset = $null

# What -CheckOnly and -Update answer with. Four codes, because there are four answers and
# a caller that has to tell them apart should not have to read prose to do it. "Could not
# ask" is its own answer and never borrows the one for "up to date": a machine with no
# network would otherwise be told it is current, which is the one wrong thing an update
# check can say. An update that goes ahead exits with the installer's own code instead.
$ExitCurrent     = 0
$ExitAvailable   = 10
$ExitLocalNewer  = 11
$ExitUnavailable = 12
# -Compatibility answers with its own line, `compatibility: refreshed <sequence>`,
# `compatibility: refused <reason>` or `compatibility: unavailable`, and exits 0, 13 or 12.
# Refused is its own answer: the data arrived and the validator would not have it.
$ExitCompatibilityRefused = 13
# The other edition is installed and nothing said to replace it: nothing was downloaded and
# nothing changed. The installer refuses the same way with the same code, and Install.cmd
# reads it as its cue to ask.
$ExitOtherEdition = 14

# Install another version... (v0.6.12): which versions a person may pick, and which not.
# Nothing older than $PickFloor is offered: it is this app's first finished release, 0.1.0, and only its own alpha and
# beta were published before it (v0.6.x is Codex Auto Resume's line). Both were published with every question to GitHub
# switched off (release.json, repository_configured false), so from either the Dashboard could not bring a person back. The advanced edition is published from
# $AdvancedSince on (release.json, advanced.since), so no row of it is shown below that. An installer below
# $EditionsSince cannot be told an edition change was asked for, so a change of edition needs a target at least that
# new. The policy keys an administrator sets are read from
# $PolicySince on; while any of $PolicyValues is set, an older version would stop applying it, so
# none is offered. $PolicyValues are the values a version below $PolicySince would drop
# (src/antigravity_auto_resume/managed.py, VALUES): a value that guards a feature no older version has
# is not among them, since no older version could do what it holds back.
# This app's installer has known both editions and the policy keys since its first release, so $EditionsSince and
# $PolicySince are $PickFloor: no row this app's list can show is refused for either (edition-first,
# managed-policy). Codex Auto Resume, whose v0.6.26 this app began from, gained them in v0.6.11; the checks stay for
# a history that grows.
$PickFloor = '0.1.0'
# The first version that lists the installation in Add or remove programs and keeps an uninstaller for that entry
# (src/antigravity_auto_resume/addremove.py, FIRST_VERSION). A pick of anything older removes both first, since that
# version's own installer and uninstaller know neither and would leave an entry that says the wrong version and
# points at an uninstaller nothing removes.
$EntryFrom = '0.1.0'
$EditionsSince = '0.1.0'
$AdvancedSince = '0.1.2'
$PolicySince = '0.1.0'
$PolicyKeys = @('HKEY_LOCAL_MACHINE', 'HKEY_CURRENT_USER')
$PolicyPath = 'Software\Policies\AntigravityAutoResume'
$PolicyValues = @('DisableAutoResume', 'ForceObserveOnly', 'DisableUpdateCheck', 'DisableStatusFile',
                  'MaxRecoveryAttempts', 'QuietHours')
# The state's schema from each version on, newest first; the first row is this version's own. A
# target on schema 4 or 3 is offered with the state converted first (downgrade-state --to <its schema>,
# the word `convert3` on its row, which has meant "converted first" since schema 3 was the only older
# one); a target on any other is not offered at all. This app's history is one row: every version from its
# first release, 0.1.0, writes schema 6 (src/antigravity_auto_resume/store/schema.py, SCHEMA_VERSION), so every
# row it lists keeps the state as it is. A version that moves the schema adds its row at the top. Codex Auto Resume's
# rows (schemas 3 to 5, v0.6.0 to v0.6.26) are not this app's: none of its versions was published under this name.
# (The comma keeps one row a table of one row: @() would unroll it into its two values.)
$StateSchemaSince = @(,@('0.1.0', 6))
# The oldest schema whose reader may use this version's state (store/schema.py READABLE_FROM), and the first version
# whose store reads that mark. A target on this version's own schema keeps the state as it is (`kept`), and so does one
# from $StateMarkSince on whose schema is $StateReadableFrom or later: it reads a newer state so marked as its own. A
# version before $StateMarkSince knows no mark and reads its own schema alone. This app's store has read the mark
# since its first release (it began from Codex Auto Resume's v0.6.26, whose store has since v0.6.18), so a later
# schema marked readable from $StateReadableFrom is kept for every version from 0.1.0 on.
$StateReadableFrom = 5
$StateMarkSince = '0.1.0'
# The advanced edition first ships in 0.1.2, with form 10, readable from form 7.
$AdvancedStateSince = ,@('0.1.2', 10)
$AdvancedReadableFrom = 7
$AdvancedMarkSince = '0.1.2'
# The list is read page by page, $PickPageSize to a page (release_pages in release.json), at most
# $PickMaxPages of them - a page with fewer ends it, and so does a full one whose last release is older
# than $PickFloor, since the list is newest first and nothing past it is ever offered; a full last one
# that ends neither way is no answer - and all of it within $PickBudgetSeconds, each page within
# $PickPageTimeoutMax or what is left of the budget, whichever is less. The run is bounded by the budget
# alone, not by pages times a page's limit (the owner, 2026-11-23, audit4 F5: 60 s a page, as a slow
# network needs - 0.8 MB in 60 s is about 14 KB/s - where 20 s asked for about 40 KB/s; today three
# pages are read). The window waits longer than the budget for the answer. Twenty pages are 600
# published releases (v0.6.26; it was five, 150, and the 150th would have come around March 2027),
# so about 590 above the floor list in full - some years at the pace since v0.5.0. Thirty to a page
# is the page STANDARDS.md C3 names; a page of thirty of today's notes is about a fortieth of $ReleasesMaxChars.
$PickPageSize = 30
$PickMaxPages = 20
$PickBudgetSeconds = 400
$PickPageTimeoutMax = 60
# I12 as the owner amended it on 2026-10-03: its two pre-release clauses bind the update check's offer,
# and a version picked by name and confirmed - a pre-release too, older or newer - follows "older only
# with -Force", the confirmation being the yes. Both $false is I12 as it was written before: a
# pre-release only where the update check would offer that same one, the others greyed.
$PickNewerPrereleases = $true
$PickOlderPrereleases = $true
# -Pick refused to go ahead, and said why on its `pick: refused <reason>` line. Nothing was changed -
# except for `state`, which started the watcher again. Its own code: no answer to the update
# question, and not the other edition's refusal either.
$ExitPickRefused = 15
# -AskFirst, answered with anything but `install`: the download was verified and nothing was installed, said on an
# `update: later <installed> <version>` line. Its own code, apart from every answer of the update check.
$ExitLater = 16
# The archive was installed by its own setup program (Read-SetupHandover): handed over, neither failed nor installed by
# this script, said on an `update: handover <from> <version> <code>` or `pick: handover <version> <edition> <code>` line
# with that program's exit code.
$ExitHandedOver = 17

function Step { param([string]$Text) Write-Host ('  ' + $Text) }
function Ok   { param([string]$Text) Write-Host ('  [ok] ' + $Text) }
function Fail { param([string]$Text) Write-Host ('  [!] ' + $Text) -ForegroundColor Red }

function Warn { param([string]$m) Write-Host ('  [!]  ' + $m) -ForegroundColor Yellow }

# ----------------------------------------------------------------------- inside another app (v0.6.17)
# A process descended from an MSIX app - the Codex app, Claude desktop - writes HKCU and %APPDATA% into that app's
# private view, which Windows itself never reads. The repair branch below runs the installation's setup itself,
# never through install.ps1, so it asks what install.ps1 asks before it does: run by an agent inside one of those
# apps, the setup runs again outside through WMI instead, with this run's environment and ANTIGRAVITY_AUTO_RESUME_OUTSIDE=1,
# what it prints passed on as it prints it, and its exit code this run's (Resolve-OutsideRun). Where it cannot get
# out, it carries on and says once what may stay inside the app.
# >>> the outside gate: the same text as build/install/install.ps1's, which tests/test_host_app.py holds equal.
# Opens a process for limited query: its creation time (FILETIME; 0 where it cannot be opened) and its package
# family name (null without package identity).
$script:HostAppSource = @'
using System;
using System.Runtime.InteropServices;
using System.Text;
namespace AntigravityAutoResumeInstall
{
    public static class HostApp
    {
        [DllImport("kernel32.dll", ExactSpelling = true)]
        static extern IntPtr OpenProcess(uint access, bool inherit, int process);
        [DllImport("kernel32.dll", ExactSpelling = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        static extern bool GetProcessTimes(IntPtr process, out long created, out long exited, out long kernel, out long user);
        [DllImport("kernel32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
        static extern int GetPackageFamilyName(IntPtr process, ref uint length, StringBuilder name);
        [DllImport("kernel32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
        static extern int GetCurrentPackageFamilyName(ref uint length, StringBuilder name);
        [DllImport("kernel32.dll", ExactSpelling = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        static extern bool CloseHandle(IntPtr handle);

        public static long Open(int id, bool self, out string package)
        {
            package = null;
            IntPtr handle = OpenProcess(0x1000, false, id);
            if (handle == IntPtr.Zero) return 0;
            try
            {
                long created, exited, kernel, user;
                if (!GetProcessTimes(handle, out created, out exited, out kernel, out user)) return 0;
                var name = new StringBuilder(256);
                uint length = (uint)name.Capacity;
                int answer = self ? GetCurrentPackageFamilyName(ref length, name) : GetPackageFamilyName(handle, ref length, name);
                if (answer == 0 && name.Length > 0) package = name.ToString();
                return created;
            }
            finally
            {
                CloseHandle(handle);
            }
        }
    }
}
'@

function Find-PackagedAncestor {
    <#
        The package family name of this process, or of its nearest live ancestor that has one, or $null: the
        decision over a process table, `$Table[pid] = @{ Parent; Created; Package }`. The walk stops - outside -
        where a parent is not in the table or could not be opened (Created 0), where a parent was created after its
        child (its id was reused), on a cycle, and after 32 steps. Pure, so a test can feed it a table of its own.
    #>
    param([hashtable]$Table, [int]$Self)
    $row = $Table[$Self]
    if ($null -eq $row) { return $null }
    if ($row.Package) { return [string]$row.Package }
    $seen = @{ $Self = $true }
    for ($step = 0; $step -lt 32; $step++) {
        $id = [int]$row.Parent
        $parent = $Table[$id]
        if ($null -eq $parent -or -not $parent.Created) { return $null }
        if ($seen.ContainsKey($id)) { return $null }
        $seen[$id] = $true
        if ([long]$parent.Created -gt [long]$row.Created) { return $null }
        if ($parent.Package) { return [string]$parent.Package }
        $row = $parent
    }
    return $null
}

function Get-ProcessTable {
    # This process and its ancestors as far as the walk can go, for Find-PackagedAncestor.
    param([int]$Self)
    Add-Type -TypeDefinition $script:HostAppSource -ErrorAction Stop
    $parents = @{}
    foreach ($process in @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId -ErrorAction Stop)) {
        $parents[[int]$process.ProcessId] = [int]$process.ParentProcessId
    }
    $table = @{}
    $id = $Self
    for ($step = 0; $step -le 33 -and $parents.ContainsKey($id) -and -not $table.ContainsKey($id); $step++) {
        $package = $null
        $created = [AntigravityAutoResumeInstall.HostApp]::Open($id, ($id -eq $Self), [ref]$package)
        $table[$id] = @{ Parent = $parents[$id]; Created = $created; Package = $package }
        if (-not $created) { break }
        $id = $parents[$id]
    }
    return $table
}

function Get-OutsideSource {
    <#
        What the run outside executes: the same text on every run, whatever it is asked to do - no value is ever part
        of it (STANDARDS D8). What it is to do comes in its environment as the ANTIGRAVITY_AUTO_RESUME_RELAY_* variables
        Get-OutsideVariables writes, each value UTF-8 in base64, and it takes them out of its environment before
        anything else runs. It then runs the script or program by its full path with the switches and the named
        values, then the arguments as they are, with the chosen variables set, everything it prints appended line by
        line to the log as it prints it, and its exit code written to the code file last.
    #>
    return @(
        '$ErrorActionPreference = ''Continue'''
        '$relayText = New-Object System.Text.UTF8Encoding $false'
        '$relay = @{}'
        'foreach ($relayName in @([Environment]::GetEnvironmentVariables().Keys | ForEach-Object { [string]$_ })) {'
        '    if (-not $relayName.StartsWith(''ANTIGRAVITY_AUTO_RESUME_RELAY_'', [StringComparison]::OrdinalIgnoreCase)) { continue }'
        '    try { $relay[$relayName.Substring(30)] = $relayText.GetString([Convert]::FromBase64String([string][Environment]::GetEnvironmentVariable($relayName))) } catch { }'
        '    [Environment]::SetEnvironmentVariable($relayName, $null)'
        '}'
        '$relayLog = [string]$relay[''LOG'']'
        '$relayCode = 1'
        'try {'
        '    $relayNamed = @{}'
        '    for ($relayIndex = 0; $relayIndex -lt [int]$relay[''SWITCHES'']; $relayIndex++) { $relayNamed[[string]$relay[''SWITCH_'' + $relayIndex]] = $true }'
        '    for ($relayIndex = 0; $relayIndex -lt [int]$relay[''VALUES'']; $relayIndex++) { $relayNamed[[string]$relay[''VALUE_NAME_'' + $relayIndex]] = [string]$relay[''VALUE_'' + $relayIndex] }'
        '    $relayRest = @(for ($relayIndex = 0; $relayIndex -lt [int]$relay[''ARGUMENTS'']; $relayIndex++) { [string]$relay[''ARGUMENT_'' + $relayIndex] })'
        '    for ($relayIndex = 0; $relayIndex -lt [int]$relay[''VARIABLES'']; $relayIndex++) { [Environment]::SetEnvironmentVariable([string]$relay[''VARIABLE_NAME_'' + $relayIndex], [string]$relay[''VARIABLE_'' + $relayIndex]) }'
        '    & ([string]$relay[''SCRIPT'']) @relayNamed @relayRest *>&1 | ForEach-Object { [IO.File]::AppendAllText($relayLog, [string]$_ + "`r`n", $relayText) }'
        '    $relayCode = $LASTEXITCODE'
        '    if ($null -eq $relayCode) { $relayCode = 0 }'
        '} catch { [IO.File]::AppendAllText($relayLog, [string]$_ + "`r`n", $relayText) }'
        '[IO.File]::WriteAllText([string]$relay[''CODE''], [string]$relayCode)'
        'exit $relayCode'
    ) -join "`r`n"
}

function Get-OutsideVariables {
    <#
        What the run outside is to do, as "NAME=value" lines for its environment block - the ANTIGRAVITY_AUTO_RESUME_RELAY_*
        variables Get-OutsideSource reads, each value UTF-8 in base64, so no character of one is read as anything but
        itself: $Script - a script or a program - by its full path with $Switches and $Values, then $Arguments as they
        are, with $Environment's variables set (this process's own reach it anyway), what it prints appended to $Log
        and its exit code written to $CodeFile.
    #>
    param([string]$Script, [string[]]$Switches, [hashtable]$Values, [string[]]$Arguments, [string]$Log, [string]$CodeFile,
          [hashtable]$Environment)
    $given = [ordered]@{ SCRIPT = $Script; LOG = $Log; CODE = $CodeFile }
    $count = 0
    foreach ($name in $Switches) { $given['SWITCH_' + $count] = $name; $count++ }
    $given['SWITCHES'] = $count
    $count = 0
    if ($Values) {
        foreach ($name in @($Values.Keys | Sort-Object)) {
            $given['VALUE_NAME_' + $count] = $name
            $given['VALUE_' + $count] = $Values[$name]
            $count++
        }
    }
    $given['VALUES'] = $count
    $count = 0
    foreach ($argument in $Arguments) { $given['ARGUMENT_' + $count] = $argument; $count++ }
    $given['ARGUMENTS'] = $count
    $count = 0
    if ($Environment) {
        foreach ($name in @($Environment.Keys | Sort-Object)) {
            $given['VARIABLE_NAME_' + $count] = $name
            $given['VARIABLE_' + $count] = $Environment[$name]
            $count++
        }
    }
    $given['VARIABLES'] = $count
    $utf8 = New-Object System.Text.UTF8Encoding $false
    return [string[]]@(foreach ($key in $given.Keys) {
        'ANTIGRAVITY_AUTO_RESUME_RELAY_' + $key + '=' + [Convert]::ToBase64String($utf8.GetBytes([string]$given[$key]))
    })
}

function Send-OutsideLines {
    # The whole lines the run outside has added to $Log since byte $From, printed here; where it has got to. -All
    # prints a last line that has no line end too.
    param([string]$Log, [long]$From, [switch]$All)
    if (-not (Test-Path -LiteralPath $Log)) { return $From }
    $stream = $null
    $bytes = $null
    $read = 0
    try {
        $stream = New-Object System.IO.FileStream($Log, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read,
                                                  ([System.IO.FileShare]::ReadWrite -bor [System.IO.FileShare]::Delete))
        if ($stream.Length -le $From) { return $From }
        $null = $stream.Seek($From, [System.IO.SeekOrigin]::Begin)
        $bytes = New-Object byte[] ([int]($stream.Length - $From))
        $read = $stream.Read($bytes, 0, $bytes.Length)
    } catch {
        return $From
    } finally {
        if ($stream) { $stream.Dispose() }
    }
    $end = $read
    if (-not $All) { $end = [Array]::LastIndexOf($bytes, [byte]10, [Math]::Max(0, $read - 1)) + 1 }
    if ($end -le 0) { return $From }
    $lines = @([System.Text.Encoding]::UTF8.GetString($bytes, 0, $end) -split "`r`n|`n")
    if ($lines.Count -gt 0 -and $lines[$lines.Count - 1] -eq '') { $lines = @($lines | Select-Object -First ($lines.Count - 1)) }
    foreach ($line in $lines) { Write-Host $line }
    return $From + $end
}

function Invoke-Outside {
    <#
        Runs $Source in Windows PowerShell outside every app's private view: created by WMI's Win32_Process.Create,
        with this run's environment, $Variables (Get-OutsideVariables) and ANTIGRAVITY_AUTO_RESUME_OUTSIDE=1, its console
        hidden (SW_HIDE: WMI refuses CREATE_NO_WINDOW), in this run's folder. Passes on what it writes to $Log as it
        writes it, and returns its exit code once it has ended - or $null where it could not be started.
        $Source goes to it as a file, outside.ps1 beside $Log in this run's own folder (removed with that folder),
        written afresh from the constant each run and started with -File: never as base64 on the command line, the
        hidden encoded shape antivirus heuristics block (issue #65). -ExecutionPolicy Bypass lets the unsigned file
        run where it was already on this command line; the values stay in the environment block alone.
    #>
    param([string]$Source, [string[]]$Variables, [string]$Log, [string]$CodeFile)
    $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $sourceFile = Join-Path (Split-Path -Parent $Log) 'outside.ps1'
    [System.IO.File]::WriteAllText($sourceFile, $Source, (New-Object System.Text.UTF8Encoding $true))
    $line = '"' + $powershell + '" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + $sourceFile + '"'
    # This run's own ANTIGRAVITY_AUTO_RESUME_RELAY_* variables, if it has any, are not the run outside's: $Variables are.
    $environment = @(foreach ($variable in [Environment]::GetEnvironmentVariables().GetEnumerator()) {
        $name = [string]$variable.Key
        if ($name -ne 'ANTIGRAVITY_AUTO_RESUME_OUTSIDE' -and
            -not $name.StartsWith('ANTIGRAVITY_AUTO_RESUME_RELAY_', [StringComparison]::OrdinalIgnoreCase)) {
            $name + '=' + [string]$variable.Value
        }
    }) + 'ANTIGRAVITY_AUTO_RESUME_OUTSIDE=1' + @(foreach ($entry in $Variables) { [string]$entry })
    $startup = New-CimInstance -ClassName Win32_ProcessStartup -ClientOnly -Property @{
        ShowWindow = [uint16]0; EnvironmentVariables = [string[]]$environment }
    $created = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -ErrorAction Stop -Arguments @{
        CommandLine = $line; CurrentDirectory = [Environment]::CurrentDirectory; ProcessStartupInformation = $startup }
    if ($created.ReturnValue -ne 0 -or -not $created.ProcessId) { return $null }
    $id = [int]$created.ProcessId
    $process = $null
    try { $process = [System.Diagnostics.Process]::GetProcessById($id); $null = $process.Handle } catch { $process = $null }
    $position = [long]0
    while ($true) {
        if ($process) { $ended = $process.HasExited }
        else { $ended = (Test-Path -LiteralPath $CodeFile) -or -not (Get-Process -Id $id -ErrorAction SilentlyContinue) }
        $position = Send-OutsideLines -Log $Log -From $position
        if ($ended) { break }
        Start-Sleep -Milliseconds 200
    }
    $null = Send-OutsideLines -Log $Log -From $position -All
    $said = $null
    try { $said = [System.IO.File]::ReadAllText($CodeFile).Trim() } catch { $said = $null }
    $code = 0
    if ([int]::TryParse([string]$said, [ref]$code)) { return $code }
    return 1
}

function Resolve-OutsideRun {
    <#
        Whether this run goes on here: $null, or the exit code of the run outside that did its work instead. A run
        ANTIGRAVITY_AUTO_RESUME_OUTSIDE=1 marks is one: it never relaunches, and the mark goes no further than it.
    #>
    param([string]$Script, [string[]]$Switches, [hashtable]$Values, [string[]]$Arguments, [hashtable]$Environment)
    if ($env:ANTIGRAVITY_AUTO_RESUME_OUTSIDE -eq '1') {
        $env:ANTIGRAVITY_AUTO_RESUME_OUTSIDE = $null
        return $null
    }
    $app = $null
    try { $app = Find-PackagedAncestor -Table (Get-ProcessTable -Self $PID) -Self $PID } catch { $app = $null }
    if (-not $app) { return $null }
    $folder = Join-Path ([System.IO.Path]::GetTempPath()) ('AntigravityAutoResume-Outside-' + [guid]::NewGuid().ToString('N').Substring(0, 16))
    $code = $null
    try {
        $null = New-Item -ItemType Directory -Path $folder -ErrorAction Stop
        $log = Join-Path $folder 'output.txt'
        $codeFile = Join-Path $folder 'code.txt'
        $variables = Get-OutsideVariables -Script $Script -Switches $Switches -Values $Values -Arguments $Arguments `
                                          -Log $log -CodeFile $codeFile -Environment $Environment
        $code = Invoke-Outside -Source (Get-OutsideSource) -Variables $variables -Log $log -CodeFile $codeFile
    } catch {
        $code = $null
    } finally {
        Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
    }
    if ($null -ne $code) { return $code }
    $name = $app
    if ($app.LastIndexOf('_') -gt 0) { $name = $app.Substring(0, $app.LastIndexOf('_')) }
    Warn ('This may be running inside ' + $name + '. A program started from another app ' +
          'installed as a package can be, and Windows then keeps what it registers inside that app: the entry in ' +
          'Settings > Apps, the start at sign-in, the notifications'' name, the link handler and the Start menu ' +
          'entry. If Settings > Apps lacks the entry or it does not start at sign-in, open the Dashboard from the ' +
          'Start menu and choose Repair installation.')
    return $null
}
# <<< the outside gate

function Release-PickLockForRunOutside {
    <#
        The install lock a pick holds, let go of just before the installer runs - where that installer will relaunch
        itself outside another app's private view (v0.6.23 audit, N6). The relaunched copy is another process, and its
        WaitOne(0) on a mutex this process owns fails: "Another Antigravity Auto Resume installation is already running", so a
        pick from inside the Codex app or Claude desktop could never succeed. Where the installer runs here, on this
        thread, it takes the lock again as its owner, and the lock is kept to the end as before. Returns whether the lock
        is still held.
    #>
    param($Lock, [bool]$Held)
    if (-not $Held -or $env:ANTIGRAVITY_AUTO_RESUME_OUTSIDE -eq '1') { return $Held }
    $app = $null
    try { $app = Find-PackagedAncestor -Table (Get-ProcessTable -Self $PID) -Self $PID } catch { $app = $null }
    if (-not $app) { return $Held }
    try { $Lock.ReleaseMutex(); return $false } catch { return $Held }
}

function Get-Sha256 {
    <#
        The digest of a downloaded archive, computed with .NET rather than `Get-FileHash`.

        This is the one number that decides whether anything is installed, so it must not
        depend on a cmdlet resolving. `Get-FileHash` has now failed to resolve twice while
        every other cmdlet in the same script still worked: once under the release runner's
        PSModulePath, where `build/make_gui.ps1` moved off it for the same reason, and once
        in the process the Dashboard's update button starts on a user's machine, where the
        archive downloaded and then could not be verified. The second one is why this
        exists: the update refused to install, which was right, but the feature was
        unusable and the message named a cmdlet rather than anything a person could act on.

        `[Security.Cryptography.SHA256]` is part of the runtime PowerShell is already
        hosted in. There is nothing left to autoload.
    #>
    param([string]$Path)
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $stream = [IO.File]::OpenRead((Resolve-Path -LiteralPath $Path))
        try { return [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '').ToLower() }
        finally { $stream.Dispose() }
    } finally { $sha.Dispose() }
}

function Read-Json {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { throw ('This plugin is incomplete: ' + $Path + ' is missing.') }
    return Get-Content -LiteralPath $Path -Raw -Encoding UTF8 | ConvertFrom-Json
}

function Get-PluginVersion {
    $manifest = Read-Json (Join-Path $PluginRoot 'plugin\plugin.json')
    # Under StrictMode a missing property throws before the check below can report it,
    # so ask whether it is there rather than reading it and hoping.
    if (-not $manifest.PSObject.Properties.Match('version').Count) {
        throw 'The plugin manifest has no version, so there is nothing to fetch.'
    }
    $version = $manifest.version
    # Strict semver, because the version is spliced into a URL. Anything else stops here
    # rather than reaching the network. The two suffixes are the literal -alpha and -beta of a
    # planned pre-release (v0.6.9-alpha, v0.6.11-beta), each naming its own tag and archive -
    # in lower case, as tags are: -cnotmatch, because -notmatch ignores case. A stage's later
    # pre-releases number it from .2 to .999 with no leading zero (v0.6.11-beta.2): the plain
    # word is its first, so there is no .0 or .1. \z, not $, which .NET also matches before a
    # final line break; [0-9], not \d, which takes any script's digits.
    # The same rule as every other check of this product's version (tests/test_version_rule.py).
    if ($version -cnotmatch '^[0-9]+\.[0-9]+\.[0-9]+(-(alpha|beta)(\.([2-9]|[1-9][0-9]{1,2}))?)?\z') {
        throw ('The plugin manifest declares an unusable version: ' + $version)
    }
    return $version
}

function Get-PinnedDigest {
    param($Release, [string]$Version)
    if (-not $Release.PSObject.Properties.Match('sha256').Count) { return $null }
    $table = $Release.sha256
    if ($null -eq $table) { return $null }
    if (-not $table.PSObject.Properties.Match($Version).Count) { return $null }
    $digest = $table.$Version
    if ([string]::IsNullOrWhiteSpace($digest)) { return $null }
    if ($digest -notmatch '^[0-9a-fA-F]{64}$') {
        throw ('scripts/release.json has a malformed digest for ' + $Version + '.')
    }
    return $digest.ToLower()
}

function Get-EditionRelease {
    <#
        The part of scripts/release.json that names and pins one edition's archive: an object
        with `archive` and `sha256`, which is how Get-PinnedDigest reads it.

        The top-level keys are the standard edition's and stay so, because every published
        bootstrap reads them from its own copy and has to go on finding the standard archive
        under the name it always built. The advanced edition's are a second constant under
        `advanced`. So an edition only ever chooses between two fixed templates.
    #>
    param($Release, [string]$Edition)
    if ($Edition -ne 'advanced') { return $Release }
    if (-not $Release.PSObject.Properties.Match('advanced').Count -or $null -eq $Release.advanced) {
        throw 'scripts/release.json names no advanced edition, so there is none to fetch.'
    }
    return $Release.advanced
}

function Get-FinalUri {
    param($Response)
    # Where the bytes actually came from, after redirects. Windows PowerShell 5.1 hands
    # back an HttpWebResponse, which spells it ResponseUri; PowerShell 7 hands back an
    # HttpResponseMessage, which does not have that property at all and spells it
    # RequestMessage.RequestUri. Reading only the 5.1 name would throw under StrictMode
    # on pwsh - fail closed, but fail closed on every download, which is not a check so
    # much as an outage. Neither present means we cannot tell, and the caller treats
    # cannot tell as a refusal.
    $base = $Response.BaseResponse
    if ($base.PSObject.Properties.Match('ResponseUri').Count) { return $base.ResponseUri }
    if ($base.PSObject.Properties.Match('RequestMessage').Count -and $base.RequestMessage) {
        return $base.RequestMessage.RequestUri
    }
    return $null
}

function Assert-TrustedHost {
    # The hosts a download may have come from are the caller's: the archive's three by
    # default, and the compatibility data's one for that fetch alone, so allowing a host for
    # one download never widens what may serve another.
    param($Response, [string]$What, [string[]]$Hosts = $AllowedHosts)
    $final = Get-FinalUri -Response $Response
    if ($null -eq $final) {
        throw ($What + ': this PowerShell does not report where the download came from, so it was refused.')
    }
    if ($final.Scheme -ne 'https' -or ($Hosts -notcontains $final.Host)) {
        throw ($What + ' was redirected to a host this installer does not trust: ' + $final.Host)
    }
}

function Get-RateLimitReset {
    <#
        Where $Failure - an exception a request threw, with what it wraps - is GitHub refusing for its rate limit, when
        the limit resets: the X-RateLimit-Reset it sent, in Unix seconds, or 'unknown' where it sent none that reads;
        $null for any other failure. A refusal for the limit is a 403 or 429 that says the requests left are 0
        (X-RateLimit-Remaining, the primary limit) or when to retry (Retry-After, the secondary one), or any 429.

        The response is found on whichever exception in the chain carries one (WebException under Windows PowerShell,
        HttpResponseException under PowerShell 7), and its headers are read the way each keeps them. Only digits are
        taken for a time, and only a plausible one; nothing else of the response is read.
    #>
    param($Failure)
    $seen = 0
    $current = $Failure
    while ($null -ne $current -and $seen -lt 8) {
        $seen++
        $response = $null
        if ($current.PSObject.Properties.Match('Response').Count) { $response = $current.Response }
        if ($null -ne $response) {
            $status = 0
            try { $status = [int]$response.StatusCode } catch { $status = 0 }
            if ($status -ne 403 -and $status -ne 429) { return $null }
            $headers = @{}
            foreach ($name in @('X-RateLimit-Remaining', 'X-RateLimit-Reset', 'Retry-After')) {
                $value = $null
                try {
                    if ($response.Headers -is [Net.WebHeaderCollection]) { $value = $response.Headers[$name] }
                    else {
                        $values = $null
                        if ($response.Headers.TryGetValues($name, [ref]$values)) { $value = @($values)[0] }
                    }
                } catch { $value = $null }
                if ($null -ne $value) { $headers[$name] = ([string]$value).Trim() }
            }
            $limited = ($status -eq 429) -or ($headers['X-RateLimit-Remaining'] -eq '0') -or $headers.ContainsKey('Retry-After')
            if (-not $limited) { return $null }
            $reset = $headers['X-RateLimit-Reset']
            if ($reset -match '^[0-9]{9,11}$') { return $reset }
            $after = $headers['Retry-After']
            if ($after -match '^[0-9]{1,6}$') {
                return [string]([DateTimeOffset]::UtcNow.ToUnixTimeSeconds() + [int64]$after)
            }
            return 'unknown'
        }
        # What it wraps: under Windows PowerShell the runspace's EndInvoke throws a MethodInvocationException around
        # a CmdletInvocationException around the WebException. An error record's own exception is looked at only
        # where nothing is wrapped.
        $next = $current.InnerException
        if ($null -eq $next -and $current.PSObject.Properties.Match('ErrorRecord').Count -and
            $null -ne $current.ErrorRecord -and -not [object]::ReferenceEquals($current.ErrorRecord.Exception, $current)) {
            $next = $current.ErrorRecord.Exception
        }
        $current = $next
    }
    return $null
}

function Write-ReleasesUnread {
    <#
        The `releases:` line, said where GitHub's list of this repository's releases was asked for and not read (GitHub
        #41): `releases: rate-limited <reset>` where GitHub refused for its rate limit ($RateLimitReset: Unix seconds,
        or `unknown`), `releases: unread` for anything else - so the window can say that pre-releases were not checked,
        and why, beside an answer that does not depend on them. Its own line, before the answer's; it changes no answer
        and no exit code. With the reset in this machine's time for whoever reads the output.
    #>
    if ($script:RateLimitReset) {
        Write-Host ('releases: rate-limited ' + $script:RateLimitReset)
        if ($script:RateLimitReset -ne 'unknown') {
            $local = [DateTimeOffset]::FromUnixTimeSeconds([int64]$script:RateLimitReset).ToLocalTime()
            Step ('GitHub refused: the limit on requests from this network was reached. It resets at ' +
                  $local.ToString('yyyy-MM-dd HH:mm', [Globalization.CultureInfo]::InvariantCulture) + '.')
        } else {
            Step 'GitHub refused: the limit on requests from this network was reached.'
        }
    } else {
        Write-Host 'releases: unread'
    }
}

function Invoke-BoundedWebRequest {
    <#
        Invoke-WebRequest with $Parameters, answered within $Seconds of being asked - lookup,
        response and body - or a throw.

        Under Windows PowerShell 5.1, which the settings window starts, -TimeoutSec bounds only
        the wait for a response to begin. The body is read after that for as long as bytes keep
        arriving: a list sent one byte a second kept a -TimeoutSec 5 request going for 29 s, and
        a 300 KB list over a very slow link does the same without anyone meaning it to. The window
        waits a fixed time for -CheckOnly and calls anything slower "running", so a request that
        rides on the check needs a deadline it cannot overrun. The request therefore runs in a
        runspace of its own, and this waits for it at most $Seconds; one still going then is
        stopped - Invoke-WebRequest aborts its connection when it is - and this throws.

        What runs there is what this session would run under the name: the cmdlet, or a function
        standing in for it, carried over by its text - which is how the tests replace the network,
        so a stand-in is never passed over for the real one. Anything else under the name is
        refused rather than guessed at.
    #>
    param([hashtable]$Parameters, [int]$Seconds, [string]$What)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $command = Get-Command -Name Invoke-WebRequest -ErrorAction Stop
    $state = [Management.Automation.Runspaces.InitialSessionState]::CreateDefault()
    if ($command.CommandType -eq 'Function') {
        $state.Commands.Add((New-Object Management.Automation.Runspaces.SessionStateFunctionEntry `
                                        -ArgumentList 'Invoke-WebRequest', $command.Definition))
    } elseif ($command.CommandType -ne 'Cmdlet') {
        throw ('Invoke-WebRequest is a ' + $command.CommandType + ' here, which this script does not run.')
    }
    $runspace = [Management.Automation.Runspaces.RunspaceFactory]::CreateRunspace($state)
    $shell = [PowerShell]::Create()
    $finished = $false
    try {
        $runspace.Open()
        $shell.Runspace = $runspace
        [void]$shell.AddCommand('Invoke-WebRequest')
        foreach ($name in $Parameters.Keys) { [void]$shell.AddParameter($name, $Parameters[$name]) }
        [void]$shell.AddParameter('ErrorAction', 'Stop')
        $pending = $shell.BeginInvoke()
        $left = [int][Math]::Max(0, $Seconds * 1000 - $clock.ElapsedMilliseconds)
        if (-not $pending.AsyncWaitHandle.WaitOne($left)) {
            # A moment for it to let go of a file it was writing, so the caller can remove it.
            $finished = $shell.BeginStop($null, $null).AsyncWaitHandle.WaitOne(2000)
            throw ($What + ' did not arrive within ' + $Seconds + ' s.')
        }
        $finished = $true
        try { $answer = @($shell.EndInvoke($pending)) }
        catch {
            $limit = Get-RateLimitReset $_.Exception
            if ($limit) { $script:RateLimitReset = $limit }
            $inner = $_.Exception
            while ($null -ne $inner.InnerException) { $inner = $inner.InnerException }
            throw ($What + ' could not be fetched: ' + $inner.Message)
        }
        if ($answer.Count -eq 0) { return $null }
        return $answer[0]
    } finally {
        # One that would not stop ends with this process; disposing it here would wait for it.
        if ($finished) { $shell.Dispose(); $runspace.Dispose() }
    }
}

function Get-VersionParts {
    param([string]$Version)
    # Get-PluginVersion's rule, with a ceiling on each number so it stays an integer.
    if ($Version -cnotmatch '^([0-9]{1,6})\.([0-9]{1,6})\.([0-9]{1,6})(?:-(alpha|beta)(?:\.([2-9]|[1-9][0-9]{1,2}))?)?\z') {
        throw ('Not a version this product uses: ' + $Version)
    }
    # A fourth and a fifth part order the pre-releases just before their own release - the
    # stage, then its number, where the plain word is the stage's first:
    # 0.6.11-alpha < 0.6.11-alpha.2 < 0.6.11-beta < 0.6.11-beta.2 < 0.6.11.
    $stage = 2
    $number = 0
    if ($Matches[4] -ceq 'alpha') { $stage = 0 }
    elseif ($Matches[4] -ceq 'beta') { $stage = 1 }
    if ($stage -lt 2) {
        $number = 1
        if ($Matches[5]) { $number = [int]$Matches[5] }
    }
    return @([int]$Matches[1], [int]$Matches[2], [int]$Matches[3], $stage, $number)
}

function Format-UnreadVersion {
    # An installed manifest's version this copy could not read, as it may be printed: printable
    # ASCII and not much of it. It is shown so a person can tell a newer build from a broken one,
    # and a line break in it must never print a line that reads like one of this script's answers.
    param($Version)
    $shown = ([string]$Version) -replace '[^\x20-\x7E]', '?'
    if ($shown.Length -gt 40) { $shown = $shown.Substring(0, 40) + '...' }
    return $shown
}

function Compare-ProductVersion {
    param([string]$Left, [string]$Right)
    # -1, 0 or 1, as integers. Compared as text, '0.10.0' sorts before '0.9.0' and the tenth
    # minor release of a line would look like a downgrade.
    $a = Get-VersionParts $Left
    $b = Get-VersionParts $Right
    for ($i = 0; $i -lt 5; $i++) {
        if ($a[$i] -lt $b[$i]) { return -1 }
        if ($a[$i] -gt $b[$i]) { return 1 }
    }
    return 0
}

function Get-NewestPublishedVersion {
    param($Release)
    foreach ($name in @('owner', 'repo', 'latest')) {
        if (-not $Release.PSObject.Properties.Match($name).Count) {
            throw ('scripts/release.json has no "' + $name + '", so there is nothing to ask.')
        }
    }
    # HEAD, so the tag page's body is never transferred - and therefore never available
    # to be parsed by a later change to this script. The answer is the URL, not the page.
    $response = Invoke-WebRequest -Uri $Release.latest -UseBasicParsing -Method Head `
                                  -MaximumRedirection 5 -TimeoutSec 60
    Assert-TrustedHost -Response $response -What 'The release page'
    $final = Get-FinalUri -Response $response
    # Asked again rather than assumed. Assert-TrustedHost refuses a response that will
    # not say where it came from, so this is unreachable today; it is here because every
    # line below reads a property of $final, and "the check above would have caught it"
    # is the shape of reasoning that stops being true when the check above is edited.
    if ($null -eq $final) { throw 'The release page did not say where it came from.' }
    if ($final.Host -ne 'github.com') {
        throw ('The release page ended on ' + $final.Host + ', which does not answer for this project.')
    }
    # The literal owner and repository, not a pattern. A redirect to a fork, or to
    # another repository of the same owner, is a different project's release, and a
    # release page that answers for a different project answers nothing here.
    $expected = '/' + $Release.owner + '/' + $Release.repo + '/releases/tag/'
    if (-not $final.AbsolutePath.StartsWith($expected, [StringComparison]::Ordinal)) {
        throw ('The release page redirected outside this repository: ' + $final.AbsolutePath)
    }
    $tag = $final.AbsolutePath.Substring($expected.Length)
    if ($tag -notmatch '^v[0-9]{1,6}\.[0-9]{1,6}\.[0-9]{1,6}\z') {
        throw ('The newest release is not tagged the way this product tags releases: ' + $tag)
    }
    # Rebuilt from the three numbers rather than reused as text: what reaches the URL
    # below is arithmetic, and a leading zero or an unexpected character cannot survive
    # being turned into an integer and back.
    $parts = $tag.Substring(1).Split('.')
    return ([string][int]$parts[0]) + '.' + ([string][int]$parts[1]) + '.' + ([string][int]$parts[2])
}

function Get-PrereleaseVersion {
    <#
        A pre-release's version as this product writes it, rebuilt, or a throw: MAJOR.MINOR.PATCH,
        then -alpha or -beta, then a stage's later number .2 to .999 - the rule every check of this
        product's version applies (tests/test_version_rule.py), less the release, which is not a
        pre-release. What comes back is made of integers and one of two literal words, and it has to
        be exactly what came in: a leading zero is a tag this product never makes, and rebuilding it
        would name a different tag from the one that was read or offered.
    #>
    param([string]$Text)
    if ($Text -cnotmatch '^([0-9]{1,6})\.([0-9]{1,6})\.([0-9]{1,6})-(alpha|beta)(?:\.([2-9]|[1-9][0-9]{1,2}))?\z') {
        throw ('Not a pre-release this product publishes: ' + (Format-UnreadVersion $Text))
    }
    $word = 'beta'
    if ($Matches[4] -ceq 'alpha') { $word = 'alpha' }
    $rebuilt = ([string][int]$Matches[1]) + '.' + ([string][int]$Matches[2]) + '.' + ([string][int]$Matches[3]) + '-' + $word
    if ($Matches[5]) { $rebuilt += '.' + ([string][int]$Matches[5]) }
    if ($rebuilt -cne $Text) { throw ('Not a pre-release this product publishes: ' + (Format-UnreadVersion $Text)) }
    return $rebuilt
}

function Get-ChosenVersion {
    <#
        Any version this product publishes, rebuilt, or a throw: a release, MAJOR.MINOR.PATCH, from
        its three integers, or a pre-release by Get-PrereleaseVersion - the rule every check of this
        product's version applies (tests/test_version_rule.py). What comes back has to be exactly
        what came in, for the reason Get-PrereleaseVersion gives. It is what -Pick and a tag in the
        list of releases are read through, so what reaches a URL from either is arithmetic.
    #>
    param([string]$Text)
    if ($Text -cmatch '^([0-9]{1,6})\.([0-9]{1,6})\.([0-9]{1,6})\z') {
        $rebuilt = ([string][int]$Matches[1]) + '.' + ([string][int]$Matches[2]) + '.' + ([string][int]$Matches[3])
        if ($rebuilt -cne $Text) { throw ('Not a version this product publishes: ' + (Format-UnreadVersion $Text)) }
        return $rebuilt
    }
    try { return Get-PrereleaseVersion $Text }
    catch { throw ('Not a version this product publishes: ' + (Format-UnreadVersion $Text)) }
}

function Read-ReleasesPage {
    <#
        One page of GitHub's list of this repository's releases, as a list, or a throw where it
        cannot be read. Both readers of the list - the update check's (Get-PublishedPrereleases) and
        the picker's (Get-ReleasePages) - come through here, so neither checks less than the other.

        One GET, unauthenticated, to $Uri, a constant of scripts/release.json, with a deadline of
        $TimeoutSec for all of it (Invoke-BoundedWebRequest). No redirect is followed, the answer
        has to come from api.github.com for this exact owner and repository, a body over
        $ReleasesMaxChars is refused before it is parsed, and a body that is not a JSON list is no
        list. What the entries hold is the caller's to read.
    #>
    param($Release, [string]$Uri, [int]$TimeoutSec)
    $response = Invoke-BoundedWebRequest -What 'The list of releases' -Seconds $TimeoutSec -Parameters @{
        Uri = $Uri; UseBasicParsing = $true; Method = 'Get'; MaximumRedirection = 0
        TimeoutSec = $TimeoutSec }
    if ($null -eq $response) { throw 'The list of releases was empty.' }
    Assert-TrustedHost -Response $response -What 'The list of releases' -Hosts $ReleasesHosts
    $final = Get-FinalUri -Response $response
    # The literal owner and repository, as the release page's are: another repository's list says
    # nothing about this one.
    $expected = '/repos/' + $Release.owner + '/' + $Release.repo + '/releases'
    if ($final.AbsolutePath -cne $expected) {
        throw ('The list of releases came from outside this repository: ' + $final.AbsolutePath)
    }
    if (-not $response.PSObject.Properties.Match('Content').Count) { throw 'The list of releases was empty.' }
    $body = [string]$response.Content
    if ($body.Length -gt $ReleasesMaxChars) { throw 'The list of releases is larger than this script reads.' }
    if (-not $body.TrimStart().StartsWith('[', [StringComparison]::Ordinal)) {
        throw 'The list of releases is not a list.'
    }
    # Windows PowerShell hands a JSON list back as one array and PowerShell 7 as its items, so
    # both are made into the same list here.
    $list = @(ConvertFrom-Json -InputObject $body)
    if ($list.Count -eq 1 -and $list[0] -is [array]) { $list = @($list[0]) }
    return ,$list
}

function Get-PublishedPrereleases {
    <#
        Every pre-release GitHub's list of this repository's releases names as published, by this
        product's version rule - or a throw where the list cannot be read.

        One page: the constant `releases` in scripts/release.json, read by Read-ReleasesPage with a
        deadline of $TimeoutSec. An entry counts only when it is published (`draft` false), a
        pre-release (`prerelease` true) and tagged `v` and a version Get-PrereleaseVersion accepts;
        anything else in the list, or about an entry, is passed over.

        With -Edition, an entry counts only when that edition's archive is among its uploaded assets, and its checksum
        too where the digest is not pinned - the rule the picker applies (Get-VersionVerdict): a pre-release whose archive
        is not uploaded yet was offered, said yes to, and downloaded to a 404 (v0.6.23 audit, N8). Without it, as before.

        $TimeoutSec bounds the whole call, the reading of the entries too (v0.6.26 audit4 D2): a list whose entries take
        longer than that to go through, or one entry with more than the 1,000 files GitHub lets a release carry, is a
        throw - no list - and never a reader left running past the deadline it was given.
    #>
    param($Release, [int]$TimeoutSec = 15, [string]$Edition = '')
    foreach ($name in @('owner', 'repo', 'releases')) {
        if (-not $Release.PSObject.Properties.Match($name).Count) {
            throw ('scripts/release.json has no "' + $name + '", so there is no list to read.')
        }
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $list = Read-ReleasesPage -Release $Release -Uri $Release.releases -TimeoutSec $TimeoutSec
    $found = @()
    foreach ($entry in $list) {
        if ($clock.Elapsed.TotalSeconds -gt $TimeoutSec) { throw 'The list of releases took longer to read than its deadline.' }
        if ($entry -isnot [Management.Automation.PSCustomObject]) { continue }
        $fields = $entry.PSObject.Properties
        if (-not $fields.Match('draft').Count -or -not $fields.Match('prerelease').Count -or
            -not $fields.Match('tag_name').Count) { continue }
        if ($entry.draft -isnot [bool] -or $entry.draft) { continue }
        if ($entry.prerelease -isnot [bool] -or -not $entry.prerelease) { continue }
        $tag = $entry.tag_name
        if ($tag -isnot [string] -or -not $tag.StartsWith('v', [StringComparison]::Ordinal)) { continue }
        $number = $null
        try { $number = Get-PrereleaseVersion $tag.Substring(1) } catch { continue }
        if ($Edition) {
            $template = Get-EditionRelease -Release $Release -Edition $Edition
            if (-not $fields.Match('assets').Count -or $null -eq $entry.assets -or $entry.assets -isnot [array]) { continue }
            # GitHub lets a release carry 1,000 files; a list naming more is not GitHub's, and nothing of it is taken.
            if ($entry.assets.Count -gt 1000) { throw 'The list of releases names more files on a release than GitHub allows.' }
            $names = New-Object 'System.Collections.Generic.List[string]'
            foreach ($asset in $entry.assets) {
                if ($clock.Elapsed.TotalSeconds -gt $TimeoutSec) { throw 'The list of releases took longer to read than its deadline.' }
                if ($asset -isnot [Management.Automation.PSCustomObject]) { continue }
                if (-not $asset.PSObject.Properties.Match('name').Count -or $asset.name -isnot [string]) { continue }
                $names.Add($asset.name)
            }
            $names = $names.ToArray()
            $archive = $template.archive.Replace('{version}', $number)
            if ($names -cnotcontains $archive) { continue }
            if (-not (Get-PinnedDigest -Release $template -Version $number) -and $names -cnotcontains ($archive + '.sha256')) { continue }
        }
        $found += ,$number
    }
    return ,$found
}

function Get-NewerPrerelease {
    <#
        The newest pre-release this repository has published (Get-PublishedPrereleases) that is newer
        than both $Installed and $Stable, the newest release - or $null where there is none. It throws
        where the list cannot be read, and the caller takes that as nothing to offer, never as an
        answer about the release.
    #>
    param($Release, [string]$Installed, [string]$Stable, [int]$TimeoutSec = 15, [string]$Edition = '')
    $best = $null
    foreach ($candidate in (Get-PublishedPrereleases -Release $Release -TimeoutSec $TimeoutSec -Edition $Edition)) {
        if ((Compare-ProductVersion -Left $candidate -Right $Installed) -le 0) { continue }
        if ((Compare-ProductVersion -Left $candidate -Right $Stable) -le 0) { continue }
        if ($null -eq $best -or (Compare-ProductVersion -Left $candidate -Right $best) -gt 0) { $best = $candidate }
    }
    return $best
}

function Get-ReleasePages {
    <#
        Every release GitHub's list of this repository's releases names as published, read page by
        page for the picker - or a throw where any page cannot be read, so the answer is never a
        part of the list taken for all of it.

        Page 1, 2, ... of the constant `release_pages` in scripts/release.json, whose `{page}` is the
        one thing put into it, each read by Read-ReleasesPage within what is left of
        $PickBudgetSeconds, at most $PickPageTimeoutMax. A page with fewer than $PickPageSize entries
        is the last, and so is a full one whose last entry that counts is older than $PickFloor: the
        list is newest first, so the pages after it hold only versions the picker never offers (an
        old release named earlier on a page, out of its place, ends nothing). No more than
        $PickMaxPages are asked for - and a last one asked for that is as full as the rest and ends
        neither way is a throw, since more may follow it, and the oldest would be left out unsaid. An entry
        counts only when it is published (`draft` false), tagged `v` and a version
        Get-ChosenVersion accepts, marked a pre-release exactly when its version is one, and has a
        list of assets; of the assets only their names are kept, and only names that are text. A version the list names twice is taken where it is named first.
        Each comes back as Version, Prerelease and Assets.

        Each page's deadline, and $PickBudgetSeconds, bound the reading of its entries as well as its request (v0.6.26
        audit4 D2): a page whose entries are not gone through by then, or an entry with more than the 1,000 files GitHub
        lets a release carry, is a throw - nothing listed - never a reader left running past the window's wait.

        A page with more than $PickPageSize entries is a throw too (v0.6.26 review R1): GitHub never sends more than
        the per_page it was asked for, and a list that long is what kept Get-VersionTable busy past every wait.
        $Clock, when given, is the run's own stopwatch, which Get-VersionTable is held to afterwards.
    #>
    param($Release, [Diagnostics.Stopwatch]$Clock = $null)
    foreach ($name in @('owner', 'repo', 'release_pages')) {
        if (-not $Release.PSObject.Properties.Match($name).Count) {
            throw ('scripts/release.json has no "' + $name + '", so there is no list to read.')
        }
    }
    $template = [string]$Release.release_pages
    $clock = $Clock
    if ($null -eq $clock) { $clock = [Diagnostics.Stopwatch]::StartNew() }
    $found = @()
    $seen = @{}
    $ended = $false
    for ($page = 1; $page -le $PickMaxPages; $page++) {
        $last = $null
        $left = $PickBudgetSeconds - $clock.Elapsed.TotalSeconds
        $seconds = [int][Math]::Floor([Math]::Min([double]$PickPageTimeoutMax, $left))
        if ($seconds -lt $ReleasesTimeoutMin) { throw 'Too little time was left to read the rest of the list of releases.' }
        # The page's own deadline, from before its request, and never past the whole call's.
        $until = [Math]::Min($clock.Elapsed.TotalSeconds + $seconds, [double]$PickBudgetSeconds)
        $list = Read-ReleasesPage -Release $Release -Uri $template.Replace('{page}', [string]$page) -TimeoutSec $seconds
        if ($list.Count -gt $PickPageSize) { throw 'A page of the list of releases holds more releases than were asked for.' }
        foreach ($entry in $list) {
            if ($clock.Elapsed.TotalSeconds -gt $until) { throw 'A page of the list of releases took longer to read than its deadline.' }
            if ($entry -isnot [Management.Automation.PSCustomObject]) { continue }
            $fields = $entry.PSObject.Properties
            if (-not $fields.Match('draft').Count -or -not $fields.Match('prerelease').Count -or
                -not $fields.Match('tag_name').Count -or -not $fields.Match('assets').Count) { continue }
            if ($entry.draft -isnot [bool] -or $entry.draft) { continue }
            if ($entry.prerelease -isnot [bool]) { continue }
            $tag = $entry.tag_name
            if ($tag -isnot [string] -or -not $tag.StartsWith('v', [StringComparison]::Ordinal)) { continue }
            $number = $null
            try { $number = Get-ChosenVersion $tag.Substring(1) } catch { continue }
            if ($entry.prerelease -ne $number.Contains('-')) { continue }
            if ($null -eq $entry.assets -or $entry.assets -isnot [array]) { continue }
            # GitHub lets a release carry 1,000 files; a list naming more is not GitHub's, and nothing of it is taken.
            if ($entry.assets.Count -gt 1000) { throw 'The list of releases names more files on a release than GitHub allows.' }
            $last = $number
            $kept = New-Object 'System.Collections.Generic.List[string]'
            foreach ($asset in $entry.assets) {
                if ($clock.Elapsed.TotalSeconds -gt $until) { throw 'A page of the list of releases took longer to read than its deadline.' }
                if ($asset -isnot [Management.Automation.PSCustomObject]) { continue }
                if (-not $asset.PSObject.Properties.Match('name').Count -or $asset.name -isnot [string]) { continue }
                $kept.Add($asset.name)
            }
            $names = $kept.ToArray()
            if ($seen.ContainsKey($number)) { continue }
            $seen[$number] = $true
            $found += ,([pscustomobject]@{ Version = $number; Prerelease = $entry.prerelease; Assets = $names })
        }
        if ($list.Count -lt $PickPageSize) { $ended = $true; break }
        if ($null -ne $last -and (Compare-ProductVersion -Left $last -Right $PickFloor) -lt 0) { $ended = $true; break }
    }
    if (-not $ended) {
        throw ('The list of releases goes on past the ' + $PickMaxPages + ' pages read, so none of it is shown.')
    }
    return ,$found
}

function Get-PolicyInForce {
    <#
        Whether an administrator's policy key holds anything a version below $PolicySince would stop
        applying: any of $PolicyValues by name, under either of $PolicyKeys - or a key that is there
        and cannot be read, which may hold any of them. No network, and read only: the key is opened
        and its value names listed, nothing is written, and no value is parsed. So a value managed.py
        would ignore as malformed still counts here: it can only make the picker offer less.
    #>
    foreach ($root in $PolicyKeys) {
        $names = @()
        try {
            $key = Get-Item -LiteralPath ('Registry::' + $root + '\' + $PolicyPath) -ErrorAction Stop
            $names = @($key.GetValueNames())
        } catch [Management.Automation.ItemNotFoundException] {
            continue
        } catch {
            return $true
        }
        foreach ($name in $names) {
            if ($PolicyValues -contains [string]$name) { return $true }
        }
    }
    return $false
}

function Get-SinceValue {
    # The value a table of (version, value) rows, newest first, gives $Version: the first row whose
    # version it is at or past - or $null where it is older than all of them.
    param([string]$Version, $Table)
    foreach ($row in $Table) {
        if ((Compare-ProductVersion -Left $Version -Right $row[0]) -ge 0) { return $row[1] }
    }
    return $null
}

function Get-VersionVerdict {
    <#
        What the picker says of one version in one edition, from the list's $Entry, the installed
        $Installed and $InstalledEdition, scripts/release.json's $Release, whether a policy is in
        force ($Policy, Get-PolicyInForce), the update check's own offer of a pre-release ($Offer)
        and the newest release ($Latest). $null where the row is not shown at all: below
        $PickFloor, or advanced below $AdvancedSince. Otherwise Version, Edition, Answer and Detail,
        the first that applies:
          installed -            the version and edition installed
          refused no-archive     no archive of this edition was published under this number
          refused no-checksum    neither a pinned digest nor a published .sha256 to check it by
          refused edition-first  another edition, and its installer predates editions
          refused managed-policy a policy is in force, and this version would stop applying it
          refused older-prerelease  a pre-release older than what is installed
          refused not-offered    a pre-release, not older than what is installed, that is not the
                                 update check's own offer (the version installed, in the other
                                 edition, never is)
          offered <words>        newer|older|same, release|prerelease, kept|convert3 (converted first,
                                 to the target's schema), and any of
                                 latest, edition, advanced-off - comma-joined, in that order
    #>
    param($Entry, [string]$Edition, [string]$Installed, [string]$InstalledEdition, $Release,
          [bool]$Policy, $Offer, $Latest)
    $number = [string]$Entry.Version
    if ((Compare-ProductVersion -Left $number -Right $PickFloor) -lt 0) { return $null }
    if ($Edition -eq 'advanced' -and (Compare-ProductVersion -Left $number -Right $AdvancedSince) -lt 0) { return $null }
    $schema = Get-SinceValue -Version $number -Table $StateSchemaSince
    $kept = ($schema -eq $StateSchemaSince[0][1] -or
             ($schema -ge $StateReadableFrom -and (Compare-ProductVersion -Left $number -Right $StateMarkSince) -ge 0))
    if (-not $kept -and $schema -ne 5 -and $schema -ne 4 -and $schema -ne 3) { return $null }
    $order = Compare-ProductVersion -Left $number -Right $Installed
    $other = $Edition -ne $InstalledEdition
    $row = [pscustomobject]@{ Version = $number; Edition = $Edition; Answer = 'refused'; Detail = '' }
    if ($order -eq 0 -and -not $other) { $row.Answer = 'installed'; $row.Detail = '-'; return $row }
    $template = Get-EditionRelease -Release $Release -Edition $Edition
    $archive = $template.archive.Replace('{version}', $number)
    $assets = @($Entry.Assets)
    if ($assets -cnotcontains $archive) { $row.Detail = 'no-archive'; return $row }
    if (-not (Get-PinnedDigest -Release $template -Version $number) -and $assets -cnotcontains ($archive + '.sha256')) {
        $row.Detail = 'no-checksum'; return $row
    }
    if ($other -and (Compare-ProductVersion -Left $number -Right $EditionsSince) -lt 0) { $row.Detail = 'edition-first'; return $row }
    if ($Policy -and (Compare-ProductVersion -Left $number -Right $PolicySince) -lt 0) { $row.Detail = 'managed-policy'; return $row }
    if ($Entry.Prerelease -and $order -lt 0 -and -not $PickOlderPrereleases) { $row.Detail = 'older-prerelease'; return $row }
    # The check offers its pre-release over the installation, in its edition: a pre-release of the
    # other edition is no offer the check makes, and neither is the one installed, in either.
    if ($Entry.Prerelease -and $order -ge 0 -and -not $PickNewerPrereleases -and ($other -or $number -cne [string]$Offer)) {
        $row.Detail = 'not-offered'; return $row
    }
    $words = @()
    if ($order -gt 0) { $words += 'newer' } elseif ($order -lt 0) { $words += 'older' } else { $words += 'same' }
    if ($Entry.Prerelease) { $words += 'prerelease' } else { $words += 'release' }
    if ($kept) { $words += 'kept' } else { $words += 'convert3' }
    if (-not $Entry.Prerelease -and $number -ceq [string]$Latest) { $words += 'latest' }
    if ($other) { $words += 'edition' }
    if ($Edition -eq 'advanced') {
        # An older form is read only by a version that reads the advanced state's mark, on a form it is marked readable from.
        $form = Get-SinceValue -Version $number -Table $AdvancedStateSince
        $readsMark = (Compare-ProductVersion -Left $number -Right $AdvancedMarkSince) -ge 0 -and $form -ge $AdvancedReadableFrom
        if ($form -ne $AdvancedStateSince[0][1] -and -not $readsMark) { $words += 'advanced-off' }
    }
    $row.Answer = 'offered'
    $row.Detail = $words -join ','
    return $row
}

function Get-VersionTable {
    <#
        Every row the picker shows, newest first and, at one version, the installed edition first -
        from the list Get-ReleasePages read - with the newest release ($null where the list names
        none) and the update check's own offer: the rule of Get-NewerPrerelease applied to this list,
        the newest pre-release newer than both what is installed and the newest release.

        With $Clock (the run's stopwatch, which Get-ReleasePages read the pages by), it throws once $PickBudgetSeconds
        has passed (v0.6.26 review R1): a table is never made past the budget the window waits longer than.
    #>
    param($Listed, [string]$Installed, [string]$InstalledEdition, $Release, [bool]$Policy,
          [Diagnostics.Stopwatch]$Clock = $null)
    $latest = $null
    foreach ($entry in $Listed) {
        if ($null -ne $Clock -and $Clock.Elapsed.TotalSeconds -gt $PickBudgetSeconds) { throw 'The list of releases took longer to go through than its budget.' }
        if ($entry.Prerelease) { continue }
        if ($null -eq $latest -or (Compare-ProductVersion -Left $entry.Version -Right $latest) -gt 0) { $latest = $entry.Version }
    }
    $offer = $null
    foreach ($entry in $Listed) {
        if ($null -ne $Clock -and $Clock.Elapsed.TotalSeconds -gt $PickBudgetSeconds) { throw 'The list of releases took longer to go through than its budget.' }
        if (-not $entry.Prerelease) { continue }
        if ((Compare-ProductVersion -Left $entry.Version -Right $Installed) -le 0) { continue }
        if ($null -ne $latest -and (Compare-ProductVersion -Left $entry.Version -Right $latest) -le 0) { continue }
        if ($null -eq $offer -or (Compare-ProductVersion -Left $entry.Version -Right $offer) -gt 0) { $offer = $entry.Version }
    }
    # Sorted by the five numbers Compare-ProductVersion compares, written to sort as text.
    $sorted = @($Listed | Sort-Object -Descending -Property @{ Expression = {
        (Get-VersionParts $_.Version | ForEach-Object { '{0:D6}' -f $_ }) -join '.' } })
    $otherEdition = 'advanced'
    if ($InstalledEdition -eq 'advanced') { $otherEdition = 'standard' }
    $editions = @($InstalledEdition, $otherEdition)
    if ($null -ne $Clock -and $Clock.Elapsed.TotalSeconds -gt $PickBudgetSeconds) { throw 'The list of releases took longer to go through than its budget.' }
    $kept = New-Object 'System.Collections.Generic.List[object]'
    foreach ($entry in $sorted) {
        if ($null -ne $Clock -and $Clock.Elapsed.TotalSeconds -gt $PickBudgetSeconds) { throw 'The list of releases took longer to go through than its budget.' }
        foreach ($edition in $editions) {
            $row = Get-VersionVerdict -Entry $entry -Edition $edition -Installed $Installed -InstalledEdition $InstalledEdition `
                                      -Release $Release -Policy $Policy -Offer $offer -Latest $latest
            if ($null -ne $row) { $kept.Add($row) }
        }
    }
    $rows = @($kept.ToArray())
    return [pscustomobject]@{ Rows = $rows; Latest = $latest; Offer = $offer }
}

function Get-Remote {
    # -Deadline makes -TimeoutSec a deadline for the whole download (Invoke-BoundedWebRequest): what
    # rides on an update check takes it. An archive never does - on a slow link it simply takes long.
    # Without -Deadline - the archive and its checksum - the body is streamed to the file as it comes
    # (Save-StreamedDownload), and -Count prints its bytes for the setup window's bar.
    # With -Deadline, -MaxBytes bounds what of the body is written (Save-BoundedDownload): one byte past it at most.
    param([string]$Uri, [string]$OutFile, [string]$What, [string[]]$Hosts = $AllowedHosts,
          [int]$TimeoutSec = 300, [switch]$Deadline, [switch]$Count, [long]$MaxBytes = 0)
    # -UseBasicParsing keeps this working on a Windows with no Internet Explorer engine,
    # which is every current one.
    if ($Deadline) {
        # Every hop checked before it is asked and the body bounded as it arrives, as the archive's download does; the
        # request under a deadline below only where the .NET request cannot be made at all (the archive's own rule).
        $bounded = $null
        try {
            $bounded = New-DownloadRequest -Uri ([Uri]$Uri) -Offset 0 -Cookies (New-Object Net.CookieContainer) `
                                           -TimeoutSec $TimeoutSec
        } catch { $bounded = $null }
        if ($null -ne $bounded) {
            Save-BoundedDownload -First $bounded -Uri ([Uri]$Uri) -OutFile $OutFile -What $What -Hosts $Hosts `
                                 -Seconds $TimeoutSec -MaxBytes $MaxBytes
            return
        }
        $response = Invoke-BoundedWebRequest -What $What -Seconds $TimeoutSec -Parameters @{
            Uri = $Uri; OutFile = $OutFile; UseBasicParsing = $true; PassThru = $true; MaximumRedirection = 5
            TimeoutSec = $TimeoutSec }
        Assert-TrustedHost -Response $response -What $What -Hosts $Hosts
        return
    }
    # The first request is made here, before anything is sent. Only where it cannot be made at all - the .NET
    # type or a member missing, or a PowerShell whose language mode does not let a script call it - does the
    # download go the way it went before; any failure after this one (an HTTP error, the network, a body cut
    # short, a host refused) is the download's answer, and nothing else is tried.
    $first = $null
    try {
        $first = New-DownloadRequest -Uri ([Uri]$Uri) -Offset 0 -Cookies (New-Object Net.CookieContainer) `
                                     -TimeoutSec $TimeoutSec
    } catch { $first = $null }
    if ($null -eq $first) {
        $response = Invoke-WebRequest -Uri $Uri -OutFile $OutFile -UseBasicParsing -PassThru `
                                     -MaximumRedirection 5 -TimeoutSec $TimeoutSec
        Assert-TrustedHost -Response $response -What $What -Hosts $Hosts
        return
    }
    Save-StreamedDownload -First $first -Uri ([Uri]$Uri) -OutFile $OutFile -What $What -Hosts $Hosts `
                          -TimeoutSec $TimeoutSec -Count:$Count
}

function Get-ThrownException {
    # What a .NET call threw, without the wrapper PowerShell puts around it ("Exception calling ... with ...
    # argument(s)"), so a failure reads as the call's own words and keeps what it carries (a WebException's
    # Response, which Get-RateLimitReset reads).
    param($Exception)
    $current = $Exception
    while ($current -is [Management.Automation.MethodInvocationException] -and $null -ne $current.InnerException) {
        $current = $current.InnerException
    }
    return $current
}

function Get-DownloadWords {
    <#
        The words Invoke-WebRequest under Windows PowerShell 5.1 says a failure in, so the streamed download
        says the same: for -Source 'cmdlet' its own resources (WebCmdletStrings), for 'net' those of the .NET
        request under it (System.SR) - in this PowerShell's language; $Fallback where they cannot be read.
    #>
    param([string]$Source, [string]$Name, [string]$Fallback)
    $words = $null
    try {
        if ($Source -eq 'cmdlet') {
            $assembly = [Microsoft.PowerShell.Commands.WebRequestSession].Assembly
            $words = (New-Object Resources.ResourceManager('WebCmdletStrings', $assembly)).GetString($Name)
        } else {
            $type = [Net.HttpWebRequest].Assembly.GetType('System.SR')
            $method = $type.GetMethod('GetString', [Reflection.BindingFlags]'NonPublic,Public,Static', $null,
                                      [type[]]@([string]), $null)
            $words = $method.Invoke($null, @($Name))
        }
    } catch { $words = $null }
    if ($words) { return [string]$words }
    return $Fallback
}

function New-DownloadRequest {
    <#
        One request of the streamed download, made and not sent: as Invoke-WebRequest under Windows PowerShell
        5.1 makes its own - the TLS settings this script set on ServicePointManager, the system proxy and its
        credentials as .NET has them (the request's own default, which the cmdlet leaves too), the User-Agent the
        cmdlet sends (a new WebRequestSession's: "Mozilla/5.0 (Windows NT; Windows NT 10.0; <culture>)
        WindowsPowerShell/<version>"), the cookies of the download so far, $TimeoutSec for a response to begin
        (0: no limit, as -TimeoutSec 0), and the read timeout the cmdlet leaves alone. It follows no redirect:
        Open-Download checks each hop before it is asked. With -Offset, it asks for the rest from that byte on.
    #>
    param([Uri]$Uri, [long]$Offset, [Net.CookieContainer]$Cookies, [int]$TimeoutSec)
    $request = [Net.WebRequest]::Create($Uri)
    if ($request -isnot [Net.HttpWebRequest]) { throw ('Not an HTTP address: ' + $Uri) }
    $request.Method = 'GET'
    $request.UserAgent = (New-Object Microsoft.PowerShell.Commands.WebRequestSession).UserAgent
    $request.CookieContainer = $Cookies
    $request.AllowAutoRedirect = $false
    if ($TimeoutSec -le 0) { $request.Timeout = [Threading.Timeout]::Infinite }
    elseif ($TimeoutSec -gt [int]([int]::MaxValue / 1000)) { $request.Timeout = [int]::MaxValue }
    else { $request.Timeout = $TimeoutSec * 1000 }
    if ($Offset -gt 0) { $request.AddRange([long]$Offset) }
    return $request
}

# The streamed download's one door to the network: $Request sent, and the response - or what the request threw,
# as it threw it. As Invoke-WebRequest under Windows PowerShell 5.1 waits for its own: asked without blocking, given
# up on after the request's Timeout with the cmdlet's own words, and aborted when given up on or when the script is
# stopped (Ctrl+C) while it waits. A function of this name already in the session stands in for it, as a function
# named Invoke-WebRequest stands in for the cmdlet - which is how the tests replace the network; every check of
# what comes back is the caller's, outside it.
if (-not (Test-Path -LiteralPath 'Function:\Get-DownloadResponse')) {
    function Get-DownloadResponse {
        param($Request)
        $answered = $false
        try {
            # A request that fails as it is sent (one already aborted) fails in its own words, as one that fails later.
            try { $pending = $Request.BeginGetResponse($null, $null) }
            catch { $answered = $true; throw (Get-ThrownException $_.Exception) }
            $clock = [Diagnostics.Stopwatch]::StartNew()
            while (-not $pending.AsyncWaitHandle.WaitOne(250)) {
                if ($Request.Timeout -ne [Threading.Timeout]::Infinite -and $clock.ElapsedMilliseconds -ge $Request.Timeout) {
                    throw (New-Object Net.WebException(
                        (Get-DownloadWords -Source 'cmdlet' -Name 'RequestTimeout' -Fallback 'The operation has timed out.'),
                        [Net.WebExceptionStatus]::Timeout))
                }
            }
            $answered = $true
            try { return $Request.EndGetResponse($pending) }
            catch { throw (Get-ThrownException $_.Exception) }
        } finally {
            if (-not $answered) { $Request.Abort() }
        }
    }
}

function Assert-TrustedHop {
    # An address the download is about to ask, or the one its answer came from, held to Assert-TrustedHost's
    # rule and refused in its words: https, and one of the caller's hosts.
    param([Uri]$Uri, [string]$What, [string[]]$Hosts)
    $base = New-Object psobject
    $base | Add-Member -MemberType NoteProperty -Name ResponseUri -Value $Uri
    $response = New-Object psobject
    $response | Add-Member -MemberType NoteProperty -Name BaseResponse -Value $base
    Assert-TrustedHost -Response $response -What $What -Hosts $Hosts
}

function New-ServerError {
    <#
        The WebException the cmdlet's request threw for a response it would not take - under -MaximumRedirection a
        3xx it did not follow (no Location, or 304, 305, 306) - in .NET's words ("The remote server returned an
        error: (304) Not Modified."), with the response on it as .NET puts it there.
    #>
    param($Response)
    $code = [int]$Response.StatusCode
    $name = Get-DownloadWords -Source 'net' -Name ('net_httpstatuscode_' + ([Net.HttpStatusCode]$code).ToString()) -Fallback ''
    if (-not $name -and $Response.PSObject.Properties.Match('StatusDescription').Count) { $name = [string]$Response.StatusDescription }
    $status = '(' + $code + ')'
    if ($name) { $status += ' ' + $name }
    $words = Get-DownloadWords -Source 'net' -Name 'net_servererror' -Fallback 'The remote server returned an error: {0}.'
    return (New-Object Net.WebException(($words -f $status), $null, [Net.WebExceptionStatus]::ProtocolError, $Response))
}

function Open-Download {
    <#
        The response to the download of $Uri, from -Offset on: its redirects followed here, as -MaximumRedirection 5
        followed them - 300, 301, 302, 303 and 307, and 308 as well, an absolute or a relative Location, at most
        five - and every address it is sent to checked (Assert-TrustedHop) BEFORE it is asked, so a hop outside the
        caller's hosts, or over http, is refused without a byte asked of it. Any other 3xx, or one with no Location,
        fails as the cmdlet's request failed for it (New-ServerError); a Location that is no address, as it failed
        for that. The answer is checked again, where it says it came from, before a byte of its body is read.
        -Request is the first request when it is already made. With -Clock (Save-BoundedDownload), $TimeoutSec is a
        deadline for all of it, from when that clock started: each request gets only what is left of it.
    #>
    param([Uri]$Uri, [long]$Offset, [Net.CookieContainer]$Cookies, [string]$What, [string[]]$Hosts,
          [int]$TimeoutSec, $Request, [Diagnostics.Stopwatch]$Clock)
    $address = $Uri
    $hops = 0
    while ($true) {
        if ($null -eq $Request) {
            $seconds = $TimeoutSec
            if ($null -ne $Clock) {
                $seconds = $TimeoutSec - [int][Math]::Floor($Clock.Elapsed.TotalSeconds)
                if ($seconds -le 0) { throw ($What + ' did not arrive within ' + $TimeoutSec + ' s.') }
            }
            $Request = New-DownloadRequest -Uri $address -Offset $Offset -Cookies $Cookies -TimeoutSec $seconds
        }
        $response = Get-DownloadResponse -Request $Request
        $Request = $null
        $code = [int]$response.StatusCode
        if ($code -lt 300 -or $code -gt 399) { break }
        $location = $null
        if (@(300, 301, 302, 303, 307, 308) -contains $code) { $location = $response.Headers['Location'] }
        # A 3xx the cmdlet's request did not follow was its failure, the response on it.
        if ([string]::IsNullOrEmpty($location)) { throw (New-ServerError -Response $response) }
        try { $next = New-Object Uri($address, $location) }
        catch {
            throw (New-Object Net.WebException(
                (Get-DownloadWords -Source 'net' -Name 'net_resubmitprotofailed' -Fallback 'Cannot handle redirect from HTTP/HTTPS protocols to other dissimilar ones.'),
                (Get-ThrownException $_.Exception), [Net.WebExceptionStatus]::ProtocolError, $response))
        }
        $response.Close()
        if ($hops -ge 5) {
            throw (New-Object Net.WebException(
                (Get-DownloadWords -Source 'net' -Name 'net_tooManyRedirections' -Fallback 'Too many automatic redirections were attempted.'),
                [Net.WebExceptionStatus]::ProtocolError))
        }
        $hops++
        $address = $next
        Assert-TrustedHop -Uri $address -What $What -Hosts $Hosts
    }
    $from = $address
    if ($response.PSObject.Properties.Match('ResponseUri').Count -and $null -ne $response.ResponseUri) {
        $from = $response.ResponseUri
    }
    try { Assert-TrustedHop -Uri $from -What $What -Hosts $Hosts }
    catch { $response.Close(); throw }
    return $response
}

function Save-StreamedDownload {
    <#
        The download of $Uri written to $OutFile as it arrives, through a fixed 64 KB buffer - nothing of it held in
        memory - into a file of its own beside $OutFile, which becomes $OutFile only once all of it has arrived: on
        any failure nothing is left at $OutFile. The answer is checked (Open-Download) before a byte is written.

        With -Count - the archive's, given the setup window's progress lines ($progressLines) - the bytes as they arrive - `progress:
        download <bytes>/<total>`, at most one line per whole percent, as install.ps1's Progress says its counts -
        where the response says how long it is (Content-Length); with no length, no line. The console's own
        progress bar shows them as the cmdlet's did.

        A body that ends short of its Content-Length is named as cut short, never handed on as a whole file. A
        connection that drops, or closes, after some of the body arrived and before all of it is asked again from
        where it stopped (Range), through the same checks, at most twice; only a 206 whose Content-Range starts there
        and ends at the last byte is taken, and anything else is the cut-short failure - with what that request got
        where it failed (a rate limit is named as one, and still found on what is thrown). A failure before the
        first byte is the download's answer, as it was.
    #>
    param($First, [Uri]$Uri, [string]$OutFile, [string]$What, [string[]]$Hosts, [int]$TimeoutSec, [switch]$Count)
    $cookies = $First.CookieContainer
    $response = Open-Download -Uri $Uri -Offset 0 -Cookies $cookies -What $What -Hosts $Hosts -TimeoutSec $TimeoutSec `
                              -Request $First
    $partial = $OutFile + '.' + [Guid]::NewGuid().ToString('N') + '.partial'
    $file = $null
    $kept = $false
    $activity = Get-DownloadWords -Source 'cmdlet' -Name 'WriteRequestProgressActivity' -Fallback 'Writing web request'
    $status = Get-DownloadWords -Source 'cmdlet' -Name 'WriteRequestProgressStatus' `
                                -Fallback 'Writing request stream... (Number of bytes written: {0})'
    try {
        $total = [long]$response.ContentLength
        # The window reads whole numbers it can hold; a length past that is no line at all.
        $lines = $Count -and $total -gt 0 -and $total -le [int]::MaxValue
        $said = 0
        $shown = [long]-1
        $file = New-Object IO.FileStream($partial, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        $buffer = New-Object byte[] 65536
        $received = [long]0
        $resumes = 0
        while ($true) {
            $broken = $null
            try {
                $stream = $response.GetResponseStream()
                while ($true) {
                    # Only the read is the connection's; a failure to write the file is this machine's and ends here.
                    try { $read = $stream.Read($buffer, 0, $buffer.Length) }
                    catch { $broken = Get-ThrownException $_.Exception; break }
                    if ($read -le 0) { break }
                    $file.Write($buffer, 0, $read)
                    $received += $read
                    if ($total -gt 0) { $step = [long][Math]::Floor(100 * $received / $total) }
                    else { $step = [long][Math]::Floor($received / 1048576) }
                    if ($step -gt $shown) {
                        $shown = $step
                        Write-Progress -Activity $activity -Status ($status -f $received)
                    }
                    if ($lines) {
                        $percent = [int][Math]::Floor(100 * [Math]::Min($received, $total) / $total)
                        if ($percent -gt $said) {
                            $said = $percent
                            Write-Host ('  progress: download ' + [Math]::Min($received, $total) + '/' + $total)
                        }
                    }
                }
            } finally {
                $response.Close()
            }
            $short = $What + ' was cut short: ' + $received + ' of ' + $total + ' bytes arrived.'
            if ($null -eq $broken) {
                # The whole of it, or all there is to know of it; or closed early, which is resumed as a drop is.
                if ($total -lt 0 -or $received -ge $total) { break }
                if ($received -le 0) { throw $short }
            } else {
                $dropped = ($broken -is [IO.IOException]) -or ($broken -is [Net.WebException])
                # Before the first byte, without a length to resume against, or for anything but the connection: as it was.
                if (-not $dropped -or $received -le 0 -or $total -le 0) { throw $broken }
            }
            if ($resumes -ge 2) { throw $short }
            $resumes++
            $response = $null
            try {
                $response = Open-Download -Uri $Uri -Offset $received -Cookies $cookies -What $What -Hosts $Hosts `
                                          -TimeoutSec $TimeoutSec
            } catch {
                $failure = Get-ThrownException $_.Exception
                $asked = $short + ' Asking for the rest: ' + $failure.Message
                if ($failure -is [Net.WebException]) {
                    throw (New-Object Net.WebException($asked, $failure, $failure.Status, $failure.Response))
                }
                if ($failure -is [IO.IOException]) { throw (New-Object IO.IOException($asked, $failure)) }
                throw
            }
            $range = $response.Headers['Content-Range']
            $whole = ([string]$range) -match '^bytes ([0-9]{1,19})-([0-9]{1,19})/([0-9]{1,19}|\*)$'
            if ([int]$response.StatusCode -ne 206 -or -not $whole -or
                [long]$Matches[1] -ne $received -or [long]$Matches[2] -ne ($total - 1) -or
                ($Matches[3] -ne '*' -and [long]$Matches[3] -ne $total)) {
                $response.Close()
                throw $short
            }
        }
        if ($total -ge 0 -and $received -lt $total) {
            throw ($What + ' was cut short: ' + $received + ' of ' + $total + ' bytes arrived.')
        }
        if ($total -ge 0 -and $received -gt $total) {
            throw ($What + ' was longer than the server said: ' + $received + ' bytes, not ' + $total + '.')
        }
        $file.Dispose()
        $file = $null
        if (Test-Path -LiteralPath $OutFile) { Remove-Item -LiteralPath $OutFile -Force }
        [IO.File]::Move($partial, $OutFile)
        $kept = $true
    } finally {
        Write-Progress -Activity $activity -Completed
        # An answer given up on before or while its body was read is let go of; closing one twice does nothing.
        if ($null -ne $response) { $response.Close() }
        if ($null -ne $file) { $file.Dispose() }
        if (-not $kept) { Remove-Item -LiteralPath $partial -Force -ErrorAction SilentlyContinue }
    }
}

function Save-BoundedDownload {
    <#
        A download that rides on an update check (Get-Remote -Deadline): all of it - every hop, the answer and its body
        - within $Seconds of being asked, and no more than $MaxBytes of its body written (0: no bound). Every redirect
        hop is held to the caller's hosts BEFORE it is asked, and the answer before a byte of it is read (Open-Download,
        the archive's own rule); the body goes through a fixed 64 KB buffer into a file of its own beside $OutFile, read
        no further than one byte past $MaxBytes - a file longer than the bound, which the caller refuses as too large,
        never one of whatever length a server chose - and becomes $OutFile only once it is all there. On any failure
        nothing is left at $OutFile. It replaced Invoke-WebRequest -MaximumRedirection 5 -OutFile under a deadline,
        which followed every redirect before it checked where the answer came from and wrote the whole body before
        anyone looked at its size (v0.6.18 security review, M5). A rate limit a failure carries is noted as that
        download's was (Get-RateLimitReset).
    #>
    param($First, [Uri]$Uri, [string]$OutFile, [string]$What, [string[]]$Hosts, [int]$Seconds, [long]$MaxBytes)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $late = $What + ' did not arrive within ' + $Seconds + ' s.'
    $deadline = [long]$Seconds * 1000
    try {
        $response = Open-Download -Uri $Uri -Offset 0 -Cookies $First.CookieContainer -What $What -Hosts $Hosts `
                                  -TimeoutSec $Seconds -Request $First -Clock $clock
    } catch {
        $limit = Get-RateLimitReset $_.Exception
        if ($limit) { $script:RateLimitReset = $limit }
        throw
    }
    $partial = $OutFile + '.' + [Guid]::NewGuid().ToString('N') + '.partial'
    $file = $null
    $kept = $false
    try {
        $total = [long]$response.ContentLength
        $file = New-Object IO.FileStream($partial, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        $buffer = New-Object byte[] 65536
        $received = [long]0
        $stream = $response.GetResponseStream()
        while ($true) {
            $left = $deadline - $clock.ElapsedMilliseconds
            if ($left -le 0) { throw $late }
            # A read that waits is given only what is left; a stream that takes no timeout is bounded by the check above.
            try { $stream.ReadTimeout = [int][Math]::Min([long][int]::MaxValue, $left) } catch { }
            $want = $buffer.Length
            if ($MaxBytes -gt 0) { $want = [int][Math]::Min([long]$want, $MaxBytes + 1 - $received) }
            try { $read = $stream.Read($buffer, 0, $want) }
            catch {
                if ($clock.ElapsedMilliseconds -ge $deadline) { throw $late }
                throw
            }
            if ($read -le 0) { break }
            $file.Write($buffer, 0, $read)
            $received += $read
            if ($MaxBytes -gt 0 -and $received -gt $MaxBytes) { break }
        }
        if ($clock.ElapsedMilliseconds -gt $deadline) { throw $late }
        $over = $MaxBytes -gt 0 -and $received -gt $MaxBytes
        if (-not $over -and $total -ge 0 -and $received -lt $total) {
            throw ($What + ' was cut short: ' + $received + ' of ' + $total + ' bytes arrived.')
        }
        $file.Dispose()
        $file = $null
        if (Test-Path -LiteralPath $OutFile) { Remove-Item -LiteralPath $OutFile -Force }
        [IO.File]::Move($partial, $OutFile)
        $kept = $true
    } finally {
        $response.Close()
        if ($null -ne $file) { $file.Dispose() }
        if (-not $kept) { Remove-Item -LiteralPath $partial -Force -ErrorAction SilentlyContinue }
    }
}

function Get-CompatibilityTimeout {
    <#
        The seconds the refresh that rides on an update check may wait for its download,
        given how long this script has already run: what is left of $CheckBudgetSeconds
        after a name lookup and the validator's start, at most $CompatibilityCheckTimeoutMax
        - and 0, meaning do not try, when that is under $CompatibilityCheckTimeoutMin.
    #>
    param([double]$Elapsed)
    $left = $CheckBudgetSeconds - $Elapsed - $LookupAllowanceSeconds - $ValidatorAllowanceSeconds
    $seconds = [int][Math]::Floor([Math]::Min([double]$CompatibilityCheckTimeoutMax, $left))
    if ($seconds -lt $CompatibilityCheckTimeoutMin) { return 0 }
    return $seconds
}

function Get-ReleasesListTimeout {
    # The seconds the update check's question about pre-releases may wait, given how long this
    # script has already run: what is left of $CheckBudgetSeconds after a name lookup, at most
    # $ReleasesTimeoutMax - and 0, meaning do not ask, when that is under $ReleasesTimeoutMin.
    param([double]$Elapsed)
    $left = $CheckBudgetSeconds - $Elapsed - $LookupAllowanceSeconds
    $seconds = [int][Math]::Floor([Math]::Min([double]$ReleasesTimeoutMax, $left))
    if ($seconds -lt $ReleasesTimeoutMin) { return 0 }
    return $seconds
}

function Test-ReleaseRepositoryConfigured {
    param($Release)
    if ($null -eq $Release) { return $false }
    if ($Release.PSObject.Properties['repository_configured'] -and -not $Release.repository_configured) { return $false }
    if ([string]::IsNullOrWhiteSpace([string]$Release.owner) -or $Release.owner -eq 'UNCONFIGURED') { return $false }
    if ([string]::IsNullOrWhiteSpace([string]$Release.repo)) { return $false }
    return $true
}

function Update-CompatibilityData {
    <#
        Fetch the Antigravity Desktop compatibility data from its one address and hand it to the
        installation's Python validator - the only thing that writes it anywhere.

        Returns the answer for the `compatibility:` line - 'refreshed <sequence>',
        'refused <reason>' or 'unavailable' - and never throws: a refresh that could not
        happen is an answer, and it must never change what an update check answers.
        Nothing is downloaded where there is no installation to validate it with, or with
        -TimeoutSec 0 (no time left), and the host is named on the output before it is asked.
    #>
    param([string]$Home_, [string]$Python, [string]$Source, [int]$TimeoutSec = 60)
    if (-not $Python) { $Python = Join-Path $Home_ 'runtime\python.exe' }
    if (-not $Source) { $Source = Join-Path $Home_ 'app\src' }
    if (-not (Test-Path -LiteralPath $Python) -or
        -not (Test-Path -LiteralPath (Join-Path $Source 'antigravity_auto_resume\controlcli.py'))) {
        Step 'There is no installation here to check the compatibility data with, so it was not asked for.'
        return 'unavailable'
    }
    if ([string]::IsNullOrWhiteSpace($CompatibilityUrl)) {
        Step 'No remote compatibility data URL is configured yet; nothing was downloaded.'
        return 'unavailable'
    }
    if ($TimeoutSec -le 0) {
        Step 'Too little of the update check''s time is left to ask for the compatibility data;'
        Step 'it was not asked for, and the data already in force still applies.'
        return 'unavailable'
    }
    Step 'Asking raw.githubusercontent.com for the Antigravity Desktop compatibility data. Nothing is uploaded,'
    Step 'and nothing is kept unless this installation''s validator accepts it.'
    $folder = Join-Path ([IO.Path]::GetTempPath()) ('antigravity-auto-resume-compat-' + [Guid]::NewGuid().ToString('N'))
    try {
        try {
            [Net.ServicePointManager]::SecurityProtocol =
                [Net.SecurityProtocolType]::Tls12 -bor [Net.SecurityProtocolType]::Tls13
        } catch {
            [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        }
        New-Item -ItemType Directory -Force -Path $folder | Out-Null
        $file = Join-Path $folder 'antigravity_compat.json'
        try {
            Get-Remote -Uri $CompatibilityUrl -OutFile $file -What 'The compatibility data' `
                       -Hosts $CompatibilityHosts -TimeoutSec $TimeoutSec -Deadline -MaxBytes $CompatibilityMaxBytes
        } catch { return 'unavailable' }
        if (-not (Test-Path -LiteralPath $file)) { return 'unavailable' }
        if ((Get-Item -LiteralPath $file).Length -gt $CompatibilityMaxBytes) { return 'refused too_large' }
        # The bridge's own entry, as the settings window starts it; the path travels as its
        # own argument, which survives a non-ASCII profile directory.
        $code = 'import sys;sys.path.insert(0,sys.argv[1]);from antigravity_auto_resume.controlcli import main;sys.exit(main(sys.argv[2:]))'
        $ErrorActionPreference = 'Continue'
        # -X disable-remote-debug, before anything else, wherever this script runs the bundled interpreter: remote
        # debugging off (PEP 768, Python 3.14; src/antigravity_auto_resume/startup.py, NO_REMOTE_DEBUG).
        $printed = @(& $Python -X disable-remote-debug -c $code $Source --home $Home_ compat-import --file $file)
        $line = @($printed | Where-Object { $_ -and ([string]$_).Trim() }) | Select-Object -Last 1
        if (-not $line) { return 'unavailable' }
        $reply = ([string]$line) | ConvertFrom-Json
        if ($reply.ok -ne $true) { return 'unavailable' }
        $result = $reply.result
        if ($result.imported -eq $true) { return ('refreshed ' + [string][int]$result.sequence) }
        $reason = [string]$result.reason
        if ($reason -notmatch '^[a-z_]{1,40}$') { $reason = 'invalid_field' }
        return ('refused ' + $reason)
    } catch {
        return 'unavailable'
    } finally {
        Remove-Item -Recurse -Force -LiteralPath $folder -ErrorAction SilentlyContinue
    }
}

function Get-CompatibilityExit {
    param([string]$Answer)
    if ($Answer -like 'refreshed *') { return 0 }
    if ($Answer -like 'refused *') { return $ExitCompatibilityRefused }
    return $ExitUnavailable
}

function Test-Archive {
    # An archive nothing asks an edition of is held to the standard one: what every archive
    # was before there were two.
    param([string]$Zip, [string]$Version, [string]$Edition = 'standard')
    # Everything the release is defined to contain. The same list the release workflow
    # checks before publishing, so "it built" and "it downloaded" mean the same thing.
    $required = @('payload/runtime/python.exe',
                  'payload/app/src/antigravity_auto_resume/mcpserver.py',
                  'payload/app/mcp/antigravity-auto-resume-mcp.exe',
                  'payload/app/.mcp.json',
                  'payload/app/plugin/plugin.json',
                  'payload/app/scripts/plugin_setup.py',
                  'payload/app/antigravity-plugin/plugin.json',
                  'payload/app/antigravity-plugin/hooks.json',
                  'payload/app/antigravity-plugin/scripts/on_stop.py',
                  'payload/app/antigravity-plugin/sidecars/relay/sidecar.json',
                  'payload/app/antigravity-plugin/sidecars/relay/run_relay.py',
                  'payload/AntigravityAutoResumeSettings.exe',
                  'install/install.ps1',
                  'Install.cmd')
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Zip))
    try {
        $names = @($archive.Entries.FullName)
        foreach ($entry in $required) {
            if ($names -notcontains $entry) { throw ('The archive is missing ' + $entry + '.') }
            $zipEntry = $archive.GetEntry($entry)
            if ($null -ne $zipEntry -and $zipEntry.Length -eq 0) { throw ('The archive carries an empty file: ' + $entry + '.') }
        }
        # The payload root, exactly: the settings window and its icon, and nothing else.
        # The installer copies those two by name into the installation home, so a file
        # that should not be there is a sign this is not the build it claims to be - and
        # it used to be worse than a sign, because the root was copied by wildcard and
        # any name at all landed in the home, ownership markers and state included.
        $rootFiles = @('AntigravityAutoResumeSettings.exe', 'antigravity-auto-resume.ico')
        $atRoot = @($names | Where-Object { $_ -match '^payload/[^/]+$' })
        foreach ($name in $rootFiles) {
            if ($atRoot -notcontains ('payload/' + $name)) {
                throw ('The archive is missing payload/' + $name + '.')
            }
        }
        foreach ($name in $atRoot) {
            if ($rootFiles -notcontains $name.Substring('payload/'.Length)) {
                throw ('The archive carries an unexpected file at the payload root: ' + $name + '.')
            }
        }
        # No entry may escape the directory it is extracted into.
        foreach ($name in $names) {
            if ($name -match '(^|[\\/])\.\.([\\/]|$)' -or $name -match '^([\\/]|[A-Za-z]:)') {
                throw ('The archive contains an unsafe path: ' + $name)
            }
        }
        # And it has to be this product at this version, not merely a well-formed zip.
        $entry = $archive.GetEntry('payload/app/plugin/plugin.json')
        # GetEntry is ordinal while -notcontains above is not, so an entry differing only
        # in case satisfies the presence check and returns $null here. Say so instead of
        # dereferencing nothing.
        if ($null -eq $entry) { throw 'The archive names its manifest with unexpected casing.' }
        $reader = New-Object IO.StreamReader($entry.Open())
        try { $manifest = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
        if ($manifest.name -ne 'antigravity-auto-resume') {
            throw ('The archive contains a different product: ' + $manifest.name)
        }
        if ($manifest.version -ne $Version) {
            throw ('The archive is version ' + $manifest.version + ', not ' + $Version + '.')
        }
        # And the edition this run asked for. The advanced package in app\src is what makes an
        # installation advanced (Get-Edition below), so an advanced archive has to carry it, and a
        # standard one may carry nothing of that edition: not the package, and not its skill,
        # which ships beside the standard skill. Names are compared as the extraction will
        # write them: either separator, no '.' or empty segment, and no '.' or ' ' at the end of
        # a segment, which Windows drops - the extraction below puts 'src/./x', 'src//x' and
        # 'src/x./y' into src\x, which the raw name hid from this check. A standard
        # archive holds nothing there in any case; an advanced one holds the package in exactly
        # its case, which is the one Python imports (Get-Edition). An archive named for one
        # edition and holding the other is refused here, before anything of it is unpacked.
        $package = 'payload/app/src/antigravity_auto_resume_advanced/'
        $skill = 'payload/app/skills/antigravity-auto-resume-advanced/'
        $written = @($names | ForEach-Object { @($_ -split '[\\/]' | ForEach-Object { $_.TrimEnd('.', ' ') } | Where-Object { $_ -ne '' }) -join '/' })
        if ($Edition -eq 'advanced') {
            if ($written -cnotcontains ($package + '__init__.py')) {
                throw ('The archive is not the advanced edition: it has no ' + $package + '__init__.py.')
            }
        } else {
            for ($index = 0; $index -lt $written.Count; $index++) {
                $path = $written[$index] + '/'
                if ($path.StartsWith($package, [StringComparison]::OrdinalIgnoreCase) -or
                    $path.StartsWith($skill, [StringComparison]::OrdinalIgnoreCase)) {
                    throw ('The archive holds the advanced edition (' + $names[$index] + '), and the standard edition was asked for.')
                }
            }
        }
    } finally { $archive.Dispose() }
}

# Which edition the tree whose `src` this is: the advanced one when the advanced package is in it,
# the standard one otherwise. Nothing is stamped anywhere to say which. It is the fact the product
# itself reads (src/antigravity_auto_resume/edition.py, name()) and the installer reads the same way, so
# the three agree about an installation - even one whose advanced package would not load.
function Get-Edition {
    param([string]$Src)
    # The package's directory in exactly this case. Python's import finds a package by its
    # directory's own name, case and all, so a tree that spells it otherwise is the standard
    # edition to the product; Test-Path, which ignores case, called it advanced. Its __init__.py
    # may be in any case, as it may for Python, which asks the file system for that file.
    $package = @(Get-ChildItem -LiteralPath $Src -Directory -Force -ErrorAction SilentlyContinue |
                 Where-Object { $_.Name -ceq 'antigravity_auto_resume_advanced' })
    if ($package.Count -and (Test-Path -LiteralPath (Join-Path $package[0].FullName '__init__.py') -PathType Leaf)) {
        return 'advanced'
    }
    return 'standard'
}

function Get-InstalledVersion {
    param([string]$Home_)
    $manifest = Join-Path $Home_ 'app\plugin\plugin.json'
    if (-not (Test-Path -LiteralPath (Join-Path $Home_ 'runtime\python.exe'))) { return $null }
    if (-not (Test-Path -LiteralPath $manifest)) { return $null }
    try { return (Get-Content -LiteralPath $manifest -Raw -Encoding UTF8 | ConvertFrom-Json).version }
    catch { return $null }
}

function Get-IncompleteWatcherFile {
    # A registration-only repair cannot recreate missing watcher files. Preserve the version gates
    # and avoid silently downloading the same file again after a security product removed it.
    param([string]$Home_, $Standing)
    if ($null -eq $Standing -or $Standing -ne 0) { return }
    $runtime = Join-Path $Home_ 'runtime'
    if (-not (Test-Path -LiteralPath (Join-Path $runtime 'python.exe') -PathType Leaf)) { return }
    $required = @('runtime\pythonw.exe', 'runtime\python3.dll',
                  'runtime\vcruntime140.dll', 'runtime\vcruntime140_1.dll', 'runtime\sqlite3.dll',
                  'app\scripts\watcher_launcher.py', 'app\scripts\plugin_setup.py')
    $pth = @(Get-ChildItem -LiteralPath $runtime -File -Filter 'python3*._pth' -Force -ErrorAction SilentlyContinue |
             Where-Object { $_.Name -cmatch '^python3[0-9]+\._pth\z' } | Sort-Object -Property Name) | Select-Object -First 1
    if ($pth) {
        $stem = $pth.Name.Substring(0, $pth.Name.Length - '._pth'.Length)
        $required += @(('runtime\' + $pth.Name), ('runtime\' + $stem + '.dll'), ('runtime\' + $stem + '.zip'))
    } else {
        $required += 'runtime\python314._pth'
    }
    foreach ($name in $required) {
        $file = Get-Item -LiteralPath (Join-Path $Home_ $name) -Force -ErrorAction SilentlyContinue
        if ($null -eq $file -or $file.PSIsContainer -or
            ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.Length -eq 0) {
            return $name
        }
    }
}

function Get-PendingInstall {
    # A pre-record installer replaces app wholesale. Its complete tree without our tag
    # supersedes a leftover record, even after a downgrade to the same edition.
    param([string]$Root)
    $name = '.antigravity-auto-resume-installing'
    $path = Join-Path $Root $name
    if (-not (Test-Path -LiteralPath $path)) { return }
    $app = Join-Path $Root 'app'
    if ((Test-Path -LiteralPath (Join-Path $app 'plugin\plugin.json') -PathType Leaf) -and
        -not (Test-Path -LiteralPath (Join-Path $app $name) -PathType Leaf)) { return }
    $line = [IO.File]::ReadAllText($path)
    if ($line -cnotmatch '\A(first|first-advanced|standard|advanced) (running|stopped) (on|off) ([0-9A-Za-z.+-]*)\z') {
        throw 'The unfinished installation record cannot be read. No program files were replaced. Uninstall, which keeps your settings, and install again.'
    }
    $returning = $Matches[1] -ceq 'first-advanced'
    $from = if ($returning) { 'first' } else { $Matches[1] }
    return @{ From = $from; Returning = $returning; Running = $Matches[2] -ceq 'running'
              Skip = $Matches[3] -ceq 'off'; Version = $Matches[4] }
}

function Get-InstalledEdition {
    # The edition installed at $Home_, or $null where nothing is - by the rule the installer
    # applies before it replaces anything (build/install/install.ps1): an `app` folder there,
    # and the edition of its `src`. So the two always agree about whether a run changes the
    # edition, and the installer's own refusal is never where anyone first hears of it.
    param([string]$Home_)
    $app = Join-Path $Home_ 'app'
    if (-not (Test-Path -LiteralPath $app)) { return $null }
    return Get-Edition -Src (Join-Path $app 'src')
}

function Get-TreeEdition {
    # The edition of the plugin tree this script came in. Main's tree on GitHub has no advanced
    # package in `src`, so a checkout is the standard edition; the copy inside
    # an advanced installation, which its settings window runs, is the advanced one.
    param([string]$Root)
    return Get-Edition -Src (Join-Path $Root 'src')
}

function Resolve-Edition {
    <#
        The edition this run installs, and what that means for the installation already here.

        The edition -Edition names, where it names one; otherwise the installed one, so that a
        repair or an update stays in the edition a person chose; otherwise the plugin tree's own.
        The answer carries one of three words: 'same' - nothing is installed, or this edition
        is; 'change' - the other edition is installed and -Force says to replace it; 'refused' -
        the other edition is installed and nothing said to replace it. Only a named edition can
        differ from the installed one, so a change always takes -Edition and -Force together.
    #>
    param([string]$Asked, [string]$Installed, [string]$Tree, [switch]$Force)
    $chosen = $Tree
    if ($Installed) { $chosen = $Installed }
    if ($Asked) { $chosen = $Asked.ToLowerInvariant() }
    $verdict = 'same'
    if ($Installed -and $Installed -ne $chosen) {
        $verdict = 'refused'
        if ($Force) { $verdict = 'change' }
    }
    return [pscustomobject]@{ Edition = $chosen; Verdict = $verdict }
}

function Get-EditionStatement {
    # What moving from one edition to the other keeps and what it changes, in one line said
    # before anything is done. The installer says the same line (build/install/install.ps1) as
    # it replaces the program files; a test holds the two copies to each other.
    param([string]$From, [string]$To)
    $words = @{ standard = 'Standard edition'; advanced = 'Advanced edition' }
    $line = $words[$From] + ' -> ' + $words[$To] + '; settings and pending recoveries are kept; '
    if ($To -eq 'advanced') { return $line + 'every advanced feature starts off' }
    return $line + 'the advanced features go, and their code with them'
}

function Read-SetupHandover {
    <#
        The setup handover (v0.6.26): from v0.6.27 the product is not Python, and its archive need not be the shape
        Test-Archive requires. An archive that carries setup-handover.json at its root - beside Install.cmd, never in the
        payload root, which every Test-Archive keeps to two files - says it is installed by the setup program it names,
        which this run then starts in place of install\install.ps1. An explicit word, never a way round a failed check:
        an archive without it is held to Test-Archive exactly as before, and so is one with it that carries either file
        today's install runs (install/install.ps1, payload/runtime/python.exe). Trust is the archive's own, the digest
        checked before this: the program run is inside it, and nothing more is fetched.
        Returns $null where there is no handover, the setup program's path in the archive and whether the archive is
        that shape otherwise, and throws - refusing the archive - for anything else: another casing, a second copy, an
        unsafe entry, another format, version or edition than this run's, or a program path that could leave the folder.
    #>
    param([string]$Zip, [string]$Version, [string]$Edition)
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Zip))
    try {
        $names = @($archive.Entries.FullName)
        $marker = 'setup-handover.json'
        $entry = $archive.GetEntry($marker)
        if ($null -eq $entry) {
            if ($names -contains $marker) { throw 'The archive names its setup handover with unexpected casing.' }
            return $null
        }
        if (@($names -ceq $marker).Count -ne 1 -or $entry.Length -gt 65536) { throw 'The archive''s setup handover is not one small file.' }
        foreach ($name in $names) {
            # A ':' anywhere names a stream of another file (setup.exe:hidden), never a file of its own.
            if ($name -match '(^|[\\/])\.\.([\\/]|$)' -or $name -match '^([\\/]|[A-Za-z]:)' -or $name.Contains(':')) { throw ('The archive contains an unsafe path: ' + $name) }
        }
        # Each name once, in any casing: a second entry by a name would be what the extraction writes in the first's place.
        if (@($names | Sort-Object -Unique).Count -ne $names.Count) { throw 'The archive names an entry more than once.' }
        $reader = New-Object IO.StreamReader($entry.Open())
        try {
            $said = $reader.ReadToEnd() | ConvertFrom-Json
            if ($null -eq $said) { throw 'empty' }
        } catch { throw 'The archive''s setup handover is not JSON.' } finally { $reader.Dispose() }
        $field = @{}
        # The marker's four keys, in double quotes: the word setup in single ones is the installed setup's command alone.
        foreach ($key in "format", "version", "edition", "setup") {
            # Match, as the release readers above ask a property: the plain index after .Properties reads to the bare-host
            # scan as a host name ending in the .properties domain (test_privacy_bare_hosts). The keys hold no wildcard.
            $property = @($said.PSObject.Properties.Match($key))[0]
            if ($null -eq $property -or $property.Value -isnot [string]) { throw ('The archive''s setup handover has no ' + $key + '.') }
            $field[$key] = $property.Value
        }
        if ($field.format -cne 'antigravity-auto-resume/setup-handover/1') { throw ('The archive asks for a setup handover this copy does not know: ' + $field.format) }
        if ($field.version -cne $Version) { throw ('The archive''s setup handover is for v' + $field.version + ', not v' + $Version + '.') }
        if ($field.edition -cne $Edition) { throw ('The archive''s setup handover is for the ' + $field.edition + ' edition, not the ' + $Edition + ' one.') }
        # Relative, '/'-separated segments of plain characters that neither begin nor end with a dot: no '..', no drive,
        # no name Windows would shorten - and an entry of the archive by exactly that name.
        $segment = '[A-Za-z0-9_-]([A-Za-z0-9._-]*[A-Za-z0-9_-])?'
        if ($field.setup -cnotmatch ('^(' + $segment + '/)*' + $segment + '\.exe\z') -or $names -cnotcontains $field.setup) {
            throw ('The archive''s setup handover names no program of its own: ' + $field.setup)
        }
        $python = ($names -ccontains 'install/install.ps1') -or ($names -ccontains 'payload/runtime/python.exe')
        return [pscustomobject]@{ Setup = $field.setup; Python = $python }
    } finally { $archive.Dispose() }
}

function Resolve-SetupProgram {
    # The handover's setup program, unpacked: its full path, inside $Unpacked with no link on the way to it, and a Windows
    # program - a PE image, executable, not a DLL, of the Windows GUI subsystem, so starting it opens no console. Throws otherwise.
    param([string]$Unpacked, [string]$Setup)
    $root = [IO.Path]::GetFullPath($Unpacked).TrimEnd('\')
    $path = [IO.Path]::GetFullPath((Join-Path $root $Setup.Replace('/', '\')))
    if (-not $path.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) { throw ('The setup program is outside the archive''s folder: ' + $Setup) }
    $at = $root
    foreach ($part in $Setup.Split('/')) {
        $at = Join-Path $at $part
        $item = New-Object IO.FileInfo $at
        if (-not $item.Exists -and -not (New-Object IO.DirectoryInfo $at).Exists) { throw ('The archive did not unpack ' + $Setup + '.') }
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw ('The way to the setup program is a link: ' + $Setup) }
    }
    $head = New-Object byte[] 4096
    $stream = [IO.File]::OpenRead($path)
    try { $read = $stream.Read($head, 0, $head.Length) } finally { $stream.Dispose() }
    $pe = -1
    if ($read -ge 64 -and $head[0] -eq 0x4D -and $head[1] -eq 0x5A) { $pe = [BitConverter]::ToInt32($head, 60) }
    if ($pe -lt 64 -or $pe + 94 -gt $read -or [BitConverter]::ToUInt32($head, $pe) -ne 0x4550 -or
        ([BitConverter]::ToUInt16($head, $pe + 22) -band 0x2002) -ne 2 -or [BitConverter]::ToUInt16($head, $pe + 92) -ne 2) {
        throw ('The setup program is not a Windows program: ' + $Setup)
    }
    return $path
}

function Invoke-InstalledSetup {
    <#
        The installation's own plugin_setup.py with $Arguments, run by its own runtime\python.exe:
        the version that is installed now, whatever this run is about to install. Returns what it
        printed and its exit code. A console program, by the call operator, in this console.

        -Outside (v0.6.17), for a run that writes the registrations: inside another app's private view it runs
        outside instead, through the outside gate above - what it prints passed on, not returned (Printed is
        empty), and its exit code the run's - or here, after the gate's one warning, where it cannot get out.
    #>
    param([string]$Home_, [string[]]$Arguments, [switch]$Outside)
    $python = Join-Path $Home_ 'runtime\python.exe'
    $setup = Join-Path $Home_ 'app\scripts\plugin_setup.py'
    if ($Outside) {
        $outsideCode = Resolve-OutsideRun -Script $python -Arguments (@('-X', 'disable-remote-debug', $setup) + @($Arguments))
        if ($null -ne $outsideCode) { return [pscustomobject]@{ Printed = @(); Code = $outsideCode } }
    }
    $ErrorActionPreference = 'Continue'
    # Nothing, until the interpreter sets it: one that cannot be started left the last native call's code here, which
    # read as success (v0.6.23 audit, N5); null is 1 below, and under Set-StrictMode the variable now always exists.
    $global:LASTEXITCODE = $null
    $printed = @(& $python -X disable-remote-debug $setup @Arguments)
    $code = $LASTEXITCODE
    if ($null -eq $code) { $code = 1 }
    return [pscustomobject]@{ Printed = @($printed | ForEach-Object { [string]$_ }); Code = $code }
}

function Convert-StateForOlder {
    <#
        The state converted for a version on schema 4 or 3 (-To), before that version's installer runs: the
        installed version's own `downgrade-state --to <-To> --stop-watcher`, which asks the watcher to
        stop, waits for it a minute at most and never kills it. Its one `downgrade:` line has to
        agree with its exit code, and the answer is that line's: 'converted <rows> <made_final>
        <conversations_off> <unfollowed_off> <0|1>', 'nothing', 'watcher-running' - or 'failed',
        which is also what a line and a code that disagree, no line, or two lines are.
    #>
    param([string]$Home_, [int]$To = 3)
    if ($To -ne 3 -and $To -ne 4 -and $To -ne 5) { return 'failed' }
    $done = Invoke-InstalledSetup -Home_ $Home_ -Arguments @('downgrade-state', '--to', [string]$To, '--stop-watcher')
    $lines = @($done.Printed | Where-Object { $_.StartsWith('downgrade: ', [StringComparison]::Ordinal) })
    if ($lines.Count -ne 1) { return 'failed' }
    $line = $lines[0]
    if ($done.Code -eq 0 -and $line -cmatch '^downgrade: converted ([0-9]{1,9}) ([0-9]{1,9}) ([0-9]{1,9}) ([0-9]{1,9}) ([01])\z') {
        $numbers = @($Matches[1], $Matches[2], $Matches[3], $Matches[4], $Matches[5])
        return ('converted ' + (@($numbers | ForEach-Object { [string][int]$_ }) -join ' '))
    }
    if ($done.Code -eq 0 -and $line -ceq 'downgrade: nothing') { return 'nothing' }
    if ($done.Code -eq 3 -and $line -ceq 'downgrade: watcher-running') { return 'watcher-running' }
    return 'failed'
}

function Remove-EntryBeforeOlder {
    <#
        Before the installer of a version that does not know the entry in Add or remove programs runs over one
        that does: the installed version's own `remove-entry`, which takes the entry and the uninstaller kept
        for it away. 'removed' (or nothing there to remove), 'kept' when the target keeps the entry itself,
        'none' when the installed version has no such command, 'failed' when it could not. A pre-release of the
        entry's own release may or may not have the command yet, so it is tried, and an engine that does not
        know it (argparse's 2) answers 'none'.
    #>
    param([string]$Home_, [string]$Installed, [string]$Target)
    try {
        $has = @(Get-VersionParts $Installed)
        $first = @(Get-VersionParts $EntryFrom)
        for ($i = 0; $i -lt 3; $i++) {
            if ($has[$i] -lt $first[$i]) { return 'none' }
            if ($has[$i] -gt $first[$i]) { break }
        }
        if ((Compare-ProductVersion -Left $Target -Right $EntryFrom) -ge 0) { return 'kept' }
    } catch { return 'none' }
    # It removes the entry from the registry: outside another app's view, or it removes nothing Windows reads.
    $done = Invoke-InstalledSetup -Home_ $Home_ -Arguments @('remove-entry') -Outside
    if ($done.Code -eq 0) { return 'removed' }
    if ($done.Code -eq 2) { return 'none' }
    return 'failed'
}

function Start-CurrentWatcher {
    # The installed version's watcher started again, after a conversion that failed: `setup
    # --keep-state`, the repair branch's own run, which changes no decision a person made.
    # -WasStopped: no watcher ran before (--watcher-was-stopped, v0.6.16 on), so it is started only where it runs at
    # sign-in anyway. Setup's exit code is left in $script:CurrentWatcherCode; nothing is returned.
    param([string]$Home_, [switch]$NoStartup, [switch]$WasStopped)
    $arguments = @('setup', '--keep-state')
    if ($NoStartup) { $arguments += '--no-startup' }
    if ($WasStopped) { $arguments += '--watcher-was-stopped' }
    # It writes the registrations the repair branch writes, so outside another app's view as that branch does.
    $script:CurrentWatcherCode = (Invoke-InstalledSetup -Home_ $Home_ -Arguments $arguments -Outside).Code
}

function Start-WatcherAfterOlder {
    <#
        The watcher the conversion for an older version stopped, running again once that version's installer ended 0 -
        now the older version's. That installer found no watcher, so it told its setup none ran, and where the start at
        sign-in is off its setup left recovery off: nobody had asked for that. The version installed now is asked whether
        its watcher runs, and where it does not, its own `setup --keep-state` starts it (Start-CurrentWatcher without
        -WasStopped: one did run). 'running' (its setup started it already), 'started', or 'not-started'.
    #>
    param([string]$Home_, [switch]$NoStartup)
    if ((Test-CurrentWatcherStopped -Home_ $Home_) -eq $false) { return 'running' }
    $script:CurrentWatcherCode = $null
    Start-CurrentWatcher -Home_ $Home_ -NoStartup:$NoStartup
    if ($script:CurrentWatcherCode -eq 0) { return 'started' }
    return 'not-started'
}

function Test-CurrentWatcherStopped {
    # $true when the installed version says its watcher is not running (`watcher-running` exits 1), $false when it
    # runs (0), $null when the version cannot say (no such command before v0.6.17: argparse's 2).
    param([string]$Home_)
    $code = $null
    try { $code = (Invoke-InstalledSetup -Home_ $Home_ -Arguments @('watcher-running')).Code } catch { return $null }
    if ($code -eq 0) { return $false }
    if ($code -eq 1) { return $true }
    return $null
}

function Get-StateBackupKeys {
    # The state copies a conversion leaves (state.v<N>-backup-<stamp>.sqlite) in the home's config folder, each as its
    # name, write time and length: what Find-NewStateBackup compares after the conversion.
    param([string]$Home_)
    $keys = @{}
    $config = Join-Path $Home_ 'config'
    foreach ($copy in @(Get-ChildItem -LiteralPath $config -File -Filter 'state.v*-backup-*.sqlite' -ErrorAction SilentlyContinue)) {
        $keys[$copy.Name + '|' + $copy.LastWriteTimeUtc.Ticks + '|' + $copy.Length] = $true
    }
    return $keys
}

function Find-NewStateBackup {
    <#
        The copy of the state this run's conversion took: a state.v<N>-backup-*.sqlite that was not in the config folder,
        as it is now, before the conversion (-Before, from Get-StateBackupKeys) - never one chosen by its time, which an
        earlier pick's copy passes when the clock was set back since, and then sorts first by its later name. Its full
        path, or '' when there is none.
    #>
    param([string]$Home_, [hashtable]$Before)
    $config = Join-Path $Home_ 'config'
    $new = @(Get-ChildItem -LiteralPath $config -File -Filter 'state.v*-backup-*.sqlite' -ErrorAction SilentlyContinue |
             Where-Object { $_.Name -cmatch '^state\.v[0-9]+-backup-[0-9]{8}T[0-9]{6}Z\.sqlite\z' -and
                            -not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
                            -not $Before.ContainsKey($_.Name + '|' + $_.LastWriteTimeUtc.Ticks + '|' + $_.Length) } |
             Sort-Object -Property Name -Descending)
    if ($new.Count -eq 0) { return '' }
    return $new[0].FullName
}

function Restore-AfterFailedPick {
    <#
        After Install another version...'s installer failed (-Pick, a non-zero exit) while the version that was
        installed still is - it stopped before it moved anything, or put its copy back - what this run changed
        before it is put back as it was (v0.6.18 installer audit, R4): the state the conversion rewrote, from the copy
        the conversion took of it moments before (the newest state.v<N>-backup-*.sqlite written since -Since, and only
        while the watcher is not running); the uninstaller kept for the entry in Add or remove programs, from the copy
        saved before remove-entry took it (-KeptCopy); and then the installed version's own `setup --keep-state`,
        which writes the entry again and starts the watcher (only where it would run at sign-in when none ran before:
        -WasStopped). Where the installer replaced the program files before it failed, the version it installed
        owns the converted state, and nothing is put back. Returns 'restored', or 'replaced' for that case.
        -Backup: the copy this run's conversion took (Find-NewStateBackup), the only one taken when it is given ('' when
        none was found); the pick route always gives it, so a clock set back never puts an earlier pick's copy back.
    #>
    param([string]$Home_, [string]$Installed, [string]$Converted, [datetime]$Since, [string]$KeptCopy,
          [switch]$NoStartup, [switch]$WasStopped, [string]$Backup)
    $now = Get-InstalledVersion -Home_ $Home_
    if (-not $now -or [string]$now -cne $Installed) {
        Step 'The installer stopped after it had replaced the program files; read its messages above.'
        return 'replaced'
    }
    Step ('v' + $Installed + ' is still installed. Putting back what was changed for the other version.')
    $byName = $PSBoundParameters.ContainsKey('Backup')
    if ($Converted -clike 'converted *') {
        $config = Join-Path $Home_ 'config'
        $state = Join-Path $config 'state.sqlite'
        $copies = @(Get-ChildItem -LiteralPath $config -File -Filter 'state.v*-backup-*.sqlite' -ErrorAction SilentlyContinue |
                    Where-Object { $_.Name -cmatch '^state\.v[0-9]+-backup-[0-9]{8}T[0-9]{6}Z\.sqlite\z' -and
                                   -not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) } |
                    Where-Object { if ($byName) { $Backup -and $_.FullName -ceq $Backup }
                                   else { $_.LastWriteTimeUtc -ge $Since.ToUniversalTime().AddSeconds(-2) } } |
                    Sort-Object -Property Name -Descending)
        if ($copies.Count -eq 0) {
            Fail 'The state stays converted for the older version: the copy taken before the conversion was not found.'
        } elseif ((Test-CurrentWatcherStopped -Home_ $Home_) -eq $false) {
            Fail 'The state stays converted for the older version: the watcher is running, so it was not replaced under it.'
        } else {
            $writing = $state + '.restoring'
            try {
                [IO.File]::Copy($copies[0].FullName, $writing, $true)
                # [NullString]: a plain $null reaches .NET as an empty path, which Replace refuses.
                [IO.File]::Replace($writing, $state, [NullString]::Value)
                Ok 'The state was put back as it was before the conversion'
            } catch {
                Remove-Item -LiteralPath $writing -Force -ErrorAction SilentlyContinue
                Fail ('The state stays converted for the older version: ' + $_.Exception.Message)
            }
        }
    }
    $folder = Join-Path $Home_ 'uninstall'
    $kept = Join-Path $folder 'install.ps1'
    if ($KeptCopy -and (Test-Path -LiteralPath $KeptCopy -PathType Leaf) -and -not (Test-Path -LiteralPath $kept)) {
        try {
            $item = New-Object IO.DirectoryInfo $folder
            if ($item.Exists -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'its folder is a link' }
            if (-not $item.Exists) { $null = [IO.Directory]::CreateDirectory($folder) }
            [IO.File]::Copy($KeptCopy, $kept, $false)
            Ok 'The uninstaller kept for the entry in Add or remove programs was put back'
        } catch {
            Fail ('The uninstaller kept for the entry in Add or remove programs could not be put back: ' + $_.Exception.Message)
        }
    }
    $script:CurrentWatcherCode = $null
    try {
        if ($WasStopped) { Start-CurrentWatcher -Home_ $Home_ -NoStartup:$NoStartup -WasStopped }
        else { Start-CurrentWatcher -Home_ $Home_ -NoStartup:$NoStartup }
    } catch { $script:CurrentWatcherCode = $null }
    if ($script:CurrentWatcherCode -eq 0) { Ok 'The entry in Add or remove programs and the watcher are as they were' }
    else { Fail 'The installed version''s setup did not confirm everything; open the Dashboard and choose Repair installation.' }
    return 'restored'
}

# What Install another version... writes down before it changes anything, at the root of the installation: the version
# that is installed, whether its watcher ran, and which copies of the state were there already; and beside it the
# uninstaller kept for Settings > Apps. A PC that lost power between the conversion and the older version's installer had
# neither the entry nor its state back, for what to put back was known to that run alone.
$PickRecordName = '.antigravity-auto-resume-pick.json'
$PickUninstallerName = '.antigravity-auto-resume-pick-uninstaller.ps1'

function Save-PickRecord {
    # Whole or not at all. One that cannot be written stops nothing: the pick goes on as it always did.
    param([string]$Home_, [string]$Installed, [bool]$WasStopped, [hashtable]$Before, [string]$KeptCopy)
    try {
        if (Test-Path -LiteralPath $KeptCopy -PathType Leaf) {
            [IO.File]::Copy($KeptCopy, (Join-Path $Home_ $PickUninstallerName), $true)
        }
        $path = Join-Path $Home_ $PickRecordName
        $record = @{ installed = $Installed; stopped = $WasStopped; before = @($Before.Keys | ForEach-Object { [string]$_ }) }
        [IO.File]::WriteAllText(($path + '.writing'), (ConvertTo-Json $record))
        Move-Item -LiteralPath ($path + '.writing') -Destination $path -Force -ErrorAction Stop
    } catch { Remove-PickRecord -Home_ $Home_ }
}

function Remove-PickRecord {
    param([string]$Home_)
    foreach ($name in @($PickRecordName, ($PickRecordName + '.writing'), $PickUninstallerName)) {
        Remove-Item -LiteralPath (Join-Path $Home_ $name) -Force -ErrorAction SilentlyContinue
    }
}

function Get-StateForm {
    # The schema a state file says it is on (SQLite's user_version, four bytes of its header), or $null.
    param([string]$Path)
    try {
        $stream = [IO.File]::Open($Path, 'Open', 'Read', 'ReadWrite, Delete')
        try {
            $head = New-Object byte[] 64
            if ($stream.Read($head, 0, 64) -ne 64) { return $null }
        } finally { $stream.Dispose() }
        if ([Text.Encoding]::ASCII.GetString($head, 0, 15) -cne 'SQLite format 3') { return $null }
        return [int](16777216 * [int64]$head[60] + 65536 * $head[61] + 256 * $head[62] + $head[63])
    } catch { return $null }
}

function Resume-InterruptedPick {
    <#
        A pick that ended without a word - the power went - before the older version's installer replaced anything: what
        it had changed is put back as a failed pick's is (Restore-AfterFailedPick). The caller holds the install lock; a
        run that hands over to a setup program holds none, and that archive's install.ps1 does this under its own. The state
        only where nothing has opened it since: still on the older version's schema, with this pick's copy of it on this
        version's; a watcher that ran since has brought it up again and may have added to it. Where another version is
        installed by now, the record is only removed.
    #>
    param([string]$Home_, [switch]$NoStartup)
    $path = Join-Path $Home_ $PickRecordName
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return }
    $now = Get-InstalledVersion -Home_ $Home_
    if (-not $now) { return }
    # Each of the three is $null where the record lacks it, so a record cut short is no record.
    $record = $null
    try {
        $record = Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json |
            Select-Object -Property installed, stopped, before
    } catch { $record = $null }
    $was = ''
    if ($record) { $was = [string]$record.installed }
    if ($was -ceq [string]$now) {
        Step 'Install another version... was interrupted before the other version was installed.'
        $before = @{}
        foreach ($key in @($record.before | Where-Object { $_ })) { $before[[string]$key] = $true }
        $backup = Find-NewStateBackup -Home_ $Home_ -Before $before
        $state = Join-Path (Join-Path $Home_ 'config') 'state.sqlite'
        $log = New-Object IO.FileInfo ($state + '-wal')
        $converted = 'nothing'
        $form = Get-StateForm -Path $state
        if ($backup -and $null -ne $form -and $form -lt (Get-StateForm -Path $backup) -and -not ($log.Exists -and $log.Length -gt 0)) {
            $converted = 'converted before it was interrupted'
        }
        $wasStopped = [bool]$record.stopped
        $null = Restore-AfterFailedPick -Home_ $Home_ -Installed $was -Converted $converted -Since ([datetime]::MinValue) `
            -KeptCopy (Join-Path $Home_ $PickUninstallerName) -NoStartup:$NoStartup -WasStopped:$wasStopped -Backup $backup
    }
    Remove-PickRecord -Home_ $Home_
}

function Get-ReplacedMeanwhile {
    <#
        The installation as it is now, in words, where it is not the one this run looked at when it began and going on would
        put an older version or the other edition over it, which nobody was asked about: an update that waited for its
        download while a newer version was installed. $null where this run may go on. -Any: for a pick, whose row was judged
        - and its state converted - for the version that was there, any other one stops it.
    #>
    param([string]$Home_, [string]$Was, [string]$WasEdition, [string]$Target, [string]$Edition, [switch]$Any)
    $now = [string](Get-InstalledVersion -Home_ $Home_)
    $nowEdition = [string](Get-InstalledEdition -Home_ $Home_)
    if (-not $now -or ($now -ceq $Was -and $nowEdition -ceq $WasEdition)) { return $null }
    if (-not $Any -and $nowEdition -ceq $Edition) {
        try { if ((Compare-ProductVersion -Left $now -Right $Target) -le 0) { return $null } } catch { }
    }
    return ('v' + $now + ' (' + $nowEdition + ')')
}

function Write-ReplacedMeanwhile {
    param([string]$Now, [string]$Target)
    Fail ($Now + ' was installed while this run was preparing v' + $Target + ', so v' + $Target + ' was not installed over it.')
    Step 'Nothing was installed, and nothing was changed.'
}

# ---------------------------------------------------------------------------- run

# The setup window's progress lines (ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES=1, gui/InstallerFlow.cs InstallerProgress): this
# script counts one thing itself, the archive's bytes as they arrive (Get-Remote -Count, Save-StreamedDownload:
# `progress: download <bytes>/<total>`, where the response says its length), and passes the request on to the installer
# it runs and to nothing else it starts (the installed setup, a watcher started again). The download used to be one
# step: Invoke-WebRequest -PassThru under Windows PowerShell 5.1 holds the whole body and writes the -OutFile file only
# once it has all of it (measured 2026-10-21, a 4 MB body sent over 4 s, polled every 250 ms: the file was absent
# throughout and whole at the end), so there was nothing to count; the streamed download writes as it reads.
$progressLines = $env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES -ceq '1'
$env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES = $null

Write-Host ''
Write-Host 'Antigravity Auto Resume - setting up'
Write-Host ''

# Not $version: PowerShell's names ignore case, and that one would overwrite -Version.
$pluginVersion = Get-PluginVersion
$release = Read-Json (Join-Path $PSScriptRoot 'release.json')
$installHome = $env:ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME
if ([string]::IsNullOrWhiteSpace($installHome)) {
    $installHome = Join-Path $env:USERPROFILE '.antigravity-auto-resume'
}

$pending = Get-PendingInstall $installHome
$installed = Get-InstalledVersion -Home_ $installHome
if ($pending) {
    $installed = $pending.Version
    Step 'The previous installation did not finish. Run its installer again to finish it before choosing another version.'
    if ($Pick) { Write-Host 'pick: refused state'; exit $ExitPickRefused }
    if ($Versions) { Write-Host 'versions: unavailable'; exit $ExitUnavailable }
}
# What is there as this run begins, looked at again before replacing it (Get-ReplacedMeanwhile).
$foundVersion = [string](Get-InstalledVersion -Home_ $installHome)
$foundEdition = [string](Get-InstalledEdition -Home_ $installHome)

# ------------------------------------------------------ the versions a person may pick
# Its own run, which installs nothing and asks one thing: the list of this repository's releases,
# every page of it. Each row is a version and an edition, offered or refused with its reason, and
# the last line says what they were judged against. A list that could not be read lists nothing:
# `versions: unavailable`, never a part of it, and never the Antigravity Desktop compatibility data either.
if ($Versions) {
    if ($CheckOnly -or $Update -or $ArchivePath -or $Compatibility -or $Version -or $Pick -or $Edition -or $Force) {
        Fail '-Versions lists the versions there are to pick from, and goes with nothing else.'
        Write-Host 'versions: unavailable'
        exit $ExitUnavailable
    }
    $installedEdition = Get-InstalledEdition -Home_ $installHome
    $readable = $false
    if ($installed -and $installedEdition) {
        try { $null = Get-VersionParts ([string]$installed); $readable = $true } catch { $readable = $false }
    }
    if (-not $readable) {
        Fail ('There is no installation at ' + $installHome + ' whose version this copy can read, so there is nothing to pick another version for.')
        Write-Host 'versions: unavailable'
        exit $ExitUnavailable
    }
    if (-not (Test-ReleaseRepositoryConfigured -Release $release)) {
        Fail 'No Antigravity Auto Resume release repository is configured yet; remote version listing is disabled.'
        Write-Host 'versions: unavailable'
        exit $ExitUnavailable
    }
    Step 'Asking api.github.com for this repository''s whole list of releases, page by page. Nothing is uploaded.'
    $listed = $null
    $table = $null
    $runClock = [Diagnostics.Stopwatch]::StartNew()
    try {
        $listed = Get-ReleasePages -Release $release -Clock $runClock
        $table = Get-VersionTable -Listed $listed -Installed $installed -InstalledEdition $installedEdition `
                                  -Release $release -Policy (Get-PolicyInForce) -Clock $runClock
    }
    catch {
        Fail ('The list of releases could not be read (' + $_.Exception.Message + ').')
        Write-ReleasesUnread
        Write-Host 'versions: unavailable'
        Step 'Nothing was changed.'
        exit $ExitUnavailable
    }
    foreach ($row in $table.Rows) {
        Write-Host ('version: ' + $row.Version + ' ' + $row.Edition + ' ' + $row.Answer + ' ' + $row.Detail)
    }
    $newestShown = '-'
    if ($table.Latest) { $newestShown = $table.Latest }
    Write-Host ('versions: listed ' + $installed + ' ' + $installedEdition + ' ' + $newestShown + ' v' + $PickFloor +
                ' v' + $AdvancedSince)
    exit $ExitCurrent
}

# ---------------------------------------------------------- the version a person picked
# Its own run: the version and edition of a row -Versions offered, which a person confirmed. -Force
# comes exactly when the row is older or of the other edition, so a stray one never widens a pick.
# The list is read again, because it may have changed since it was shown, and the row has to be
# offered still, as it was; then the archive is fetched and checked as every install's is, and only
# after it passed - under the install lock - is the state converted, where the row says so. Nothing
# from the archive runs before that.
$pickConvert = $false
if ($Pick) {
    if ($CheckOnly -or $Update -or $ArchivePath -or $Compatibility -or $Version) {
        Fail '-Pick installs the version picked in Install another version..., and goes with -Edition, -Force and -NoStartup alone.'
        Step 'Nothing was downloaded, and nothing was changed.'
        exit 1
    }
    $picked = $null
    try { $picked = Get-ChosenVersion $Pick }
    catch {
        Fail $_.Exception.Message
        Step 'Nothing was downloaded, and nothing was changed.'
        exit 1
    }
    if (-not $Edition) {
        Fail '-Pick goes with -Edition: the edition of the row that was picked.'
        Step 'Nothing was downloaded, and nothing was changed.'
        exit 1
    }
    $pickEdition = $Edition.ToLowerInvariant()
    $installedEdition = Get-InstalledEdition -Home_ $installHome
    $order = $null
    if ($installed -and $installedEdition) {
        try { $order = Compare-ProductVersion -Left $picked -Right ([string]$installed) } catch { $order = $null }
    }
    if ($null -eq $order) {
        Fail ('There is no installation at ' + $installHome + ' whose version this copy can read.')
        Write-Host 'pick: refused unreadable'
        Step 'Nothing was downloaded, and nothing was changed.'
        exit $ExitPickRefused
    }
    $changesEdition = $pickEdition -ne $installedEdition
    if ($order -eq 0 -and -not $changesEdition) {
        Ok ('v' + $picked + ' is the version installed at ' + $installHome + '.')
        Write-Host 'pick: refused installed'
        exit $ExitPickRefused
    }
    $needsForce = ($order -lt 0) -or $changesEdition
    if ($needsForce -and -not $Force) {
        Fail ('v' + $picked + ' (' + $pickEdition + ') is older or of the other edition, and -Force did not say it was confirmed.')
        Write-Host 'pick: refused needs-force'
        Step 'Nothing was downloaded, and nothing was changed.'
        exit $ExitPickRefused
    }
    if ($Force -and -not $needsForce) {
        Fail ('v' + $picked + ' (' + $pickEdition + ') is newer and of this edition, which -Force is not for.')
        Write-Host 'pick: refused force-not-needed'
        Step 'Nothing was downloaded, and nothing was changed.'
        exit $ExitPickRefused
    }
    if (-not (Test-ReleaseRepositoryConfigured -Release $release)) {
        Fail 'No Antigravity Auto Resume release repository is configured yet; remote picks are disabled.'
        Write-Host 'pick: unavailable'
        Step 'Nothing was downloaded, and nothing was changed.'
        exit $ExitUnavailable
    }
    Step 'Asking api.github.com for this repository''s whole list of releases again, page by page. Nothing is uploaded.'
    $listed = $null
    $table = $null
    $runClock = [Diagnostics.Stopwatch]::StartNew()
    try {
        $listed = Get-ReleasePages -Release $release -Clock $runClock
        $table = Get-VersionTable -Listed $listed -Installed ([string]$installed) -InstalledEdition $installedEdition `
                                  -Release $release -Policy (Get-PolicyInForce) -Clock $runClock
    }
    catch {
        Fail ('The list of releases could not be read (' + $_.Exception.Message + ').')
        Write-ReleasesUnread
        Write-Host 'pick: unavailable'
        Step 'Nothing was downloaded, and nothing was changed.'
        exit $ExitUnavailable
    }
    $rows = @($table.Rows | Where-Object { $_.Version -ceq $picked -and $_.Edition -ceq $pickEdition })
    $words = @()
    if ($rows.Count -eq 1 -and $rows[0].Answer -ceq 'offered') { $words = @($rows[0].Detail.Split(',')) }
    if ($words.Count -eq 0 -or (($words -ccontains 'older') -ne ($order -lt 0)) -or
        (($words -ccontains 'edition') -ne $changesEdition)) {
        Fail ('v' + $picked + ' (' + $pickEdition + ') is not offered now as it was when the list was shown.')
        Write-Host 'pick: refused changed'
        Step 'Nothing was downloaded, and nothing was changed.'
        exit $ExitPickRefused
    }
    Write-Host ('pick: offered ' + $rows[0].Detail)
    $pickConvert = $words -ccontains 'convert3'
    $pickSchema = Get-SinceValue -Version $picked -Table $StateSchemaSince
}

# ------------------------------------ the Antigravity Desktop compatibility data only
if ($Compatibility) {
    if ($CheckOnly -or $Update -or $ArchivePath -or $Force -or $Edition -or $Version) {
        Fail 'Use -Compatibility on its own: it refreshes data and installs nothing.'
        Write-Host 'compatibility: unavailable'
        exit $ExitUnavailable
    }
    $answer = Update-CompatibilityData -Home_ $installHome
    Write-Host ('compatibility: ' + $answer)
    if ($answer -like 'refreshed *') { Ok 'The compatibility data is up to date.' }
    elseif ($answer -like 'refused *') { Step 'The data was refused; what was in force before still is.' }
    else { Step 'Nothing was changed. The data already in force still applies.' }
    exit (Get-CompatibilityExit $answer)
}

# ------------------------------------------------------- is there a newer release?
if ($CheckOnly -and $Update) {
    Fail 'Use -CheckOnly or -Update, not both.'
    exit $ExitUnavailable
}
if (($CheckOnly -or $Update) -and $ArchivePath) {
    Fail 'A file you already have is not an update: -ArchivePath and -Update ask different questions.'
    exit $ExitUnavailable
}

# ------------------------------------------------ the pre-release a person said yes to
# Its own run, and a narrow one: the version a check offered, over the installation that asked,
# in that installation's edition. So it takes nothing that would widen it - not a second
# question, not a file, not another edition, and not -Force, because a pre-release is never
# installed over a version as new as itself or newer.
if ($Version -and ($CheckOnly -or $Update -or $ArchivePath -or $Edition -or $Force)) {
    Fail '-Version installs the pre-release an update check offered, and goes with -NoStartup alone.'
    Step 'Nothing was downloaded, and nothing was changed.'
    exit 1
}

# ------------------------------------------------------ which edition this run installs
# Settled before anything is asked or fetched, so a run that may not go ahead has touched
# nothing. An update never crosses editions: it installs a newer release of the edition that
# is installed, and a move to the other one is a reinstall a person asks for by name.
if ($Edition -and ($CheckOnly -or $Update)) {
    Fail 'An update stays in the edition that is installed, so -Edition does not go with -CheckOnly or -Update.'
    Step ('Moving to the other edition is a reinstall: run this again with -Edition ' + $Edition + ' -Force.')
    exit $ExitUnavailable
}
$installedEdition = Get-InstalledEdition -Home_ $installHome
if ($pending) {
    $installedEdition = $pending.From
    if ($installedEdition -ceq 'first') { $installedEdition = $null }
}
$plan = Resolve-Edition -Asked $Edition -Installed $installedEdition -Tree (Get-TreeEdition -Root $PluginRoot) -Force:$Force
$targetEdition = $plan.Edition
if ($plan.Verdict -eq 'refused') {
    Write-Host ('edition: ' + $installedEdition)
    Fail ('The ' + $installedEdition + ' edition is installed here, and this run asked for the ' + $targetEdition + ' edition.')
    Step 'Moving between editions is a reinstall, never an update, so nothing was downloaded'
    Step 'and nothing was changed.'
    Step ('To replace it, run this again with -Edition ' + $Edition + ' -Force.')
    exit $ExitOtherEdition
}
# A change says what it keeps and what it changes before anything is fetched. The installer says
# it again as it replaces the program files, and is told the change was asked for.
if ($plan.Verdict -eq 'change') { Write-Host (Get-EditionStatement -From $installedEdition -To $targetEdition) }
Write-Host ('edition: ' + $targetEdition)

# What gets installed. It is the plugin's own version for every ordinary run, and only
# -Update, -Version and -Pick ever move it.
$target = $pluginVersion
if ($Pick) { $target = $picked }
if ($Version) {
    try { $target = Get-PrereleaseVersion $Version }
    catch {
        Fail $_.Exception.Message
        Step 'Nothing was downloaded, and nothing was changed.'
        exit 1
    }
    # An update of an installation that asked, never a first install: a pre-release is installed
    # only over a version it is newer than, which there has to be one of to compare.
    $order = $null
    if ($installed) {
        try { $order = Compare-ProductVersion -Left $target -Right $installed } catch { $order = $null }
    }
    if ($null -eq $order) {
        Fail ('There is no installation at ' + $installHome + ' whose version this copy can read, so v' + $target +
              ' would not be an update of one.')
        Step 'Nothing was downloaded, and nothing was changed.'
        exit 1
    }
    if ($order -le 0) {
        Fail ('v' + $installed + ' is installed at ' + $installHome + ', and the pre-release v' + $target +
              ' is not newer than it.')
        Step 'Nothing was downloaded, and nothing was replaced with an older or the same version.'
        exit 1
    }
    if (-not (Test-ReleaseRepositoryConfigured -Release $release)) {
        Fail 'No Antigravity Auto Resume release repository is configured yet; remote release installs are disabled.'
        Write-Host 'update: unavailable'
        Step 'Nothing was downloaded, and nothing was changed.'
        exit $ExitUnavailable
    }
    # The check's two questions again, now that a person said yes: a release may have been published
    # while the question was open, and what is installed is only what the check would still offer - a
    # pre-release the list names as published, newer than the newest release. A release newer than it
    # is answered as the check answers it, and a question that could not be asked as "unavailable".
    Step 'Asking github.com which release is newest. Nothing is uploaded, and no page is read.'
    $newest = $null
    try { $newest = Get-NewestPublishedVersion -Release $release }
    catch {
        Fail $_.Exception.Message
        Write-Host 'update: unavailable'
        Step ('Nothing was downloaded, and nothing was changed: whether a release newer than v' + $target +
              ' has been published could not be told.')
        exit $ExitUnavailable
    }
    if ((Compare-ProductVersion -Left $target -Right $newest) -le 0) {
        Fail ('v' + $newest + ' has been published, and the pre-release v' + $target + ' is not newer than it.')
        Write-Host ('update: available ' + $installed + ' ' + $newest)
        Step 'Nothing was downloaded, and nothing was changed. Check for updates again to install the release.'
        exit $ExitAvailable
    }
    Step 'Asking api.github.com for this repository''s list of releases, for the pre-release.'
    $listed = $null
    try { $listed = Get-PublishedPrereleases -Release $release -TimeoutSec $ReleasesVersionTimeout -Edition $targetEdition }
    catch {
        Fail ('The list of releases could not be read (' + $_.Exception.Message + ').')
        Write-Host 'update: unavailable'
        Step ('Nothing was downloaded, and nothing was changed: whether v' + $target +
              ' is a published pre-release could not be told.')
        exit $ExitUnavailable
    }
    if ($listed -cnotcontains $target) {
        Fail ('v' + $target + ' is not a published pre-release among this repository''s newest releases.')
        Step 'Nothing was downloaded, and nothing was changed.'
        exit 1
    }
    Ok ('v' + $target + ' is a pre-release, tested less than a release, and newer than the newest release, v' +
        $newest + '. This machine has v' + $installed + '.')
    Write-Host ('update: available ' + $installed + ' ' + $target)
}
if ($CheckOnly -or $Update) {
    if (-not (Test-ReleaseRepositoryConfigured -Release $release)) {
        Fail 'No Antigravity Auto Resume release repository is configured yet; update checks are disabled.'
        Write-Host 'update: unavailable'
        Step 'Nothing was changed. This says nothing about whether an update exists.'
        exit $ExitUnavailable
    }
    # "Up to date" is a question about the version that would run, which is the installed
    # one wherever there is one. A plugin tree sitting at a version the machine has not
    # installed yet is an install that has not happened, not an answer to this.
    $current = $pluginVersion
    if ($installed) { $current = $installed }
    Step 'Asking github.com which release is newest. Nothing is uploaded, and no page is read.'
    $newest = $null
    try { $newest = Get-NewestPublishedVersion -Release $release }
    catch {
        Fail $_.Exception.Message
        Write-Host 'update: unavailable'
        Step 'Nothing was changed. This says nothing about whether an update exists.'
        exit $ExitUnavailable
    }
    # The installed version is compared only once it has been read. One this copy cannot read -
    # a later build with a word after its version that did not exist when this copy was
    # published - is neither older nor newer as far as this copy can tell, so there is no
    # answer to give but "unavailable", and nothing is installed over it.
    $order = $null
    try { $order = Compare-ProductVersion -Left $newest -Right $current }
    catch {
        Fail ('The installation at ' + $installHome + ' says it is version ' + (Format-UnreadVersion $current) +
              ', which this copy of the plugin cannot read, so it cannot tell whether v' + $newest + ' is newer.')
        Write-Host 'update: unavailable'
        Step 'Nothing was changed. This says nothing about whether an update exists.'
        exit $ExitUnavailable
    }
    # The second of the two moments the Antigravity Desktop compatibility data is refreshed: a person
    # asked, and github.com answered. Its own line, never a different update answer - and
    # never a late one: it gets only what is left of the time the window waits for this.
    $compatibilityTimeout = Get-CompatibilityTimeout -Elapsed $ScriptClock.Elapsed.TotalSeconds
    Write-Host ('compatibility: ' + (Update-CompatibilityData -Home_ $installHome -TimeoutSec $compatibilityTimeout))
    # The check's own second question, asked by -CheckOnly alone: is there a pre-release newer than
    # both? Its own line, `prerelease: v<version>`, and only when there is one. It never changes the
    # answer below, and a list that could not be read offers nothing rather than claiming anything.
    if ($CheckOnly) {
        $listTimeout = Get-ReleasesListTimeout -Elapsed $ScriptClock.Elapsed.TotalSeconds
        $prerelease = $null
        if ($listTimeout -le 0) {
            Step 'Too little of the update check''s time is left to look for a pre-release; none is offered.'
            Write-ReleasesUnread
        } else {
            Step 'Asking api.github.com for this repository''s list of releases, for a newer pre-release.'
            try {
                $prerelease = Get-NewerPrerelease -Release $release -Installed $current -Stable $newest -TimeoutSec $listTimeout `
                                                  -Edition $targetEdition
            } catch {
                Step 'The list of releases could not be read, so no pre-release is offered. The answer below does not depend on it.'
                Write-ReleasesUnread
            }
        }
        if ($prerelease) {
            Ok ('v' + $prerelease + ' is a pre-release, newer than this machine''s v' + $current +
                ' and the newest release, v' + $newest + ', and tested less than a release.')
            Write-Host ('prerelease: v' + $prerelease)
        }
    }
    if ($order -lt 0) {
        Ok ('This is v' + $current + ', which is ahead of the newest published release, v' + $newest + '.')
        Write-Host ('update: newer-local ' + $current + ' ' + $newest)
        Step 'Nothing was changed. An update would be a downgrade.'
        exit $ExitLocalNewer
    }
    if ($order -eq 0) {
        Ok ('v' + $current + ' is the newest published release.')
        Write-Host ('update: current ' + $current)
        exit $ExitCurrent
    }
    Ok ('v' + $newest + ' has been published. This machine has v' + $current + '.')
    Write-Host ('update: available ' + $current + ' ' + $newest)
    if ($CheckOnly) {
        Step 'Nothing was installed. Run this again with -Update to install it.'
        exit $ExitAvailable
    }
    $target = $newest
}

# Whether what is installed is older than, the same as, or newer than what would be
# installed. Null where there is no installation, or one whose manifest cannot be read.
#
# A manifest that reads and declares a version this copy cannot read is not "no installation".
# A copy of this script knows the version words of the day it was published and no later one:
# the published v0.6.10 and v0.6.11-alpha bootstraps knew -alpha and not -beta, took an installed
# 0.6.11-beta for nothing installed, and installed their own older release over it. Those copies
# cannot be changed; this one refuses instead, until -Force says to replace what it cannot read.
# Every copy published before the numbered pre-releases (-beta.2) cannot read those either.
#
# The "newer" case is the one -Update creates and nothing else did: an update leaves the
# machine ahead of the plugin tree it was started from, because a bootstrap in an older source tree
# still declares that tree's version. Without this, the next ordinary run of this script
# would see a version it does not have and install it - over a newer one, silently. An
# installation is only ever replaced by an older one on purpose, which is what -Force is.
#
# Only an installation of the edition this run installs can be "already installed". The other
# edition at the same version is a different installation, and replacing it is what this run
# was asked to do - so it is never checked over in its place.
$standing = $null
$unread = $false
if ($installed -and $plan.Verdict -eq 'same') {
    try { $standing = Compare-ProductVersion -Left $installed -Right $target }
    catch { $standing = $null; $unread = $true }
}

if ($unread -and -not $Force) {
    Fail ('The installation at ' + $installHome + ' says it is version ' + (Format-UnreadVersion $installed) +
          ', which this copy of the plugin cannot read.')
    Step ('It may be newer than the v' + $target + ' this copy carries, so nothing was downloaded')
    Step 'and nothing was replaced.'
    Step ('Add -Force to install v' + $target + ' over it.')
    exit 1
}

if ($pending -and $standing -eq 0) { $standing = $null }
if ($null -ne $standing -and $standing -ge 0 -and -not $Force) {
    $missing = Get-IncompleteWatcherFile -Home_ $installHome -Standing $standing
    if ($missing) {
        Fail ('The watcher file ' + $missing + ' is missing or invalid.')
        Step 'Check your security software history before repairing the installation.'
        Step ('Then add -Force to install the files of v' + $target + ' again.')
        exit 1
    }
    if ($standing -eq 0) {
        Ok ('v' + $target + ' is already installed at ' + $installHome)
    } else {
        Ok ('v' + $installed + ' is installed at ' + $installHome + ', which is newer than the v' +
            $target + ' this copy of the plugin carries.')
        Step 'Nothing was downloaded, and nothing was replaced with an older version.'
        Step 'Add -Force to install this version over it.'
    }
    # Still converge. Re-running setup is the repair path: it re-registers the sign-in
    # entry and the notification handler against the installed runtime and starts the
    # watcher if it is not running. All of that is cheap, and any of it can be missing
    # on a machine where the last install was interrupted.
    Step 'Checking it over'
    Write-Host ''
    # This branch writes to the installation without going through install.ps1, so it
    # has to take install.ps1's lock itself. It used to take none at all, which meant a
    # repair and a running installer could rewrite the same registrations at once - the
    # one case the lock exists for. Windows releases it when this process ends, moments
    # from now; an abandoned lock means the previous holder died, so it is taken rather
    # than treated as contention.
    $lock = New-Object System.Threading.Mutex($false, 'Local\AntigravityAutoResume.Install')
    $held = $false
    try { $held = $lock.WaitOne(0) }
    catch [System.Threading.AbandonedMutexException] { $held = $true }
    if (-not $held) {
        Fail 'Another Antigravity Auto Resume installation is already running.'
        Step 'Wait for it to finish, then try again.'
        exit 1
    }
    if (Get-PendingInstall $installHome) {
        Fail 'An installation did not finish. Run the installer again to finish it.'
        exit 1
    }
    # What a pick that a restart ended left changed is put back first.
    Resume-InterruptedPick -Home_ $installHome -NoStartup:$NoStartup
    $python = Join-Path $installHome 'runtime\python.exe'
    $setup = Join-Path $installHome 'app\scripts\plugin_setup.py'
    # `--keep-state`, always: this branch is reached only when the installation is already
    # at this version or past it, so it is a repair and never a first install. Plain
    # `setup` runs the engine's `enable` and re-registers the sign-in entry, which would
    # switch recovery back on for someone who paused it and put back a sign-in entry they
    # removed - a decision, taken while claiming to check the installation over.
    $arguments = @('-X', 'disable-remote-debug', $setup, 'setup', '--keep-state', '--repair-antigravity-plugin')
    if ($NoStartup) { $arguments += '--no-startup' }
    # This branch looks at the watcher again below (watcher-running) and says the last word, so a watcher setup could
    # not confirm within its wait is "not confirmed yet" in setup's own line (v0.6.17). Said as a variable for this
    # one call, never an argument: the setup that runs is the INSTALLED one, which may be older than this script and
    # rejects an argument it does not know - so it would not run at all - while it ignores a variable it does not read.
    $lookAgain = @{ ANTIGRAVITY_AUTO_RESUME_SETUP_WILL_LOOK_AGAIN = '1' }
    # Inside another app's private view, the setup runs outside it instead, with this lock still held here, and its
    # code is this run's (the outside gate above).
    $outsideCode = Resolve-OutsideRun -Script $python -Arguments $arguments -Environment $lookAgain
    if ($null -ne $outsideCode) { $code = $outsideCode }
    else {
        $env:ANTIGRAVITY_AUTO_RESUME_SETUP_WILL_LOOK_AGAIN = '1'
        try { & $python @arguments } finally { $env:ANTIGRAVITY_AUTO_RESUME_SETUP_WILL_LOOK_AGAIN = $null }
        $code = $LASTEXITCODE
        if ($null -eq $code) { $code = 0 }
    }
    # 2 is a setup that did everything but could not confirm the watcher within its wait. A watcher that took its
    # mutex since - on a busy PC it can take longer than that wait (v0.6.17 live acceptance) - is running, and this
    # run's code says so: the watcher is looked at once more, here (a look writes nothing, so it need not go outside).
    if ($code -eq 2) {
        # In English, for this English log. An installed setup that predates watcher-running fails with 2: still unconfirmed.
        $env:ANTIGRAVITY_AUTO_RESUME_SETUP_ENGLISH = '1'
        try { & $python -X disable-remote-debug $setup 'watcher-running' } finally { $env:ANTIGRAVITY_AUTO_RESUME_SETUP_ENGLISH = $null }
        if ($LASTEXITCODE -eq 0) { $code = 0 }
    }
    exit $code
}

# No lock is taken around the download. Fetching and verifying touch nothing shared -
# the working directory is unique to this run - and the step that does, the install
# itself, takes the lock inside install.ps1. A second bootstrap is therefore refused at
# the moment it would actually collide rather than at the moment it starts. The repair
# branch above is the exception: it skips install.ps1, so it takes the lock itself.
$started = $false
$work = Join-Path ([IO.Path]::GetTempPath()) ('antigravity-auto-resume-' + [Guid]::NewGuid().ToString('N'))
try {
    [Net.ServicePointManager]::SecurityProtocol =
        [Net.SecurityProtocolType]::Tls12 -bor [Net.SecurityProtocolType]::Tls13
} catch {
    # Tls13 is not a member on older builds. Tls12 alone is still acceptable.
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
}

if (-not $ArchivePath -and -not (Test-ReleaseRepositoryConfigured -Release $release)) {
    Fail 'No Antigravity Auto Resume release repository is configured yet; supply -ArchivePath for local offline install.'
    exit $ExitUnavailable
}
try {
    New-Item -ItemType Directory -Force -Path $work | Out-Null
    # The edition's own template, so an advanced installation updates to the advanced archive
    # and a standard one to the name every published bootstrap has always built.
    $name = (Get-EditionRelease -Release $release -Edition $targetEdition).archive.Replace('{version}', $target)
    $zip = Join-Path $work $name

    if ($ArchivePath) {
        if (-not (Test-Path -LiteralPath $ArchivePath)) { Fail ('No such file: ' + $ArchivePath); exit 1 }
        Step ('Using the archive you provided: ' + $ArchivePath)
        Copy-Item -LiteralPath $ArchivePath -Destination $zip -Force
    } else {
        $base = $release.download.Replace('{version}', $target)
        Step ('Downloading v' + $target + ' from github.com over HTTPS.')
        Step ('Nothing is uploaded, and nothing runs until the download is verified.')
        Get-Remote -Uri ($base + $name) -OutFile $zip -What 'The archive' -Count:$progressLines
    }

    $actual = Get-Sha256 -Path $zip
    $pinned = Get-PinnedDigest -Release (Get-EditionRelease -Release $release -Edition $targetEdition) -Version $target
    if ($pinned) {
        if ($actual -ne $pinned) { throw 'The download does not match the digest pinned in this plugin.' }
        Ok 'SHA-256 matches the digest pinned in this plugin'
    } elseif ($ArchivePath) {
        # Nothing to check a local file against. Say so; the layout and version checks
        # below still run, and they are the reason this is not simply unchecked.
        # Deliberately not an [ok]: nothing was compared. Printing a hash-shaped string
        # beside a tick is how an unverified file comes to look like a verified one.
        Step ('SHA-256 ' + $actual.Substring(0, 16) + '... - NOT checked against anything.')
        Step ('This version has no pinned digest, and a local file has no published')
        Step ('checksum to fetch. Only the contents checks below apply.')
    } else {
        $sidecar = $zip + '.sha256'
        Get-Remote -Uri ($base + $name + '.sha256') -OutFile $sidecar -What 'The checksum'
        $recorded = ((Get-Content -LiteralPath $sidecar -Raw) -split '\s+')[0].Trim().ToLower()
        if ($recorded -notmatch '^[0-9a-f]{64}$') { throw 'The published checksum file is not a SHA-256.' }
        if ($actual -ne $recorded) { throw 'The download does not match its published checksum.' }
        Ok 'SHA-256 matches the checksum published beside it (no pinned digest for this version)'
    }

    # An archive that names its own setup program (Read-SetupHandover) is held to Test-Archive as well where it carries
    # today's installer; one with no such word is held to it as it always was.
    $handover = Read-SetupHandover -Zip $zip -Version $target -Edition $targetEdition
    if ($null -eq $handover -or $handover.Python) {
        Test-Archive -Zip $zip -Version $target -Edition $targetEdition
        Ok ('Archive contents verified as Antigravity Auto Resume v' + $target)
    }
    if ($handover) { Ok ('The archive asks to be installed by its own setup program, ' + $handover.Setup) }

    $unpacked = Join-Path $work 'unpacked'
    [IO.Compression.ZipFile]::ExtractToDirectory((Resolve-Path -LiteralPath $zip), $unpacked)

    # What is new, from the archive just verified, and the person's word before anything is installed. The folder is
    # this run's own and goes with it; the caller reads the changelog there while this waits.
    if ($AskFirst -and -not $Pick) {
        Write-Host ('notes: ' + (Join-Path $unpacked 'payload\app\docs'))
        Write-Host ('ask: install v' + $target)
        $answer = [Console]::In.ReadLine()
        if ($answer -cne 'install') {
            Write-Host ('update: later ' + $installed + ' ' + $target)
            Step 'Nothing was installed.'
            exit $ExitLater
        }
    }

    # The handover: the setup program in the archive just verified, started in this run's place with install.ps1's own
    # switches, as a setup program passes them on - and waited for, since it runs from this run's folder, removed at the
    # end. It is a Windows program, started through the shell, so it opens no console and holds none of this run's
    # handles. A pick needs no lock or state conversion here: a release that hands over is on this version's schema.
    if ($handover) {
        $meanwhile = $null
        if ($Pick -or -not $Force) {
            $meanwhile = Get-ReplacedMeanwhile -Home_ $installHome -Was $foundVersion -WasEdition $foundEdition `
                                               -Target $target -Edition $targetEdition -Any:([bool]$Pick)
        }
        if ($meanwhile) {
            Write-ReplacedMeanwhile -Now $meanwhile -Target $target
            if ($Pick) { Write-Host 'pick: refused changed'; exit $ExitPickRefused }
            exit 1
        }
        $setupProgram = Resolve-SetupProgram -Unpacked $unpacked -Setup $handover.Setup
        $mode = 'install'
        if ($Pick) { $mode = 'another' } elseif ($Update -or $Version) { $mode = 'update' }
        $handed = @('-Handover', $mode, '-Edition', $targetEdition)
        if ($NoStartup) { $handed += '-SkipStartup' }
        if ($Force -and $handover.Python) { $handed += '-Force' }
        if ($plan.Verdict -eq 'change') { $handed += '-AllowEditionChange' }
        Step ('Handing over to the setup program of v' + $target + '. Its own window installs it.')
        $env:ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME = $installHome
        # Never elevated: RunAsInvoker, for this start alone, is the shell's word for "the caller's own rights" - no UAC
        # prompt for a manifest that asks for an administrator or for a name that looks like an installer, which would
        # otherwise run elevated from this user's TEMP folder. A program that does need more fails by itself.
        $compatLayer = $env:__COMPAT_LAYER
        $env:__COMPAT_LAYER = 'RunAsInvoker'
        try { $setupRun = Start-Process -FilePath $setupProgram -ArgumentList $handed -WorkingDirectory (Split-Path -Parent $setupProgram) -PassThru }
        finally { $env:__COMPAT_LAYER = $compatLayer }
        $started = $true
        $null = $setupRun.Handle
        $setupRun.WaitForExit()
        $ended = $setupRun.ExitCode
        if ($ended -eq 0) { Ok ('Handed over to the setup program of v' + $target + ', which ended with code 0.') }
        else { Step ('Handed over to the setup program of v' + $target + ', which did not finish: it ended with code ' + $ended + '.') }
        $from = $pluginVersion
        if ($installed) { $from = $installed }
        if ($Pick) { Write-Host ('pick: handover ' + $target + ' ' + $targetEdition + ' ' + $ended) }
        elseif ($Update -or $Version) { Write-Host ('update: handover ' + $from + ' ' + $target + ' ' + $ended) }
        exit $ExitHandedOver
    }

    if ($Pick) {
        # The install lock, from before the state is converted until this process ends: the
        # installer below runs on this thread and takes it again, which a Mutex allows its owner. A
        # repair or another install cannot come between the conversion and the installer.
        $pickLock = New-Object System.Threading.Mutex($false, 'Local\AntigravityAutoResume.Install')
        $pickHeld = $false
        try { $pickHeld = $pickLock.WaitOne(0) }
        catch [System.Threading.AbandonedMutexException] { $pickHeld = $true }
        if (-not $pickHeld) {
            Fail 'Another Antigravity Auto Resume installation is already running.'
            Write-Host 'pick: refused busy'
            Step 'Nothing was installed, and nothing was changed.'
            exit $ExitPickRefused
        }
        $meanwhile = Get-ReplacedMeanwhile -Home_ $installHome -Was $foundVersion -WasEdition $foundEdition `
                                           -Target $target -Edition $targetEdition -Any
        if ($meanwhile) {
            Write-ReplacedMeanwhile -Now $meanwhile -Target $target
            Write-Host 'pick: refused changed'
            exit $ExitPickRefused
        }
        # A pick a restart ended is put right first: its copy of the state is of the state as it was, and this one's would not be.
        Resume-InterruptedPick -Home_ $installHome -NoStartup:$NoStartup
        # What a failed installer below finds put back (Restore-AfterFailedPick): when this began, whether a watcher
        # ran, and the uninstaller kept for the entry in Add or remove programs, saved before remove-entry takes it.
        $pickSince = Get-Date
        $pickWatcherStopped = Test-CurrentWatcherStopped -Home_ $installHome
        $pickKeptCopy = Join-Path $work 'kept-uninstaller.ps1'
        $pickKept = Join-Path (Join-Path $installHome 'uninstall') 'install.ps1'
        # Read through .NET, not Get-Item: a plain file, never a link.
        $pickKeptItem = New-Object IO.FileInfo $pickKept
        if ($pickKeptItem.Exists -and -not ($pickKeptItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            try { [IO.File]::Copy($pickKept, $pickKeptCopy, $true) } catch { }
        }
        # And written down where a restart leaves it (Resume-InterruptedPick), until the installer below has ended.
        Save-PickRecord -Home_ $installHome -Installed ([string]$installed) -WasStopped ($pickWatcherStopped -eq $true) `
                        -Before (Get-StateBackupKeys -Home_ $installHome) -KeptCopy $pickKeptCopy
        $converted = 'nothing'
        $pickBackup = ''
        if ($pickConvert) {
            Step 'Converting the state for the older version, after asking the watcher to stop. A copy of it'
            Step 'as it is now is kept beside it.'
            # Which copy is this run's, by what the folder held before (Find-NewStateBackup), not by the clock.
            $pickBackupsBefore = Get-StateBackupKeys -Home_ $installHome
            $converted = Convert-StateForOlder -Home_ $installHome -To $pickSchema
            $pickBackup = Find-NewStateBackup -Home_ $installHome -Before $pickBackupsBefore
            if ($converted -ceq 'watcher-running') {
                Fail 'The watcher did not stop within a minute; it was asked to, and was not stopped any other way.'
                Write-Host 'pick: refused watcher-running'
                Step 'Nothing was installed, and the state was not converted.'
                Remove-PickRecord -Home_ $installHome
                exit $ExitPickRefused
            }
            if ($converted -cnotlike 'converted *' -and $converted -cne 'nothing') {
                Fail 'The state could not be converted for that version, so it is as it was.'
                Start-CurrentWatcher -Home_ $installHome -NoStartup:$NoStartup
                Write-Host 'pick: refused state'
                Step 'Nothing was installed, and the watcher was started again.'
                Remove-PickRecord -Home_ $installHome
                exit $ExitPickRefused
            }
            if ($converted -clike 'converted *') { Write-Host ('pick: state ' + $converted) }
        }
    } else {
        # -Force was given for what is there, whatever it is; every other run was judged against what it found first.
        if ((Test-Path variable:foundVersion) -and -not $Force) {
            $meanwhile = Get-ReplacedMeanwhile -Home_ $installHome -Was $foundVersion -WasEdition $foundEdition `
                                               -Target $target -Edition $targetEdition
            if ($meanwhile) {
                Write-ReplacedMeanwhile -Now $meanwhile -Target $target
                exit 1
            }
        }
    }

    if ($Pick) {
        $entry = Remove-EntryBeforeOlder -Home_ $installHome -Installed ([string]$installed) -Target $target
        if ($entry -ceq 'removed') { Step 'The entry in Add or remove programs and its uninstaller were removed; that version has neither.' }
        elseif ($entry -ceq 'failed') { Fail 'The entry in Add or remove programs could not be removed first; it may name a version that is no longer installed.' }
    }

    Step 'Installing'
    Write-Host ''
    $installer = Join-Path $unpacked 'install\install.ps1'
    # Splat named switches so PowerShell binds them as switches and preserves the person's choices.
    $arguments = @{}
    if ($NoStartup) { $arguments['SkipStartup'] = $true }
    if ($Force) { $arguments['Force'] = $true }
    # Only a change this run was asked for, with -Edition and -Force. The installer refuses an
    # edition change nobody told it about.
    if ($plan.Verdict -eq 'change') { $arguments['AllowEditionChange'] = $true }
    # From here on "nothing was installed" would be a lie: the installer moves the old
    # payload aside before it copies, so a failure inside it leaves a machine that has
    # been touched. It reports and rolls back its own work; this script must not claim
    # otherwise on its way out.
    $started = $true
    if ($Pick) { $pickHeld = Release-PickLockForRunOutside -Lock $pickLock -Held $pickHeld }
    # A throw out of the installer, such as an unreadable journal, is a failed installer like a
    # non-zero code, so a pick below puts back what it changed in either case (v0.6.23 audit, N2); it used to cross
    # this line into the catch at the end, which only reports, and left the watcher off and the state converted.
    try {
        if ($progressLines) { $env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES = '1' }
        & $installer @arguments
        $code = $LASTEXITCODE
        if ($null -eq $code) { $code = 0 }
    } catch {
        Write-Host ''
        Fail $_.Exception.Message
        Step 'The installer had already started; read its messages above.'
        $code = 1
    }
    if ($Pick -and $code -eq 0) { Write-Host ('pick: installed ' + $target + ' ' + $targetEdition) }
    # A failed pick leaves the version that was installed as it was: its state, its entry in Add or remove programs
    # and its watcher (v0.6.18 installer audit, R4). The exit code stays the installer's.
    $restored = $null
    if ($Pick -and $code -ne 0) {
        Write-Host ''
        $restored = Restore-AfterFailedPick -Home_ $installHome -Installed ([string]$installed) -Converted $converted `
                                        -Since $pickSince -KeptCopy $pickKeptCopy -NoStartup:$NoStartup `
                                        -WasStopped:($pickWatcherStopped -eq $true) -Backup $pickBackup
    }
    # The installer ended, and a failed one's changes are put back: nothing is left for a later run to put right.
    if ($Pick -and (Test-Path variable:PickRecordName)) { Remove-PickRecord -Home_ $installHome }
    # The watcher a conversion stopped runs again, on whichever version is installed now - except where none ran when the
    # pick began, and where the put-back above started it already. `$converted` and `$pickWatcherStopped` are set on the
    # pick route alone, so each is read only where it exists (StrictMode 2.0).
    $startAgain = (Test-Path variable:converted) -and $converted -clike 'converted *' -and
                  (Test-Path variable:pickWatcherStopped) -and $pickWatcherStopped -eq $false
    if ($startAgain -and -not ($restored -ceq 'restored')) {
        # A start that throws is a watcher not started, never the install's failure: the exit code stays the installer's.
        try { $after = Start-WatcherAfterOlder -Home_ $installHome -NoStartup:$NoStartup }
        catch {
            Warn ('The watcher could not be started: ' + $_.Exception.Message)
            $after = 'not-started'
        }
        if ($after -ceq 'started') { Ok 'The watcher that was stopped for the older version was started again' }
        elseif ($after -ceq 'not-started') {
            Warn 'The watcher that was stopped for the older version is not running, so nothing is being recovered now.'
            Write-Host '       Open Start Menu > Antigravity Auto Resume and use Start watcher, or sign out and back in.'
        }
    }
    exit $code
} catch {
    Write-Host ''
    Fail $_.Exception.Message
    if ($started) { Step 'The installer had already started; read its messages above.' }
    else { Step 'Nothing was installed.' }
    exit 1
} finally {
    # The download is deleted whether it was used or not: a rejected archive should not
    # be left on disk where someone could run it by hand.
    Remove-Item -Recurse -Force -LiteralPath $work -ErrorAction SilentlyContinue
}
