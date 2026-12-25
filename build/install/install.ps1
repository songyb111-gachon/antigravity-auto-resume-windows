<#
    Installer for antigravity-auto-resume.

    It deploys a self-contained payload: the application and its own Python runtime.
    There is no system Python requirement, no network requirement and no administrator
    requirement, and it registers nothing outside the current user.

    Re-running it is the upgrade and the repair path. Runtime state - settings, pending
    recoveries, retry budgets and logs - lives beside the installation and is never
    touched here; only the program files are replaced.

    An archive of the other edition from the one installed replaces it only when that was
    asked for: -AllowEditionChange, which Install.cmd passes after a y/N answer and the
    bootstrap only after -Edition and -Force. Without it this says what the change would
    keep and change, and stops with 14 before anything is moved.
#>
[CmdletBinding()]
param(
    [switch]$SkipStartup,        # install, but do not run at Windows sign-in
    [switch]$Uninstall,          # remove the program, keeping settings and pending state
    [switch]$Purge,              # with -Uninstall: also delete settings, state and logs
    [switch]$AllowEditionChange, # replace the installed edition with this archive's other one
    [switch]$Silent,             # for Install.cmd and Uninstall.cmd, which ask nothing and wait for no key with it
    [switch]$DesktopShortcut,    # make this installation's shortcut on the Desktop; with neither, it is left as it is
    [switch]$NoDesktopShortcut,  # remove it, if it is this installation's
    [switch]$Force,              # allow replacing a newer Antigravity plugin
    [Parameter(Position = 0)]
    [ValidateSet('-SkipStartup')]
    [string]$LegacySwitch
)

# Published bootstraps through v0.6.10 splatted '-SkipStartup' by position.
# Read it as the sign-in choice the person made.
if ($LegacySwitch) { $SkipStartup = [switch]$true }

$ErrorActionPreference = 'Stop'
$script:Failed = $false
# Text in and out as UTF-8. The setup step's lines are UTF-8 (scripts/plugin_setup.py reconfigures its
# streams), and PowerShell 5.1 decodes a program's output by [Console]::OutputEncoding - the console's code
# page, 949 on a Korean Windows - so its Korean lines arrived as broken characters (issue #33). The Dashboard
# reads this script's output as UTF-8 too. A process with no console to set is no failure.
try { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false } catch { }

function Step { param([string]$m) Write-Host ('  ' + $m) }
function Ok   { param([string]$m) Write-Host ('  [ok] ' + $m) }
function Warn { param([string]$m) Write-Host ('  [!]  ' + $m) -ForegroundColor Yellow }
function Fail { param([string]$m) Write-Host ('  [x]  ' + $m) -ForegroundColor Red; $script:Failed = $true }

# ----------------------------------------------------------------------- inside another app (v0.6.17)
# A process descended from an MSIX app writes HKCU and %APPDATA%
# into that app's private view, which Windows itself never reads (measured 2026-10-19). Run by an agent inside one
# of them, this installer would put the entry in Settings > Apps, the Run value, the notifications' identity, the
# link handler and the Start menu shortcut where Windows never looks. Nothing in this process tells - not its
# package, token or job - but a live ancestor with package identity does, walked parent by parent with a
# creation-time guard against a reused process id; gui/HostApp.cs makes the same decision for the Dashboard and the
# setup programs. Inside, this script runs again outside through WMI's Win32_Process.Create - the WMI service
# creates the process, with this run's environment and parameters and ANTIGRAVITY_AUTO_RESUME_OUTSIDE=1, which stops a
# second relaunch - passes on what that run prints as it prints it, and ends with its exit code. Where it cannot
# get out, it carries on and says once what will stay inside the app.

# >>> the outside gate: the same text in scripts/bootstrap.ps1, which runs the installation's setup itself in its
# repair branch. Both scripts ship in every archive but neither can find the other from every place it runs (the kept
# uninstaller), so each carries it, and tests/test_host_app.py holds the two copies equal.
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

if ($DesktopShortcut -and $NoDesktopShortcut) {
    Fail '-DesktopShortcut and -NoDesktopShortcut ask for opposite things; nothing was changed.'
    exit 1
}

$outsideSwitches = @(foreach ($name in 'SkipStartup', 'Uninstall', 'Purge', 'AllowEditionChange', 'Silent',
                                       'DesktopShortcut', 'NoDesktopShortcut', 'Force') {
    if (Get-Variable -Name $name -ValueOnly) { $name }
})
$outsideCode = Resolve-OutsideRun -Script $PSCommandPath -Switches $outsideSwitches
if ($null -ne $outsideCode) { exit $outsideCode }

# The setup window's progress lines (Progress), read once - after the outside gate, so a run outside gets the variable
# with the rest of this run's environment - and then taken out of it: what this run starts that lives on (the watcher,
# the Dashboard it opens again) never inherits it. The setup step and the health check get it back for their own call
# (Invoke-Setup).
$script:ProgressLines = $env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES -ceq '1'
$script:ProgressSaid = @{}
$env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES = $null
# Whether a person has just answered "Run at Windows sign-in" in the setup window (build/setup/Setup.cs), which alone says
# so: this run's -SkipStartup, or its absence, is then that answer. In every other run nobody was asked, and what is
# known of an earlier choice counts (Get-SignInLeft). Read once, as the counts are.
$script:SignInAnswered = $env:ANTIGRAVITY_AUTO_RESUME_SETUP_SIGN_IN_ANSWERED -ceq '1'
$env:ANTIGRAVITY_AUTO_RESUME_SETUP_SIGN_IN_ANSWERED = $null

# One installation at a time: the setup program, upgrades and the bootstrap repair
# share the program files and the Antigravity plugin directory.
#
# The mutex is not released explicitly. This script has many exit points, and Windows
# releases a mutex when the owning process ends, which for an installer is moments after
# the last of them. A previous run that was killed leaves it abandoned rather than held:
# WaitOne then throws instead of returning, and an abandoned lock means the holder is
# gone, so it is taken rather than treated as contention.
$script:InstallLock = New-Object System.Threading.Mutex($false, 'Local\AntigravityAutoResume.Install')
$held = $false
try { $held = $script:InstallLock.WaitOne(0) }
catch [System.Threading.AbandonedMutexException] { $held = $true }
if (-not $held) {
    Fail 'Another Antigravity Auto Resume installation is already running.'
    Write-Host '       Wait for it to finish, then run this again.'
    exit 1
}

# The same override the Python side honours. It exists for a machine whose profile is
# not where the state should live, and the two have to agree about it: the installer
# deploying to one home while setup configures another is exactly the split this
# release removes.
$InstallHome = $env:ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME
if ([string]::IsNullOrWhiteSpace($InstallHome)) {
    $InstallHome = Join-Path $env:USERPROFILE '.antigravity-auto-resume'
}
$AppDir      = Join-Path $InstallHome 'app'
$RunDir      = Join-Path $InstallHome 'runtime'
$ChosenRuntimes = Join-Path $InstallHome 'runtimes'
$Payload     = Join-Path (Split-Path -Parent $PSScriptRoot) 'payload'
$Python      = Join-Path $RunDir 'python.exe'
# What a run that does not finish leaves behind, so the next one can tell a program
# directory that was moved aside from one that was only ever a leftover. It lives at the
# installation root and nowhere else: `config\` and `logs\` hold the user's settings and
# recovery history, and an installer has no business writing its own bookkeeping there.
# The name says whose it is, so whoever finds it knows what they are looking at.
$Journal     = Join-Path $InstallHome '.antigravity-auto-resume-install-journal.json'

function Quote-Argument {
    <#
        Quote one argument the way CommandLineToArgvW will read it back.

        Start-Process joins -ArgumentList with single spaces and quotes nothing. Each
        argument needs quoting so a product or profile path containing a space arrives
        as one argument to the bundled interpreter.

        The backslash rule is the documented one: a run of backslashes matters only
        immediately before a quote, where it has to be doubled.
    #>
    param([string]$Value)
    $quoted = New-Object System.Text.StringBuilder
    [void]$quoted.Append('"')
    $slashes = 0
    foreach ($ch in $Value.ToCharArray()) {
        if ($ch -eq '\') { $slashes++; continue }
        if ($ch -eq '"') {
            [void]$quoted.Append('\' * ($slashes * 2 + 1)).Append('"')
        } else {
            [void]$quoted.Append('\' * $slashes).Append($ch)
        }
        $slashes = 0
    }
    [void]$quoted.Append('\' * ($slashes * 2)).Append('"')
    return $quoted.ToString()
}

function Resolve-Canonical {
    <#
        One spelling for one location, with every reparse point followed.

        Ownership is decided by comparing paths, so the comparison has to survive the
        several names Windows will hand out for the same directory: an 8.3 short name, a
        different case, a junction or a `\\?\` extended-length prefix. `GetFullPath` alone
        normalises separators and nothing else, so a junction pointing out of the
        installation would still read as inside it.

        Returns $null when the path cannot be resolved. Callers treat that as "not ours".
    #>
    param([string]$Path)
    if ([string]::IsNullOrWhiteSpace($Path)) { return $null }
    $text = $Path
    if ($text.StartsWith('\\?\UNC\')) { $text = '\\' + $text.Substring(8) }
    elseif ($text.StartsWith('\\?\')) { $text = $text.Substring(4) }
    try { $text = [IO.Path]::GetFullPath($text) } catch { return $null }

    # Resolve component by component, from the root down. Resolving only the leaf is not
    # enough: `<home>\escape\keep.txt` has no reparse point at `keep.txt`, so a leaf-only
    # resolver reports it as living under `<home>` while it actually lives wherever
    # `escape` points. A directory in the middle of the path is exactly where a junction
    # is useful to whoever placed it.
    $root = [IO.Path]::GetPathRoot($text)
    $rest = $text.Substring($root.Length)
    $current = $root.TrimEnd('\')
    if ($current -eq '') { $current = $root }
    foreach ($part in $rest.Split([char]'\', [StringSplitOptions]::RemoveEmptyEntries)) {
        $current = Join-Path $current $part
        try {
            $item = Get-Item -LiteralPath $current -Force -ErrorAction Stop
            # Windows PowerShell can return no object for a missing literal
            # component below a directory containing square brackets.
            if ($null -eq $item) { continue }
        } catch {
            continue        # not on disk yet; the remaining components are literal
        }
        $guard = 0
        while ($item.LinkType -and $item.Target -and $guard -lt 16) {
            $target = @($item.Target)[0]
            try { $item = Get-Item -LiteralPath $target -Force -ErrorAction Stop } catch { break }
            $guard++
        }
        $current = $item.FullName
    }
    return $current.TrimEnd('\')
}

function Test-PathInside {
    <#
        True when Child is Parent, or lives under it, after both are canonicalised.

        Used for every destructive decision in this file: which directories may be
        deleted and which running processes may be stopped. The comparison must be
        based on the canonical paths.
    #>
    param([string]$Child, [string]$Parent)
    $c = Resolve-Canonical $Child
    $p = Resolve-Canonical $Parent
    if (-not $c -or -not $p) { return $false }
    if ($c -eq $p) { return $true }
    return $c.StartsWith($p + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)
}

function Write-RootNotResolved {
    <#
        The refusal when the installation root cannot be proved to hold app\ and runtime\: `$Done` is "removed" or
        "installed". A program folder that is a link or a junction - runtime\ moved to another drive and linked - resolves
        outside the root and is refused for that, safely, and this says so (v0.6.23 audit, N10) instead of leaving the
        person to guess. Nothing is followed or changed.
    #>
    param([string]$Done)
    Fail ('The installation root could not be resolved; nothing was ' + $Done + '.')
    foreach ($dir in @($AppDir, $RunDir)) {
        $item = Get-Item -LiteralPath $dir -Force -ErrorAction SilentlyContinue
        if ($item -and $item.LinkType) {
            Write-Host ('       ' + $dir + ' is a link to another place, and this installer never follows a link.')
            Write-Host ('       Move that folder back under ' + $InstallHome + ', then run this again.')
        }
    }
}

function Get-Edition {
    <#
        Which edition the tree whose `src` this is: the advanced one when the advanced
        package is in it, the standard one otherwise. Nothing is stamped anywhere to say
        which. It is the fact the product itself reads (src/antigravity_auto_resume/edition.py,
        name()), and scripts/bootstrap.ps1 reads it the same way, so the three agree -
        even about an installation whose advanced package would not load.
    #>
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

function Get-AppVersion {
    <#
        The version the program files under Root (an app\ tree) declare: the plugin manifest's own "version", or
        $null where there is no manifest, it cannot be read or it names no version. The one fact that tells a repair
        from an update - this archive's version over the same version already installed - and read the way the
        product reads it (config.version), from the tree itself rather than from a name.
    #>
    param([string]$Root)
    $manifest = Join-Path (Join-Path $Root 'plugin') 'plugin.json'
    try {
        $item = Get-Item -LiteralPath $manifest -Force -ErrorAction Stop
        if ($item.PSIsContainer) { return $null }
        $declared = ([IO.File]::ReadAllText($item.FullName) | ConvertFrom-Json).version
        if ($declared -is [string] -and $declared.Trim()) { return $declared.Trim() }
    } catch { }
    return $null
}

function Get-EditionStatement {
    # What moving from one edition to the other keeps and what it changes, in one line said
    # before anything is done. The bootstrap says the same line (scripts/bootstrap.ps1) before
    # it downloads anything; a test holds the two copies to each other.
    param([string]$From, [string]$To)
    $words = @{ standard = 'Standard edition'; advanced = 'Advanced edition' }
    $line = $words[$From] + ' -> ' + $words[$To] + '; settings and pending recoveries are kept; '
    if ($To -eq 'advanced') { return $line + 'every advanced feature starts off' }
    return $line + 'the advanced features go, and their code with them'
}

function Get-OwnedMcpProcess {
    <#
        Running MCP launchers that belong to an installation we are managing.

        A process name is not ownership. This used to match `Name='antigravity-auto-resume-mcp.exe'`
        and force-stop every hit, so a build, a test fixture or a second installation
        running an executable with the same filename was killed by an unrelated install.

        A process whose ExecutablePath cannot be read is skipped: not being able to tell
        is not permission to kill.
    #>
    param([string[]]$Roots)
    $found = @()
    $all = @(Get-CimInstance Win32_Process -Filter "Name='antigravity-auto-resume-mcp.exe'" -ErrorAction SilentlyContinue)
    foreach ($process in $all) {
        $exe = $process.ExecutablePath
        if ([string]::IsNullOrWhiteSpace($exe)) { continue }
        foreach ($root in $Roots) {
            if ($root -and (Test-PathInside $exe $root)) { $found += $process; break }
        }
    }
    return ,$found
}

function Get-OwnedDashboardProcess {
    <#
        This installation's Dashboard windows that are open, found as the MCP launchers are: by their
        executable's path inside the installation, never by name alone. The one that started this update
        (ANTIGRAVITY_AUTO_RESUME_UPDATING_DASHBOARD, its process id) is not among them: it waits for this, and
        opens the new version itself once it is done.
    #>
    $found = @()
    $starter = 0
    [void][int]::TryParse([string]$env:ANTIGRAVITY_AUTO_RESUME_UPDATING_DASHBOARD, [ref]$starter)
    $all = @(Get-CimInstance Win32_Process -Filter "Name='AntigravityAutoResumeSettings.exe'" -ErrorAction SilentlyContinue)
    foreach ($process in $all) {
        $exe = $process.ExecutablePath
        if ([string]::IsNullOrWhiteSpace($exe) -or $process.ProcessId -eq $starter) { continue }
        if (Test-PathInside $exe $OwnedHome) { $found += $process }
    }
    return ,$found
}

function Get-UpdateEventName {
    <#
        The event an update sets to ask this installation's Dashboard windows to close themselves - the
        window's own close, never anything ended from outside (gui/WindowReopen.cs, WatchForUpdate). Named
        after the installation's folder, so another installation's windows never hear it: the first sixteen
        hex digits of the SHA-256 of its full path in lower case, as UTF-8.
    #>
    param([string]$Root)
    $full = [IO.Path]::GetFullPath($Root).TrimEnd('\').ToLowerInvariant()
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $hash = $sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($full)) } finally { $sha.Dispose() }
    return 'Local\AntigravityAutoResume.CloseForUpdate.' + (-join ($hash[0..7] | ForEach-Object { $_.ToString('x2') }))
}

function Get-OwnedWatcherProcess {
    <#
        The watcher belonging to this installation, if one is running.

        Found by what it is, not by what it is called: the bundled interpreter of *this*
        installation, running this installation's watcher launcher. Any other Python on
        the machine - another project, a second installation - is not ours to wait for.

        An upgrade has to know, because renaming the program directories under a running
        watcher succeeds and leaves the old code executing from the renamed copy. v0.5.7
        is a security fix; an upgrade that left the vulnerable watcher running until the
        next sign-in would not have fixed anything yet.
    #>
    $found = @()
    $all = @(Get-CimInstance Win32_Process -Filter "Name='pythonw.exe' OR Name='python.exe'" -ErrorAction SilentlyContinue)
    foreach ($process in $all) {
        $exe = $process.ExecutablePath
        $line = $process.CommandLine
        if ([string]::IsNullOrWhiteSpace($exe) -or [string]::IsNullOrWhiteSpace($line)) { continue }
        # v0.6.23: or a Python the person chose in the advanced edition (src/antigravity_auto_resume/chosen_runtime.py).
        if (-not (Test-PathInside $exe $RunDir) -and -not (Test-PathInside $exe $ChosenRuntimes)) { continue }
        if ($line -notmatch 'watcher-launcher\.py') { continue }
        $found += $process
    }
    # The leading comma keeps an empty or one-element result an array. Callers read
    # (Get-OwnedWatcherProcess).Count; wrapping the call in @() instead would make a
    # one-element array of the array, whose Count is always 1 - which is exactly how
    # the first version of the upgrade handover waited sixty seconds for a watcher
    # that had exited in under one.
    return ,$found
}

function Get-DashboardPage {
    <#
        The page an older Dashboard window was opened on, read from its command line: the one thing a window that does
        not answer an update's request says about where it is. Only the words its own reopen takes for a page
        (`--page=<name>`, and `--settings`, the older spelling); '' where it says none, and it opens on the Overview.
    #>
    param([string]$CommandLine)
    $page = ''
    foreach ($word in @([regex]::Matches([string]$CommandLine, '"([^"]*)"|(\S+)') |
                        ForEach-Object { if ($_.Groups[1].Success) { $_.Groups[1].Value } else { $_.Groups[2].Value } })) {
        if ($word -cmatch '^--page=(overview|pending|history|statistics|diagnostics|settings)$') { $page = $Matches[1] }
        elseif ($word -ceq '--settings') { $page = 'settings' }
    }
    return $page
}

function Test-DashboardAnswered {
    <#
        Whether a Dashboard window answered an update's request: it wrote where it was and is closing itself
        (reopen-after-update-<its process id>.txt), or it wrote that it keeps unsaved Settings changes and stays open
        (update-unsaved-<its process id>.txt, gui/WindowReopen.cs). A window from before v0.6.16 never writes either.
    #>
    param([int]$ProcessId)
    $config = Join-Path $InstallHome 'config'
    foreach ($name in @('reopen-after-update-', 'update-unsaved-')) {
        if (Test-Path -LiteralPath (Join-Path $config ($name + $ProcessId + '.txt')) -PathType Leaf) { return $true }
    }
    return $false
}

function Test-DashboardUnsaved {
    param([int]$ProcessId)
    return (Test-Path -LiteralPath (Join-Path (Join-Path $InstallHome 'config') ('update-unsaved-' + $ProcessId + '.txt')) -PathType Leaf)
}

function Close-DashboardWindow {
    <#
        The fallback for a window that did not answer: its own close, as a person closes it - WM_CLOSE to its main
        window (Process.CloseMainWindow), which every Dashboard before v0.6.16 answers by closing. Never ended from
        outside. False where it has no window to be asked.
    #>
    param([int]$ProcessId)
    try {
        $process = [System.Diagnostics.Process]::GetProcessById($ProcessId)
        try { return [bool]$process.CloseMainWindow() } finally { $process.Dispose() }
    } catch { return $false }
}

function Close-OwnedDashboard {
    <#
        Asks this installation's open Dashboard windows to close, and says how it went: before an update or a repair
        replaces the files they run, and before an uninstall removes them.

        Each window is asked through its own close (gui/WindowReopen.cs): the event named after the installation
        (Get-UpdateEventName). A window of this version answers at once - it writes where it was and closes, or writes
        that it keeps unsaved Settings changes and stays open. A window of an earlier version does not listen for the
        event and answers nothing: most updates come from v0.6.15, and such a window kept the update waiting a minute
        and was then said to have unsaved changes it never had (v0.6.16 acceptance). So a window that has not answered
        in $AnswerSeconds is closed as a person closes it (Close-DashboardWindow), and opens again on the new version
        (Open-ClosedDashboard) on the page its command line names, else the Overview.

        Nothing is ended by force. Returns Unsaved - the windows that answered that they keep unsaved changes - and
        Stuck - the windows still open that did not say so, which could not be asked or did not close - and
        Fallback, the page of each window closed by the fallback ('' for the Overview), which is also kept for
        Open-ClosedDashboard. Sets $script:DashboardsAskedAt, so the windows open again on every way out.
    #>
    param([int]$AnswerSeconds = 10, [int]$CloseSeconds = 20)
    $result = @{ Unsaved = 0; Stuck = 0; Fallback = @() }
    if ((Get-OwnedDashboardProcess).Count -eq 0) { return $result }
    $config = Join-Path $InstallHome 'config'
    # An answer an earlier run left is no answer to this one.
    foreach ($stale in @(Get-ChildItem -LiteralPath $config -File -Filter 'update-unsaved-*.txt' -ErrorAction SilentlyContinue)) {
        $null = Remove-OwnedItem $stale.FullName
    }
    $script:DashboardsAskedAt = [DateTime]::UtcNow
    $closeEvents = @()
    foreach ($root in @($InstallHome, $OwnedHome) | Select-Object -Unique) {
        try {
            $closeEvent = New-Object System.Threading.EventWaitHandle($false,
                [System.Threading.EventResetMode]::ManualReset, (Get-UpdateEventName $root))
            [void]$closeEvent.Set()
            $closeEvents += $closeEvent
        } catch { }
    }
    $fallback = @()
    # Each list is taken whole before it is read: Get-OwnedDashboardProcess hands back one array (its leading comma),
    # which a pipeline or @() would take as a single item.
    try {
        # The answers: every window closed, or said why it stays.
        # Every wait here is timed by a Stopwatch: a clock set back would stretch one that reads the time of day.
        $clock = [Diagnostics.Stopwatch]::StartNew()
        while ($clock.Elapsed.TotalSeconds -lt $AnswerSeconds) {
            $windows = Get-OwnedDashboardProcess
            $silent = @($windows | Where-Object { -not (Test-DashboardAnswered $_.ProcessId) })
            if ($silent.Count -eq 0) { break }
            Start-Sleep -Milliseconds 250
        }
        # The fallback, for each window that said nothing.
        $windows = Get-OwnedDashboardProcess
        foreach ($process in $windows) {
            if (Test-DashboardAnswered $process.ProcessId) { continue }
            if (Close-DashboardWindow $process.ProcessId) {
                $fallback += @{ Id = [int]$process.ProcessId; Page = (Get-DashboardPage $process.CommandLine) }
            }
        }
        # Every window but one that keeps unsaved changes closes now, and its bridge with it.
        $clock = [Diagnostics.Stopwatch]::StartNew()
        while ($clock.Elapsed.TotalSeconds -lt $CloseSeconds) {
            $windows = Get-OwnedDashboardProcess
            $open = @($windows | Where-Object { -not (Test-DashboardUnsaved $_.ProcessId) })
            if ($open.Count -eq 0) { break }
            Start-Sleep -Milliseconds 250
        }
    } finally {
        foreach ($closeEvent in $closeEvents) { [void]$closeEvent.Reset(); $closeEvent.Dispose() }
    }
    $still = Get-OwnedDashboardProcess
    $stillIds = @($still | ForEach-Object { [int]$_.ProcessId })
    $result.Unsaved = @($still | Where-Object { Test-DashboardUnsaved $_.ProcessId }).Count
    $result.Stuck = $still.Count - $result.Unsaved
    $result.Fallback = @($fallback | Where-Object { $stillIds -notcontains $_.Id } | ForEach-Object { [string]$_.Page })
    $script:DashboardsFallback = $result.Fallback
    foreach ($answer in @(Get-ChildItem -LiteralPath $config -File -Filter 'update-unsaved-*.txt' -ErrorAction SilentlyContinue)) {
        $null = Remove-OwnedItem $answer.FullName
    }
    return $result
}

function Get-InstallationHolder {
    <#
        What of this installation still runs that an uninstall does not stop itself, and so would hold its files: each
        process whose program is inside the installation - a Dashboard that stayed open, the runtime python.exe one
        started, a command run by hand - but the watcher, which the uninstall's own first step stops, and this
        installation's tool launchers, which it ends before the files go, with whatever each of them started. Waits up
        to $Seconds for what is closing to have closed. Changes nothing.
    #>
    param([int]$Seconds = 10)
    $roots = @($OwnedHome, $InstallHome) | Where-Object { $_ } | Select-Object -Unique
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $all = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue)
        # Each list taken whole first: the two hand back one array (their leading comma).
        $watchers = Get-OwnedWatcherProcess
        $launchers = Get-OwnedMcpProcess -Roots @($OwnedHome)
        $spared = @($watchers | ForEach-Object { [int]$_.ProcessId }) + @($launchers | ForEach-Object { [int]$_.ProcessId })
        # And what each of those started, however deep.
        $grew = $true
        while ($grew) {
            $grew = $false
            foreach ($process in $all) {
                $id = [int]$process.ProcessId
                if ($spared -notcontains $id -and $spared -contains [int]$process.ParentProcessId) { $spared += $id; $grew = $true }
            }
        }
        $held = @()
        foreach ($process in $all) {
            $exe = [string]$process.ExecutablePath
            if (-not $exe -or [int]$process.ProcessId -eq $PID -or $spared -contains [int]$process.ProcessId) { continue }
            $near = $false
            foreach ($root in $roots) { if ($exe.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { $near = $true } }
            if ($near -and (Test-PathInside $exe $OwnedHome)) { $held += $process }
        }
        if ($held.Count -eq 0 -or $clock.Elapsed.TotalSeconds -ge $Seconds) { return ,$held }
        Start-Sleep -Milliseconds 500
    }
}

function Test-FileFree {
    # Whether nothing holds a file open: it opens for writing with no sharing, and is closed at once, unchanged. A
    # running program's own file never opens so. A file that may not be written to at all is not held by anything.
    param([string]$Path)
    try {
        $stream = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
        $stream.Dispose()
        return $true
    } catch [System.UnauthorizedAccessException] {
        return $true
    } catch {
        return $false
    }
}

function Test-AntigravityRelayHolder {
    param($Process)
    # What Antigravity itself runs of this product: the plugin's relay, and the server of its tools and panel.
    # The watcher can also run under pythonw. Match the bundled interpreter and the script each is started with.
    # Win32_Process always has CommandLine; it is empty where the process cannot be read.
    return ($Process.ExecutablePath -ieq (Join-Path $RunDir 'pythonw.exe') -and
            [string]$Process.CommandLine -match ('^\s*(?:"[^"]+"|\S+)\s+-I\s+-B\s+(?:"run_relay\.py"|run_relay\.py|' +
                '"?-X"?\s+"?disable-remote-debug"?\s+(?:"[^"]+\\mcp\\run_mcp\.py"|\S+\\mcp\\run_mcp\.py))(?:\s|$)'))
}

function Get-UninstallBlocker {
    <#
        What would stop an uninstall part way, found before anything is removed. The v0.6.16 acceptance's uninstall
        ran with the Dashboard open: the watcher, the sign-in start, the Start menu entry and the plugin went, and
        then the program files could not - the Dashboard and the runtime python.exe it started held them - and it
        stopped with half a product left. So the Dashboard is asked to close first, as an update asks it
        (Close-OwnedDashboard), and then what still runs here (Get-InstallationHolder) and each program file at the
        root that something holds are named. An empty list: nothing holds the files. Changes nothing but the windows
        asked to close, and the records they wrote.

        A window asked so writes where it was for the installer to open it again (reopen-after-update-<its process
        id>.txt) - as it does for an update, for it cannot tell the two apart. An uninstall opens nothing again, so
        each record is removed here, once the windows have answered: the v0.6.17 acceptance's keep-data uninstall left
        one in config\, which the uninstall keeps, and the reinstall after it, which is no update, never swept it.
    #>
    $blockers = @()
    if ((Get-OwnedDashboardProcess).Count -gt 0) {
        Step 'Closing the Dashboard so its files can be removed'
        $closed = Close-OwnedDashboard
        foreach ($record in @(Get-ChildItem -LiteralPath (Join-Path $InstallHome 'config') -File `
                                            -Filter 'reopen-after-update*.txt' -ErrorAction SilentlyContinue)) {
            $null = Remove-OwnedItem $record.FullName
        }
        if ($closed.Unsaved -gt 0) { $blockers += 'A Dashboard window has unsaved Settings changes: save or undo them, then close it.' }
        if ($closed.Stuck -gt 0) { $blockers += 'A Dashboard window could not be closed: close it.' }
        if ($blockers.Count -eq 0) { Ok 'The Dashboard closed' }
    }
    if ($blockers.Count -eq 0) {
        $holders = Get-InstallationHolder
        foreach ($process in $holders) {
            if (Test-AntigravityRelayHolder $process) {
                $blockers += 'Close Antigravity to release the plugin files, then run this uninstaller again.'
            } else {
                $blockers += ([string]$process.Name + ' (process ' + $process.ProcessId + ') is running ' + $process.ExecutablePath)
            }
        }
    }
    foreach ($file in @('AntigravityAutoResumeSettings.exe', 'antigravity-auto-resume.ico')) {
        $path = Join-Path $OwnedHome $file
        if ((Test-Path -LiteralPath $path -PathType Leaf) -and -not (Test-FileFree $path)) { $blockers += ($path + ' is in use.') }
    }
    return ,$blockers
}

function Invoke-AntigravityPlugin {
    param([string]$Interpreter, [string]$SetupScript, [string]$Action, [switch]$Force)
    $argv = @('-X', 'disable-remote-debug', '-I', '-B', $SetupScript, 'antigravity-plugin', $Action)
    if ($Force) { $argv += '--force' }
    $line = (($argv | ForEach-Object { Quote-Argument $_ }) -join ' ')
    $out = [IO.Path]::GetTempFileName()
    $err = [IO.Path]::GetTempFileName()
    try {
        if ($script:ProgressLines -and $Action -ceq 'install') { $env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES = '1' }
        $process = Start-Process -FilePath $Interpreter -ArgumentList $line -NoNewWindow -Wait -PassThru `
                   -RedirectStandardOutput $out -RedirectStandardError $err
        foreach ($log in @($out, $err)) {
            Get-Content -LiteralPath $log -Encoding UTF8 | ForEach-Object { Write-Host ('    ' + $_) }
        }
        return $process.ExitCode
    } catch {
        Warn ('Could not run Antigravity plugin setup: ' + $_.Exception.Message)
        return 1
    } finally {
        $env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES = $null
        Remove-Item -Force -ErrorAction SilentlyContinue -LiteralPath $out, $err
    }
}

function Remove-OwnedItem {
    <#
        Delete one path, but only after re-proving it lies inside the verified root.

        $OwnedHome is set once, from the engine's own provenance check, and is the
        canonical path - so this is not a second ownership rule, it is the confinement
        half of the same one. Re-checking each target rather than trusting the loop that
        produced it is what stops a junction inside the installation from redirecting a
        recursive delete somewhere else between the check and the deletion.

        Returns $true when the path is gone afterwards.
    #>
    param([string]$Path)
    if ([string]::IsNullOrWhiteSpace($OwnedHome)) {
        Warn ('Refusing to delete ' + $Path + ': the installation root was never verified.')
        return $false
    }
    if (-not (Test-PathInside $Path $OwnedHome)) {
        Warn ('Refusing to delete ' + $Path + ': it is outside the verified installation.')
        return $false
    }
    Remove-Item -LiteralPath $Path -Recurse -Force -ErrorAction SilentlyContinue
    return (-not (Test-Path -LiteralPath $Path))
}

# How much of a step is done, for the setup window's bar: `progress: <step> <done>/<total>`, an English line of its own
# that the window reads and keeps out of the log it shows (gui/InstallerFlow.cs, InstallerProgress). Only when the
# window asked for it with ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES=1 ($script:ProgressLines, read once after the outside
# gate): Install.cmd's console, the CI logs and every other caller see exactly what they always did. Real counts only,
# never a guess, and at most one line per whole percent of the step, so the pipe is not flooded.
function Progress {
    param([string]$Step, [int]$Done, [int]$Total)
    if (-not $script:ProgressLines -or $Total -le 0) { return }
    # Read through Get-Variable: the bootstrap runs this script under Set-StrictMode 2.0, where reading a variable
    # never set throws (v0.6.18's installer audit: every Dashboard update failed and rolled back).
    $said_table = Get-Variable -Name ProgressSaid -Scope Script -ValueOnly -ErrorAction SilentlyContinue
    if ($null -eq $said_table) { $script:ProgressSaid = @{} }
    $count = [Math]::Max(0, [Math]::Min($Done, $Total))
    $percent = [int][Math]::Floor(100 * $count / $Total)
    # Nothing for a share below one percent: the bar stands at the step's milestone already.
    $said = 0
    if ($script:ProgressSaid.ContainsKey($Step)) { $said = $script:ProgressSaid[$Step] }
    if ($percent -le $said) { return }
    $script:ProgressSaid[$Step] = $percent
    Write-Host ('  progress: ' + $Step + ' ' + $count + '/' + $Total)
}

function Get-PayloadTree {
    <#
        Every folder and file under Source, each with where it goes under Destination ({ From; To; Folder }):
        what the copy of the program files copies, one file at a time so the setup window's bar can follow it
        (Progress). Hidden and system ones too, as `Copy-Item -Recurse -Force` took them.
    #>
    param([string]$Source, [string]$Destination)
    $base = (Get-Item -LiteralPath $Source -Force -ErrorAction Stop).FullName.TrimEnd('\')
    foreach ($item in @(Get-ChildItem -LiteralPath $base -Recurse -Force -ErrorAction Stop)) {
        @{ From = $item.FullName
           To = (Join-Path $Destination $item.FullName.Substring($base.Length + 1))
           Folder = [bool]$item.PSIsContainer }
    }
}

function Get-ChosenPython {
    <#
        python.exe of the Python a person chose in the advanced edition, or $null: runtimes\chosen.json names a version
        of 3.N.M's shape whose folder holds python.exe, neither folder a link (src/antigravity_auto_resume/chosen_runtime.py
        reads the same record). For the compile below alone: a Python named here that cannot run is a compile that
        fails, and nothing else.
    #>
    # Read through Get-Variable, as Progress reads its own (Set-StrictMode 2.0 throws on a variable never set).
    $runtimes = Get-Variable -Name ChosenRuntimes -ValueOnly -ErrorAction SilentlyContinue
    if ([string]::IsNullOrEmpty($runtimes)) { return $null }
    $item = Get-Item -LiteralPath (Join-Path $runtimes 'chosen.json') -Force -ErrorAction SilentlyContinue
    if (-not $item -or $item.PSIsContainer -or $item.Length -gt 4096) { return $null }
    try { $version = [string](([IO.File]::ReadAllText($item.FullName) | ConvertFrom-Json).version) } catch { return $null }
    if ($version -cnotmatch '^3\.[1-9][0-9]\.(0|[1-9][0-9]{0,2})$') { return $null }
    $folder = Join-Path $runtimes $version
    foreach ($dir in @($runtimes, $folder)) {
        $seen = Get-Item -LiteralPath $dir -Force -ErrorAction SilentlyContinue
        if (-not $seen -or -not $seen.PSIsContainer -or ($seen.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return $null }
    }
    $exe = Join-Path $folder 'python.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { return $null }
    return $exe
}

function Get-CompilePythons {
    <#
        Every Python that will import the program just copied, each once: the bundled one (setup, the launcher, the
        Dashboard's bridge where nothing is chosen) and, in the advanced edition, the chosen one (the bridge and the
        watcher's child). Each keeps its own compiled files (__pycache__\<module>.cpython-3NN.pyc).
    #>
    param([string]$Edition)
    $bundled = [string](Get-Variable -Name Python -ValueOnly -ErrorAction SilentlyContinue)
    $found = @()
    if ($bundled) { $found += $bundled }
    if ($Edition -eq 'advanced') {
        $chosen = Get-ChosenPython
        if ($chosen -and -not [string]::Equals($chosen, $bundled, [StringComparison]::OrdinalIgnoreCase)) { $found += $chosen }
    }
    return ,$found
}

function Invoke-Precompile {
    <#
        Compiles every module under Source once for each of Pythons, counted in the setup window's bar as the rest of the
        "files" step (Progress): `Before` of `Total` are done already, and each Python adds Sources.

        v0.6.24: the archive carries no compiled files (build/make_release.py), so the first process to import the
        program after an update compiled every module it imported before it could answer. Measured on a scratch copy
        of the advanced edition: the Dashboard's first answer 9 to 10 s from its bridge's start, 2 to 3 s once its
        Python had compiled the tree; the v0.6.23 final's acceptance saw the reopened Dashboard on Loading... for
        13.7 s after an update over a stopped watcher, whose chosen Python had compiled nothing yet. Done here, once,
        while the person is watching a step that counts it, the Dashboard and the watcher start on compiled files.

        Only speed rides on it: a Python that cannot be started, a module that does not compile, a run cut short - each
        leaves those modules to be compiled by whoever imports them first, as before, and the count goes on to that
        Python's share. Nothing it prints is read but its count: one line a module.
    #>
    param([string[]]$Pythons, [string]$Source, [int]$Sources, [int]$Before, [int]$Total)
    # One line, with no quote marks: Windows PowerShell 5.1 passes a native program's argument's inner quotes on
    # unescaped. chr(42)+chr(46)+chr(112)+chr(121) is *.py. Eight at a time: most of a module's time is writing its
    # compiled file (measured: 2 s of compiling and 4 s of writing for the advanced tree's 394 modules), which another
    # thread's compile waits for no longer - 3.3 s in place of 5 to 6.6 s. Each module is said once it is written, in
    # order.
    $code = 'import sys,pathlib,compileall,concurrent.futures as c;[print(r,flush=True) for r in ' +
            'c.ThreadPoolExecutor(8).map(lambda f:compileall.compile_file(str(f),quiet=2),' +
            'sorted(pathlib.Path(sys.argv[1]).rglob(chr(42)+chr(46)+chr(112)+chr(121))))]'
    $done = $Before
    foreach ($interpreter in @($Pythons)) {
        $start = $done
        $clock = [Diagnostics.Stopwatch]::StartNew()
        if (Test-Path -LiteralPath $interpreter -PathType Leaf) {
            try {
                & {
                    # A line the interpreter writes to stderr is never a terminating error here (v0.6.23 audit, N4).
                    $ErrorActionPreference = 'Continue'
                    & $interpreter -X disable-remote-debug -I -c $code $Source 2>$null | ForEach-Object {
                        # $done here is this block's own copy, from the count so far.
                        if ($done -lt $start + $Sources) { $done++; Progress 'files' $done $Total }
                    }
                }
            } catch { $null = $_ }
        }
        $done = $start + $Sources
        Progress 'files' $done $Total
        # The folder's name alone - runtime, or the chosen version - never the path with the person's name in it.
        Write-Host ('  Compiled the program for ' + (Split-Path -Leaf (Split-Path -Parent $interpreter)) + ' (' +
                    $clock.Elapsed.TotalSeconds.ToString('0.0', [Globalization.CultureInfo]::InvariantCulture) + ' s)')
    }
}

# The proof that a folder is ours (config.OWNER_MARKER), and the note that an uninstall got as far as its
# program files: from then on nothing is left to ask the engine, which goes with them.
$OwnerMarker = '.owned-by-antigravity-auto-resume'
$RemovalNote = '.antigravity-auto-resume-removing'

function Test-OrdinaryFile {
    # A plain file, not a folder and not a link.
    param([string]$Path)
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    return [bool]($item -and -not $item.PSIsContainer -and -not ($item.Attributes -band [IO.FileAttributes]::ReparsePoint))
}

function Write-RemovalFile {
    # $Name at the root, unless it is there. Whether it is there afterwards.
    param([string]$Name, [string]$Text)
    $path = Join-Path $OwnedHome $Name
    if (Test-OrdinaryFile $path) { return $true }
    try {
        $stream = [IO.File]::Open($path, 'CreateNew', 'Write', 'None')
        try {
            $bytes = [Text.Encoding]::ASCII.GetBytes($Text + "`r`n")
            $stream.Write($bytes, 0, $bytes.Length)
            $stream.Flush($true)
        } finally { $stream.Dispose() }
        return $true
    } catch { return $false }
}

function Get-MissingWatcherFile {
    # What our Python watcher needs to run: pythonw.exe, python.exe, the runtime DLLs, the standard library zip,
    # its ._pth file, the watcher launcher and setup script. Returns the first missing, empty, folder or link path
    # relative to $Root, or $null when every one is a whole ordinary file.
    param([string]$Root)
    $runtime = Join-Path $Root 'runtime'
    $required = @('runtime\python.exe', 'runtime\pythonw.exe', 'runtime\python3.dll',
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
        $file = Get-Item -LiteralPath (Join-Path $Root $name) -Force -ErrorAction SilentlyContinue
        if ($null -eq $file -or $file.PSIsContainer -or
            ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.Length -eq 0) {
            return $name
        }
    }
    return $null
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

function Set-InstallTag {
    param([string]$App = $AppDir)
    $tag = Join-Path $App '.antigravity-auto-resume-installing'
    if (-not (Test-Path -LiteralPath $tag -PathType Leaf)) {
        [IO.File]::Open($tag, 'CreateNew').Dispose()
    }
}

function Save-PendingInstall {
    # The install mutex is held. Publish atomically before stopping a watcher or moving
    # anything. The copy journal cannot do this job: it ends before setup even starts.
    param([string]$From, [bool]$Running, [string]$Version)
    if (-not $From) { $From = 'first' }
    if ($Version -cnotmatch '\A[0-9A-Za-z.+-]*\z') { $Version = '' }
    $watch = if ($Running) { 'running' } else { 'stopped' }
    $signin = if ($SkipStartup) { 'off' } else { 'on' }
    $temp = $pendingPath + '.writing'
    if (Test-Path -LiteralPath $temp) { [IO.File]::Delete($temp) }
    $stream = [IO.File]::Open($temp, 'CreateNew', 'Write', 'None')
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes("$From $watch $signin $Version")
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Flush($true)
    } finally { $stream.Dispose() }
    # The record first, its tag after: a complete tree without the tag makes a record void, so a run cut short between
    # the two leaves a finished installation. The other way round the tag made a stale record true again.
    if (Test-Path -LiteralPath $pendingPath) { [IO.File]::Replace($temp, $pendingPath, [System.Management.Automation.Language.NullString]::Value) }
    else { [IO.File]::Move($temp, $pendingPath) }
    if (Test-Path -LiteralPath $AppDir) { Set-InstallTag }
}

function Complete-InstallRecord {
    # The root record is authoritative. Losing power before the second delete
    # leaves only a harmless tag, which the next replacement takes away.
    if (Test-Path -LiteralPath $pendingPath -PathType Leaf) { [IO.File]::Delete($pendingPath) }
    if ((Test-Path -LiteralPath $installTag -PathType Leaf) -and -not (Remove-OwnedItem $installTag)) {
        Warn 'A temporary installation tag could not be removed.'
    }
}

# The record of the "Run at Windows sign-in" choice an uninstall that keeps the data leaves beside edition-left.txt
# (gui/InstallerFlow.cs SignInLeftFile and SignInLeftAt read it).
$SignInLeftName = 'sign-in-left.txt'

function Save-SignInLeft {
    <#
        After an uninstall that keeps the data: whether this installation started at Windows sign-in, as `on` or `off`
        in config\sign-in-left.txt, so the setup window of a reinstall over the kept data starts its switch from it
        rather than on (the choice lived only in the Run value the uninstall removes). Read from what the engine's
        uninstall said: its `removed:` line names the login autostart value only where the value was this
        installation's; an uninstall that said no `removed:` line leaves no record, for nothing is known. Only into a
        config folder inside the installation that is no link; one that cannot be written leaves no record, and the
        switch starts on as before.
    #>
    param([string[]]$Said, [string]$Config)
    $lines = @($Said | ForEach-Object { ([string]$_).Trim() })
    $removed = @($lines | Where-Object { $_.StartsWith('removed: ') })
    if ($removed.Count -eq 0) { return }
    $folder = Get-Item -LiteralPath $Config -Force -ErrorAction SilentlyContinue
    if (-not $folder -or -not $folder.PSIsContainer -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return }
    if ($OwnedHome -and -not (Test-PathInside $folder.FullName $OwnedHome)) { return }
    # Nothing is known where the Run key could not be read, or where the value there starts another installation - this
    # one's own choice went with it. An `off` that nobody chose would keep a later installation from starting.
    if (@($lines | Where-Object { $_ -clike "warning: Cannot read the current user's Run key*" -or
                                  $_ -clike 'kept the login autostart value*' }).Count -gt 0) { return }
    $on = @($removed | Where-Object { $_ -like '*login autostart value*' }).Count -gt 0
    # A retry cannot remove the Run value a second time. Successful setup clears this note,
    # so an existing choice belongs to this removal - the engine's own `on` too, written before it takes the value away.
    if (Test-Path -LiteralPath (Join-Path $folder.FullName $SignInLeftName)) { return }
    $word = if ($on) { 'on' } else { 'off' }
    try { [IO.File]::WriteAllText((Join-Path $folder.FullName $SignInLeftName), ($word + "`r`n")) } catch { }
}

function Get-SignInLeft {
    # What Save-SignInLeft wrote: 'on', 'off', or $null where there is no such record that can be read, as
    # gui/InstallerFlow.cs SignInLeftAt reads it.
    $path = Join-Path (Join-Path $InstallHome 'config') $SignInLeftName
    $item = Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
    if (-not $item -or $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $item.Length -gt 64) { return $null }
    try { $word = ([IO.File]::ReadAllText($item.FullName)).Trim() } catch { return $null }
    if ($word -ceq 'on' -or $word -ceq 'off') { return $word }
    return $null
}

function Remove-SignInLeft {
    <#
        The sign-in record an earlier uninstall left (Save-SignInLeft), once an installation has been set up again: the
        window that started this run has read it, and the next uninstall writes its own.
    #>
    $path = Join-Path (Join-Path $InstallHome 'config') $SignInLeftName
    if (Test-Path -LiteralPath $path -PathType Leaf) { $null = Remove-OwnedItem $path }
}

function Invoke-Setup {
    # The command's stdout must not leak into the return value: a bare call would make
    # the function return every printed line AND the exit code as an array, and any
    # comparison against 0 would then be true no matter how well setup went.
    param([string[]]$Arguments, [string]$Interpreter = '', [string]$SetupScript = '')
    $python = if ($Interpreter) { $Interpreter } else { $Python }
    $setup = if ($SetupScript) { $SetupScript } else { Join-Path $AppDir 'scripts\plugin_setup.py' }
    # The setup step and the health check count their own steps for the setup window's bar (Progress): the variable
    # is set for those two calls alone, as the other hints to setup are.
    $counted = $script:ProgressLines -and @($Arguments).Count -gt 0 -and
               (@($Arguments)[0] -ceq 'setup' -or @($Arguments)[0] -ceq 'doctor')
    if ($counted) { $env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES = '1' }
    # Setup's exit code decides, never its stderr. Run outside another app, this script's streams are merged
    # (Get-OutsideSource: `*>&1`), and Windows PowerShell then makes each stderr line of a native program a
    # NativeCommandError, which this script's 'Stop' made terminating: setup's `error: ...` line stopped setup half way
    # and failed the install (v0.6.18 installer audit, R1). For this call alone; the bootstrap's Invoke-InstalledSetup
    # does the same.
    $ErrorActionPreference = 'Continue'
    # Failed until the interpreter says otherwise: a python.exe that cannot be started leaves $LASTEXITCODE as the last
    # native call set it, and this returned that - a setup step that never ran read as success (v0.6.23 audit, N5).
    $global:LASTEXITCODE = 1
    # -X disable-remote-debug, before anything else, wherever this script runs the bundled interpreter: remote debugging
    # off (PEP 768, Python 3.14; src/antigravity_auto_resume/startup.py, NO_REMOTE_DEBUG).
    # v0.6.26: and its lines kept, for the last word to repeat one (the health check's problem line). The log this
    # relays into is English, whatever the stored or Windows language is (v0.6.26): setup's summary block too.
    $script:SetupLines = New-Object System.Collections.Generic.List[string]
    $env:ANTIGRAVITY_AUTO_RESUME_SETUP_ENGLISH = '1'
    try { & $python -X disable-remote-debug $setup @Arguments | ForEach-Object { $script:SetupLines.Add([string]$_); Write-Host ('    ' + $_) } }
    finally {
        $env:ANTIGRAVITY_AUTO_RESUME_SETUP_ENGLISH = $null
        if ($counted) { $env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES = $null }
    }
    return $LASTEXITCODE
}

function Invoke-EnterEdition {
    # Tell the archive's advanced plug to turn off every feature an earlier advanced installation left on,
    # before any file of the advanced edition is copied into the installation home.
    return (Invoke-Setup @('enter-edition', 'standard') -Interpreter $claimPython -SetupScript $claimer)
}

function Set-DesktopShortcut {
    <#
        The shortcut on the Desktop, where this run was asked about it: -DesktopShortcut or -NoDesktopShortcut, from the
        command line (the setup window's box is on its Finish page and asks the installed engine itself, once this run is
        over). Asked about nothing - -Silent alone, as winget runs it, and every update - it is left as it
        is. Either way it decides nothing: one that cannot be written is said (InstallerFlow reads these two lines for
        the Finish page), and the run goes on and ends as it would have.
    #>
    if (-not $DesktopShortcut -and -not $NoDesktopShortcut) { return }
    $word = if ($DesktopShortcut) { 'make' } else { 'remove' }
    try { $code = Invoke-Setup @('desktop-shortcut', $word) } catch { $code = 1 }
    if ($code -eq 0) {
        if ($DesktopShortcut) { Ok 'The shortcut on the Desktop is there' } else { Ok 'No shortcut of this installation is on the Desktop' }
    } elseif ($code -eq 3) {
        Warn 'Another shortcut with the same name is on the Desktop. It was left as it is, and none was made.'
    } else {
        Warn 'The desktop shortcut could not be changed. Everything else went on as usual.'
    }
}

function Install-KeptUninstaller {
    <#
        Keep a copy of this script in the installation, for the entry in Add or remove programs.

        The archive's own Uninstall.cmd is gone once a setup program has run: it unpacks the
        archive into a temporary folder and removes it. Windows' list of installed programs, and
        `winget uninstall` with it, runs a command line, so there has to be a file for that command
        to name. This script is that file - uninstalling is its -Uninstall branch, which asks the
        installed engine about the installation and needs nothing else from the archive.

        One file, in a folder of the installation's own, written beside its name and moved into
        place so a copy cut short is never the one that runs. A link or a junction where the
        folder should be is not followed and not replaced: the path is refused unless it resolves
        inside the verified root, the confinement every other write in this file keeps.

        Returns $true when the copy is there afterwards.
    #>
    param([string]$Source)
    $folder = Join-Path $OwnedHome 'uninstall'
    $target = Join-Path $folder 'install.ps1'
    if (-not (Test-PathInside $target $OwnedHome)) {
        Warn ('Not keeping an uninstaller: ' + $folder + ' is outside the verified installation.')
        return $false
    }
    $existing = Get-Item -LiteralPath $folder -Force -ErrorAction SilentlyContinue
    if ($existing -and (-not $existing.PSIsContainer -or $existing.LinkType)) {
        Warn ('Not keeping an uninstaller: ' + $folder + ' is not an ordinary folder.')
        return $false
    }
    if ((Resolve-Canonical $Source) -eq (Resolve-Canonical $target)) { return $true }
    $temp = $target + '.writing'
    try {
        if (-not $existing) { New-Item -ItemType Directory -Path $folder -ErrorAction Stop | Out-Null }
        Copy-Item -LiteralPath $Source -Destination $temp -Force -ErrorAction Stop
        Move-Item -LiteralPath $temp -Destination $target -Force -ErrorAction Stop
    } catch {
        Warn ('Could not keep an uninstaller: ' + $_.Exception.Message)
        $null = Remove-OwnedItem $temp
        return $false
    }
    return $true
}

function Test-DefaultHome {
    <#
        True when the installation root $Root is the ordinary one, `.antigravity-auto-resume` in the profile $Profile.

        The kept uninstaller (Install-KeptUninstaller), and with it the entry in Add or remove programs, is for the
        ordinary home. Whether ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME is set does not say which home this is: the Dashboard sets
        it to its own root for every update it starts (gui/DashboardMaintenance.cs, StartBootstrap), and that root is
        the ordinary home nearly always. Read as "set means moved", every update from the Dashboard kept no uninstaller,
        so no entry was ever written after one, and Repair could not add it (GitHub #43). So the root this run really
        installed is compared with the ordinary one.

        Both go through Resolve-Canonical, so one place has one spelling: a different case (the compare ignores it), a
        trailing separator, `.` and `..`, forward slashes, a `\\?\` prefix, an 8.3 short name (Windows PowerShell's
        GetFullPath gives the long name of a path that exists, and both exist here) and a junction are all the same
        folder. Environment variables are not expanded, on purpose: $InstallHome takes the variable as it is written, so
        a `%USERPROFILE%` in it names another folder, and $Root is the folder the files went to - which is what decides.
    #>
    param([string]$Root, [string]$Profile)
    if ([string]::IsNullOrWhiteSpace($Root) -or [string]::IsNullOrWhiteSpace($Profile)) { return $false }
    $ordinary = Resolve-Canonical (Join-Path $Profile '.antigravity-auto-resume')
    $here = Resolve-Canonical $Root
    if (-not $ordinary -or -not $here) { return $false }
    return [string]::Equals($ordinary, $here, [StringComparison]::OrdinalIgnoreCase)
}

function Protect-RelocatedHome {
    <#
        An installation root outside the person's profile $Profile (ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME) given an access list of
        its own: the person, SYSTEM and Administrators, full control, inherited by everything under it, and nothing
        inherited from above. A folder made under a drive root takes the root's `Authenticated Users: Modify`, and every
        other account on the PC could then replace the launcher, the program or the runtime that run as the person at
        each sign-in (v0.6.18 security review, R2). Inside the profile nothing changes: the profile is the person's own.

        Chosen over refusing such a home: an installation already relocated keeps working and is made private on its next
        update or repair, and nothing the person can do there today is taken away. Where the drive keeps no access list
        (FAT, exFAT) or the list cannot be written, it says so and goes on. Returns 'profile', 'protected' or 'failed'.
    #>
    param([string]$Root, [string]$Profile)
    if (-not [string]::IsNullOrWhiteSpace($Profile) -and (Test-PathInside $Root $Profile)) { return 'profile' }
    try {
        $person = [Security.Principal.WindowsIdentity]::GetCurrent().User
        $system = New-Object Security.Principal.SecurityIdentifier 'S-1-5-18'
        $administrators = New-Object Security.Principal.SecurityIdentifier 'S-1-5-32-544'
        $acl = New-Object Security.AccessControl.DirectorySecurity
        $acl.SetAccessRuleProtection($true, $false)
        $inherit = [Security.AccessControl.InheritanceFlags]'ContainerInherit, ObjectInherit'
        foreach ($who in @($person, $system, $administrators)) {
            $acl.AddAccessRule((New-Object Security.AccessControl.FileSystemAccessRule(
                $who, [Security.AccessControl.FileSystemRights]::FullControl, $inherit,
                [Security.AccessControl.PropagationFlags]::None, [Security.AccessControl.AccessControlType]::Allow)))
        }
        (New-Object IO.DirectoryInfo $Root).SetAccessControl($acl)
        return 'protected'
    } catch {
        Warn ('The installation folder outside your profile could not be made private to you: ' + $_.Exception.Message)
        Write-Host '       Other accounts on this PC may be able to change its files. Install into your profile, or'
        Write-Host '       give the folder an access list that lets only you, SYSTEM and Administrators change it.'
        return 'failed'
    }
}

function Read-UninstallEntry {
    # The two values that say whose an entry in Add or remove programs is, or $null when there is none. The only
    # read of the registry in this file, and one of the two calls into it (Remove-UninstallEntry is the other);
    # tests stand in for both, so none of them reaches the real one.
    param([string]$Name)
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Uninstall\' + $Name)
    if ($null -eq $key) { return $null }
    try {
        return @{ InstallLocation = [string]$key.GetValue('InstallLocation'); UninstallString = [string]$key.GetValue('UninstallString') }
    } finally { $key.Close() }
}

function Remove-UninstallEntry {
    param([string]$Name)
    [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey('Software\Microsoft\Windows\CurrentVersion\Uninstall\' + $Name, $false)
}

function Remove-OwnUninstallEntry {
    <#
        Take this installation's entry in Add or remove programs away, and nobody else's.

        Called once, after every removal has succeeded: until then a failed uninstall stays listed, and the
        entry's own command is what runs it again. The engine writes the entry (src/antigravity_auto_resume/
        addremove.py) and would remove it too, early, in its own uninstall step; it is told not to
        (ANTIGRAVITY_AUTO_RESUME_KEEP_ENTRY) so that this is the only place it goes.

        An entry is this installation's when it is installed at this root and its command runs this root's
        kept uninstaller - the engine's own rule, in the same two conditions (addremove.owned): one of the
        command's arguments after the program it starts is the kept script. Both forms the engine writes are
        that: PowerShell's `-File "<root>\uninstall\install.ps1"`, and since v0.6.16 the installation's own
        program, `"<root>\AntigravityAutoResumeSettings.exe" "--uninstall" "<root>\uninstall\install.ps1"`, which
        the first version of this read only as the first and so left behind after every uninstall. One of the
        two fixed names, which differ by edition and never exist together; an entry that says anything else is
        left as it is.
    #>
    param([string]$Root)
    $kept = Resolve-Canonical (Join-Path (Join-Path $Root 'uninstall') 'install.ps1')
    foreach ($name in @('AntigravityAutoResume', 'AntigravityAutoResumeAdvanced')) {
        try {
            $entry = Read-UninstallEntry $name
            if ($null -eq $entry) { continue }
            $here = (Resolve-Canonical $entry.InstallLocation) -eq (Resolve-Canonical $Root)
            $runs = $false
            # The command's words as Windows reads them: a quoted one whole, any other up to a space. The first is
            # the program it starts, and is never the script.
            $words = @([regex]::Matches([string]$entry.UninstallString, '"([^"]*)"|(\S+)') |
                       ForEach-Object { if ($_.Groups[1].Success) { $_.Groups[1].Value } else { $_.Groups[2].Value } })
            foreach ($word in @($words | Select-Object -Skip 1)) {
                if ($kept -and (Resolve-Canonical $word) -eq $kept) { $runs = $true }
            }
            if ($here -and $runs) {
                Step 'Removing the entry in Add or remove programs'
                Remove-UninstallEntry $name
            }
        } catch {
            Warn ('Could not remove the entry in Add or remove programs: ' + $_.Exception.Message)
        }
    }
}

function Remove-HomeLocks {
    <#
        -Purge: the watchers' lock files, the one thing of ours outside the installation (src/antigravity_auto_resume/win/
        homelock.py) - $Local\antigravity-auto-resume\homes\<sha256 of an installation home's path>.lock and id-<volume>-<file
        index>.lock, empty files every installation of this Windows user shares. Only files of those two names go,
        never through a link, and each folder only once it is empty. A lock another installation's watcher holds is
        open and cannot be deleted: it stays, with the folders above it, and the uninstall goes on. Says what became
        of them in one line; nothing where there is no folder.
    #>
    param([string]$Local)
    if (-not $Local) { return }
    $top = Join-Path $Local 'antigravity-auto-resume'
    $folder = Join-Path $top 'homes'
    $topItem = Get-Item -LiteralPath $top -Force -ErrorAction SilentlyContinue
    if (-not $topItem -or -not $topItem.PSIsContainer) { return }
    if ($topItem.LinkType) { Step ('Left ' + $top + ': it is a link, not followed.'); return }
    $held = 0
    $folderItem = Get-Item -LiteralPath $folder -Force -ErrorAction SilentlyContinue
    if ($folderItem -and $folderItem.PSIsContainer -and $folderItem.LinkType) {
        Step ('Left ' + $folder + ': it is a link, not followed.')
        return
    }
    if ($folderItem -and $folderItem.PSIsContainer) {
        foreach ($file in @(Get-ChildItem -LiteralPath $folder -File -Force -ErrorAction SilentlyContinue)) {
            if ($file.LinkType -or $file.Name -notmatch '^([0-9a-f]{64}|id-[0-9a-f]{8}-[0-9a-f]{16})\.lock$') { continue }
            try { [IO.File]::Delete($file.FullName) } catch { $held++ }
        }
        if (@(Get-ChildItem -LiteralPath $folder -Force -ErrorAction SilentlyContinue).Count -eq 0) {
            try { [IO.Directory]::Delete($folder) } catch { }
        }
    }
    if (@(Get-ChildItem -LiteralPath $top -Force -ErrorAction SilentlyContinue).Count -eq 0) {
        try { [IO.Directory]::Delete($top) } catch { }
    }
    if (-not (Test-Path -LiteralPath $folder)) { Step ('Removed the watchers'' lock files in ' + $folder + '.') }
    elseif ($held -gt 0) {
        Step ('Left ' + $held + ' lock file(s) in ' + $folder + ': in use by another installation''s watcher.')
    } else { Step ('Left ' + $folder + ': it holds files that are not lock files.') }
}

function Write-CopyJournal {
    <#
        Write down what is about to be moved aside, before any of it moves.

        The rollback further down only covers a failure this process survives to catch.
        A power cut between the move and the copy leaves the only complete tree under an
        `*.old-*` name - and the first thing the next run does is sweep every `*.old-*`
        directory away, so the recovery attempt is what destroys the installation. This
        file is the one thing that can tell that run the difference.

        Written atomically, because a half-written journal is worse than none: the text
        goes to a temporary name first and is then moved over the real one, so a crash
        during the write leaves either the previous journal or no journal at all.
        ConvertTo-Json, so whoever finds the file can read what happened to their
        installation without needing this script to explain it.
    #>
    param([string]$Path, [string]$Root, $Entries, [switch]$Copied)
    $moved = @()
    foreach ($entry in $Entries) {
        $moved += @{ name = $entry.src; target = $entry.dst; movedAside = $entry.aside }
    }
    # `copied` says whether the new trees were all in place when this was written: false before the copy starts, true
    # once it is done. A run that finds the journal with `copied` false knows a target that is there is half a copy,
    # not a tree to keep (v0.6.23 audit, N9); a journal without the field is an older run's and is read as before.
    $record = @{ version = 1
                 written = (Get-Date -Format 'yyyy-MM-ddTHH:mm:ssK')
                 home    = $Root
                 copied  = [bool]$Copied
                 moved   = $moved }
    $temp = $Path + '.writing'
    Set-Content -LiteralPath $temp -Value (ConvertTo-Json $record -Depth 4) -Encoding UTF8 -ErrorAction Stop
    Move-Item -LiteralPath $temp -Destination $Path -Force -ErrorAction Stop
}

function Restore-InterruptedCopy {
    <#
        Put back a program directory that an interrupted run left moved aside.

        Read before the sweep, because the sweep is the danger: a tree missing from its
        target and sitting under the aside name the journal records is the installation,
        not a leftover, and deleting it would leave nothing to install over.

        Both ends of every move are re-checked against the root this run already proved
        it owns. The journal is a file on disk like any other, and a path read out of a
        file is not permission to move something.

        Returns the aside paths the journal still accounts for, so the sweep that
        follows leaves them where they are until this run has written a complete copy.
    #>
    param([string]$Path, [string]$Root)
    $claimed = @()
    if (-not (Test-Path -LiteralPath $Path)) { return ,$claimed }
    try {
        $record = Get-Content -LiteralPath $Path -Raw -Encoding UTF8 -ErrorAction Stop | ConvertFrom-Json
    } catch {
        Warn 'An interrupted installation left a journal here that cannot be read.'
        Write-Host ('       ' + $Path)
        # An empty protected set would let the caller sweep every *.old-* tree,
        # including the only complete installation the unreadable journal described.
        # Refuse before the sweep rather than interpreting unknown as nothing to keep.
        throw 'Installation stopped before moving or sweeping anything. Preserve the journal and *.old-* folders for repair.'
    }
    if (-not $record -or -not $record.PSObject.Properties.Match('moved').Count -or
        $null -eq $record.moved -or @($record.moved).Count -eq 0) {
        throw 'The interrupted-installation journal has no usable move records. Nothing was moved or swept.'
    }
    # Validate the entire list before moving its first tree. Skipping a malformed
    # entry would give the sweep permission to delete the tree that entry described.
    foreach ($entry in @($record.moved)) {
        foreach ($field in @('name', 'target', 'movedAside')) {
            if ($null -eq $entry -or -not $entry.PSObject.Properties.Match($field).Count -or
                $entry.$field -isnot [string] -or [string]::IsNullOrWhiteSpace($entry.$field)) {
                throw 'The interrupted-installation journal contains an invalid move record. Nothing was moved or swept.'
            }
        }
    }
    $unfinished = $record.PSObject.Properties.Match('copied').Count -gt 0 -and $record.copied -eq $false
    foreach ($entry in @($record.moved)) {
        $target = $entry.target
        $aside  = $entry.movedAside
        if ([string]::IsNullOrWhiteSpace($target) -or [string]::IsNullOrWhiteSpace($aside)) { continue }
        if (-not (Test-PathInside $aside $Root) -or -not (Test-PathInside $target $Root)) {
            Warn ('The journal names a path outside this installation; ignoring it: ' + $aside)
            continue
        }
        $canonical = Resolve-Canonical $aside
        if ($canonical) { $claimed += $canonical }
        # The target being there means the copy got far enough to recreate it, so the
        # aside copy is a leftover this run will replace rather than the only one left.
        #
        # Unless the journal says the copy was not finished (`copied` false): then the target is half a copy, and the
        # aside tree is still the installation. Left as it was, the half-copied `app\src` could lack the advanced
        # package, read as the standard edition, and an agreed "change" installed the advanced edition from standard
        # with every feature off (v0.6.23 audit, N9). The half is cleared and the whole tree put back, as a failed
        # copy's own rollback does, before anything reads which edition is installed.
        if (Test-Path -LiteralPath $target) {
            if (-not $unfinished -or -not (Test-Path -LiteralPath $aside)) { continue }
            Step ('Clearing the half-copied ' + $entry.name + ' folder an interrupted installation left')
            if (-not (Remove-OwnedItem $target)) {
                Warn ('Could not clear ' + $target + '; it was left as it is, with the whole copy aside.')
                continue
            }
        }
        if (-not (Test-Path -LiteralPath $aside)) { continue }
        Step ('Putting back the ' + $entry.name + ' folder an interrupted installation left aside')
        try {
            Move-Item -LiteralPath $aside -Destination $target -ErrorAction Stop
            Ok ('Restored ' + $target)
            $claimed = @($claimed | Where-Object { $_ -ne $canonical })
        } catch {
            Warn ('Could not put ' + $aside + ' back as ' + $target + ': ' + $_.Exception.Message)
            Write-Host '       It was left exactly where it is and nothing will sweep it up.'
            Write-Host '       Close Antigravity and run this installer again.'
        }
    }
    return ,$claimed
}

Write-Host ''
Write-Host 'Antigravity Auto Resume'
Write-Host ''

if ($env:OS -ne 'Windows_NT') { Fail 'This tool targets Windows only.'; exit 1 }

# ----------------------------------------------------------------------- uninstall
if ($Uninstall) {
    # Nothing is deleted until this installation can prove the root belongs to it.
    #
    # $InstallHome comes from an environment variable, so it can point anywhere, and
    # this branch used to delete `app`, `runtime`, every `*.old-*`, and - with -Purge -
    # `config` and `logs` beneath it, with no check at all. A directory that happened to
    # contain folders with those names was indistinguishable from an installation.
    #
    # The question is answered by the engine rather than re-implemented here: `verify-home`
    # applies the same provenance rule the Python uninstall has always applied, and prints
    # the canonical root. Every deletion below is confined to that canonical path, not to
    # the string this script started from - so a junction cannot widen the target after
    # the check has passed.
    # Ask the *payload's* copy of the engine, not the installed one.
    #
    # `verify-home` arrived in v0.5.4, and this uninstaller has to work against an
    # installation made by an earlier version - where asking the installed copy gets an
    # argparse error, a non-zero exit, and a refusal to uninstall a perfectly legitimate
    # installation. The payload travels with this script and is always its own version,
    # so it can always answer. Measured, by running exactly that against a v0.5.3 tree.
    $verifier = Join-Path $Payload 'app\scripts\plugin_setup.py'
    if (-not (Test-Path -LiteralPath $verifier)) { $verifier = Join-Path $AppDir 'scripts\plugin_setup.py' }
    $interpreter = $Python
    if (-not (Test-Path -LiteralPath $interpreter)) { $interpreter = Join-Path $Payload 'runtime\python.exe' }
    # Unless an uninstall here already did what the engine does, and a restart ended it among the program files, the
    # runtime with them: its note and the proof beside it are enough to take the rest away.
    $hasVerifier = (Test-Path -LiteralPath $interpreter -PathType Leaf) -and (Test-Path -LiteralPath $verifier -PathType Leaf)
    $finishing = -not $hasVerifier -and
                 (Test-OrdinaryFile (Join-Path $InstallHome $RemovalNote)) -and
                 (Test-OrdinaryFile (Join-Path $InstallHome $OwnerMarker))
    # Refused only when neither interpreter is there: an uninstall run from the archive (Uninstall.cmd) over an
    # installation whose runtime\ an earlier run already removed still has the payload's to ask (v0.6.18 audit, R3).
    if (-not $finishing -and -not (Test-Path -LiteralPath $interpreter)) {
        Warn 'No installed runtime found here, so nothing can be verified or removed.'
        Write-Host ('       Looked in ' + $InstallHome)
        exit 1
    }
    # 'Continue' for this call: under 'Stop', Windows PowerShell 5.1 makes a native stderr line a terminating error even
    # with 2>$null, and a traceback then replaced the refusal below with a raw error (v0.6.18 installer audit, M1).
    $ErrorActionPreference = 'Continue'
    if ($finishing) { $verify = @('owned', $InstallHome); $global:LASTEXITCODE = 0 }
    else { $verify = & $interpreter -X disable-remote-debug $verifier 'verify-home' 2>$null }
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne 0) {
        Fail 'This directory is not an Antigravity Auto Resume installation, so nothing was removed.'
        Write-Host ('       ' + $InstallHome)
        Write-Host '       Refusing to delete anything here: no installation of ours has ever'
        Write-Host '       claimed this directory. If you meant a different location, set'
        Write-Host '       ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME to it and run this again.'
        exit 1
    }
    $OwnedHome = Resolve-Canonical (@($verify)[-1])
    if (-not $OwnedHome -or -not (Test-PathInside $AppDir $OwnedHome)) {
        Write-RootNotResolved -Done 'removed'
        exit 1
    }
    # Before the first removal: the Dashboard asked to close, and nothing else of this installation's left holding
    # its files (Get-UninstallBlocker). An uninstall that stops here has changed nothing, and says what holds them.
    $blockers = Get-UninstallBlocker
    if ($blockers.Count -gt 0) {
        Fail 'Antigravity Auto Resume is still in use here, so nothing was removed:'
        foreach ($line in $blockers) { Write-Host ('       ' + $line) }
        Write-Host '       Close the program holding the files, then run this uninstaller again.'
        exit 1
    }
    # The engine removes config\'s marker and runtime.json with a purge, and an installation from before the root had a
    # marker is known by those alone: stopped by a held file after that, no uninstaller would have known it again.
    # So the root says it first.
    if (-not (Write-RemovalFile $OwnerMarker 'Created by antigravity-auto-resume. Deleting this file makes `uninstall` skip this directory.')) {
        Warn 'The installation folder could not be marked as this program''s; if this uninstall stops half way, delete the folder yourself.'
    }
    if ($finishing) {
        Step 'Finishing an uninstall that was interrupted'
    } elseif ($hasVerifier) {
        Step 'Removing the watcher, autostart, notification identity and Start Menu entry'
        # Without -Purge this keeps settings and pending recoveries, which is what the
        # message at the end of this branch promises. It used to call plain `uninstall`,
        # which deletes them - so a reinstall silently lost everything that was waiting.
        $setupArgs = @('uninstall')
        if ($Purge) { $setupArgs += '--purge' }
        # The exit code matters. That step fails closed when the watcher is still
        # running or its state cannot be verified, and throwing the code away meant
        # deleting the engine and the interpreter out from under a live watcher and
        # then printing "Removed." over the top of its refusal.
        # The engine is asked to leave the entry in Add or remove programs for the end of this branch.
        $env:ANTIGRAVITY_AUTO_RESUME_KEEP_ENTRY = '1'
        try {
            # A cut-off move can leave both installed trees under aside names.
            # Run the archive's interpreter and verifier in that case, never an aside.
            $installedSetup = Join-Path $AppDir 'scripts\plugin_setup.py'
            if ((Test-Path -LiteralPath $Python -PathType Leaf) -and
                (Test-Path -LiteralPath $installedSetup -PathType Leaf) -and
                (Test-Path -LiteralPath (Join-Path $AppDir 'src\antigravity_auto_resume\__init__.py') -PathType Leaf)) {
                $code = Invoke-Setup $setupArgs
            } else {
                $code = Invoke-Setup $setupArgs -Interpreter $interpreter -SetupScript $verifier
            }
        } finally { $env:ANTIGRAVITY_AUTO_RESUME_KEEP_ENTRY = $null }
        if ($code -ne 0) {
            Fail 'The watcher could not be stopped, so nothing was removed.'
            Write-Host '       Close Antigravity, wait a moment, and run this again.'
            exit 1
        }
        # The data stays: so does the sign-in choice, for the reinstall's window (Save-SignInLeft).
        if (-not $Purge) { Save-SignInLeft -Said @($script:SetupLines) -Config (Join-Path $OwnedHome 'config') }
    } else {
        Fail 'The uninstaller could not start. Run the uninstaller from the archive.'
        exit 1
    }
    Step 'Removing the Antigravity plugin'
    if (-not $finishing) {
        if ((Invoke-AntigravityPlugin -Interpreter $interpreter -SetupScript $verifier -Action remove) -ne 0) {
            Fail 'The Antigravity plugin could not be removed.'
            Write-Host '       Close Antigravity and run this uninstaller again.'
            Write-Host 'The installed runtime was kept so this uninstall can be retried.'
            exit 1
        }
    }
    Step 'Removing program files'
    $null = Write-RemovalFile $RemovalNote 'An uninstall of Antigravity Auto Resume is under way here.'
    # The legacy tool launcher can hold the bundled runtime's DLLs open. Release only the
    # launchers whose executable path belongs to this installation.
    $ours = Get-OwnedMcpProcess -Roots @($OwnedHome)
    if ($ours.Count -gt 0) {
        Step 'Releasing the files this installation is holding open'
        foreach ($process in $ours) { Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue }
        Start-Sleep -Milliseconds 800
    }
    $stuck = @()
    foreach ($stale in (Get-ChildItem -LiteralPath $OwnedHome -Filter '*.old-*' -ErrorAction SilentlyContinue)) {
        if ($stale.Name -notmatch '^(app|runtime|AntigravityAutoResumeSettings\.exe|antigravity-auto-resume\.ico)\.old-[0-9]+(-new)?\z') { continue }
        # Its True or False is not a line for the log or the setup window.
        if (-not (Remove-OwnedItem $stale.FullName)) { $stuck += $stale.FullName }
    }
    # What is in the two program folders goes entry by entry, each proved inside the installation again
    # (Remove-OwnedItem), so the setup window's bar follows the removal (Progress); then each folder itself, as before.
    #
    # The retry this branch asks for below needs what it ran on: runtime\python.exe, and app\scripts and app\src for
    # verify-home (the kept uninstaller has no payload to fall back on). So app\ goes first, those two of it last and
    # only while nothing before them stuck, and runtime\ only once app\ is gone: one file held open under app\ used to
    # leave runtime\ deleted anyway, and the retry then stopped at "No installed runtime found" for good (v0.6.18
    # installer audit, R3).
    $retryNeeds = @('scripts', 'src')
    # v0.6.23: first the Python a person chose in the advanced edition; neither the retry nor anything else needs it.
    $programDirs = @(@((Join-Path (Split-Path -Parent $RunDir) 'runtimes'), $AppDir, $RunDir) | Where-Object { Test-Path -LiteralPath $_ })
    $programEntries = @{}
    $removeTotal = $programDirs.Count
    foreach ($dir in $programDirs) {
        $inside = @(Get-ChildItem -LiteralPath $dir -Force -ErrorAction SilentlyContinue)
        if ($dir -eq $AppDir) {
            $inside = @($inside | Where-Object { $retryNeeds -notcontains $_.Name }) +
                      @($inside | Where-Object { $retryNeeds -contains $_.Name })
        }
        $programEntries[$dir] = $inside
        $removeTotal += $inside.Count
    }
    # Settings > Apps needs the window, its kept script and the installed runtime.
    # Ask for delete sharing before deleting any part of that chain so a retry from Settings > Apps still works.
    $retryFiles = @('AntigravityAutoResumeSettings.exe', 'antigravity-auto-resume.ico', 'uninstall\install.ps1') |
        ForEach-Object { Join-Path $OwnedHome $_ }
    if (Test-Path -LiteralPath $RunDir -PathType Container) {
        $retryFiles += @(Get-ChildItem -LiteralPath $RunDir -File -Force | ForEach-Object { $_.FullName })
    }
    foreach ($path in $retryFiles) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { continue }
        if (-not (Test-PathInside $path $OwnedHome)) { $stuck += $path; continue }
        # A running program shares deletion and is refused only at the delete itself: a window opened since the check at
        # the start (Get-UninstallBlocker) would stop this after the runtime is gone.
        if ($path.EndsWith('.exe', [StringComparison]::OrdinalIgnoreCase) -and -not (Test-FileFree $path)) { $stuck += $path; continue }
        try {
            $handle = [IO.FileStream]::new($path, [IO.FileMode]::Open,
                [Security.AccessControl.FileSystemRights]'Read,Delete', [IO.FileShare]'ReadWrite,Delete',
                4096, [IO.FileOptions]::None)
            $handle.Dispose()
        } catch { $stuck += $path }
    }
    $removedCount = 0
    foreach ($dir in $programDirs) {
        if ($stuck.Count -gt 0) { break }
        foreach ($programEntry in $programEntries[$dir]) {
            if ($stuck.Count -gt 0 -and $retryNeeds -contains $programEntry.Name) { continue }
            # -ErrorAction SilentlyContinue swallows a sharing violation, so Remove-OwnedItem asks afterwards. A
            # half-deleted installation reported as "Removed." is worse than an honest failure.
            if (-not (Remove-OwnedItem $programEntry.FullName)) { $stuck += $programEntry.FullName }
            $removedCount++
            Progress 'remove_files' $removedCount $removeTotal
        }
        if ($stuck.Count -eq 0) {
            $dirGone = Remove-OwnedItem $dir
            $removedCount++
            Progress 'remove_files' $removedCount $removeTotal
            if (-not $dirGone) { $stuck += $dir }
        }
        # Nothing of runtime\ goes while anything of app\ is left.
        if ($stuck.Count -ne 0) { break }
    }
    if ($stuck.Count -gt 0) {
        Write-Host ''
        Fail 'Some program files are still in use and could not be removed:'
        foreach ($dir in $stuck) { Write-Host ('       ' + $dir) }
        Write-Host '       Close Antigravity and Antigravity Auto Resume, then run this uninstaller again. The'
        Write-Host '       watcher is already stopped and unregistered, so nothing is running now.'
        if (Test-Path -LiteralPath (Join-Path $RunDir 'python.exe')) { Write-Host 'The installed runtime was kept so this uninstall can be retried.' }
        exit 1
    }
    # The last thing to go is the proof that any of this was ours.
    #
    # A purge has already taken the other two: the Python step deletes `config/`'s marker
    # and always unlinks `runtime.json`, so the root marker is the only route left through
    # `owns_home()`. Deleting it before the check below - which can still stop the run and
    # ask the user to close the program holding the DLL and try again - made that retry impossible: the second
    # run finds no proof and refuses to remove the half-deleted installation, permanently.
    # So the check comes first, and the proof only goes when there is nothing left to do.
    # The copy journal is ours too, and an installation being removed has nothing left to
    # put back, so it goes with the rest rather than outliving the thing it described.
    # Every removal that can fail has succeeded: only now does the program leave the list of installed programs.
    Remove-OwnUninstallEntry $OwnedHome
    # This script may be the copy being removed: PowerShell has read all of it, and nothing holds the file.
    $kept = Join-Path $OwnedHome 'uninstall'
    $keptItem = Get-Item -LiteralPath $kept -Force -ErrorAction SilentlyContinue
    if ($keptItem -and $keptItem.PSIsContainer -and -not $keptItem.LinkType) { $null = Remove-OwnedItem $kept }
    foreach ($file in @('AntigravityAutoResumeSettings.exe', 'antigravity-auto-resume.ico', 'watcher-launcher.py',
                        '.antigravity-auto-resume-install-journal.json.writing',
                        '.antigravity-auto-resume-installing', '.antigravity-auto-resume-installing.writing',
                        '.antigravity-auto-resume-pick.json', '.antigravity-auto-resume-pick.json.writing',
                        '.antigravity-auto-resume-pick-uninstaller.ps1',
                        'runtime.json', '.owned-by-antigravity-auto-resume',
                        '.antigravity-auto-resume-install-journal.json', $RemovalNote)) {
        $path = Join-Path $OwnedHome $file
        if ((Test-Path -LiteralPath $path -PathType Leaf) -and -not (Remove-OwnedItem $path)) {
            Fail ('Could not remove ' + $path + '. Close what is using it and run the archive uninstaller again.')
            exit 1
        }
    }
    if ($Purge) {
        # Only on an explicit request: this is the user's recovery history.
        # Asked whether it worked: a held log file used to stay while this said it was removed (v0.6.18 audit, M3).
        $kept = @()
        $linkedKept = $false
        foreach ($dir in @((Join-Path $OwnedHome 'config'), (Join-Path $OwnedHome 'logs'))) {
            $item = Get-Item -LiteralPath $dir -Force -ErrorAction SilentlyContinue
            if (-not $item) { continue }
            # A folder that is a link or a junction is never followed, and is not removed: said as kept, not skipped in
            # silence under "Removed, including settings" (v0.6.23 audit, N3 - b13c22d99 had made the skip silent).
            if ($item.LinkType) { $kept += $dir; $linkedKept = $true; continue }
            if (-not (Remove-OwnedItem $dir)) { $kept += $dir }
        }
        # The folder itself goes when nothing is left in it - not recursively, so a file that is somebody's, or a folder
        # still held, keeps it (v0.6.23 audit, N12: an empty .antigravity-auto-resume was left after every purge).
        $homeItem = Get-Item -LiteralPath $OwnedHome -Force -ErrorAction SilentlyContinue
        if ($homeItem -and $homeItem.PSIsContainer -and -not $homeItem.LinkType -and
            @(Get-ChildItem -LiteralPath $OwnedHome -Force -ErrorAction SilentlyContinue).Count -eq 0) {
            try { [IO.Directory]::Delete($homeItem.FullName) } catch { }
        }
        # And the watchers' lock files in %LOCALAPPDATA% (2026-11-12 standards audit, S5 - F3): one another installation
        # holds stays, and never fails the uninstall.
        Remove-HomeLocks -Local $env:LOCALAPPDATA
        Write-Host ''
        if ($kept.Count -gt 0) {
            Fail 'Removed, but some settings or recovery history could not be removed:'
            foreach ($dir in $kept) { Write-Host ('       ' + $dir) }
            Write-Host '       The program is gone; close what is using them, then delete them yourself.'
            if ($linkedKept) { Write-Host '       A folder that is a link is not followed or removed; what it points to is yours to delete.' }
        } else {
            Write-Host 'Removed, including settings and recovery history.'
        }
    } else {
        Write-Host ''
        Write-Host 'Removed. Settings and pending recoveries were kept.'
        Write-Host ('They are in ' + $InstallHome + ' - re-installing picks them up again.')
    }
    Write-Host 'Your Antigravity conversations were kept.'
    # `Fail` records rather than exits, so a step that could not finish has to be answered for here. The
    # install path has read $script:Failed at the end since v0.1; this branch exited 0
    # regardless, which is how a refused removal came to be reported as a removal.
    if ($script:Failed) {
        Write-Host ''
        Write-Host 'Finished with problems. See the messages above.'
        exit 1
    }
    exit 0
}

# -------------------------------------------------------------------------- install
if (-not (Test-Path -LiteralPath $Payload)) { Fail 'This installer is missing its payload folder.'; exit 1 }

# Said before anything is done: which edition this archive installs. Every route in - Install.cmd,
# the bootstrap, an update - passes here, so every install says it.
$edition = Get-Edition -Src (Join-Path $Payload 'app\src')
Write-Host ('edition: ' + $edition)

$claimer = Join-Path $Payload 'app\scripts\plugin_setup.py'
$claimPython = Join-Path $Payload 'runtime\python.exe'
if (-not (Test-Path -LiteralPath $claimPython)) { $claimPython = $Python }

# Refuse an archive lacking any of the watcher's programs or libraries before claiming or changing anything.
$missingWatcher = Get-MissingWatcherFile -Root $Payload
if ($missingWatcher) {
    Fail ('Incomplete watcher payload: ' + $missingWatcher)
    exit 1
}

function Test-AntigravityDesktop {
    <# Whether the Antigravity desktop app is on this PC, asked of the product itself (plugin_setup.py find-desktop): a
       running one signed by Google, wherever it is installed, else the one in its default folder. Nothing is started.
       'Continue' for this call, as for claim-home below: the exit code decides, never a stderr line (M1). #>
    param([string]$Interpreter, [string]$SetupScript)
    $ErrorActionPreference = 'Continue'
    $global:LASTEXITCODE = 1
    $null = & $Interpreter -X disable-remote-debug $SetupScript 'find-desktop' 2>$null
    return $LASTEXITCODE -eq 0
}

# Before anything is claimed or written, and for every route in - the window, -Silent, winget: there is nothing to
# recover without the app.
if (-not (Test-AntigravityDesktop -Interpreter $claimPython -SetupScript $claimer)) {
    Fail 'The Antigravity desktop app was not found.'
    Write-Host '       Install it and run it once, then run this installer again.'
    Write-Host '       If it is in a folder of its own, open it and run this installer while it is open.'
    exit 1
}
Ok 'Found Antigravity'

# Nothing under this root is destroyed unless the installation can claim it.
#
# `$InstallHome` comes from an environment variable, and three deletions below act on
# whatever is beneath it: the `*.old-*` sweep, the move-aside of `app` and `runtime`, and
# the removal of the copies moved aside. The uninstall branch above already refuses a
# directory no installation of ours has claimed - and an install into that same directory
# used to delete inside it and finish with "Installed and running."
#
# `claim-home` answers the install-side half of the question, in the same engine and by
# the same rule: ours already, or empty of anything of ours - in which case it is claimed
# now, before a byte is written. That ordering is the whole point. A marker written after
# the deletions would authorise them backwards, which is not authorisation.
# 'Continue' for this call, as for verify-home above: the exit code decides, never a stderr line (M1).
$ErrorActionPreference = 'Continue'
$claim = & $claimPython -X disable-remote-debug $claimer 'claim-home' 2>$null
$ErrorActionPreference = 'Stop'
if ($LASTEXITCODE -ne 0) {
    Fail 'This directory holds files no installation of ours has claimed; nothing was installed.'
    Write-Host ('       ' + $InstallHome)
    foreach ($line in @($claim | Select-Object -Skip 2)) { Write-Host ('         ' + $line) }
    Write-Host '       Installing here would move those aside and then delete them. Point'
    Write-Host '       ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME at an empty location, or remove them'
    Write-Host '       yourself first if they really are a broken installation of ours.'
    exit 1
}
$OwnedHome = Resolve-Canonical (@($claim)[1])
if (-not $OwnedHome -or -not (Test-PathInside $AppDir $OwnedHome)) {
    Write-RootNotResolved -Done 'installed'
    exit 1
}
# A root outside the profile is made private to the person before a file of the program goes into it (R2).
if ((Protect-RelocatedHome -Root $OwnedHome -Profile $env:USERPROFILE) -eq 'protected') {
    Ok 'The installation folder, outside your profile, is private to you'
}

# Finish the previous run's move before deciding anything else.
#
# This comes first because everything below it assumes the installation is where it was
# left: `$upgrade` is decided by whether `app\` is there, and the sweep deletes every
# `*.old-*` directory it finds. A run that lost power between moving the old tree aside
# and copying the new one over leaves the only complete copy under exactly that name, so
# the two steps in that order used to answer "not installed" and then delete the proof.
if (Test-Path -LiteralPath (Join-Path $RunDir 'pythonw.exe') -PathType Leaf) {
    $relays = @(Get-CimInstance Win32_Process -Filter "Name='pythonw.exe'" -ErrorAction SilentlyContinue |
        Where-Object { Test-AntigravityRelayHolder $_ })
    if ($relays.Count -gt 0) {
        Fail 'Antigravity is holding the plugin files; the program files were not replaced.'
        Write-Host '       Close Antigravity and run this installer again.'
        exit 1
    }
}
$claimedAside = Restore-InterruptedCopy -Path $Journal -Root $OwnedHome

function Open-ClosedDashboard {
    <#
        Opens again each Dashboard window this update asked to close (the close step below), where it was: the
        arguments it wrote are its own reopen's (WindowReopen.ReopenArguments), taken only in that form, and it
        checks each again. On every way out once the windows were asked - an update that finished, and one that
        stopped or was put back (the `finally` at the end) - so an update that fails never leaves the person's
        Dashboard closed. Each window writes a record of its own, reopen-after-update-<its process id>.txt, so two
        windows open again as two. Only a record written after this run asked is opened, and every record is removed
        once read: none is left behind for a later update to open. Nothing is opened that was not open before. Once.
    #>
    param([switch]$Updated)
    if ($null -eq $script:DashboardsAskedAt -or $script:DashboardsReopened) { return }
    $script:DashboardsReopened = $true
    $dashboard = Join-Path $InstallHome 'AntigravityAutoResumeSettings.exe'
    # Only the words the window's own ParseArguments takes (gui/WindowReopen.cs): its pages, sections, themes and
    # designs by name, the bounds and the frame as numbers, a generation from 1 to 9 and a place for the keyboard it
    # gives - nothing else, such as the window's --uninstall. The numbers' ranges are the window's to check again.
    # The advanced edition's window writes its own pages too - Advanced features and Chat (advanced/gui/AdvancedPage.cs,
    # ReopenArgumentsWritten) - and a window that could not leave another app's view adds --outside (gui/HostApp.cs,
    # Outside), which every window takes: a record with either was refused here and the window, closed for a repair or
    # an update, never opened again (v0.6.19 live acceptance A8). A standard window ignores the advanced pages' names.
    $pages = 'overview|pending|history|statistics|diagnostics|settings|advanced|chat'
    $sections = 'general|recovery|continuation|appearance|advanced'
    $word = '--settings|--maximized|--outside|--page=(' + $pages + ')|--section=(' + $sections + ')' +
            '|--theme=(system|light|dark)|--design=(soft|classic|plain)' +
            '|--bounds=(-[0-9]{1,5}|[0-9]{1,6}),(-[0-9]{1,5}|[0-9]{1,6}),[0-9]{1,6},[0-9]{1,6}' +
            '|--frame=[0-9]{1,2},[0-9]{1,2},[0-9]{1,2},[0-9]{1,2}|--reopened=[1-9]' +
            '|--focus=(save|restore|close|start|page\.(' + $pages + ')|section\.(' + $sections + ')|setting\.[a-z0-9_]{1,64})'
    $rule = '^(' + $word + ')( (' + $word + '))*$'
    $records = @(Get-ChildItem -LiteralPath (Join-Path $InstallHome 'config') -File -Filter 'reopen-after-update*.txt' `
                               -ErrorAction SilentlyContinue)
    foreach ($record in $records) {
        $fresh = $record.LastWriteTimeUtc -ge $script:DashboardsAskedAt
        $line = ([string](Get-Content -LiteralPath $record.FullName -Raw -ErrorAction SilentlyContinue)).Trim()
        $null = Remove-OwnedItem $record.FullName
        if ($record.Name -cnotmatch '^reopen-after-update-[0-9]{1,10}\.txt$') { continue }
        if (-not $fresh -or -not (Test-Path -LiteralPath $dashboard -PathType Leaf)) { continue }
        if ($line -cnotmatch $rule) { continue }
        try {
            # Through the shell, never -NoNewWindow: that hands the window this script's own output and error handles,
            # so whoever reads them - the Dashboard that started an update, `$o = & Setup.exe -Silent` - waited for
            # this Dashboard to close before it saw the end. The Dashboard is a Windows program, built
            # /target:winexe, so the shell opens no console for it.
            # --after-update (gui/WindowReopen.cs): a Dashboard a person opened during the update takes this over.
            Start-Process -FilePath $dashboard -ArgumentList ($line + ' --after-update') -WorkingDirectory $InstallHome
            if ($Updated) { Ok 'The Dashboard was opened again on the new version' }
            else { Ok 'The Dashboard was opened again' }
        } catch {
            Warn 'The Dashboard could not be opened again; open it from the Start menu.'
        }
    }
    # A window of an earlier version, closed by the fallback (Close-OwnedDashboard), wrote no record: it opens on the
    # page its command line named, else the Overview - one for each window closed so.
    foreach ($page in @($script:DashboardsFallback)) {
        if (-not (Test-Path -LiteralPath $dashboard -PathType Leaf)) { break }
        try {
            if ($page -cmatch ('^(' + $pages + ')$')) {
                Start-Process -FilePath $dashboard -ArgumentList ('--page=' + $page) -WorkingDirectory $InstallHome
            } else {
                Start-Process -FilePath $dashboard -WorkingDirectory $InstallHome
            }
            if ($Updated) { Ok 'The Dashboard was opened again on the new version' }
            else { Ok 'The Dashboard was opened again' }
        } catch {
            Warn 'The Dashboard could not be opened again; open it from the Start menu.'
        }
    }
}

function Start-StoppedWatcher {
    <#
        Starts again the watcher this update stopped (the hand-over below), when the update stops before its own setup
        starts the new version's: a copy that was put back, a payload found incomplete, anything that throws. Without
        this the closing line said nothing was changed while recovery stayed off until the next sign-in (v0.6.18
        installer audit, R2). It is the installation's own `setup --keep-state` - whichever version's files are in
        place, the put-back ones after a rollback - which changes no decision a person made, as the bootstrap's repair
        runs it. Where that cannot run or does not confirm the watcher, it says recovery is off and how to start it.
        Once, and only while $script:WatcherStoppedForUpdate says a watcher was stopped and nothing has started one.
    #>
    if (-not $script:WatcherStoppedForUpdate) { return }
    $script:WatcherStoppedForUpdate = $false
    if ((Test-Path -LiteralPath $Python) -and (Test-Path -LiteralPath (Join-Path $AppDir 'scripts\plugin_setup.py'))) {
        Step 'Starting the watcher that was stopped for this update again'
        $restartArgs = @('setup', '--keep-state')
        if ($SkipStartup) { $restartArgs += '--no-startup' }
        if ((Invoke-Setup $restartArgs) -eq 0) {
            Ok 'The watcher was started again'
            return
        }
    }
    $script:WatcherLeftStopped = $true
    Warn 'The watcher that was stopped for this update is not running, so nothing is being recovered now.'
    Write-Host '       Open Start Menu > Antigravity Auto Resume and use Start watcher, or sign out and back in.'
}

$PickRecord = '.antigravity-auto-resume-pick.json'
$PickUninstaller = '.antigravity-auto-resume-pick-uninstaller.ps1'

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

function Restore-PickedState {
    <#
        Install another version... converted the state for an older version, and a restart ended it before that version's
        installer ran (scripts/bootstrap.ps1, Save-PickRecord): the copy it took of the state goes back before this version
        opens the converted one, which has lost what the older version cannot hold. Only while nothing has opened it since
        - it is still on the older schema - and only for the installation that record is of. The entry in Settings > Apps,
        its uninstaller and the watcher are this installation's own to make again.
    #>
    param([string]$Root, [string]$Installed)
    $path = Join-Path $Root '.antigravity-auto-resume-pick.json'
    if (-not $Installed -or -not (Test-OrdinaryFile $path)) { return }
    $record = $null
    try { $record = [IO.File]::ReadAllText($path) | ConvertFrom-Json | Select-Object -Property installed, before } catch { return }
    if (-not $record -or [string]$record.installed -cne $Installed) { return }
    $config = Join-Path $Root 'config'
    $state = Join-Path $config 'state.sqlite'
    $known = @($record.before | Where-Object { $_ })
    $copy = @(Get-ChildItem -LiteralPath $config -File -Filter 'state.v*-backup-*.sqlite' -ErrorAction SilentlyContinue |
              Where-Object { $_.Name -cmatch '^state\.v[0-9]+-backup-[0-9]{8}T[0-9]{6}Z\.sqlite\z' -and
                             -not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
                             $known -cnotcontains ($_.Name + '|' + $_.LastWriteTimeUtc.Ticks + '|' + $_.Length) } |
              Sort-Object -Property Name -Descending) | Select-Object -First 1
    $form = Get-StateForm $state
    if (-not $copy -or $null -eq $form -or $form -ge (Get-StateForm $copy.FullName)) { return }
    $log = New-Object IO.FileInfo ($state + '-wal')
    if ($log.Exists -and $log.Length -gt 0) { return }
    $writing = $state + '.restoring'
    # More than once: a virus scan holds a file that was just written for a moment.
    for ($try = 1; $try -le 5; $try++) {
        try {
            [IO.File]::Copy($copy.FullName, $writing, $true)
            # [NullString]: a plain $null reaches .NET as an empty path, which Replace refuses.
            [IO.File]::Replace($writing, $state, [System.Management.Automation.Language.NullString]::Value)
            Ok 'The recovery history was put back as it was before "Install another version..." was interrupted'
            return
        } catch { Start-Sleep -Milliseconds 300 }
    }
    $null = Remove-OwnedItem $writing
    Warn ('The recovery history stays as "Install another version..." left it; its copy is ' + $copy.FullName)
}

# From here on, the Dashboard windows an update asks to close (below) open again on every way out, through the
# `finally` at the end - an update that finishes, and one that stops, is refused or is put back alike. So does the
# watcher the update stopped, until the update's own setup takes over (Start-StoppedWatcher).
$script:WatcherStoppedForUpdate = $false
$script:DashboardsAskedAt = $null
$script:DashboardsReopened = $false
$script:DashboardsFallback = @()
# An update that failed and put the whole installation back leaves a finished one, unless its watcher stayed stopped.
$script:PutBackWhole = $false
$script:WatcherLeftStopped = $false
try {
    $upgrade = Test-Path -LiteralPath $AppDir
    $pendingPath = Join-Path $OwnedHome '.antigravity-auto-resume-installing'
    $installTag = Join-Path $AppDir '.antigravity-auto-resume-installing'
    $pending = Get-PendingInstall $OwnedHome
    if ($pending) {
        $upgrade = $pending.From -cne 'first'
    }
    # A first installation starts the program at sign-in - unless a person switched that off and was not asked again: with
    # the run this one finishes, or before the uninstall that kept the data here (Save-SignInLeft).
    if (-not $upgrade -and -not $SkipStartup -and -not $script:SignInAnswered) {
        if ($pending) { $SkipStartup = [bool]$pending.Skip }
        elseif ((Get-SignInLeft) -ceq 'off') {
            $SkipStartup = $true
            Step 'Run at Windows sign-in stays off, as it was before the uninstall that kept these settings; the Dashboard turns it on'
        }
    }

    # Which edition is installed, read while the old program files are still where they were.
    # The move-aside below takes the whole app tree away, which is why no advanced package can
    # outlive a move to the standard edition - and why this is the last moment to read it.
    #
    # Moving between editions is a reinstall, never an update, so it happens only when asked for.
    # Refused before the sweep, the handover and the move: a run that stops here has changed
    # nothing, and says what going ahead would keep and change. Install.cmd reads the code as its
    # cue to ask y/N and run this again with -AllowEditionChange; the bootstrap passes that only
    # after -Edition and -Force.
    $EDITION_CHANGE_REFUSED = 14
    $previousEdition = $null
    if ($upgrade -and $pending) { $previousEdition = $pending.From }
    elseif ($upgrade) { $previousEdition = Get-Edition -Src (Join-Path $AppDir 'src') }
    $editionChange = $upgrade -and ($previousEdition -ne $edition)
    # A repair is this archive's version over the same version, in the same edition (the setup program's Repair, or
    # Install.cmd run again): the last word says it repaired, not that it updated (v0.6.17, the live acceptance).
    # Read now, while the installed program files are still where they were.
    $repair = $false
    $installedVersion = ''
    if ($pending) { $installedVersion = $pending.Version }
    elseif ($upgrade) { $installedVersion = Get-AppVersion -Root $AppDir }
    if ($upgrade -and -not $editionChange) {
        if ($installedVersion -and ($installedVersion -ceq (Get-AppVersion -Root (Join-Path $Payload 'app')))) { $repair = $true }
    }
    if ($editionChange) {
        Write-Host ''
        Write-Host (Get-EditionStatement -From $previousEdition -To $edition)
        if (-not $AllowEditionChange) {
            Fail ('This archive is the ' + $edition + ' edition, and the ' + $previousEdition + ' edition is installed here.')
            Write-Host '       An edition is changed only when that is asked for, so nothing was changed.'
            Write-Host '       Install.cmd asks before it changes it; run by hand, add -AllowEditionChange.'
            exit $EDITION_CHANGE_REFUSED
        }
        Ok ('Replacing the ' + $previousEdition + ' edition with the ' + $edition + ' edition, as asked')
    }

    Step 'Checking the Antigravity plugin'
    if ((Invoke-AntigravityPlugin -Interpreter $claimPython -SetupScript $claimer -Action check -Force:$Force) -ne 0) {
        Fail 'The Antigravity plugin could not be prepared; the program files were not replaced.'
        exit 1
    }

    $runningNow = (Get-OwnedWatcherProcess).Count -gt 0
    $watcherWasRunning = $runningNow -or ($pending -and $pending.Running)
    # Setup consumes edition-left.txt before registering startup. Preserve its
    # answer across a later failure, including an advanced reinstall (K2).
    $advancedLeft = Test-Path -LiteralPath (Join-Path (Join-Path $InstallHome 'config') 'advanced')
    $leftFile = Join-Path (Join-Path $InstallHome 'config') 'edition-left.txt'
    $leftBy = $null
    $leftItem = Get-Item -LiteralPath $leftFile -Force -ErrorAction SilentlyContinue
    if ($leftItem -and -not $leftItem.PSIsContainer -and -not ($leftItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        try { $leftBy = ([IO.File]::ReadAllText($leftItem.FullName)).Trim() } catch { $leftBy = $null }
    }
    if ($pending -and $pending.Returning) { $leftBy = 'advanced' }
    $origin = $previousEdition
    if (-not $upgrade -and $edition -eq 'advanced' -and $advancedLeft -and $leftBy -ceq 'advanced') {
        $origin = 'first-advanced'
    }
    Save-PendingInstall -From $origin -Running $watcherWasRunning -Version $installedVersion
    # Until the first program file moves, a run that stops leaves the finished installation it found.
    $script:PutBackWhole = $upgrade -and -not $pending
    # An uninstall that stopped half way is over: what is here is being installed again.
    $removingNote = Join-Path $OwnedHome '.antigravity-auto-resume-removing'
    if (Test-Path -LiteralPath $removingNote -PathType Leaf) { $null = Remove-OwnedItem $removingNote }

    if ($upgrade) { Step 'Updating program files' } else { Step 'Installing program files' }

    # Sweep up copies moved aside by an earlier upgrade. They are only removable once
    # whatever was using them has exited, which is normally by now - except the ones the
    # journal still accounts for, which are either the tree just put back or the one an
    # interrupted run was replacing and could not.
    foreach ($stale in (Get-ChildItem -LiteralPath $OwnedHome -Directory -Filter '*.old-*' -ErrorAction SilentlyContinue)) {
        if ($stale.Name -notmatch '^(app|runtime)\.old-[0-9]+(-new)?\z') { continue }
        $canonical = Resolve-Canonical $stale.FullName
        if ($canonical -and ($claimedAside -contains $canonical)) {
            Step ('Keeping ' + $stale.Name + ' until this installation is complete')
            continue
        }
        $null = Remove-OwnedItem $stale.FullName
    }

    # Hand over from a running watcher before its files are replaced.
    #
    # Renaming app\ and runtime\ under a live watcher succeeds - Windows allows it - and the
    # old process carries on running the old code from the renamed copy, while setup below
    # sees the watcher mutex held, reports it already running and starts nothing. For an
    # ordinary upgrade that only delays the new version until the next sign-in. For a
    # security fix it means the fix is installed and not in effect. So the running watcher
    # is asked to stop through its own stop event - the same request "stop" and uninstall
    # make - and waited for.
    #
    # It is asked, never killed. A watcher stopped mid-submission would leave that recovery
    # unable to prove whether it was sent, and the product then refuses to send it again.
    # If it does not finish within the wait, the upgrade still completes and says plainly
    # that the old version is still running and how to replace it.
    $previousWatcherStillRunning = $false
    # Whether a watcher of this installation ran before the update: the setup below starts the new version's again only
    # then, or where it runs at sign-in anyway - never one the person had stopped (--watcher-was-stopped, v0.6.16).
    if ($runningNow) {
        Step 'Stopping the running watcher so the new version takes over'
        if ((Test-Path -LiteralPath $Python) -and (Test-Path -LiteralPath (Join-Path $AppDir 'scripts\plugin_setup.py'))) {
            $null = Invoke-Setup @('stop')
        }
        $stopClock = [Diagnostics.Stopwatch]::StartNew()
        while ($stopClock.Elapsed.TotalSeconds -lt 60 -and (Get-OwnedWatcherProcess).Count -gt 0) {
            Start-Sleep -Milliseconds 500
        }
        if ((Get-OwnedWatcherProcess).Count -gt 0) {
            $previousWatcherStillRunning = $true
            Warn 'The previous watcher is still finishing and was left running.'
        } else {
            Ok 'The previous watcher stopped'
            # Started again on every way out before the setup below (the `finally` at the end, Start-StoppedWatcher).
            if ($upgrade) { $script:WatcherStoppedForUpdate = $true }
        }
    }

    Restore-PickedState -Root $OwnedHome -Installed $installedVersion

    # The Dashboard, as the watcher (v0.6.16, the owner: after an update everything runs on the new version). An
    # open window of this installation is asked to close itself (Close-OwnedDashboard): a window of this version
    # writes where it was (config\reopen-after-update-<its process id>.txt) and closes - unless it has unsaved
    # Settings changes, which it keeps, and says so, and stays open; a window of an earlier version, which does not
    # listen, is closed as a person closes it. A window that stayed runs the previous version until it is opened
    # again, and is said as what it is. Nothing is ended by force. Each window opens again where it was once setup
    # has run (below) - and on every other way out from here, through the `finally` at the end, so an update that
    # stops or is put back leaves it open as it was. A record an earlier update left, one that stopped before it
    # read it, is never opened: removed before asking.
    if ($upgrade) {
        foreach ($stale in @(Get-ChildItem -LiteralPath (Join-Path $InstallHome 'config') -File `
                                           -Filter 'reopen-after-update*.txt' -ErrorAction SilentlyContinue)) {
            $null = Remove-OwnedItem $stale.FullName
        }
    }
    $dashboardsOpen = $upgrade -and (Get-OwnedDashboardProcess).Count -gt 0
    if ($dashboardsOpen) {
        Step 'Closing the Dashboard so it opens again on the new version'
        $closed = Close-OwnedDashboard
        if ($closed.Fallback.Count -gt 0) {
            Ok 'A Dashboard of an earlier version, which cannot be asked, was closed as a window is closed'
        }
        if ($closed.Unsaved -gt 0) {
            Warn 'A Dashboard window with unsaved changes stayed open; it runs the previous version until it is opened again.'
        }
        if ($closed.Stuck -gt 0) {
            Warn 'A Dashboard window could not be closed; it runs the previous version until it is opened again.'
        }
        if ($closed.Unsaved -eq 0 -and $closed.Stuck -eq 0) { Ok 'The Dashboard closed' }
    }

    # Replace only the program directories. Settings, state and logs sit beside them and are
    # deliberately not in this list, so an upgrade cannot lose a pending recovery.
    #
    # Move the old program directories aside. A running program can hold a bundled DLL
    # open, so deleting in place can fail part way through and leave a broken installation.
    $pairs = @(@{ src = 'app'; dst = $AppDir }, @{ src = 'runtime'; dst = $RunDir })
    # The files the payload carries at its root, by name - the settings window and its icon,
    # which is exactly what build/make_release.py puts there. Named rather than enumerated:
    # copying whatever happened to be at the payload root wrote every stray file into the
    # installation home, including names this product reads as proof that the home is ours
    # (`runtime.json`, `.owned-by-antigravity-auto-resume`) or as state. An installer authors
    # neither. Checked here, before anything is moved, so a payload missing one of them
    # fails while putting it back is still free.
    $rootFiles = @('AntigravityAutoResumeSettings.exe', 'antigravity-auto-resume.ico')
    foreach ($pair in $pairs) {
        if (-not (Test-Path -LiteralPath (Join-Path $Payload $pair.src))) { Fail ('Payload is incomplete: ' + $pair.src); exit 1 }
    }
    foreach ($name in $rootFiles) {
        if (-not (Test-Path -LiteralPath (Join-Path $Payload $name))) { Fail ('Payload is incomplete: ' + $name); exit 1 }
    }

    # Advanced settings an earlier advanced installation left here, entered again from the standard edition: every
    # advanced feature goes off BEFORE any file of the advanced edition is in place, asked of the archive's own engine.
    # Setup is told the same below, but the start at sign-in names watcher-launcher.py: a PC restarted between the copy
    # and setup would start the advanced watcher with what was armed then. Where it cannot be done, nothing is installed.
    $entersAdvanced = $edition -eq 'advanced' -and $advancedLeft -and
                      ($editionChange -or (-not $upgrade -and $leftBy -cne 'advanced'))
    if ($entersAdvanced) {
        if ((Invoke-EnterEdition) -ne 0) {
            Fail 'The advanced features left on by an earlier installation could not be turned off, so nothing was installed.'
            Write-Host '       They would have run before you turned them on again. Close the Dashboard and run this again.'
            Write-Host ('       If this is said again, delete ' + (Join-Path (Join-Path $OwnedHome 'config') 'advanced') + ':')
            Write-Host '       it holds the advanced settings alone, not your other settings or pending recoveries.'
            exit 1
        }
    }

    # Move everything aside first, copy second, and undo the whole thing on any failure -
    # including a failure during the copy. An upgrade that stops half way is worse than one
    # that does not happen: the first attempt at this rolled back a failed move but not a
    # failed copy, and left the application present and the interpreter missing.
    #
    # The names every tree will be moved to are decided before the first move and written to
    # the journal, because the undo below cannot run at all if the power goes. One stamp for
    # the whole run: the two trees have different base names, so they cannot collide.
    $stamp = Get-Date -Format 'yyyyMMddHHmmss'
    $plan = @()
    foreach ($pair in $pairs) {
        if (-not (Test-Path -LiteralPath $pair.dst)) { continue }
        $aside = $pair.dst + '.old-' + $stamp
        $plan += @{ src = $pair.src; dst = $pair.dst; aside = $aside }
    }
    $moved = @()
    $created = @()
    $script:PutBackWhole = $false
    # Its own line, so the installer window's step follows the copy rather than staying on what came before it.
    Step 'Copying the program files into place'
    try {
        if ($plan.Count -gt 0) { Write-CopyJournal -Path $Journal -Root $OwnedHome -Entries $plan }
        foreach ($pair in $plan) {
            $aside = $pair.aside
            Move-Item -LiteralPath $pair.dst -Destination $aside -ErrorAction Stop
            $moved += @{ from = $aside; to = $pair.dst }
        }
        # File by file, so the setup window's bar follows the copy as it goes (Progress): every folder first, then
        # every file, of both trees - hidden ones too, as the copy of each whole tree took them.
        $copying = @()
        foreach ($pair in $pairs) {
            New-Item -ItemType Directory -Force -Path $pair.dst | Out-Null
            $created += $pair.dst
            if ($pair.src -eq 'app') { Set-InstallTag }
            # Join-Path takes two paths in Windows PowerShell; a third argument is a
            # parameter-binding error, not a longer path.
            $copying += @(Get-PayloadTree -Source (Join-Path $Payload $pair.src) -Destination $pair.dst)
        }
        # v0.6.24: and the modules the copy brings compiled once for each Python that will run them (Invoke-Precompile),
        # after the copy, as the same step's count: the bar's one total for the step is both.
        $compileSource = (Join-Path @($pairs | Where-Object { $_.src -eq 'app' })[0].dst 'src')
        $compileSources = @($copying | Where-Object {
            -not $_.Folder -and $_.To.EndsWith('.py', [StringComparison]::OrdinalIgnoreCase) -and
            $_.To.StartsWith($compileSource + '', [StringComparison]::OrdinalIgnoreCase) }).Count
        $compilePythons = Get-CompilePythons -Edition ([string](Get-Variable -Name edition -ValueOnly -ErrorAction SilentlyContinue))
        $copyFiles = @($copying | Where-Object { -not $_.Folder }).Count + $compileSources * $compilePythons.Count
        $copied = 0
        foreach ($payloadItem in @($copying | Where-Object { $_.Folder })) {
            New-Item -ItemType Directory -Force -Path $payloadItem.To | Out-Null
        }
        foreach ($payloadItem in @($copying | Where-Object { -not $_.Folder })) {
            [IO.File]::Copy($payloadItem.From, $payloadItem.To, $true)
            $copied++
            Progress 'files' $copied $copyFiles
        }
        Invoke-Precompile -Pythons $compilePythons -Source $compileSource -Sources $compileSources -Before $copied `
                          -Total $copyFiles
        # Keep this inside the existing copy rollback, before marking either tree complete.
        $missingWatcher = Get-MissingWatcherFile -Root $OwnedHome
        if ($missingWatcher) { throw ('Incomplete watcher copy: ' + $missingWatcher) }
        # The plugin can start using these program files as soon as it is published.
        if ($plan.Count -gt 0) { Write-CopyJournal -Path $Journal -Root $OwnedHome -Entries $plan -Copied }
        Step 'Copying the Antigravity plugin'
        $pluginSetup = Join-Path $AppDir 'scripts\plugin_setup.py'
        if ((Invoke-AntigravityPlugin -Interpreter $Python -SetupScript $pluginSetup -Action install -Force:$Force) -ne 0) {
            if ($plan.Count -gt 0) { Write-CopyJournal -Path $Journal -Root $OwnedHome -Entries $plan }
            throw 'The Antigravity plugin could not be installed.'
        }
    } catch {
        Warn ('Could not replace the installation: ' + $_.Exception.Message)
        $notBack = @()
        $notCleared = @()
        $movedTargets = @($moved | ForEach-Object { $_.to })
        foreach ($directory in $created) {
            if ($movedTargets -notcontains $directory -and -not (Remove-OwnedItem $directory)) {
                $notCleared += $directory
            }
        }
        foreach ($undo in $moved) {
            if (Test-Path -LiteralPath $undo.to) { $null = Remove-OwnedItem $undo.to }
            # Moved back only where the half-copied tree is gone: moved onto a folder that is still there, it went INTO
            # it (app\app.old-<stamp>), and a later run swept it with the rest (v0.6.18 installer audit, M5). Left
            # aside under its own name, the journal below keeps it from every sweep.
            if (Test-Path -LiteralPath $undo.to) { $notBack += $undo; continue }
            Move-Item -LiteralPath $undo.from -Destination $undo.to -Force -ErrorAction SilentlyContinue
            if (-not (Test-Path -LiteralPath $undo.to)) { $notBack += $undo }
        }
        # The journal is deliberately left where it is. The undo above is best-effort, and if
        # any part of it did not take, that file is the only record of where the tree went.
        if ($notBack.Count -gt 0 -or $notCleared.Count -gt 0) {
            Fail 'The installation could not be put back completely:'
            foreach ($directory in $notCleared) { Write-Host ('       Could not clear ' + $directory) }
            foreach ($undo in $notBack) { Write-Host ('       ' + $undo.from + ' could not be put back at ' + $undo.to) }
            Write-Host '       It is kept under that name until an installation completes.'
            Write-Host '       Close Antigravity and run this installer again.'
            exit 1
        }
        # What was put back is finished only where it was before this run: not the tree an earlier run left.
        $script:PutBackWhole = $upgrade -and -not $pending
        if ($upgrade) { Fail 'The existing installation was put back; nothing was changed.' }
        else { Fail 'The first installation did not finish.' }
        Write-Host '       Close Antigravity and run this installer again.'
        exit 1
    }
    # Both trees are in place, so nothing is waiting to be put back and the copies moved
    # aside are leftovers again rather than the last good ones.
    if (Test-Path -LiteralPath $Journal) { $null = Remove-OwnedItem $Journal }
    foreach ($old in $moved) { $null = Remove-OwnedItem $old.from }

    # The settings window and the icon live at the payload root because the window
    # resolves runtime\python.exe and app\src relative to its own directory. The window may
    # be open right now, so the same move-aside rule applies to it. By name, from the list
    # checked above - never everything the payload root happens to hold.
    foreach ($name in $rootFiles) {
        $source = Join-Path $Payload $name
        $target = Join-Path $InstallHome $name
        try {
            Copy-Item -LiteralPath $source -Destination $target -Force -ErrorAction Stop
        } catch {
            $aside = $target + '.old-' + (Get-Date -Format 'yyyyMMddHHmmss')
            Move-Item -LiteralPath $target -Destination $aside -Force -ErrorAction SilentlyContinue
            # A second failure is said, and the run goes on to its setup: thrown here, it ended the update after the
            # program trees were replaced and before the watcher was set up, with no last word (v0.6.18 audit, M6).
            try { Copy-Item -LiteralPath $source -Destination $target -Force -ErrorAction Stop }
            catch {
                Fail ($name + ' could not be replaced: ' + $_.Exception.Message)
                Write-Host '       Close the Dashboard and run this installer again; the rest of the update goes on.'
            }
        }
    }
    foreach ($stale in (Get-ChildItem -LiteralPath $OwnedHome -File -Filter '*.old-*' -ErrorAction SilentlyContinue)) {
        if ($stale.Name -notmatch '^(AntigravityAutoResumeSettings\.exe|antigravity-auto-resume\.ico)\.old-[0-9]{14}(-new)?\z') { continue }
        $null = Remove-OwnedItem $stale.FullName
    }
    if (-not (Test-Path -LiteralPath $Python)) { Fail 'The bundled Python runtime is missing from the payload.'; exit 1 }
    # Under 'Stop' a line the interpreter writes to stderr is, run outside another app (streams merged, `*>&1`), a
    # terminating NativeCommandError that ended the update after the program trees were replaced (v0.6.23 audit, N4).
    # For this call alone it is only written, and the version is the text it printed.
    $runtimeVersion = @(& {
        $ErrorActionPreference = 'Continue'
        & $Python -X disable-remote-debug -c 'import sys;print(str(sys.version_info[0])+chr(46)+str(sys.version_info[1]))'
    }) | Where-Object { $_ -is [string] } | Select-Object -First 1
    Ok ('Bundled Python ' + $runtimeVersion + ' (no system Python needed)')
    # v0.6.26 final: where the advanced edition has a chosen Python every launcher would take, the log says so beside
    # the bundled one, which still runs setup - the line above alone read as if the watcher ran on the bundled one
    # (2026-11-24 acceptance). Which one is the program's own rule (chosen_runtime.chosen: the record, and every file
    # its version requires), asked of the program just copied; the edition still takes the choice back at the
    # watcher's start where its switch is off, so the line says what is in place, not what will run.
    if ([string](Get-Variable -Name edition -ValueOnly -ErrorAction SilentlyContinue) -eq 'advanced') {
        $chosenVersion = @(& {
            $ErrorActionPreference = 'Continue'
            & $Python -X disable-remote-debug -I -c 'import sys;sys.path.insert(0,sys.argv[1]);from antigravity_auto_resume import chosen_runtime;print(chosen_runtime.chosen(sys.argv[2]) or chr(45))' ([string](Get-Variable -Name compileSource -ValueOnly -ErrorAction SilentlyContinue)) $InstallHome
        }) | Where-Object { $_ -is [string] } | Select-Object -First 1
        if ([string]$chosenVersion -cmatch '^3\.[1-9][0-9]\.(0|[1-9][0-9]{0,2})$') {
            Ok ('Chosen Python ' + $chosenVersion + ' in place; the watcher uses it while that choice is on')
        }
    }

    # Release any tool launchers still using the previous version, by executable path.
    $stale = Get-OwnedMcpProcess -Roots @($OwnedHome)
    if ($stale.Count -gt 0) {
        Step 'Releasing tool processes still using the previous version'
        foreach ($process in $stale) {
            Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue
        }
    }

    # The entry in Add or remove programs is written by the engine's setup below, and only where this has
    # left an uninstaller for it to name. Only for the ordinary home: an installation somewhere the person
    # chose through ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME would need the uninstaller told where it is, and gets none.
    # The ordinary home named by that variable is still the ordinary home (Test-DefaultHome): every update the
    # Dashboard starts names it so, and kept nothing until v0.6.17 - which this puts back, update by update.
    if ([string]::IsNullOrWhiteSpace($env:ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME) -or
        (Test-DefaultHome -Root $OwnedHome -Profile $env:USERPROFILE)) {
        $null = Install-KeptUninstaller -Source $PSCommandPath
    }

    # v0.6.23: a Python chosen in the advanced edition has no reader in the standard one, and no card to delete it on.
    if ($editionChange -and $edition -eq 'standard' -and (Test-Path -LiteralPath $ChosenRuntimes)) {
        $null = Remove-OwnedItem $ChosenRuntimes
    }

    Step 'Setting up the watcher'
    # From here the new version's setup starts the watcher, and nothing else does.
    $script:WatcherStoppedForUpdate = $false
    $setupArgs = @('setup')
    # An upgrade repairs an installation; it does not get to decide anything for its owner.
    # Plain `setup` runs the engine's `enable` and registers the sign-in entry, so upgrading
    # over an installation whose owner had paused recovery switched it back on, and put back
    # a sign-in entry they had removed - silently, under the name of an update. `--keep-state`
    # leaves the pause switch alone and only re-registers an autostart that is already ours,
    # which still repairs a stale path after the runtime moves.
    #
    # Only on the upgrade branch. A first install has no decision to preserve, and has to end
    # up enabled and registered or nothing is being watched.
    if ($upgrade) { $setupArgs += '--keep-state' }
    # An edition change is the new edition's to act on, and only it knows what that means for it:
    # entering the advanced edition starts every advanced feature off, whatever an earlier advanced
    # installation left on. Setup carries the edition it replaced across to `install --edition-from`.
    #
    # A home with no program in it but advanced state in config\advanced is the other way in. An
    # uninstall keeps config\ unless it purges, so the state of an advanced installation that was
    # armed, moved to the standard edition and then uninstalled is still there, and nothing says
    # which edition ran here last. The advanced archive installed over it enters from standard as
    # far as setup is told, so every advanced feature starts off rather than coming back on.
    # Unless the uninstall said it took the advanced edition away (config\edition-left.txt, v0.6.16): then this is the
    # same edition coming back, and its choices stay as an update keeps them (K2, amended by the owner on 2026-10-18).
    if ($editionChange) { $setupArgs += @('--edition-from', $previousEdition) }
    elseif (-not $upgrade -and $edition -eq 'advanced' -and $advancedLeft -and $leftBy -cne 'advanced') {
        $setupArgs += @('--edition-from', 'standard')
    }
    if ($SkipStartup) { $setupArgs += '--no-startup' }
    if ($upgrade -and -not $watcherWasRunning) { $setupArgs += '--watcher-was-stopped' }
    # 2 means everything was done but the watcher was not seen running - a real outcome that
    # is neither success nor failure. Treating it as failure would roll back a good install;
    # treating it as success is how this script came to end with "Installed and running."
    # about a watcher nobody had looked at.
    $SETUP_UNCONFIRMED = 2
    # 4 means everything was done and the watcher, which was not running before this update, was left stopped
    # (--watcher-was-stopped): a success, whose last word says so rather than "Nothing else to do" (v0.6.23 acceptance
    # G1). Setup says it only when asked (ANTIGRAVITY_AUTO_RESUME_SETUP_SAYS_LEFT_STOPPED), so a caller that does not ask -
    # an older installer, the bootstrap - still hears 0.
    $SETUP_LEFT_STOPPED = 4
    # 5 means everything was done and the watcher, which was not running before this update because it had ended
    # unexpectedly in this sign-in - a crash, not a stop, a restart, a shutdown or a sign-out - was started again and
    # seen running (plugin_setup.py ended_by_itself, v0.6.24): a success, whose last word says why a watcher that was not running runs now. Said only
    # when asked (ANTIGRAVITY_AUTO_RESUME_SETUP_SAYS_STARTED_AGAIN), as 4 is.
    $SETUP_STARTED_AGAIN = 5
    # This run looks at the watcher again after the health check (watcher-running, below) and says the last word, so a
    # watcher setup could not confirm within its wait is "not confirmed yet" in setup's own line, not a verdict
    # the last word then contradicts (v0.6.17, the live acceptance's second round). Said as a variable for this one
    # call, the way the bootstrap says it to an installed setup that may be older.
    $env:ANTIGRAVITY_AUTO_RESUME_SETUP_WILL_LOOK_AGAIN = '1'
    $env:ANTIGRAVITY_AUTO_RESUME_SETUP_SAYS_LEFT_STOPPED = '1'
    $env:ANTIGRAVITY_AUTO_RESUME_SETUP_SAYS_STARTED_AGAIN = '1'
    try { $code = Invoke-Setup $setupArgs }
    finally {
        $env:ANTIGRAVITY_AUTO_RESUME_SETUP_WILL_LOOK_AGAIN = $null; $env:ANTIGRAVITY_AUTO_RESUME_SETUP_SAYS_LEFT_STOPPED = $null
        $env:ANTIGRAVITY_AUTO_RESUME_SETUP_SAYS_STARTED_AGAIN = $null
    }
    # A missing watcher file cannot become ready by waiting longer. Use the existing setup failure path.
    $missingWatcher = Get-MissingWatcherFile -Root $OwnedHome
    if ($missingWatcher) { Fail ('Watcher file missing or invalid after setup: ' + $missingWatcher); $code = 1 }
    $watcherUnconfirmed = $code -eq $SETUP_UNCONFIRMED
    $watcherLeftStopped = $code -eq $SETUP_LEFT_STOPPED
    $watcherStartedAgain = $code -eq $SETUP_STARTED_AGAIN
    if ($watcherStartedAgain) { $code = 0 }
    if ($code -ne 0 -and -not $watcherUnconfirmed -and -not $watcherLeftStopped) {
        Fail 'Setup did not complete. Nothing was removed; read the message above.'
        # A watcher stopped for this update that the failed setup did not start again is said, not left unsaid.
        if ($watcherWasRunning -and (Invoke-Setup @('watcher-running')) -ne 0) {
            Warn 'The watcher that was stopped for this update is not running, so nothing is being recovered now.'
            Write-Host '       Open Start Menu > Antigravity Auto Resume and use Start watcher, or run this again.'
        }
        exit 1
    }

    # Set up again: the sign-in record a keep-data uninstall left has been read by the window that started this run.
    Remove-SignInLeft
    foreach ($name in @($PickRecord, ($PickRecord + '.writing'), $PickUninstaller)) {
        $left = Join-Path $OwnedHome $name
        if (Test-OrdinaryFile $left) { $null = Remove-OwnedItem $left }
    }

    Set-DesktopShortcut

    Step 'Checking the installation'
    $null = Invoke-Setup @('doctor')
    $doctorCode = $LASTEXITCODE
    # Without Antigravity's `agy` command line no quota is read, so temporary stops are not continued: said at the end.
    $agyMissing = @($script:SetupLines | Where-Object { $_ -like 'Quota CLI (agy)  : not found*' }).Count -gt 0
    # v0.6.26 (update resilience, proposal 8): the health check's own problem line, which the last word repeats in place
    # of "Nothing else to do." - a ChatGPT app that is only closed is no problem there, and says so.
    $doctorProblem = $null
    if ($doctorCode -ne 0) {
        Warn 'The health check reported a problem. Recovery is installed but may not be ready.'
        $doctorProblem = @($script:SetupLines | Where-Object { $_ -like 'health check     : problem - *' }) | Select-Object -Last 1
        if (-not $doctorProblem) { $doctorProblem = 'health check     : problem - see the lines above' }
        $doctorProblem = $doctorProblem.Substring('health check     : problem - '.Length)
    }
    $nothingElse = if ($doctorProblem) { 'Recommended settings are already on. The health check found a problem: ' + $doctorProblem }
                   else { 'Recommended settings are already on. Nothing else to do.' }
    # Setup waits for the watcher it started while its process is alive, up to 45 seconds (plugin_setup.WATCHER_WAIT;
    # v0.6.22: the launcher takes 10 to 15 seconds before it starts the supervised child). A watcher can still take its
    # mutex just after that (v0.6.17 live acceptance: 6 to 9 seconds, on the wait it had then), and this run then ended
    # "could not be confirmed" under a health check that had just seen the mutex held. So it is looked at once more,
    # now, before the last word: a watcher running now is a watcher running.
    # The look's one line is said in English, for this English log, whatever Interface language the PC stores.
    if ($watcherUnconfirmed) {
        $env:ANTIGRAVITY_AUTO_RESUME_SETUP_ENGLISH = '1'
        try { if ((Invoke-Setup @('watcher-running')) -eq 0) { $watcherUnconfirmed = $false } }
        finally { $env:ANTIGRAVITY_AUTO_RESUME_SETUP_ENGLISH = $null }
    }

    $missingWatcher = Get-MissingWatcherFile -Root $OwnedHome
    if ($missingWatcher) { Fail ('Watcher file missing or invalid after the health check: ' + $missingWatcher) }
    # The Dashboard that closed for this update opens again on the new version, where it was (Open-ClosedDashboard).
    Open-ClosedDashboard -Updated

    Write-Host ''
    if ($script:Failed) { Write-Host 'Finished with problems. See the messages above.'; exit 1 }
    # What was done to an installation that was there: repaired (this version over itself) or updated.
    $keptLine = if ($repair) { 'Repaired. Your settings and pending recoveries were kept.' }
                else { 'Updated. Your settings and pending recoveries were kept.' }
    if ($watcherUnconfirmed) {
        if ($upgrade) { Write-Host $keptLine }
        else { Write-Host 'Installed.' }
        Write-Host 'The watcher could not be confirmed running, so nothing is being watched yet.'
        Write-Host 'Open Start Menu > Antigravity Auto Resume and use Start watcher, or run this again.'
    } elseif ($previousWatcherStillRunning) {
        Write-Host $keptLine
        Write-Host 'The previous version of the watcher was asked to stop and is still finishing'
        Write-Host 'what it was doing; nothing was ended by force. Once it has stopped, open'
        Write-Host 'Start Menu > Antigravity Auto Resume and use Start watcher - or sign out and back in.'
    } elseif ($watcherLeftStopped) {
        # The setup window reads the line after $keptLine for its Finish page (InstallerFlow.LeftStoppedLine).
        Write-Host $keptLine
        $what = if ($repair) { 'repair' } else { 'update' }
        Write-Host ('The watcher was not running before this ' + $what + ', so it was left stopped; nothing is being watched yet.')
        # v0.6.24: which - a watcher that ended by itself is started again ($watcherStartedAgain, below).
        Write-Host 'It had been stopped, or had ended with a restart, a shutdown or a sign-out, or had never started.'
        Write-Host 'Open Start Menu > Antigravity Auto Resume and use Start watcher, or use Start watcher on the Dashboard.'
    } elseif ($watcherStartedAgain) {
        Write-Host $keptLine
        $what = if ($repair) { 'repair' } else { 'update' }
        # Not InstallerFlow.LeftStoppedLine's start: the Finish page's left-stopped box is not this one's.
        Write-Host ('The watcher had ended unexpectedly before this ' + $what + ' (in this sign-in, not by a stop or ' +
                    'a restart), so it was started again and is running.')
        Write-Host $nothingElse
    } else {
        if ($upgrade) { Write-Host $keptLine }
        else { Write-Host 'Installed and running.' }
        Write-Host $nothingElse
    }
    if ($agyMissing) {
        # The setup window reads this line for its Finish page (InstallerFlow.NoAgyLine); the words are the catalog's
        # desktop.agy_missing.
        Write-Host ''
        Write-Host ('Without agy, tasks stopped by temporary errors (rate limits, server errors, timeouts) are not continued. ' +
                    'Tasks stopped by a usage limit still are, after the reset.')
    }
    Write-Host ''
    Write-Host 'To change anything: ask in Antigravity "open auto resume settings",'
    Write-Host 'or use Start Menu > Antigravity Auto Resume.'
    Complete-InstallRecord
    exit 0
} finally {
    # Every way out before the setup step - a put-back installation, a stop, an error - starts the stopped watcher again.
    try { Start-StoppedWatcher } catch { $script:WatcherLeftStopped = $true }
    if ($script:PutBackWhole -and -not $script:WatcherLeftStopped) { try { Complete-InstallRecord } catch { } }
    # Every way out once the Dashboard was asked to close - a stop, a put-back installation, an error - opens it again.
    try { Open-ClosedDashboard } catch { }
}
