"""Run the two installers' file steps, stopping at the plugin boundary for upgrade.py."""
import re

from archive import SCRATCH, functions, powershell


def span(text, start, end):
    a = text.index(start)
    return text[a:text.index(end, a + len(start))]


def files(root, native, step, worker=None):
    assert root.resolve() == root and root.is_relative_to(SCRATCH)
    source = "native" if native else "legacy"
    text = (root / source / "install/install.ps1").read_text("utf-8-sig")
    common = ["Get-Edition", "Get-AppVersion", "Resolve-Canonical", "Test-PathInside", "Remove-OwnedItem",
              "Write-CopyJournal", "Restore-InterruptedCopy", "Get-PayloadTree", "Get-MissingWatcherFile",
              "Set-InstallTag", "Save-PendingInstall", "Complete-InstallRecord", "Get-PendingInstall",
              "Install-KeptUninstaller"]
    if native:
        common += ["Get-FreeAside", "Read-ProductPublication", "Start-ProductPublication",
                   "Complete-ProductPublication", "Undo-ProductPublication", "Test-OrdinaryFile",
                   "Assert-ProductState", "Get-StateForm", "Save-MigratedFile", "Complete-Migration",
                   "Save-AdvancedSettings", "Remove-LeftLauncher", "Undo-Migration", "Restore-AdvancedSettings",
                   "Get-KeepStateSetup", "Test-KnowsWatcherWasStopped", "Get-SinceValue", "Get-VersionParts",
                   "Compare-ProductVersion", "Convert-StateForPutBack", "Resolve-MigratingCopies"]
    code = list(functions(text, *common))
    code.append(r"""
function Step {}
function Ok {}
function Progress {}
function Warn($message) { throw $message }
function Fail($message) { throw $message }
function Get-CompilePythons { return ,@() }
function Invoke-Precompile {}
function Invoke-Setup { $script:askedStop = $true; return 0 }
function Wait-WatcherEnded { return $script:askedStop -or -not $watcherWasRunning }
function Invoke-InstalledEngine($words) {
    if (($words -join ' ') -cne 'setup --keep-state --watcher-was-stopped') { throw 'Wrong restart' }
    return 0
}
function Invoke-ProductAction($action) {
    if ($action -ceq 'restore') {
        if (-not (Test-Path "$AppDir\scripts\watcher_launcher.py") -or
            (Test-Path $Core) -or -not (Test-Path "$RunDir\python314.zip")) { throw 'Wrong rollback order' }
        $script:restoreRequested = $true
    }
    [IO.File]::AppendAllText("$PSScriptRoot\actions", "$action $script:PluginPublication" + [Environment]::NewLine)
}
$script:ProductPublicationPending = $false
$script:PublishingHere = $false
function Remove-OwnUninstallEntry { throw 'Unexpected Apps action' }
function Write-MissingWatcherFile { throw 'Missing host or library' }
$InstallHome = Join-Path $PSScriptRoot 'installed product'
$OwnedHome = $InstallHome
$SkipStartup = $false
$upgrade = $true
$fromPython = $false
$watcherWasRunning = $false
$script:MigrationKept = @()
$script:MigrationAdded = @()
$script:AdvancedCopy = $null
$script:MigrationEditionFrom = $false
$script:SetupNeverRan = $false
$script:askedStop = $false
$script:restoreRequested = $false
""")
    code += [f"$edition = '{root.name}'", f"$incoming = Join-Path $PSScriptRoot '{source}'",
             "$Payload = Join-Path $incoming 'payload'"]
    code += re.findall(r"^ *\$(?:AppDir|RunDir|ChosenRuntimes|Journal|Core|installTag|pendingPath) += Join-Path .+$", text, re.M)
    code += re.findall(r"^\$(?:StateSchemaSince|AdvancedStateSince|AdvancedMarkSince|AdvancedReadableFrom|"
                       r"KeepStateSince|StoppedSince) = .+$", text, re.M)
    if step in ("copy", "cut", "recover"):
        code.append(r"""
$claimedAside = Restore-InterruptedCopy -Path $Journal -Root $OwnedHome
$pending = Get-PendingInstall $OwnedHome
$installedVersion = Get-AppVersion $AppDir
if (-not $installedVersion -or (Get-Edition "$AppDir\src") -cne $edition) { throw 'Broken previous tree' }
if ((Get-Edition "$Payload\app\src") -cne $edition) { throw 'Wrong payload' }
if ($pending -and ($pending.From -cne $edition -or $pending.Running)) { throw 'Wrong retry' }
""")
        if native:
            code.append(r"""
Assert-ProductState $OwnedHome
$fromPython = -not (Test-Path -LiteralPath $Core) -and (Test-Path "$AppDir\src\antigravity_auto_resume\__init__.py")
$null = Get-KeepStateSetup $installedVersion
""")
        if step == "recover":
            code.append("if (-not $pending -or $claimedAside.Count) { throw 'Unresolved copy' }")
        else:
            code.append("Save-PendingInstall -From $edition -Running $false -Version $installedVersion")
            code.append(span(text, "    # Sweep up copies moved aside", "    # Hand over from a running watcher"))
            if native:
                code.append("$previousWatcherStillRunning = $false")
                code.append(span(text, "    if ($script:ProductPublicationPending) {\n        if ($previousWatcher", "    $pairs = @(@{ src = 'app'"))
            code.append(span(text, "    $pairs = @(@{ src = 'app'", "    # Settle before moving" if native
                             else "    # Advanced settings an earlier"))
            copy = text[text.index("    $plan = @()" if native else "    $stamp = Get-Date", text.index("    $pairs = @(@{ src = 'app'")):]
            # A cut abandons the try without its catch. Keep the real partial files and journal.
            stop = "            $copied++" if step == "cut" else "    } catch {" if native else "        Step 'Copying the Antigravity plugin'"
            part = copy[:copy.index(stop)]
            if step == "cut":
                part += "            break\n        }\n"
            code.append(part + "    } catch { throw }\n")
            if step != "cut":
                if native:
                    code.append(span(copy, "    # Keep the last installation", "    if (-not (Test-Path -LiteralPath $Core))"))
                    code.append(r"""
Save-MigratedFile "$OwnedHome\uninstall\install.ps1"
if (-not (Install-KeptUninstaller "$incoming\install\install.ps1")) { throw 'No uninstaller' }
if ($fromPython -and $edition -eq 'advanced') { Save-AdvancedSettings }
Start-ProductPublication
""")
                # Serialize just the in-memory lists while the plugin test runs in its own process.
                code.append(r"""
@{ moved=$moved; kept=$script:MigrationKept; advanced=$script:AdvancedCopy; aside=$claimedAside; python=$fromPython } |
    ConvertTo-Json -Depth 5 | Set-Content -Encoding UTF8 -LiteralPath "$PSScriptRoot\copy.json"
""")
    else:
        code.append(r"""
$lists = Get-Content -LiteralPath "$PSScriptRoot\copy.json" -Encoding UTF8 -Raw | ConvertFrom-Json
$moved = $lists.moved
$script:MigrationKept = $lists.kept
$script:AdvancedCopy = $lists.advanced
$fromPython = $lists.python
$claimedAside = $lists.aside
""")
        if not native:
            code.append(span(text, "    $rootFiles = @(", "    foreach ($pair in $pairs)"))
            code.append(span(text, "    # Both trees are in place", "    if (-not (Test-Path -LiteralPath $Python))"))
            code.append(r"""
if (-not (Install-KeptUninstaller "$incoming\install\install.ps1")) { throw 'No uninstaller' }
""")
        if native:
            code.append("Read-ProductPublication (Get-Content -LiteralPath $Journal -Raw -Encoding UTF8 | ConvertFrom-Json)")
        if step == "undo":
            code.append("""
if ((Undo-Migration -Moved $moved -WasRunning $false) -cne 'restored' -or -not $script:restoreRequested) {
    throw 'No rollback'
}
""")
        else:
            if native:
                code.append("Complete-Migration -Moved $moved\nRemove-LeftLauncher")
                code.append(span(text, "    foreach ($aside in @($claimedAside))", "    # D8:"))
                code.append("$editionChange = $false")
                code.append(span(text, "    # D8:", "    Set-DesktopShortcut"))
            code.append("Complete-InstallRecord")
    body = "\n".join(code)
    # The selected blocks use cmdlets and .NET file calls only. A changed slice must never launch anything.
    assert not re.search(r"(?im)^\s*[^#\n].*?(?:Start-Process|Stop-Process|Get-CimInstance|HKCU:|"
                         r"Invoke-Expression|\[Diagnostics\.Process|& \$)", body)
    actions = root / "actions"
    actions.write_bytes(b"")
    powershell(root, body)
    for line in actions.read_text("utf8").splitlines():
        action, publication = line.split()
        assert action in ("restore", "publish") and re.fullmatch("[a-f0-9]{32}", publication)
        worker(root, action, publication)
