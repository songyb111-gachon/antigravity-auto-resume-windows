"""Build-time setup contract for products outside the Codex marketplace.

setup_part names a JSON file relative to car-bin (or an absolute path). Its
payload lists files under app/ relative to the profile's directory. A live
delivery plugin supplies adapter, a PowerShell file in the same source tree
defining Invoke-ProductAdapter($Action). It runs in the verified installation
context ($OwnedHome, $AppDir). It must return exactly $true on success
and throw on refusal or an unread result.
check verifies relay quiescence and ownership before replacement or removal.
publish saves the old registration before changing it. restore must tolerate
partial publication and no change. remove only removes this home's registration.
No call may send a continuation. Standalone MCP has plugin_order = "none".
"""
import json
from pathlib import Path
import re

BIN = Path(__file__).resolve().parents[2] / "rust/crates/car-bin"


def profile(n):
    if n["setup_part"] == "marketplace":
        if n["id"] != "codex" or n["plugin_order"] != "after":
            raise ValueError("only the Codex adapter uses the marketplace")
        return None
    file = (BIN / n["setup_part"]).resolve(strict=True)
    part = json.loads(file.read_bytes())
    if part["product"] != n["slug"] or n["id"] == "codex":
        raise ValueError("wrong product setup profile")
    if n["plugin_order"] not in ("before", "after", "none"):
        raise ValueError("unsupported publication order")
    if n["plugin_order"] == "none" and (part.get("adapter") or part["payload"]):
        raise ValueError("standalone MCP has no plugin payload")
    if not isinstance(part.get("dry_only", False), bool):
        raise ValueError("invalid dry_only")
    seen = set()
    for name in part["payload"]:
        if not all(re.fullmatch(r"[A-Za-z0-9_-][A-Za-z0-9_.-]*(?<!\.)", s) for s in name.split("/")):
            raise ValueError("invalid plugin payload path")
        if name.casefold() in seen:
            raise ValueError("duplicate plugin payload path")
        seen.add(name.casefold())
    return file.parent, part


def source(directory, name):
    path = (directory / name).resolve(strict=True)
    if not path.is_relative_to(directory) or not path.is_file():
        raise ValueError("setup input outside its profile")
    return path.read_bytes()


def payload(n, dry):
    spec = profile(n)
    if not spec:
        return
    directory, part = spec
    fixture = part.get("dry_only", False)
    if fixture and not dry:
        raise ValueError("a dry-only port has no installable payload")
    for name in part["payload"]:
        if fixture:
            body = b'{"dry_run":true}\n' if name.endswith(".json") else b"# Inert archive test fixture.\n"
        else:
            body = source(directory, name)
        if not body:
            raise ValueError("empty plugin input")
        yield "payload/app/" + name, body


def once(text, before, after):
    if text.count(before) != 1:
        raise ValueError("changed setup anchor: " + before)
    return text.replace(before, after)


def between(text, start, end, value):
    a = text.index(start)
    b = text.index(end, a + len(start))
    return text[:a] + value + text[b:]


def publication_hooks(directory, part):
    if part.get("dry_only"):
        adapter = "function Invoke-ProductAdapter($Action) { throw 'Dry archive only' }"
    else:
        adapter = source(directory, part["adapter"]).decode("utf-8-sig").replace("\r\n", "\n")
        if not re.search(r"(?im)^function Invoke-ProductAdapter\b", adapter):
            raise ValueError("missing setup adapter")
    # Older adapters made this id inside publish. The journal must own it before
    # the adapter can make its first change, even if publish never returns.
    old = "$script:PluginPublication = [Guid]::NewGuid().ToString('N')"
    if old in adapter:
        adapter = once(adapter, old, "if (-not $script:PluginPublication) { throw 'Missing publication id' }")
    return adapter + "\n" + Path(__file__).with_name("publication.ps1").read_text(encoding="utf8")


def publication(text, directory, part, order):
    hooks = publication_hooks(directory, part)
    text = once(text, "function Undo-Migration {", hooks + "\nfunction Undo-Migration {")
    for at in ("    $blockers = Get-UninstallBlocker", "    $upgrade = Test-Path -LiteralPath $AppDir"):
        text = once(text, at, "    Invoke-ProductAction 'check'\n" + at)
    at = "    Step 'Removing program files'"
    text = once(text, at, "    Invoke-ProductAction 'remove'\n" + at)
    if order == "before":
        at = "    Step 'Setting up the watcher'"
        text = once(text, at, "    Start-ProductPublication\n" + at)
    at = "    foreach ($new in $asideNew) { $null = Remove-OwnedItem $new.from }"
    text = once(text, at, "    Undo-ProductPublication\n" + at)
    # Even a first installation can be interrupted after publication. Its
    # journal has no moves, unlike a normal copy journal.
    at = "    if (-not $record -or -not $record.PSObject.Properties.Match('moved').Count -or"
    text = once(text, at, """    if ($record -and $record.PSObject.Properties.Match('publication').Count) {
        Read-ProductPublication $record
        if ($record.publicationOnly -eq $true -and @($record.moved).Count -eq 0) { return ,$claimed }
    }
""" + at)
    at = "    if ($retryCopy) {\n        if ($previousWatcherStillRunning)"
    text = once(text, at, """    if ($script:ProductPublicationPending) {
        if ($previousWatcherStillRunning -or -not (Wait-WatcherEnded)) { throw 'Watcher still running.' }
        if ($script:PublicationOnly) { $retryCopy = $false }
        elseif (-not $retryCopy) { throw 'Cannot confirm the interrupted migration.' }
    }
""" + at)
    at = "            # A Python migration has its own state conversion protocol."
    text = once(text, at, """            if ($script:ProductPublicationPending -and $target -eq $AppDir) {
                if ((Convert-StateForPutBack (Get-AppVersion -Root $aside[0])) -ne 'kept') {
                    throw 'Cannot confirm the previous reader.'
                }
            }
""" + at)
    text = once(text, "if ($target -eq $AppDir -and (Test-Path -LiteralPath (Join-Path $aside[0]",
                "if (-not $script:ProductPublicationPending -and $target -eq $AppDir -and (Test-Path -LiteralPath (Join-Path $aside[0]")
    at = "    $pairs = @(@{ src = 'app'; dst = $AppDir }"
    text = once(text, at, "    Undo-ProductPublication\n" + at)
    at = "    if ($canRestore) { Complete-Migration -Moved $moved }"
    publish = "\n    Start-ProductPublication" if order == "after" else ""
    text = once(text, at, at + publish + "\n    Complete-ProductPublication")
    at = "    $script:PendingMigration = $null\n    if (Test-Path -LiteralPath $Journal)"
    text = once(text, at, "    Complete-ProductPublication\n" + at)
    at = "    try { Start-StoppedWatcher"
    guard = " -and -not $canRestore" if order == "before" else ""
    return once(text, at, "    if ($script:PublishingHere -and $script:ProductPublicationPending" + guard + """) {
        if (Test-Path -LiteralPath $Core -PathType Leaf) { $null = Invoke-Setup @('stop') }
        if (-not (Wait-WatcherEnded)) { throw 'Watcher still running. Plugin left in place.' }
        Undo-ProductPublication
    }
    if ($script:ProductPublicationPending) { $script:WatcherStoppedForUpdate = $false }
""" + at)


def product_install(text, n, policy):
    if type(policy.get("keep_chosen_python", False)) is not bool:
        raise ValueError("invalid keep_chosen_python")
    if policy.get("keep_chosen_python"):
        text = once(text, "if (-not $firstHere -and (Test-Path -LiteralPath $ChosenRuntimes))",
                    "if ($editionChange -and $edition -eq 'standard' -and (Test-Path -LiteralPath $ChosenRuntimes))")
    if "setup_no_app" in n:
        word = n["setup_no_app"]
        if not re.fullmatch(r"[a-z0-9_-]+", word):
            raise ValueError("invalid setup_no_app")
        at = "    Fail 'Setup could not confirm the app and installation folder.'"
        text = once(text, at, f"""    if (@($claim).Count -eq 1 -and @($claim)[0] -ceq '{word}') {{
        Fail 'The desktop app was not found.'
        exit 1
    }}
""" + at)
    # Stay within the journal and sweep grammar, including the retry's -new.
    text = between(text, "    # the journal, because the undo below", "    $plan = @()",
                   "    # the journal so another run can recover after a power cut.\n")
    text = once(text, "    $stamp = Get-Date -Format 'yyyyMMddHHmmss'\n", "")
    at = "function Undo-Migration {"
    text = once(text, at, """function Get-FreeAside {
    param([string]$Base, [string]$Suffix = '')
    $now = Get-Date
    for ($i = 0; $i -lt 1000; $i++) {
        $path = $Base + '.old-' + $now.AddSeconds($i).ToString('yyyyMMddHHmmss') + $Suffix
        if (-not (Test-Path -LiteralPath $path -ErrorAction Stop)) { return $path }
    }
    throw 'No free backup name.'
}

""" + at)
    for old, new in (
        ("$undo.to + '.old-' + $stamp + '-new'", "Get-FreeAside $undo.to '-new'"),
        ("$pair.dst + '.old-' + $stamp", "Get-FreeAside $pair.dst"),
        ("$target + '.old-' + (Get-Date -Format 'yyyyMMddHHmmss')", "Get-FreeAside $target"),
        ("$RunDir + '.old-' + (Get-Date -Format 'yyyyMMddHHmmss') + '-new'", "Get-FreeAside $RunDir '-new'"),
        ("$aside[0] + '-new'", "Get-FreeAside $target '-new'"),
    ):
        text = once(text, old, new)
    return text


def state_reader(text, install):
    # Normalize only the recovery store. The account ledger has its own versions.
    text = between(text, "            if ([IO.Path]::GetFileName($Path) -clike 'state.v6-backup-*')",
                   "        } finally { $stream.Dispose() }", """
            $name = [IO.Path]::GetFileName($Path)
            $backup = $name -like 'state.v*-backup-*'
            if ($name -eq 'state.sqlite' -or $backup) {
                if ($read -ne 72 -or $head[15] -ne 0) { return $null }
                $base = $StateSchemaSince[0][1]
                $version = 16777216L * $head[60] + 65536 * $head[61] + 256 * $head[62] + $head[63]
                if ($version -ne $base -and
                    ($version -ne ($base + 1) -or $head[68] -ne 67 -or $head[69] -ne 65 -or
                     $head[70] -ne $version -or $head[71] -ne $base)) { return $null }
                if ($backup) {
                    $size = 256 * $head[16] + $head[17]
                    if ($size -eq 1) { $size = 65536 }
                    $pages = 16777216L * $head[28] + 65536 * $head[29] + 256 * $head[30] + $head[31]
                    if ($pages * $size -ne $stream.Length) { return $null }
                }
            }
""")
    at = "        return [int](16777216 * [int64]$head[60]"
    text = once(text, at, "        if ($name -eq 'state.sqlite' -or $backup) { return $base }\n" + at)
    # A product pick never converts the state. Never restore a different
    # schema from a conversion record whose writer we cannot identify.
    if install:
        return between(text, "    if ($record.form -eq 6 -and $form -ne 6", "    if (-not $copy) { return }", """
    if ($null -ne $record.form -and ($record.form -ne $StateSchemaSince[0][1] -or $form -ne $record.form)) {
        throw 'the state changed or could not be checked'
    }
""")
    text = once(text, "if ($copies[0].Name -clike 'state.v6-*' -and (Get-StateForm $copies[0].FullName) -ne 6)",
                "if ((Get-StateForm $copies[0].FullName) -ne $StateSchemaSince[0][1])")
    text = once(text, "($FromSix -and $record.form -ne 6)", "($record.form -ne $StateSchemaSince[0][1])")
    text = once(text, "$record.form -eq 6 -and $form -ne 6 -and (-not $backup -or $original -ne 6)",
                "$null -ne $record.form -and ($record.form -ne $StateSchemaSince[0][1] -or $form -ne $record.form)")
    return between(text, "        # The outgoing watcher could have added a home",
                   "    # The install lock on every other route too", """        if ($pickConvert -or ($null -ne $pickForm -and $pickForm -ne $pickSchema)) {
            Fail 'The selected version cannot read the state.'
            exit $ExitPickRefused
        }
    }

""")


def history(text, policy, install):
    # The marked folder extension is readable at the same floor without conversion.
    for key in ("floor", "advanced_since", "keep_state", "watcher_stopped"):
        if not re.fullmatch(r"\d+\.\d+\.\d+", policy[key]):
            raise ValueError("invalid setup version")
    for key in ("schema", "advanced_form"):
        if type(policy[key]) is not int or policy[key] <= 0:
            raise ValueError("invalid state form")
    floor, advanced = policy["floor"], policy["advanced_since"]
    schema, form = policy["schema"], policy["advanced_form"]
    text = state_reader(text, install)
    table = f"""$StateSchemaSince = @(,@('{floor}', {schema}))
$StateReadableFrom = {schema}
$StateMarkSince = '{floor}'
$AdvancedStateSince = @(,@('{advanced}', {form}))
$AdvancedReadableFrom = {form}
$AdvancedMarkSince = '{advanced}'
"""
    text = between(text, "$StateSchemaSince = ", "$AdvancedMarkSince = '0.6.17'", table)
    text = once(text, "$AdvancedMarkSince = '0.6.17'", r"""
function Assert-ProductState {
    param([string]$Root)
    $state = Join-Path $Root 'config\state.sqlite'
    try { $item = Get-Item -LiteralPath $state -Force -ErrorAction Stop }
    catch [System.Management.Automation.ItemNotFoundException] { return }
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        ($item.Length -ne 0 -and (Get-StateForm $state) -ne $StateSchemaSince[0][1])) {
        throw 'Cannot confirm the product state schema.'
    }
}
""")
    if install:
        at = "    if ($upgrade -and -not $editionChange) {"
        text = once(text, at, """    Assert-ProductState -Root $OwnedHome
    if ($upgrade) {
        $null = Get-KeepStateSetup $installedVersion
        $null = Test-KnowsWatcherWasStopped $installedVersion
    }
""" + at)
        text = between(text, "function Test-KnowsWatcherWasStopped {", "function Wait-WatcherEnded {", f"""
$KeepStateSince = '{policy["keep_state"]}'
$StoppedSince = '{policy["watcher_stopped"]}'
function Test-KnowsWatcherWasStopped {{
    param([string]$Version)
    if ((Compare-ProductVersion $Version $StoppedSince) -lt 0) {{ throw 'Cannot preserve watcher state' }}
    return $true
}}
function Get-KeepStateSetup {{
    param([string]$Version)
    if ((Compare-ProductVersion $Version $KeepStateSince) -lt 0) {{ throw 'Cannot preserve setup choices' }}
    return @('setup', '--keep-state')
}}

""")
        return between(text, "function Convert-StateForPutBack {", "function Save-AdvancedSettings {", """
function Convert-StateForPutBack {
    param($Version)
    try {
        $schema = Get-SinceValue -Version ([string]$Version) -Table $StateSchemaSince
        if ($schema -ne $StateSchemaSince[0][1]) { return 'failed' }
        Assert-ProductState -Root $OwnedHome
        return 'kept'
    } catch { return 'failed' }
}

""")
    at = "$StateForm = $null\nif ($Versions -or $Pick)"
    text = once(text, at, "Assert-ProductState -Root $installHome\n" + at)
    for field in ("PickFloor", "EntryFrom", "EditionsSince", "PolicySince", "DeleteAccountsSince"):
        text, count = re.subn(r"(?m)^\$" + field + r" = '[^']+'", "$" + field + f" = '{floor}'", text)
        if count != 1:
            raise ValueError(field)
    text = between(text, "    if (-not $kept -and $schema", "    $order = Compare-ProductVersion",
                   "    if (-not $kept -or $Edition -eq 'advanced') { return $null }\n")
    text = between(text, "function Convert-StateForOlder {", "function Stop-WatcherBeforeConversion {",
                   "function Convert-StateForOlder { return 'failed' }\n\n")
    text = between(text, "function Confirm-OlderReader {", "function Complete-ReaderStart {", "")
    text = between(text, "    if ((Test-Path -LiteralPath (Join-Path $installHome 'config\\homes-lost.txt')",
                   "    $script:RestartAfterCheck = $false", "")
    return between(text, "    $check = ''\n    if ((Test-Path variable:foundVersion)", "    if ($handover) {",
                   """    if ((Compare-ProductVersion $target $PickFloor) -lt 0 -or $targetEdition -ne 'standard') {
        throw 'This release cannot read the selected version or edition.'
    }
""")


def repair_switch(text, helper, n):
    text = once(text, "    [switch]$AskFirst\n)", """    [switch]$AskFirst,
    [switch]$Repair
)
if ($Repair) {
    foreach ($mode in 'Update','CheckOnly','Versions','Pick','Version','Compatibility','Force',
                      'ArchivePath','DeleteSavedAccounts','AskFirst','Edition') {
        if ($PSBoundParameters.ContainsKey($mode)) {
            Write-Host '  [!] Repair cannot be combined with another mode.'
            exit 1
        }
    }
}""")
    # Both callers use the same lock, publication and watcher verdict. Leave the
    # release lookup and every route into installation outside the repair call.
    start = text.index("    # Repair runs without install.ps1")
    end = text.index("\n}\n\n# No lock is taken", start)
    body = text[start:end]
    # The Dashboard releases its preflight lock just after CreateProcess returns.
    body = once(body, "$lock.WaitOne(0)", "$lock.WaitOne([int]$Repair.IsPresent * 1000)")
    resume = "    Resume-InterruptedPick -Home_ $installHome -NoStartup:$NoStartup"
    body = once(body, resume, """    if ($Repair) {
        # Check under the lock. Even restoring a pick could change the store or start a watcher.
        if (Test-Path -LiteralPath (Join-Path $installHome $PickRecordName)) {
            throw 'A version change did not finish. Run the installer again.'
        }
        try {
            $installed = Get-InstalledVersion -Home_ $installHome
            $target = Get-PluginVersion
            $same = $installed -and $target -is [string] -and (Compare-ProductVersion $installed $target) -eq 0
        } catch { $same = $false }
        if (-not $same -or
            (Get-InstalledEdition $installHome) -ne (Get-TreeEdition $PluginRoot)) {
            throw 'Repair requires the same version and edition as this copy.'
        }
        if (Get-IncompleteWatcherFile -Home_ $installHome -Standing 0) {
            throw 'A watcher file is missing or invalid. Run the installer again.'
        }
        # The script owns the mutex. Its setup must never try to take it again.
        $env:""" + n["env_setup_repair"] + """ = $null
    } else {
    """ + resume + """
    }""")
    text = text[:start] + "    Invoke-InstalledRepair" + text[end:]
    home = text[text.index("$installHome = $env:"):text.index("Assert-ProductState -Root $installHome")]
    at = "# Not $version: PowerShell's names ignore case"
    return once(text, at, "function Invoke-InstalledRepair {\n" + body + "\n}\n" + helper + """
if ($Repair) {
    try {
""" + "".join("        " + line for line in home.splitlines(True) if line.strip()) + """
        Invoke-InstalledRepair
    } catch { Fail $_.Exception.Message }
    exit 1
}

""" + at)


def repair(text, directory, part, n):
    # Keep the existing outside-process route and watcher verdict inside the lock.
    start = text.index("    # Repair must preserve both Pause")
    end = text.index("    exit $code\n}\n\n# No lock is taken", start)
    run = once(text[start:end], "            exit 1", "            throw")
    run = once(run, "if ($null -eq $code) { $code = 0 }",
               "if ($null -eq $code) { throw 'Repair returned no exit code.' }")
    hooks = publication_hooks(directory, part)
    for key in ("journal", "exe_path", "owner_marker"):
        if not re.fullmatch(r"[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)*", n[key]) or ".." in n[key]:
            raise ValueError("invalid repair path")
    helper = r"""
function Invoke-ProductRepair {
    param([string]$OwnedHome, [ref]$Result)
    $Result.Value = 1
    function Test-OrdinaryFile([string]$Path) {
        $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
        return [bool]($item -and -not $item.PSIsContainer -and -not $item.LinkType)
    }
""" + hooks + f"""
    $AppDir = Join-Path $OwnedHome 'app'
    $Core = Join-Path $OwnedHome '{n["exe_path"]}'
    $PayloadCore = $Core
    $Journal = Join-Path $OwnedHome '{n["journal"]}'
    $Uninstall = $AllowEditionChange = $false
    $edition = Get-Edition -Src (Join-Path $AppDir 'src')
    try {{
        if (-not (Test-OrdinaryFile (Join-Path $OwnedHome '{n["owner_marker"]}')) -or
            -not (Test-OrdinaryFile $Core)) {{ throw 'Cannot verify the installed program.' }}
""" + r"""
        Assert-ProductState -Root $OwnedHome
        # A copy journal needs the installer's tree and watcher rollback.
        if (Test-Path -LiteralPath $Journal -ErrorAction Stop) {
            if (-not (Test-OrdinaryFile $Journal)) { throw 'Invalid repair journal.' }
            $prior = Get-Content -LiteralPath $Journal -Raw -Encoding UTF8 | ConvertFrom-Json
            if (-not $prior.PSObject.Properties.Match('repair').Count -or
                $prior.repair -isnot [bool] -or -not $prior.repair -or -not $prior.publicationOnly) {
                throw 'An installation did not finish. Run the installer again to finish it.'
            }
            Read-ProductPublication $prior
            Undo-ProductPublication
        }
        # A refused check has changed nothing, so it leaves no journal and nothing to put back.
        Invoke-ProductAction 'check'
        Start-ProductPublication -Repair
""" + "".join("    " + line for line in run.splitlines(True)) + """
        # These three watcher outcomes also commit the installation in install.ps1.
        if ($code -in 0,2,4,5) { Complete-ProductPublication }
        else { Undo-ProductPublication }
        $Result.Value = $code
    } catch {
        Fail $_.Exception.Message
        if ($script:PublishingHere -and $script:ProductPublicationPending) {
            try { Undo-ProductPublication } catch { Fail $_.Exception.Message }
        }
    }
}
"""
    call = """    $code = 1
    Invoke-ProductRepair -OwnedHome $installHome -Result ([ref]$code)
"""
    return repair_switch(text[:start] + call + text[end:], helper, n)


def customize(text, n, install):
    spec = profile(n)
    if not spec:
        return text
    directory, part = spec
    text = history(text, part["history"], install)
    if not install and part["payload"]:
        at = "    $required = @('payload/runtime/python.exe',"
        extra = "".join("\n                  'payload/app/" + name + "'," for name in part["payload"])
        text = once(text, at, at + extra)
    if install:
        text = product_install(text, n, part["history"])
    if n["plugin_order"] != "none":
        if install:
            text = publication(text, directory, part, n["plugin_order"])
        else:
            text = repair(text, directory, part, n)
    return text
