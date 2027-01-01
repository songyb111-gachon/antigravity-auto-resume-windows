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
    """Preserve the two installer lines that frame the plugin transaction."""
    text = body.decode("utf-8").replace("\r\n", "\n")
    generic = "    Fail 'Setup could not confirm the app and installation folder.'"
    text = setup_parts.once(text, generic, """    if (@($claim).Count -eq 1 -and @($claim)[0] -ceq 'no-codex') {
        Fail 'The Antigravity desktop app was not found.'
        Write-Host '       Install it or open it and run this installer again.'
        exit 1
    }
""" + generic)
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


def stage(bins, output, advanced=False):
    output.mkdir()
    n = profile(bins, output / "profile", advanced)
    base = table(BASE / "src/rust/crates/car-brand/src/codex.rs")
    for entries in (setup_parts.payload(n, False), product_scripts.scripts(base, n)):
        for name, data in entries:
            if name == "install/install.ps1":
                data = setup_messages(data)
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
