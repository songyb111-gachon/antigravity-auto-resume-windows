"""Generate the two PowerShell variants at staging time. The published originals stay byte-for-byte."""
from pathlib import Path
import re

import setup_parts

ROOT = Path(__file__).resolve().parents[3]


def without_plugins(text):
    """Remove only the calls to the app's CLI and its cache. Keep the core's ownership checks."""
    def cut(begin, end, replacement=""):
        nonlocal text
        if text.count(begin) != 1:
            raise ValueError(f"installer changed at {begin}")
        start = text.index(begin)
        text = text[:start] + replacement + text[text.index(end, start):]

    cut("# Each Codex call has", "$Payload     =")
    cut("function Write-PluginNotUpdated {", "function Get-OwnedMcpProcess {")
    cut("function Invoke-Codex {", "function Remove-OwnedItem {")
    cut("\n    $codex = Get-CodexCli\n", "\n    if ($script:Failed) {")
    cut("\n$codex = Get-CodexCli\n", "\n$nothingChanged =")
    cut("    Step 'Registering the Codex plugin'", "    $stale = Get-OwnedMcpProcess")
    text = text.replace("    if ($canRestore) { & $registerPlugin }\n", "")
    # Direct Install.cmd has no carrier. Ask the core's app-specific part
    # before claiming, and accept only its exact positive answer.
    text = text.replace(", $PluginCacheRoot)", ")")
    text = text.replace("& $PayloadCore 'claim-home'", "& $PayloadCore 'setup-answers'")
    gate = "$OwnedHome = Resolve-Canonical (@($claim)[1])"
    if text.count(gate) != 1 or text.count("& $PayloadCore 'setup-answers'") != 1:
        raise ValueError("installer claim changed")
    text = text.replace(gate, """if (@($claim).Count -ne 2 -or @($claim)[0] -cnotin 'owned','claimed' -or
    [string]::IsNullOrWhiteSpace([string]@($claim)[1])) {
    Fail 'Setup could not confirm the app and installation folder.'
    exit 1
}
""" + gate)
    text = text.replace("Restarting the plugin tools on the new version", "Stopping the old MCP launcher")
    text = text.replace("    Write-Host 'To change anything: open Codex and ask \"open auto resume settings\",'\n"
                        "    Write-Host 'or use Start Menu > Codex Auto Resume.'",
                        "    Write-Host 'To change settings, open Start Menu > Codex Auto Resume.'")
    for forbidden in ("Get-CodexCli", "Invoke-Codex", "$PluginCacheRoot", "$registerPlugin",
                      "Get-InstalledPluginSource", "Get-MarketplaceRoot", "OpenAI\\Codex", "CODEX_HOME"):
        if forbidden in text:
            raise ValueError(f"unexpected plugin access in installer: {forbidden}")
    return text


def render(text, base, names):
    """Match longest first, in one pass. A value supplied by a product is never itself input."""
    keys = """name slug windows marketplace project install_root owner_marker installing removing journal
              pick_record pick_uninstaller policy_path install_mutex settings host launcher setup link library
              mcp_exe icon manifest manifest_path plugin_dir package advanced_package compat_url advanced_url
              compat_data uninstall_root""".split()
    keys.extend(k for k in base if k.startswith("env_") and base[k].startswith(("CODEX_AUTO_RESUME_", "CODEX_AR_")))
    pairs = {base[k]: names[k] for k in keys}
    for k in ("icon", "settings", "start_log"):
        pairs[base[k].replace(".", r"\.")] = names[k].replace(".", r"\.")
    for k in ("layout_file", "start_log"):
        pairs[Path(base[k]).stem] = Path(names[k]).stem
    pairs[base["close_event"].removesuffix("{}")] = names["close_event"].removesuffix("{}")
    pairs.update({
        "CODEX_AUTO_RESUME_": names["env_home"].removesuffix("HOME"),
        "codex_compat_advanced.json": names["advanced_url"].rsplit("/", 1)[1],
        "ChatGPT/Codex": names["app"],
        "ChatGPT": names["app"],
        "OpenAI.Codex": names["app_id"],
        "Codex": names["app"],
        "codex": names["id"],
    })
    for value in pairs.values():
        if not re.fullmatch(r"[a-zA-Z0-9_ ./\\:{}?&=~-]+", value):
            raise ValueError(f"not a literal setup name: {value!r}")
    pattern = "|".join(map(re.escape, sorted(pairs, key=len, reverse=True)))
    return re.sub(pattern, lambda m: pairs[m[0]], text)


def scripts(base, names):
    for source, target in (
        ("src/setup/rust/install.ps1", "install/install.ps1"),
        ("scripts/bootstrap.ps1", "payload/app/scripts/bootstrap.ps1"),
        ("src/setup/python/Install.cmd", "Install.cmd"),
        ("src/setup/python/Uninstall.cmd", "Uninstall.cmd"),
    ):
        original = (ROOT / source).read_bytes()
        if names == base:
            yield target, original
            continue
        text = original.decode("utf-8").replace("\r\n", "\n")
        if target == "install/install.ps1" and names["id"] != "codex":
            text = without_plugins(text)
        if names["id"] != "codex":
            text = text.replace("this copy of the plugin", "this copy of the updater")
            text = text.replace("digest pinned in this plugin", "digest pinned in this updater")
            text = text.replace("asked whether Codex takes plugins", "checked for the app")
            text = text.replace("This plugin is incomplete", "This installation is incomplete")
            text = text.replace("The plugin manifest", "The product manifest")
            text = text.replace("Only the Codex Auto Resume marketplace", "Only Codex Auto Resume")
            if source == "scripts/bootstrap.ps1":
                text = "<#\n    Check or install a release of Codex Auto Resume.\n" + text[text.index("#>"):]
        if target == "install/install.ps1":
            # An archive can be given a different home. Do not run even its installed
            # verifier until the selected product's own marker is an ordinary file.
            start = "    $verifier = $PayloadCore"
            answer = "    $OwnedHome = Resolve-Canonical (@($verify)[-1])"
            if text.count(start) != 1 or text.count(answer) != 1:
                raise ValueError("uninstall ownership check changed")
            text = text.replace(start, """    if (-not (Test-OrdinaryFile (Join-Path $InstallHome $OwnerMarker))) {
        Fail 'The installation marker is missing or invalid. Nothing was removed.'
        exit 1
    }
""" + start).replace(answer, """    if (@($verify).Count -ne 2 -or @($verify)[0] -cne 'owned') {
        Fail 'Setup could not verify the installation. Nothing was removed.'
        exit 1
    }
""" + answer)
        text = render(text, base, names)
        if target.endswith(".ps1"):
            text = setup_parts.customize(text, names, target == "install/install.ps1")
        yield target, text.replace("\n", "\r\n").encode("utf-8")
