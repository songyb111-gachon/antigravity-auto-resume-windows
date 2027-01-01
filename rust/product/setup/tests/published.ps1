$release = Get-Content "$PSScriptRoot\release.json" -Raw -Encoding UTF8 | ConvertFrom-Json
$template = Get-EditionRelease $release $edition
if (Get-PinnedDigest $template $version) { throw 'Unexpected pin' }
if ((Compare-ProductVersion $version '0.1.4') -ne 1) { throw 'Not an update' }
$plan = Resolve-Edition -Installed $edition -Tree standard
if ($plan.Edition -cne $edition -or $plan.Verdict -cne 'same') { throw 'Changed edition' }
$name = $template.archive.Replace('{version}', $version)
$zip = Join-Path $PSScriptRoot $name
$sidecar = $zip + '.sha256'
$actual = Get-Sha256 $zip
Digest
if ([IO.File]::ReadAllText($sidecar) -cne "$actual  $name`n") { throw 'Sidecar format' }
$hand = Read-SetupHandover $zip $version $edition
if (-not $hand.Python) { throw 'Published path did not require Test-Archive' }
Test-Archive $zip $version $edition
$unpacked = Join-Path $PSScriptRoot 'unpacked'
[IO.Compression.ZipFile]::ExtractToDirectory($zip, $unpacked)
$setup = Resolve-SetupProgram $unpacked $hand.Setup
$header = [IO.File]::ReadAllBytes($setup)
$header[[BitConverter]::ToInt32($header, 60) + 22] = 0
[IO.File]::WriteAllBytes($setup, $header)
$rejected = $false
try { Resolve-SetupProgram $unpacked $hand.Setup }
catch {
    if (-not $_.Exception.Message.Contains('not a Windows program')) { throw }
    $rejected = $true
}
if (-not $rejected) { throw 'Accepted a non-executable header' }
if ((Get-Edition "$unpacked\payload\app\src") -cne $edition) { throw 'Wrong extracted edition' }
$rejected = $false
try { Read-SetupHandover "$PSScriptRoot\no-setup.zip" $version $edition }
catch {
    if (-not $_.Exception.Message.Contains('names no program of its own')) { throw }
    $rejected = $true
}
if (-not $rejected) { throw 'Missing setup program accepted' }
function Refused($Name, $Reason) {
    try { Test-Archive (Join-Path $PSScriptRoot $Name) $version $edition }
    catch {
        if (-not $_.Exception.Message.Contains($Reason)) { throw }
        return
    }
    throw "Accepted $Name without detecting $Reason"
}
