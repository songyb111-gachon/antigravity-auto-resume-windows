param([string]$Program, [string]$Install, [string]$Bootstrap)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Read just the named definitions. No top-level installer or bootstrap runs.
foreach ($path in $Install,$Bootstrap) {
    $tokens = $errors = $null
    $tree = [Management.Automation.Language.Parser]::ParseFile($path,[ref]$tokens,[ref]$errors)
    if ($errors.Count) { throw $errors[0].Message }
    $source = $tree.Extent.Text
    . ([scriptblock]::Create([regex]::Match($source, '(?m)^\$StateSchemaSince = .+$').Value))
    $names = 'Assert-ProductState','Get-StateForm','Get-Edition','Fail','Ok'
    if ($path -eq $Bootstrap) { $names += 'Invoke-ProductRepair' }
    foreach ($name in $names) {
        $nodes = @($tree.FindAll({param($n)
            $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -ceq $name
        }, $true))
        if ($nodes.Count -ne 1) { throw "Missing $name" }
        $body = $nodes[0].Extent.Text
        if ($name -eq 'Invoke-ProductRepair') { $repair = $body }
        else { . ([scriptblock]::Create($body)) }
    }
    foreach ($case in 'missing','empty','base','marked','future','damaged','unmarked','wrong') {
        $accepted = $true
        try { Assert-ProductState (Join-Path $env:TEMP $case) }
        catch {
            if ($_.Exception.Message -ne 'Cannot confirm the product state schema.') { throw }
            $accepted = $false
        }
        if ($accepted -ne ($case -in 'missing','empty','base','marked')) { throw "Wrong schema verdict $case" }
    }
}

$root = Join-Path $env:TEMP 'test home'
$null = [IO.Directory]::CreateDirectory("$root\app\bin")
$null = [IO.Directory]::CreateDirectory("$root\app\src")
$null = [IO.Directory]::CreateDirectory("$root\config")
[IO.File]::Copy("$env:TEMP\marked\config\state.sqlite","$root\config\state.sqlite")
[IO.File]::Copy($Program,"$root\app\bin\antigravity-auto-resume.exe")
[IO.File]::WriteAllText("$root\.owned-by-antigravity-auto-resume", 'owned')
$journal = "$root\.antigravity-auto-resume-install-journal.json"
$mark = "$root\pending"
$python = 'forbidden'
$setup = 'stand-in'
$NoStartup = $true
function Resolve-OutsideRun($Script,$Arguments,$Environment) {
    if (($Arguments -join ' ') -cne '-X disable-remote-debug stand-in setup --keep-state --no-startup' -or
        [IO.File]::ReadAllText($mark) -cnotmatch '^[0-9a-f]{32}$') { throw 'Setup before publication or lost choices' }
    $script:ran = $true
    return $script:outcome
}
# Only the setup stand-in may answer. For code 2 leave the watcher unconfirmed.
$repair = $repair.Replace('& $python @arguments', "throw 'Unexpected launch'").Replace(
    "& "+'$python -X disable-remote-debug $setup'+" 'watcher-running'", '$global:LASTEXITCODE = 1')
if ($repair.Contains('& $python')) { throw 'Unexpected launch path' }
function Attempt($body, $want, $called) {
    . ([scriptblock]::Create($body))
    $script:ran = $false
    $result = -1
    Invoke-ProductRepair $root ([ref]$result)
    if ($result -ne $want -or $script:ran -ne $called) { throw "Repair returned $result, setup $script:ran" }
}
[IO.File]::WriteAllText($mark, 'original')
$env:STANDIN = 'wrong'
$line = (Attempt $repair 1 $false 6>&1 | Out-String)
if (-not $line.Contains('  [!] Antigravity is holding the plugin files') -or
    (Test-Path $journal) -or [IO.File]::ReadAllText($mark) -cne 'original') { throw 'Changed on refusal' }
$env:STANDIN = 'repair'
$env:STANDIN_PRIOR = $null
$outcome = 0
foreach ($cut in "Invoke-ProductAction 'check'", 'Read-ProductPublication $record',
                 'Start-ProductPublication -Repair', 'if ($code -in 0,2,4,5)', 'Complete-ProductPublication }') {
    [IO.File]::WriteAllText($mark, 'original')
    $at = $repair.IndexOf($cut)
    if ($at -lt 0) { throw "Missing step $cut" }
    if ($cut -eq 'Read-ProductPublication $record') {
        $broken = $repair.Replace("Invoke-ProductAction 'publish'", 'throw "cut"').Replace(
            'if ($script:PublishingHere -and $script:ProductPublicationPending)', 'if ($false)')
    } elseif ($cut -like 'Complete-*') {
        $broken = $repair.Replace($cut, 'Complete-ProductPublication; return }')
    } else {
        if ($cut -notlike 'if (*') { $at += $cut.Length }
        $broken = $repair.Insert($at, '; return; ')
    }
    Attempt $broken 1 ($cut -like 'if (*' -or $cut -like 'Complete-*')
    if ((Test-Path $journal) -ne ($cut -notlike 'Complete-*' -and $cut -notlike '*check*')) { throw "Journal at $cut" }
    # A cut after commit leaves the new plugin in place. Every earlier
    # retry must restore the original before publishing again.
    if ($cut -like 'Complete-*') {
        $env:STANDIN_PRIOR = [IO.File]::ReadAllText($mark)
        if ($env:STANDIN_PRIOR -cnotmatch '^[0-9a-f]{32}$') { throw 'Lost committed plugin' }
    }
    Attempt $repair 0 $true
    $env:STANDIN_PRIOR = $null
    if ((Test-Path $journal) -or [IO.File]::ReadAllText($mark) -cnotmatch '^[0-9a-f]{32}$') { throw "Retry $cut" }
}
foreach ($outcome in 1,2,4,5) {
    [IO.File]::WriteAllText($mark, 'original')
    Attempt $repair $outcome $true
    if ((Test-Path $journal) -or ([IO.File]::ReadAllText($mark) -ceq 'original') -ne ($outcome -eq 1)) {
        throw "Commit at $outcome"
    }
}
[IO.File]::WriteAllText($journal, '{"publicationOnly":false}')
Attempt $repair 1 $false
if ([IO.File]::ReadAllText($journal) -cne '{"publicationOnly":false}') { throw 'Consumed install journal' }
