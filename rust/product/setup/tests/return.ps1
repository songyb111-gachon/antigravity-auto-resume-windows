$target = '0.1.4'
$Pick = $target

$Force = $true
$NoStartup = $false
$plan = @{ Verdict = 'same' }
$installedEdition = $targetEdition
$installHome = Join-Path $PSScriptRoot 'installed product'
$release = Get-Content "$PSScriptRoot\native\payload\app\scripts\release.json" -Raw -Encoding UTF8 | ConvertFrom-Json
$entry = @{Version = $target; Assets = @($name, ($name + '.sha256')); Prerelease = $false}
$current = @{Version = '0.1.5'; Assets = @(); Prerelease = $false}
Assert-ProductState $installHome
$StateForm = Get-StateForm "$installHome\config\state.sqlite"
if ($StateForm -ne 6) { throw 'Unknown state' }
$table = Get-VersionTable @($current, $entry) '0.1.5' $installedEdition $release $false
$row = @($table.Rows | Where-Object { $_.Version -ceq $target -and $_.Edition -ceq $targetEdition })
if ($row.Count -ne 1) { throw 'Missing 0.1.4 pick' }
$row = $row[0]
if (-not $row -or $row.Answer -cne 'offered' -or $row.Detail -cne 'older,release,kept') {
    throw 'Missing 0.1.4 pick'
}
$zip = Join-Path $PSScriptRoot $name
$handover = Read-SetupHandover $zip $target $targetEdition
if ($handover) { throw 'The Python archive asked for handover' }
Test-Archive $zip $target $targetEdition
foreach ($bad in 'empty.zip','case.zip') {
    try { Test-Archive (Join-Path $PSScriptRoot $bad) $target $targetEdition }
    catch {
        if ($_.Exception.Message -notlike 'Missing or empty file: */run_mcp.py') { throw }
        continue
    }
    throw "Accepted broken Python launcher in $bad"
}
if ($targetEdition -eq 'standard') {
    $targetEdition = 'advanced'
    $refused = $false
    try { Check-Edition $installHome }
    catch {
        if ($_.Exception.Message -ne 'This release cannot read the selected version or edition.') { throw }
        $refused = $true
    }
    if (-not $refused) { throw 'Standard accepted Advanced' }
    $targetEdition = 'standard'
}
if ($targetEdition -eq 'advanced') {
    if (Get-VersionVerdict $entry advanced '0.1.5' standard $release $false $null '0.1.5') {
        throw 'Advanced return offered from Standard'
    }
    $wrong = Join-Path $PSScriptRoot 'wrong'
    $null = [IO.Directory]::CreateDirectory("$wrong\config\advanced")
    [IO.File]::WriteAllText("$wrong\config\advanced\advanced.sqlite", 'unknown')
    $refused = $false
    try { Check-Edition $wrong }
    catch {
        if ($_.Exception.Message -ne 'Cannot confirm the advanced state schema.') { throw }
        $refused = $true
    }
    if (-not $refused) { throw 'Unknown ledger accepted' }
}
Check-Edition $installHome
$Force = $false
if ((Switches).ContainsKey('Force')) { throw 'Invented consent' }
$Force = $true
$passed = Switches
if (-not $passed.ContainsKey('Force') -or -not $passed.Force) { throw 'Consent lost' }
[IO.File]::WriteAllText("$PSScriptRoot\arguments.json", ($passed | ConvertTo-Json))
