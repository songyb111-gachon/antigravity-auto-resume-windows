//! What both repeat checks of this edition turn on.

/// What is turned on before anything is judged: every capability tests/rustdiff/soak_advanced.py arms (ARMED), each with
/// its reason there, and for the same reasons nothing else.
pub const ARMED: &[&str] = &[
    "capacity_retry",
    "early_reset",
    "once_more_when_unsure",
    "send_now",
    "parallel_dispatch",
    "empty_response",
    "subagent_parent",
    "usage_meter",
    "usage_analytics",
    "every_conversation",
    "fleet_view",
    "structured_rules",
    "codex_gave_up",
    "compact_continue",
    "keep_going",
    "reset_message",
    "prompt_queue",
];

/// The two that read every conversation's newest turn at each look: on the engine's turned clock every tick is a look,
/// 0.7 s in a test build. The whole watcher's check (repeat_host.rs) has them on, the engine's alone does not.
#[allow(dead_code)]
pub const LOOKING: &[&str] = &["empty_response", "subagent_parent"];

/// Turns ARMED on, but for `without`, as the Dashboard does.
/// `ask` is the edition's bridge: a command, its argument, its reply.
pub fn arm(without: &[&str], ask: &dyn Fn(&str, serde_json::Value) -> serde_json::Value) {
    // The fixture's engine, revisions and warnings stay fixed while we arm it. Each
    // successful move returns the generation required by the next one, so we need
    // the Dashboard's full list only once per world.
    let reply = ask("advanced-list", serde_json::json!({}));
    let shown = &reply["result"];
    let mut generation = shown["generation"].clone();
    for capability in ARMED.iter().filter(|each| !without.contains(each)) {
        let card = shown["capabilities"]
            .as_array()
            .and_then(|cards| cards.iter().find(|card| card["id"] == *capability))
            .unwrap_or_else(|| panic!("this edition offers no {capability}: {reply:.300}"));
        let answer = ask(
            "advanced-arm",
            serde_json::json!({
                "capability": capability, "state": "armed", "revision": card["revision"],
                "generation": generation, "engine_version": shown["engine_version"],
                "warnings": card["warnings"], "keep_on": false}),
        );
        assert_eq!(answer["result"]["done"], true, "{capability}: {answer}");
        generation = answer["result"]["generation"].clone();
    }
}
