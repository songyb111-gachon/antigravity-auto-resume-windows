"""Stage the plugin portion of a release from the same build as the core.

From rust, run python -B product/setup/stage.py BIN_DIR NEW_DIR.
The result is an archive input tree. Merge without overwriting entries.
No setup program runs here.
"""
import argparse
import json
from pathlib import Path
import re
import sys

PRODUCT = Path(__file__).resolve().parents[1]
RUST = PRODUCT.parent
BASE = RUST / "base"
sys.path.insert(0, str(BASE / "src/setup/rust"))
import product_scripts
import setup_parts

PROGRAMS = {
    "antigravity-plugin/scripts/on_stop.exe": "on_stop.exe",
    "antigravity-plugin/sidecars/relay/relay.exe": "relay.exe",
    "antigravity-plugin/mcp/run_mcp.exe": "mcp.exe",
}


def table(*sources):
    # The product table includes the published rows then replaces individual
    # literals in adapt!. product_release.table reads only flat tables.
    rows = {}
    for source in sources:
        text = source.read_text(encoding="utf-8")
        for key, value in re.findall(r'(\w+) (?:[A-Z_0-9]+|\$name) = ("(?:[^"\\]|\\.)*");', text):
            rows[key] = json.loads(value)
    return rows


def names():
    return table(RUST / "crates/product-names/src/antigravity.rs", PRODUCT / "names.rs")


def profile(bins, work, advanced=False):
    """Supply a private setup_part to setup_parts.payload or stage_product."""
    n = names()
    directory, spec = setup_parts.profile(n)
    if directory != PRODUCT or set(PROGRAMS) != {p for p in spec["payload"] if p.endswith(".exe")}:
        raise ValueError("unexpected plugin profile")
    work.mkdir()
    if advanced:
        spec["payload"].append("skills/antigravity-auto-resume-advanced/SKILL.md")
    for name in [spec["adapter"], *spec["payload"]]:
        if name in PROGRAMS:
            data = setup_parts.source(bins.resolve(strict=True), PROGRAMS[name])
        elif name == spec["adapter"]:
            data = setup_parts.source(PRODUCT, name)
        elif name.endswith(".py"):
            # Test-Archive in the published bootstraps still requires these
            # names. The native plugin publishes neither compatibility file.
            data = b"# Compatibility marker for the native plugin.\r\n"
        else:
            root = RUST.parent
            if name.startswith("skills/antigravity-auto-resume-advanced/"):
                root = root / "advanced"
            data = setup_parts.source(root, name)
            if advanced and name == "antigravity-plugin/plugin.json":
                row = json.loads(data)
                row["displayName"] += " Advanced"
                data = (json.dumps(row, indent=2) + "\n").replace("\n", "\r\n").encode()
        if not data:
            raise ValueError("empty plugin input")
        dest = work / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
    file = work / "setup.json"
    file.write_bytes((json.dumps(spec, indent=2) + "\n").encode())
    n["setup_part"] = str(file.resolve())
    return n


def setup_messages(body):
    """Emit the published progress and preflight lines around the shared transaction."""
    text = body.decode("utf-8").replace("\r\n", "\n")
    once = setup_parts.once
    text = once(text, "        Fail 'The desktop app was not found.'", """        Fail 'The Antigravity desktop app was not found.'
        Write-Host '       Install it or open it and run this installer again.'""")
    # Only preflight failures can offer another try. The uninstaller prints
    # the blocker on its own line, as the published window expects.
    check = "    Invoke-ProductAction 'check'"
    text = once(text, check + "\n    $blockers = Get-UninstallBlocker", """    try {
        Invoke-ProductAction 'check'
    } catch {
        Fail 'The plugin could not be checked, so nothing was removed.'
        Write-Host ('       ' + $_.Exception.Message)
        exit 1
    }
    $blockers = Get-UninstallBlocker""")
    text = once(text, check + "\n    $upgrade = Test-Path", """    Step 'Checking the Antigravity plugin'
    try {
        Invoke-ProductAction 'check'
    } catch {
        Fail $_.Exception.Message
        if ($_.Exception.Message -like 'Antigravity is holding the plugin files*') {
            Write-Host '       Close Antigravity and run this installer again.'
        }
        exit 1
    }
    $upgrade = Test-Path""")
    for action, line in (("Start-ProductPublication", "Copying"), ("Invoke-ProductAction 'remove'", "Removing")):
        at = f"    {action}\n"
        text = once(text, at, f"    Step '{line} the Antigravity plugin'\n" + at)
    # A later watcher check can replace SetupLines. Keep only the flag.
    doctor = "    $null = Invoke-Setup @('doctor')"
    text = setup_parts.once(text, doctor, doctor + """
    $agyMissing = @($script:SetupLines | Where-Object { $_ -like 'Quota CLI (agy)  : not found*' }).Count -gt 0""")
    end = "    Write-Host 'To change settings, open Start Menu > Antigravity Auto Resume.'"
    text = setup_parts.once(text, end, """    if ($agyMissing) {
        Write-Host ('Without agy, tasks stopped by temporary errors (rate limits, server errors, timeouts) are not continued. ' +
                    'Tasks stopped by a usage limit still are, after the reset.')
    }
""" + end)
    return text.replace("\n", "\r\n").encode("utf-8")


def updater(body):
    """Apply the published plugin contract only to the release we can go back to."""
    text = body.decode("utf8").replace("\r\n", "\n")
    once = setup_parts.once
    native = ", ".join("'payload/app/" + name + "'" for name in PROGRAMS)
    anchor = "                  'Install.cmd')"
    text = once(text, anchor, anchor + """
    if ($Version -ceq '0.1.4') {
        $native = @(""" + native + """)
        $required = @($required | Where-Object { $native -cnotcontains $_ })
        $required += 'payload/app/antigravity-plugin/mcp/run_mcp.py'
    }""")
    # The shared presence check alone accepts empty files. Match the published refusal.
    at = "            if ($names -notcontains $entry) { throw ('The archive is missing ' + $entry + '.') }"
    text = once(text, at, at + """
            $file = $archive.GetEntry($entry)
            if ($null -eq $file -or $file.Length -eq 0) { throw ('Missing or empty file: ' + $entry) }""")
    # Only the same-edition return to the known Advanced reader. Keep the core's
    # refusal for any other Advanced pick, including switches from Standard.
    at = "    if (-not $kept -or $Edition -eq 'advanced') { return $null }"
    text = once(text, at, """    if (-not $kept) { return $null }
    if ($Edition -eq 'advanced' -and ($number -cne '0.1.4' -or $InstalledEdition -ne 'advanced' -or
        (Get-SinceValue -Version $number -Table $AdvancedStateSince) -ne $AdvancedReadableFrom)) { return $null }""")
    at = "    if ((Compare-ProductVersion $target $PickFloor) -lt 0 -or $targetEdition -ne 'standard') {"
    text = once(text, at, r"""    if ((Compare-ProductVersion $target $PickFloor) -lt 0) { throw 'Unsupported version.' }
    if ($targetEdition -eq 'advanced' -and $Pick -and $Force -and $target -ceq '0.1.4' -and
        $installedEdition -eq 'advanced' -and -not $handover) {
        $ledger = $installHome
        foreach ($part in 'config','advanced','advanced.sqlite') {
            $ledger = Join-Path $ledger $part
            try { $item = Get-Item -LiteralPath $ledger -Force -ErrorAction Stop }
            catch [System.Management.Automation.ItemNotFoundException] { break }
            if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
                ($part -ne 'advanced.sqlite' -and -not $item.PSIsContainer) -or
                ($part -eq 'advanced.sqlite' -and (Get-StateForm $ledger) -ne $AdvancedReadableFrom)) {
                throw 'Cannot confirm the advanced state schema.'
            }
        }
    } elseif ($targetEdition -ne 'standard') {""")
    at = "    if ($NoStartup) { $arguments['SkipStartup'] = $true }"
    return once(text, at, at + """
    if ($Pick -and $Force -and $target -ceq '0.1.4') { $arguments['Force'] = $true }""").replace("\n", "\r\n").encode()


def finish(tree, advanced=False):
    """Complete the core's stage_product tree before writing either edition."""
    hand = tree / "setup-handover.json"
    marker = json.loads(hand.read_bytes())
    app = tree / "payload/app"
    for path in ("plugin/plugin.json", "antigravity-plugin/plugin.json"):
        row = json.loads((app / path).read_bytes())
        if row["version"] != marker["version"] or row["name"] != "antigravity-auto-resume":
            raise ValueError("inconsistent plugin metadata")
    record = json.loads((RUST.parent / "scripts/release.json").read_bytes())
    file = app / "scripts/release.json"
    generated = json.loads(file.read_bytes())
    if any(record[key] != generated[key] for key in ("owner", "repo", "archive", "download")):
        raise ValueError("unexpected release repository or archive")
    generated["advanced"] = record["advanced"]
    file.write_bytes((json.dumps(generated, indent=2) + "\n").encode())
    bootstrap = app / "scripts/bootstrap.ps1"
    bootstrap.write_bytes(updater(bootstrap.read_bytes()))
    script = tree / "install/install.ps1"
    script.write_bytes(setup_messages(script.read_bytes()))
    if advanced:
        package = app / "src/antigravity_auto_resume_advanced"
        package.mkdir()
        (package / "__init__.py").write_bytes(b"# Native Advanced edition marker.\r\n")
        marker["edition"] = "advanced"
        hand.write_bytes((json.dumps(marker, indent=2) + "\n").encode())
    template = record["advanced"] if advanced else record
    return template["archive"].replace("{version}", marker["version"])


def stage(bins, output, advanced=False):
    output.mkdir()
    n = profile(bins, output / "profile", advanced)
    base = table(BASE / "src/rust/crates/car-brand/src/codex.rs")
    for entries in (setup_parts.payload(n, False), product_scripts.scripts(base, n)):
        for name, data in entries:
            if name == "install/install.ps1":
                data = setup_messages(data)
            if name == "payload/app/scripts/bootstrap.ps1":
                data = updater(data)
            path = output / "archive" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as file:
                file.write(data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bins", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--advanced", action="store_true")
    args = parser.parse_args()
    stage(args.bins, args.output, args.advanced)
