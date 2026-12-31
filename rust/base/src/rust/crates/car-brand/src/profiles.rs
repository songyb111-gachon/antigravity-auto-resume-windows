//! Published record and wire formats, selected by the same id as the store and settings.
use crate::vocab_gen::{domain_public, domain_usage};

pub struct Profile {
    /// Exact state basename and prefix of its atomic writer's random temporary.
    pub state_files: &'static [(&'static str, &'static str)],
    pub open_request: [u8; 4],
    pub recovery_rules: &'static [&'static str],
    pub words: &'static [&'static str],
    /// None selects the native protocol result, otherwise only the named probe failures count.
    pub probe_failures: Option<&'static [(&'static str, &'static str)]>,
    pub relay_waits: &'static [&'static str],
    pub relay_refusals: &'static [&'static str],
    pub buckets: &'static [&'static str],
    pub pools: &'static [&'static str],
    /// Weekly quota slot and its length for independently metered pools.
    pub weekly: Option<(&'static str, i64)>,
}

const BASE: Profile = Profile {
    open_request: *b"CARP",
    state_files: &[],
    recovery_rules: &["usage_protocol"],
    words: &[
        "detection_blocked:engine_missing",
        "detection_blocked:history_unreadable",
        "recovery_blocked:usage_protocol",
    ],
    probe_failures: Some(&[]),
    relay_waits: &[],
    relay_refusals: &[],
    buckets: &[],
    pools: &[],
    weekly: None,
};

const POOLS: &[&str] = &["gemini", "claude_gpt"];

pub const THIS: Profile = match include!("product.in").id.as_bytes() {
    b"codex" => Profile {
        recovery_rules: domain_public::RECOVERY_RULES,
        words: domain_public::WORDS,
        probe_failures: None,
        buckets: domain_usage::BUCKETS,
        ..BASE
    },
    b"antigravity" => Profile {
        open_request: *b"AARP",
        state_files: &[
            ("desktop-compat.json", "desktop-compat."),
            ("relay-seen.json", "relay-seen."),
        ],
        recovery_rules: &["relay_refuses", "usage_protocol"],
        words: &[
            "detection_blocked:engine_missing",
            "detection_blocked:history_unreadable",
            "recovery_blocked:relay_refuses",
            "recovery_blocked:usage_protocol",
        ],
        probe_failures: Some(&[
            ("agy_output_unreadable", "usage_probe_broken_answer"),
            ("pool_absent", "usage_probe_broken_answer"),
            ("no_binding_bucket", "usage_probe_broken_answer"),
            ("agy_timeout", "usage_probe_broken_start"),
        ]),
        relay_waits: &["queue_process_not_started", "thread_submission_cooldown"],
        relay_refusals: &[
            "refused:agentapi_unavailable",
            "refused:format",
            "refused:launch",
            "refused:request_id",
            "refused:unbound",
        ],
        buckets: POOLS,
        pools: POOLS,
        weekly: Some(("secondary", 10080)),
    },
    _ => BASE,
};
