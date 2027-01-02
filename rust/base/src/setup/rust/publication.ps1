# The id belongs to this copy, even across a power cut during publish.
$script:ProductPublicationPending = $false
$script:PublishingHere = $false
$script:PublicationOnly = $false
function Invoke-ProductAction {
    param([string]$Action)
    $answer = @(Invoke-ProductAdapter $Action)
    if ($answer.Count -ne 1 -or $answer[0] -isnot [bool] -or -not $answer[0]) {
        throw ('Product setup refused ' + $Action)
    }
}

function Read-ProductPublication($Record) {
    if ($Record.version -ne 1 -or $Record.home -isnot [string] -or $Record.home -ine $OwnedHome -or
        $Record.copied -isnot [bool] -or -not $Record.copied -or
        $Record.publication -isnot [string] -or $Record.publication -cnotmatch '^[0-9a-f]{32}\z' -or
        $Record.publicationOnly -isnot [bool] -or $Record.moved -isnot [array] -or
        $Record.publicationOnly -ne ($Record.moved.Count -eq 0)) {
        throw 'Invalid plugin publication journal.'
    }
    $script:PluginPublication = $Record.publication
    $script:PublicationOnly = $Record.publicationOnly
    $script:ProductPublicationPending = $true
}

function Start-ProductPublication {
    param([switch]$Repair)
    if ($script:ProductPublicationPending) { throw 'Plugin publication already pending.' }
    $existing = Test-Path -LiteralPath $Journal -ErrorAction Stop
    if ($existing) {
        if (-not (Test-OrdinaryFile $Journal)) { throw 'Invalid migration journal.' }
        $record = Get-Content -LiteralPath $Journal -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($record.PSObject.Properties.Match('publication').Count) { throw 'Unfinished publication.' }
    } else {
        $record = [pscustomobject]@{version=1; home=$OwnedHome; copied=$true; moved=@()}
    }
    $id = [Guid]::NewGuid().ToString('N')
    $record | Add-Member NoteProperty publication $id
    $record | Add-Member NoteProperty publicationOnly (-not $existing)
    if ($Repair) { $record | Add-Member NoteProperty repair $true }
    $temp = $Journal + '.' + $id
    $bytes = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json $record -Depth 4))
    $out = [IO.File]::Open($temp, 'CreateNew', 'Write', 'None')
    try { $out.Write($bytes, 0, $bytes.Length); $out.Flush($true) } finally { $out.Dispose() }
    if ($existing) { [IO.File]::Replace($temp, $Journal, [NullString]::Value) }
    else { [IO.File]::Move($temp, $Journal) }
    Read-ProductPublication $record
    $script:PublishingHere = $true
    Invoke-ProductAction 'publish'
}

function Complete-ProductPublication {
    if (-not $script:ProductPublicationPending) { return }
    [IO.File]::Delete($Journal)
    $script:ProductPublicationPending = $false
    $script:PublishingHere = $false
    $script:PluginPublication = $null
}

function Undo-ProductPublication {
    if ($script:ProductPublicationPending) {
        Invoke-ProductAction 'restore'
        Complete-ProductPublication
    }
}
