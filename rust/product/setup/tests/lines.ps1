param([string]$Program, [string]$Install)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$tokens = $errors = $null
$tree = [Management.Automation.Language.Parser]::ParseFile($Install,[ref]$tokens,[ref]$errors)
if ($errors.Count) { throw $errors[0].Message }
$source = $tree.Extent.Text.Replace([Environment]::NewLine, [string][char]10)
$allowed = 'Invoke-ProductAdapter','Invoke-ProductAction','Step','Fail','Get-FreeAside'
foreach ($hook in $tree.FindAll({param($n)
    $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $allowed -contains $n.Name
}, $true)) { . ([scriptblock]::Create($hook.Extent.Text)) }

function Slice($begin,$end) {
    $a = $source.IndexOf($begin)
    $b = $source.IndexOf($end,$a+1)
    if ($a -lt 0 -or $b -le $a) { throw "Missing $begin" }
    return $source.Substring($a,$b-$a)
}
$OwnedHome = Join-Path $env:TEMP 'test home'
$null = [IO.Directory]::CreateDirectory($OwnedHome)
$AppDir = Join-Path $OwnedHome 'app'
$PayloadCore = $Core = $verifier = $Program
$AllowEditionChange = $finishing = $Uninstall = $false
$edition = 'standard'
function Test-OrdinaryFile($p) { return $p -ceq $script:Program }
$env:STANDIN = 'wrong'
# The two preflights exit on refusal. Capture Write-Host, including its exact spaces.
$check = Slice "    Step 'Checking the Antigravity plugin'" '    $upgrade = Test-Path'
$begin = "    try {" + [char]10 + "        Invoke-ProductAction 'check'"
$remove = Slice $begin '    $blockers = Get-UninstallBlocker'
$lines = @(& ([scriptblock]::Create($check.Replace('exit 1','return'))) 6>&1)
$Uninstall = $true
$lines += @(& ([scriptblock]::Create($remove.Replace('exit 1','return'))) 6>&1)
foreach ($step in 'Copying the program files','Copying the Antigravity plugin','Setting up the watcher',
                    'Checking the installation','Removing the Antigravity plugin','Removing program files') {
    $m = [regex]::Match($source,"(?m)^    Step '$step[^']*'$")
    if (-not $m.Success) { throw "Missing step $step" }
    $lines += @(& ([scriptblock]::Create($m.Value)) 6>&1)
}
$agyMissing = $true
$warn = Slice '    if ($agyMissing) {' "    Write-Host 'To change settings"
$lines += @(& ([scriptblock]::Create($warn)) 6>&1)
[IO.File]::WriteAllLines("$env:TEMP\lines.txt", [string[]]$lines)

# The second move in the same second must not nest inside the first.
function Get-Date { return [datetime]::new(2027,1,1) }
foreach ($suffix in '','-new') {
    $one = Get-FreeAside $AppDir $suffix
    $null = [IO.Directory]::CreateDirectory($one)
    $two = Get-FreeAside $AppDir $suffix
    if ($two -eq $one -or (Test-Path $two)) { throw 'Reused backup name' }
}
$first = Slice '    if ($script:PublishingHere -and $script:ProductPublicationPending' '    try { Start-StoppedWatcher'
$script:PublishingHere = $script:ProductPublicationPending = $true
$canRestore = $false
$stop = $wait = $undo = $false
function Invoke-Setup($words) { if ($words[0] -ceq 'stop') { $script:stop = $true } }
function Wait-WatcherEnded { $script:wait = $script:stop; return $script:wait }
function Undo-ProductPublication { $script:undo = $script:wait }
& ([scriptblock]::Create($first))
if (-not $undo) { throw 'First installation did not wait for stop before undo' }

# Observe the generated retention condition without deleting a runtime.
$ChosenRuntimes = Join-Path $OwnedHome 'runtimes'
$null = [IO.Directory]::CreateDirectory($ChosenRuntimes)
function Remove-OwnedItem($path) {
    if ($path -cne $ChosenRuntimes) { throw 'Wrong runtime folder' }
    $script:retired = $true
}
$policy = [scriptblock]::Create((Slice '    # D8:' '    Set-DesktopShortcut'))
$firstHere = $false
foreach ($editionChange in $false,$true) {
    foreach ($edition in 'standard','advanced') {
        $script:retired = $false
        & $policy
        if ($script:retired -ne ($editionChange -and $edition -eq 'standard')) { throw 'Lost chosen Python' }
    }
}
