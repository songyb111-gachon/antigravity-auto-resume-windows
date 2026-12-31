//! The words that start every command line of Codex's that ours make: the engine, and its telemetry off.

/// `codex_exe` with its telemetry off (STANDARDS C10): the start of every command line of Codex's that ours make.
pub fn telemetry_off(codex_exe: &str) -> Vec<String> {
    [
        codex_exe,
        "-c",
        "analytics.enabled=false",
        "-c",
        "otel.exporter=\"none\"",
        "-c",
        "otel.trace_exporter=\"none\"",
        "-c",
        "otel.metrics_exporter=\"none\"",
        "-c",
        "otel.log_user_prompt=false",
        "-c",
        "chatgpt_base_url=\"https://chatgpt.com/backend-api/\"",
    ]
    .iter()
    .map(|each| (*each).to_owned())
    .collect()
}
