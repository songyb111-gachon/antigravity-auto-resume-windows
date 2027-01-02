param([string]$Program, [string]$ScriptFile)
Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
$tokens = $null
$errors = $null
$tree = [Management.Automation.Language.Parser]::ParseFile($ScriptFile,[ref]$tokens,[ref]$errors)
if ($errors.Count) { throw $errors[0].Message }
# Extract only the adapter and the core's publication functions. Never
# dot-source the generated setup or evaluate any other part of its body.
$allowed = 'Invoke-ProductAdapter','Invoke-ProductAction','Start-ProductPublication','Undo-ProductPublication',
    'Read-ProductPublication','Complete-ProductPublication'
$hooks = @($tree.FindAll({ param($n)
    $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $allowed -contains $n.Name
}, $true))
if ($hooks.Count -ne $allowed.Count) { throw 'Missing publication hooks' }
foreach ($hook in $hooks) { . ([scriptblock]::Create(($hook.Extent.Text.Replace("WaitForExit(300000)", "WaitForExit(5000)")))) }
$script:PluginPublication = $null
$script:ProductPublicationPending = $false
$OwnedHome = Join-Path $env:TEMP 'test home'
$null = [IO.Directory]::CreateDirectory($OwnedHome)
$Journal = Join-Path $OwnedHome 'journal.json'
$AppDir = Join-Path $OwnedHome 'app'
$PayloadCore = $Program
$Core = $Program
$verifier = $Program
$AllowEditionChange = $false
$edition = 'standard'
$Uninstall = $false
$finishing = $false
function Test-OrdinaryFile($p) { return $p -ceq $script:Program }
function Ok($line) { $script:found = $line }
function Refusal($code, $pattern) {
    $env:STANDIN = $code
    try { Invoke-ProductAction 'check' }
    catch { if ($_.Exception.Message -like $pattern) { return }; throw }
    throw 'Expected a refusal'
}
$env:STANDIN = 'ok'
$answer = @(Invoke-ProductAdapter 'check')
if ($answer.Count -ne 1 -or $answer[0] -isnot [bool] -or -not $answer[0]) { throw 'Bad success' }
if ($script:found -cne 'Found Antigravity') { throw 'Missing app line' }
Refusal 'wrong' 'Antigravity is holding the plugin files*'
Refusal 'bad-code' '*did not confirm*'
foreach ($code in 'double','noise','empty') { Refusal $code '*one clear answer*' }
$env:STANDIN = 'ok'
$PayloadCore = 'wrong'
try { Start-ProductPublication; throw 'Unexpected success' }
catch { if ($_.Exception.Message -notlike '*did not confirm*') { throw } }
if (-not $script:ProductPublicationPending) { throw 'Undo not armed' }
$prior = Get-Content -LiteralPath $Journal -Raw -Encoding UTF8 | ConvertFrom-Json
if ($prior.publication -cne [IO.File]::ReadAllText("$OwnedHome\pending")) { throw 'Wrong identity' }
$script:PluginPublication = $null
$script:ProductPublicationPending = $false
Read-ProductPublication $prior
$PayloadCore = $Program
$Core = 'wrong'
Undo-ProductPublication
Undo-ProductPublication
if ($script:ProductPublicationPending -or
    (Get-Content -LiteralPath (Join-Path $OwnedHome 'pending') -Encoding UTF8) -cne 'restored') { throw 'Failed undo' }
$Uninstall = $true
$PayloadCore = 'wrong'
Invoke-ProductAction 'check'
Invoke-ProductAction 'remove'
$env:STANDIN = 'skipped'
Invoke-ProductAction 'check'
Invoke-ProductAction 'remove'
$env:STANDIN = 'saved'
Invoke-ProductAction 'remove'
$env:STANDIN = 'ok'
$finishing = $true
$env:ANTIGRAVITY_HOME = Join-Path $env:TEMP 'store\antigravity'
$place = Join-Path $env:TEMP 'store\config\plugins\antigravity-auto-resume'
$verifier = 'missing'
foreach ($action in 'check','remove') { Invoke-ProductAction $action }
$null = [IO.Directory]::CreateDirectory($place)
foreach ($action in 'check','remove') {
    try { Invoke-ProductAction $action; throw 'Accepted remaining plugin' }
    catch { if ($_.Exception.Message -notlike 'Run Uninstall.cmd*') { throw } }
}
$env:ANTIGRAVITY_HOME = 'relative\antigravity'
Refusal 'ok' 'Run Uninstall.cmd*'
$env:ANTIGRAVITY_HOME = Join-Path $env:TEMP 'store\antigravity'
$Uninstall = $false
$finishing = $false
$PayloadCore = $Program
$Core = $Program
if (-not $tree.Extent.Text.Contains('WaitForExit(300000)')) { throw 'Missing timeout' }
$env:STANDIN = 'hang'
try { Start-ProductPublication; throw 'Unexpected timeout success' }
catch { if ($_.Exception.Message -notlike '*timed out*') { throw } }
if (-not $script:ProductPublicationPending) { throw 'Timed out without undo' }
$env:STANDIN = 'ok'
Undo-ProductPublication
if ((Get-Content -LiteralPath (Join-Path $OwnedHome 'pending') -Encoding UTF8) -cne 'restored') { throw 'Timeout undo' }
'PowerShell adapter and installer parse passed'
