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


def publication(text, directory, part, order):
    if part.get("dry_only"):
        adapter = "function Invoke-ProductAdapter($Action) { throw 'Dry archive only' }"
    else:
        adapter = source(directory, part["adapter"]).decode("utf-8-sig").replace("\r\n", "\n")
        if not re.search(r"(?im)^function Invoke-ProductAdapter\b", adapter):
            raise ValueError("missing setup adapter")
    # Arm compensation before the first write, including a throw mid-publication.
    hooks = adapter + """
$script:ProductPublicationPending = $false
function Invoke-ProductAction {
    param([string]$Action)
    $answer = @(Invoke-ProductAdapter $Action)
    if ($answer.Count -ne 1 -or $answer[0] -isnot [bool] -or -not $answer[0]) {
        throw ('Product setup refused ' + $Action)
    }
}
function Start-ProductPublication {
    $script:ProductPublicationPending = $true
    Invoke-ProductAction 'publish'
}
function Undo-ProductPublication {
    if ($script:ProductPublicationPending) {
        Invoke-ProductAction 'restore'
        $script:ProductPublicationPending = $false
    }
}
"""
    text = once(text, "function Undo-Migration {", hooks + "\nfunction Undo-Migration {")
    for at in ("    $blockers = Get-UninstallBlocker", "    $upgrade = Test-Path -LiteralPath $AppDir"):
        text = once(text, at, "    Invoke-ProductAction 'check'\n" + at)
    at = "    Step 'Removing program files'"
    text = once(text, at, "    Invoke-ProductAction 'remove'\n" + at)
    if order == "before":
        at = "    Step 'Setting up the watcher'"
        text = once(text, at, "    Start-ProductPublication\n" + at)
    # Restore only after the new watcher has stopped and the old reader can take the state.
    at = "    $asideNew = @()"
    text = once(text, at, "    Undo-ProductPublication\n" + at)
    at = "    if ($canRestore) { Complete-Migration -Moved $moved }"
    publish = "\n    Start-ProductPublication" if order == "after" else ""
    text = once(text, at, at + publish + "\n    $script:ProductPublicationPending = $false")
    at = "    try { Start-StoppedWatcher"
    # For a reversible migration Undo-Migration alone knows if the watcher stopped
    # and whether the previous reader can still take the state.
    guard = " -and -not $canRestore" if order == "before" else ""
    return once(text, at, "    if ($script:ProductPublicationPending" + guard + ") {\n"
                "        Undo-ProductPublication\n    }\n" + at)


def history(text, policy, install):
    # A stable single form needs no conversion. Never apply Codex's transitions to it.
    for key in ("floor", "advanced_since", "keep_state", "watcher_stopped"):
        if not re.fullmatch(r"\d+\.\d+\.\d+", policy[key]):
            raise ValueError("invalid setup version")
    for key in ("schema", "advanced_form"):
        if type(policy[key]) is not int or policy[key] <= 0:
            raise ValueError("invalid state form")
    floor, advanced = policy["floor"], policy["advanced_since"]
    schema, form = policy["schema"], policy["advanced_form"]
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
    if install and n["plugin_order"] != "none":
        text = publication(text, directory, part, n["plugin_order"])
    return text
