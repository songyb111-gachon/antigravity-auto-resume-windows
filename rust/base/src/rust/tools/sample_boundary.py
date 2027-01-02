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
    log = folder / "log.json"
    sentences = {
        "queue_submission_started": "Example queue_submission_started",
        "queue_receipt_exit_nonzero": "Example queue_receipt_exit_nonzero {detail}",
        "queue_receipt_empty_stdout": "Example queue_receipt_empty_stdout",
        "queue_receipt_unrecognized_stdout": "Example queue_receipt_unrecognized_stdout",
        "waiting_for_app/desktop_app_unavailable": "Example waiting_for_app desktop_app_unavailable",
        "waiting_for_app/app_server_unmatched": "Example waiting_for_app app_server_unmatched",
        "waiting_for_app/app_server_unmatched:named_engine": "Example waiting_for_app app_server_unmatched:named_engine",
        "waiting_for_loaded_thread/notLoaded": "Example waiting_for_loaded_thread notLoaded",
        "waiting_for_loaded_thread/held_by_other_session": "Example waiting_for_loaded_thread held_by_other_session",
        "waiting_for_loaded_thread/version_newer_than_engine": "Example waiting_for_loaded_thread version_newer_than_engine",
        "waiting_for_usage/usage_probe_broken_answer": "Example waiting_for_usage usage_probe_broken_answer",
        "waiting_for_usage/usage_probe_broken_request": "Example waiting_for_usage usage_probe_broken_request",
        "waiting_for_usage/usage_probe_broken_start": "Example waiting_for_usage usage_probe_broken_start",
        "detection_unavailable_no_submission": "Example detection_unavailable_no_submission",
        "plug_record_withdrawn": "Example plug_record_withdrawn",
        "plug_record_withdraw_refused": "Example plug_record_withdraw_refused",
        "not_taken_up/unknown_conversation": "Example not_taken_up unknown_conversation",
        "not_taken_up/waiting_for_example": "Example not_taken_up waiting_for_example",
        "detection_unavailable_recorded_only": "Example recorded only",
    }
    log.write_text(json.dumps(sentences, indent=2), encoding="utf8")
    script = folder / "sample.js"
    style = folder / "sample.css"
    table = table.replace('TOOL_OPEN_SETTINGS = "open_settings"', 'TOOL_OPEN_SETTINGS = "open_example"')
    script.write_text("window.__CODEX_AUTO_RESUME = 'open_settings'; t('sample.literal'); t('sample.family.' + key);", encoding="utf8")
    style.write_text("/* sample style */\n:root { --font: system-ui, sans-serif; @LIGHT@ }", encoding="utf8", newline="\n")
    rows = {
        "look": "tests/data/sample_look.rs",
        "tip_pools": "yes",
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
        "report_rule": "Example rule",
        "report_note": "Example note",
        "report_windows": "yes",
        "log_words": log.as_posix(),
        "log_home": "this Example home",
        "log_adapter": "initialising Example adapter",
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
        "setup_plugin": "yes",
        "setup_install_lines": "0.27|plugin_check|Checking the Example plugin;0.62|plugin|Copying the Example plugin",
        "setup_update_lines": "0.40|prepare|Checking the Example plugin;0.68|plugin|Copying the Example plugin",
        "setup_remove_lines": "0.40|remove_plugin|Removing the Example plugin",
        "setup_held": "[x]  Example held before changes",
        "setup_held_remove": "Close Example before removing",
        "setup_held_word": "installer.done.blocked",
        "setup_again_word": "action.install",
        "setup_without": "Without Example tools",
        "setup_without_word": "installer.done.unconfirmed",
        "setup_no_app": "no-example",
        "app_exe_help": "cli.app_exe_help",
        "own_report": "yes",
        "local_card": "yes",
        "rescan_reason": "reason.",
        "no_answer_word": "action.install",
        "updated_from_word": "pick.floor",
        "pick_notes": "none",
        "reasons": "engine_unavailable app_server_unmatched",
        "card_refresh": "yes",
        "relay": "yes",
        "card_labels": "example.home example.version",
    }
    path = folder / "sample.rs"
    table += "".join(f"    {k} {k.upper()} = {json.dumps(v, ensure_ascii=False)};\n" for k, v in rows.items())
    path.write_text(table + "}\n", encoding="utf8", newline="\n")
    return path


if __name__ == "__main__":
    print(write(Path(sys.argv[1]).resolve(), *sys.argv[2:]))
