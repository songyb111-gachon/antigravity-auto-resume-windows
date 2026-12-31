# Evaluate only the recovery functions. Never run setup or its registration commands.
param($Config, $Mode)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $Config
$repo = Join-Path $PSScriptRoot '..\..\..\..\..\..'
$PickRecordName = $PickRecord = '.codex-auto-resume-pick.json'
$PickUninstallerName = '.codex-auto-resume-pick-uninstaller.ps1'
function Get-InstalledVersion { '9.0.0' }
function Start-CurrentWatcher { $script:CurrentWatcherCode = 0 }
function Test-CurrentWatcherStopped { $true }
function Step {}
function Ok {}
function Fail { throw $args[0] }
function Warn { throw $args[0] }
$source = if ($Mode -in 'installer','purge','bad-installer','putback','previous-core') { 'src/setup/rust/install.ps1' } else { 'scripts/bootstrap.ps1' }
$text = Get-Content -LiteralPath (Join-Path $repo $source) -Raw -Encoding UTF8
$text = $text.Replace('Local\CodexAutoResume.Install', "Local\car-forms-$PID").Replace(
    'Join-Path $Home_ ''app\bin\codex-auto-resume.exe''', "'Test-Ready'")
$tree = [Management.Automation.Language.Parser]::ParseInput($text, [ref]$null, [ref]$null)
foreach ($fn in $tree.EndBlock.Statements) {
    if ($fn -is [Management.Automation.Language.FunctionDefinitionAst] -and $fn.Name -in @(
        'Test-BetaFourIdle','Get-StateForm','Find-NewStateBackup','Restore-AfterFailedPick','Resume-InterruptedPick',
        'Remove-PickRecord','Test-OrdinaryFile','Restore-PickedState',
        'Convert-StateForPutBack','Get-VersionParts','Compare-ProductVersion','Get-SinceValue','Get-VersionVerdict',
        'Write-RemovalFile','Remove-PurgeRemainder','Enter-InstallMutex','Complete-ReaderStart','Confirm-OlderReader','Save-PickRecord','Get-StateBackupKeys'
    )) { . ([scriptblock]::Create($fn.Extent.Text)) }
}
function Get-EditionRelease { @{ archive = 'archive.zip' } }
function Get-PinnedDigest { 'sum' }
function Get-PendingInstall {}
function Get-InstalledEdition { 'standard' }
function Test-Ready { $script:checked = $args[1]; $global:LASTEXITCODE = 0 }
function Convert-StateForOlder {
    param($Home_, $To)
    $script:asked = $To
    return 'converted 1 0 0 0 0'
}
if ($Mode -like 'stop-*') {
    $installHome = $env:USERPROFILE = $env:LOCALAPPDATA = $env:CODEX_HOME = $root
    $env:CAR_CORE_WORLD = Join-Path $root 'world.json'
    [IO.File]::WriteAllText($env:CAR_CORE_WORLD, '{"watcher_running":false}')
    $record = Join-Path $root '.codex-auto-resume-installing'
    $line = 'standard running off 9.0.0'
    $case = $Mode
    $NoStartup = $true
    $FolderPick = $RestartAfterCheck = $started = $off = $false
    function Test-CurrentWatcherStopped { $script:off }
    function Invoke-TestStop {
        if ([IO.File]::ReadAllText($record) -cne $line) { throw 'wrong start' }
        $null = & $env:STOP_CLI --home $root stop
        if ($LASTEXITCODE -or [IO.File]::Exists($record)) { throw 'CLI did not retire start' }
    }
    function Stop-WatcherBeforeConversion {
        Invoke-TestStop
        $script:off = $case -ne 'stop-timeout'
        return $script:off
    }
    function Start-WatcherAfterOlder { $script:started = $true; $script:off = $false; 'started' }
    $ready = Confirm-OlderReader $root '9.0.0' standard older
    if ($ready -ne ($case -ne 'stop-timeout')) { throw 'wrong stop answer' }
    if (-not [IO.File]::Exists($record) -or [IO.File]::ReadAllText($record) -cne $line) { throw 'lost owed start' }
    if ($case -eq 'stop-cut') { exit 0 }
    if ($case -eq 'stop-person') { Invoke-TestStop }
    if ($case -eq 'stop-timeout') { function Start-WatcherAfterOlder { 'running' } }
    $start = $text.IndexOf('    if ((Test-Path variable:ReaderLock)')
    $end = $text.IndexOf('    # The download is deleted', $start)
    . ([scriptblock]::Create($text.Substring($start,$end-$start)))
    if ($started -ne ($case -eq 'stop-success')) { throw 'wrong restart' }
    if ([IO.File]::Exists($record) -ne ($case -eq 'stop-timeout')) { throw 'wrong retirement' }
    exit 0
}
if ($Mode -like '0.6.*') {
    $installHome = $root
    $target = $Mode
    $handover = $Pick = $true
    $NoStartup = $false
    $foundVersion = '9.0.0'
    $foundEdition = $targetEdition = 'standard'
    $gate = $text.IndexOf('    $script:RestartAfterCheck = $false')
    $end = $text.IndexOf('    # The handover:', $gate)
    . ([scriptblock]::Create($text.Substring($gate,$end-$gate)))
    if ($ReaderLock) { $ReaderLock.Dispose() }
    if ((Get-StateForm (Join-Path $Config 'state.sqlite')) -eq 5) {
        if ($checked -ne 'stops' -or $asked) { throw 'unchecked form five' }
        exit 0
    }
    if ($asked -ne 5) { throw "$Mode cannot go on to schema 3" }
    exit 0
}
function Test-PathInside { $true }
if ($Mode -like 'bad-*') {
    $failed = $false
    try {
        if ($Mode -eq 'bad-installer') { Restore-PickedState -Root $root -Installed '9.0.0' }
        else { Resume-InterruptedPick -Home_ $root }
    } catch { $failed = $true }
    if (-not $failed -or -not (Test-Path -LiteralPath (Join-Path $root $PickRecord))) { throw 'lost record' }
    exit 0
}
switch ($Mode) {
    'lost-reply' {
        $installHome = $root
        $pickWatcherStopped = $true
        $pickRecorded = $true
        $pickStopped = $true
        $pickSchema = 3
        $pickBackup = Find-NewStateBackup -Home_ $root -Before @{}
        $converted = 'failed'
        $pickForm = 6
        $NoStartup = $false
        function Fail {}
        $start = $text.IndexOf("            if (`$converted -cnotlike 'converted *'")
        $end = $text.IndexOf("            if (`$converted -clike 'converted *'", $start)
        $branch = $text.Substring($start,$end-$start).Replace('exit $ExitPickRefused','return')
        & ([scriptblock]::Create($branch))
        if (Test-Path -LiteralPath (Join-Path $root $PickRecord)) { throw 'unresolved' }
    }
    'placeholder' {
        function Test-ReaderIdle { $true }
        # Give the same config directory a simulated cloud tag, then a junction.
        function Get-Item { [pscustomobject]@{ Attributes = 'ReparsePoint'; LinkType = $kind } }
        $kind = $null
        if (-not (Test-BetaFourIdle $root older)) { throw 'refused placeholder' }
        $kind = 'Junction'
        if (Test-BetaFourIdle $root older) { throw 'followed junction' }
    }
    'putback' {
        $OwnedHome = $root
        $Core = $PSCommandPath
        foreach ($line in ($text -split "\n")) {
            if ($line -cmatch '^\$StateSchemaSince = ') { . ([scriptblock]::Create($line)) }
        }
        function Invoke-Setup {
            param($Arguments)
            if (($Arguments -join ' ') -cne 'prepare-change schema5') { throw 'wrong target' }
            $script:SetupLines = @('downgrade: converted 1 0 0 0 0')
            return 0
        }
        if ((Convert-StateForPutBack '0.6.17') -cne 'converted 1 0 0 0 0') { throw 'left form 6' }
    }
    'previous-core' {
        $OwnedHome = $root
        $OwnerMarker = '.owned-by-codex-auto-resume'
        $RemovalNote = '.codex-auto-resume-removing'
        $Purge = $true
        $Core = $PSCommandPath
        $verifier = 'fixture'
        $logs = [IO.Directory]::CreateDirectory((Join-Path $root 'logs')).FullName
        $personal = Join-Path $logs 'personal.txt'
        [IO.File]::WriteAllText($personal, 'mine')
        foreach ($dir in $Config, $logs) {
            [IO.File]::WriteAllText((Join-Path $dir $OwnerMarker), 'ours')
        }
        $requests = [IO.Directory]::CreateDirectory((Join-Path $Config 'usage-checks')).FullName
        $receipt = Join-Path $Config 'usage-answers.sqlite'
        $id = 'a1' * 32
        foreach ($name in 'usage-answers.sqlite','usage-answers.sqlite-wal','usage-answers.sqlite-shm','usage-answers.sqlite-journal',
                 'homes-lost.txt','homes-lost.42.tmp','default-home.txt','default-home.42.tmp','.state-new.lock','.state-42-3.tmp-journal',
                 'state.sqlite-mj00AF','state.sqlite.restoring',"once-words-$id.spent",'status.json','settings.12345678.json.tmp',
                 'compat-cache.123.json.tmp','reopen-after-update-123.txt','settings.unreadable-20251231T235959Z-2.json') {
            [IO.File]::WriteAllText((Join-Path $Config $name), 'ours')
        }
        foreach ($name in $id,"$id.lock",'early','42-3.tmp') {
            [IO.File]::WriteAllText((Join-Path $requests $name), 'ours')
        }
        function Invoke-Setup { throw 'unexpected program' }
        function Invoke-InstalledEngine {
            # The old installer knew the live file and the markers alone.
            [IO.File]::Delete((Join-Path $Config 'state.sqlite'))
            foreach ($dir in $Config, $logs) { [IO.File]::Delete((Join-Path $dir $OwnerMarker)) }
            return 0
        }
        $start = $text.IndexOf('        # Only an explicit purge may discard')
        $end = $text.IndexOf('        # The data stays:', $start)
        . ([scriptblock]::Create($text.Substring($start,$end-$start)))
        $held = [IO.File]::Open($receipt, 'Open', 'Read', 'ReadWrite')
        try {
            if (Remove-PurgeRemainder (Get-Item -LiteralPath $Config)) { throw 'claimed a held receipt was removed' }
        } finally { $held.Dispose() }
        foreach ($dir in $Config, $logs) {
            if (-not (Remove-PurgeRemainder (Get-Item -LiteralPath $dir))) { throw 'failed purge' }
        }
        if (Test-Path -LiteralPath $Config) { throw 'history left' }
        if ([IO.File]::ReadAllText($personal) -cne 'mine' -or
            -not [IO.File]::Exists((Join-Path $logs $OwnerMarker))) { throw 'lost proof' }
        exit 0
    }
    'purge' {
        $OwnedHome = $root
        $OwnerMarker = '.owned-by-codex-auto-resume'
        $logs = [IO.Directory]::CreateDirectory((Join-Path $root 'logs')).FullName
        $log = Join-Path $logs 'launcher.log'
        [IO.File]::WriteAllText($log, 'held')
        $backup = (Get-ChildItem -LiteralPath $Config -Filter 'state.v6-backup-*').FullName
        foreach ($file in $log, $backup) {
            $dir = Get-Item -LiteralPath (Split-Path -Parent $file)
            [IO.File]::WriteAllText((Join-Path $dir.FullName $OwnerMarker), 'ours')
            $hold = [IO.File]::Open($file, 'Open', 'Read', 'ReadWrite')
            try {
                if (Remove-PurgeRemainder $dir) { throw "success with $file still there" }
            } finally { $hold.Dispose() }
            if (-not (Remove-PurgeRemainder $dir) -or [IO.File]::Exists($file)) { throw 'failed retry' }
        }
        exit 0
    }
    'offers' {
        $PickFloor = '0.6.0'
        $StateForm = Get-StateForm (Join-Path $Config 'state.sqlite')
        foreach ($line in ($text -split "\n")) {
            if ($line -cmatch '^\$(StateSchemaSince|StateReadableFrom|StateMarkSince) = ') { . ([scriptblock]::Create($line)) }
        }
        foreach ($v in '0.6.16','0.6.17','0.6.18') {
            $entry = @{ Version = $v; Prerelease = $false; Assets = @('archive.zip') }
            $row = Get-VersionVerdict $entry standard '9.0.0' standard $null $false $null $null
            if ($row.Answer -ne 'offered' -or $row.Detail -notlike '*convert3*') {
                throw "$v $($row.Detail)"
            }
        }
    }
    'installer' { Restore-PickedState -Root $root -Installed '9.0.0' }
    'restart' { Resume-InterruptedPick -Home_ $root }
    'failure' {
        $copy = Find-NewStateBackup -Home_ $root -Before @{}
        Restore-AfterFailedPick -Home_ $root -Installed '9.0.0' -Converted 'converted 1' -Backup $copy
    }
}
if ((Get-StateForm (Join-Path $Config 'state.sqlite')) -ne 6) { throw 'still reduced' }
