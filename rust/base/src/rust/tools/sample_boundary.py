"""Make the example product exercise the optional rows in the shared Rust tests.

Pass a fresh build directory and optionally a registered settings profile id.
Use the printed file as CAR_PRODUCT_NAMES with
--cfg car_product_file and run the product_boundary, product_limits and ledger_test
tests of car-control, car-appjoin, car-engine and car-store.
"""
import json
from pathlib import Path
import re
import sys


def write(folder, profile=None):
    folder.mkdir()
    example = Path(__file__).resolve().parents[1] / "crates/car-brand/tests/data/example_names.rs"
    table = example.read_text(encoding="utf8").rsplit("}", 1)[0]
    if profile:
        table = re.sub(r'\bid ID = .*?;', f'id ID = {json.dumps(profile)};', table)
    table = re.sub(r'\bapp APP = .*?;', 'app APP = "Example";', table)
    table = re.sub(r'\bapp_cli APP_CLI = .*?;', 'app_cli APP_CLI = "sample ";', table)
    script = folder / "sample.js"
    style = folder / "sample.css"
    table = table.replace('TOOL_OPEN_SETTINGS = "open_settings"', 'TOOL_OPEN_SETTINGS = "open_example"')
    script.write_text("window.__CODEX_AUTO_RESUME = 'open_settings'; t('sample.literal'); t('sample.family.' + key);", encoding="utf8")
    style.write_text("/* sample style */\n:root { --font: system-ui, sans-serif; @LIGHT@ }", encoding="utf8", newline="\n")
    rows = {
        "mcp_apart": "yes",
        "mcp_summary_only": "yes",
        "mcp_end_key": "ends_with_sample",
        "panel_script": script.as_posix(),
        "panel_style": style.as_posix(),
        "panel_mime": "text/html;profile=sample",
        "panel_tool_meta": '{"ui":{"resourceUri":"@URI@"},"sample/ui":{"entrypoints":[{"type":"aux_pane","title":"Example"},{"type":"global","title":"Example"}]}}',
        "panel_resource_meta": "null",
        "panel_result_meta": "null",
        "capacity_retry_after": "yes",
        "forced_ordinary_cap": "yes",
        "extra_notices": "terminal_permission=terminal_policy",
        "extra_skips": "waiting_for_example",
        "extra_reasons": "engine_incompatible",
        "report_version": "sample_version",
        "report_engine": "desktop",
        "report_version_form": "bare",
        "report_source": "desktop_view",
        "report_log_line": "compatibility: @WORD@ for Desktop @VERSION@ (",
        "report_log_passes": "VERIFIED CHECKED",
        "report_log_covers": "engine_present",
        "rescan_arrived": "marker_in_transcript",
        "report_written_reset": "yes",
        "retry_busy_ledger": "yes",
    }
    path = folder / "sample.rs"
    table += "".join(f"    {k} {k.upper()} = {json.dumps(v, ensure_ascii=False)};\n" for k, v in rows.items())
    path.write_text(table + "}\n", encoding="utf8", newline="\n")
    return path


if __name__ == "__main__":
    print(write(Path(sys.argv[1]).resolve(), *sys.argv[2:]))
