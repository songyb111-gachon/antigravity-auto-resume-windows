//! Whether a route may be offered, against the published Python (`golden/export2_readiness.py`).
mod fixtures;
use app_antigravity::{
    cli::{Loaded, gate},
    errors::Pool,
    quota::{Bucket, Pools, QuotaReason, Reading, Window, parse_usage},
    readiness::{
        Basis, Client, CreditGuard, Live, Quota, READING_SECONDS, Readiness, Reason, StopKind,
        client_ready,
        compat::{Verdict, is_version, verdict_for},
        desktop_loaded,
        plugin::{Edition, PluginFolder, plugin_copy, relay_word},
        quota_ready, readiness,
    },
    relay::document::{BEAT_FORMAT, Identity, RelayStatus, relay_status},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn cases(text: &str) -> Vec<Value> {
    serde_json::from_value(crate::fixtures::read(text)).expect("fixtures")
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
const VERDICTS: [Verdict; 6] = [
    Verdict::Verified,
    Verdict::Checked,
    Verdict::Compatible,
    Verdict::FailedHere,
    Verdict::Incompatible,
    Verdict::Unknown,
];
fn verdict(word: &Value) -> Verdict {
    VERDICTS
        .into_iter()
        .find(|v| v.as_str() == text(word))
        .expect("a verdict")
}
/// A relay in this state, made by the reader of heartbeats. It is run (1, 900).
fn relay(state: &str) -> RelayStatus {
    let beat =
        json!({"format": BEAT_FORMAT, "pid": 1, "started_at": 900.0, "last_beat_at": 1000.0});
    let now = if state == "on" { 1001.0 } else { 2000.0 };
    let raw = beat.to_string();
    let found = match state {
        "off" => RelayStatus::Off,
        "stale" => RelayStatus::Stale,
        _ => relay_status(
            app_antigravity::relay::document::BeatFile::Read(raw.as_bytes()),
            now,
        ),
    };
    assert_eq!(found.as_str(), state);
    found
}
const RUN: Identity = Identity {
    pid: 1,
    started_at: 900.0,
};

#[test]
fn golden_versions_and_verdicts() {
    let all = cases(include_str!("golden/ready_compat.json"));
    let mut sent_to = 0;
    for c in &all {
        let data = c["data"].is_object().then_some(&c["data"]);
        let ours = verdict_for(c["version"].as_str(), data);
        assert_eq!(ours.as_str(), c["word"], "{c}");
        assert_eq!(ours.gate_word(), c["gate"], "{c}");
        sent_to += usize::from(ours != Verdict::Unknown);
    }
    println!(
        "compatibility: {} cases, {sent_to} known, 0 differ",
        all.len()
    );
    assert!(sent_to >= 100);
    assert!(is_version("2.38.0") && is_version("2.38.0.1") && !is_version("2.38.0.0"));
    // A word the data may not hold is no leave to send.
    assert_eq!(
        verdict_for(
            Some("1.2.3"),
            Some(&json!({"default": "fine", "versions": {}}))
        ),
        Verdict::Unknown
    );
    assert_eq!(
        verdict_for(Some("1.2.3"), Some(&json!({}))),
        Verdict::Unknown
    );
}

#[test]
fn golden_engine_gate_and_loaded() {
    for c in cases(include_str!("golden/ready_engine.json")) {
        // A heartbeat without its identity cannot establish a running relay.
        let relay = if c["state"] == "on" && c["identity"] == false {
            RelayStatus::Stale
        } else {
            relay(text(&c["state"]))
        };
        let ours = client_ready(
            Client::Desktop {
                home_found: c["home"] == true,
                relay: &relay,
                verdict: verdict(&c["word"]),
            },
            CreditGuard::AfterResetOnly,
        );
        let theirs = match text(&c["gate"]) {
            "verified" | "checked" | "structurally_compatible" => Ok(()),
            "incompatible" | "failed_here" => Err(Reason::EngineIncompatible),
            _ => Err(Reason::EngineUnknown),
        };
        assert_eq!(ours, theirs, "{c}");
    }
    for c in cases(include_str!("golden/ready_loaded.json")) {
        let other = Identity {
            pid: 4,
            started_at: 900.0,
        };
        let run = |same: bool| Some(if same { RUN } else { other });
        let ours = desktop_loaded(
            &relay(text(&c["state"])),
            run(c["same"] == true),
            c["idle"].as_bool(),
            run(c["after"] == true),
            c["cli"].as_bool(),
        );
        assert_eq!(ours.as_str(), c["loaded"], "{c}");
    }
    assert_eq!(
        desktop_loaded(&relay("on"), Some(RUN), Some(true), Some(RUN), None),
        Loaded::Unknown
    );
    for c in cases(include_str!("golden/ready_word.json")) {
        let runs = c["source"].as_str().map(|source| source != "installed");
        assert_eq!(
            relay_word(&relay(text(&c["state"])), runs).as_str(),
            c["word"],
            "{c}"
        );
    }
}

#[test]
fn golden_plugin_copies() {
    let all = cases(include_str!("golden/ready_plugin.json"));
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &all {
        let installed = if c["installed"] == "advanced" {
            Edition::Advanced
        } else {
            Edition::Standard
        };
        let sidecar = c["sidecar"].as_str().map(str::as_bytes);
        // The caller asks Windows about the folder the plugin names, and only about that.
        let named = sidecar.and_then(app_antigravity::readiness::plugin::bound_home);
        let folder = match text(&c["folder"]) {
            "missing" => PluginFolder::Missing,
            "there" => PluginFolder::There {
                plugin_json: c["plugin"].as_str().map(str::as_bytes),
                sidecar_json: sidecar,
                same_home: c["same"]
                    .as_bool()
                    .map(|same| same && named.as_deref() == c["bound"].as_str()),
            },
            _ => PluginFolder::Unsafe,
        };
        let ours = plugin_copy(folder, installed);
        assert_eq!(ours.as_str(), c["state"], "{c}");
        use app_antigravity::readiness::plugin::PluginCopy::{OtherInstallation, Present};
        let (copy, matches) = match ours {
            Present { edition, matches } => (Some(edition.as_str()), matches),
            OtherInstallation(edition) => (Some(edition.as_str()), false),
            _ => (None, false),
        };
        assert_eq!(
            json!([copy, matches]),
            json!([c["copy"], c["matches"]]),
            "{c}"
        );
        *seen.entry(ours.as_str()).or_default() += 1;
    }
    println!("plugin copies: {} cases, {seen:?}, 0 differ", all.len());
    assert!(seen.len() == 4 && seen.values().all(|n| *n >= 20));
}

fn pool(v: &Value) -> Pool {
    match text(v) {
        "gemini" => Pool::Gemini,
        "claude_gpt" => Pool::ClaudeGpt,
        _ => Pool::Unknown,
    }
}
fn fill(entry: &mut Reading, v: &Value) {
    use QuotaReason::*;
    entry.available = v["available"].as_bool();
    entry.reset_at = v["reset_at"].as_f64();
    entry.reason = [
        LiveReading,
        QuotaStopReset,
        QuotaStopUnknown,
        AgyMissing,
        AgyTimeout,
        AgyReadingPending,
        PoolAbsent,
    ]
    .into_iter()
    .find(|r| r.as_str() == text(&v["reason"]))
    .expect("a reason");
    entry.buckets = v["buckets"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| Bucket {
            id: String::new(),
            window: Some(if b["window"] == "5h" {
                Window::FiveHours
            } else {
                Window::Weekly
            }),
            disabled: b["disabled"] == true,
            remaining: b["remaining"].as_f64(),
            fraction: true,
            reset_at: None,
        })
        .collect();
}
fn pools(v: &Value) -> Pools {
    let mut pools = parse_usage(b"");
    fill(&mut pools.gemini, &v["gemini"]);
    fill(&mut pools.claude_gpt, &v["claude_gpt"]);
    pools
}

#[test]
fn golden_quota_of_a_recovery() {
    let all = cases(include_str!("golden/ready_quota.json"));
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for c in &all {
        let f = &c["facts"];
        let (entries, live) = (
            pools(&f["entries"]),
            f["live"].is_object().then(|| pools(&f["live"]["pools"])),
        );
        let (ours, why) = quota_ready(&Quota {
            stop: if f["category"] == "usage_limit" {
                StopKind::UsageLimit
            } else {
                StopKind::Temporary
            },
            blocked_pool: pool(&f["pool"]),
            conversation_pool: pool(&f["conversation_pool"]),
            pools: Some(&entries),
            credits: CreditGuard::AfterResetOnly,
            live: live.as_ref().map(|pools| Live {
                age: f["live"]["age"].as_f64(),
                pools: Some(pools),
            }),
            newest_stop: f["stopped"].as_f64(),
            detected_at: f["detected_at"].as_f64(),
            failed_at: f["completed_at"].as_f64(),
            now: f["now"].as_f64().expect("now"),
            requires_live: f["requires_live"] == true,
        });
        let available = match ours {
            Ok(_) => Some(true),
            Err(Reason::UsageUnavailable) => Some(false),
            Err(_) => None,
        };
        assert_eq!(json!(available), c["available"], "{ours:?} {why:?} {c}");
        // The reading's word is the reference's but for one, which has two names there.
        let word = if why == QuotaReason::UnknownUsage {
            "usage_unknown"
        } else {
            why.as_str()
        };
        let theirs = if c["reason"] == "unknown_usage" {
            "usage_unknown"
        } else {
            text(&c["reason"])
        };
        assert_eq!(word, theirs, "{c}");
        *seen.entry(format!("{ours:?}")).or_default() += 1;
    }
    println!("quota: {} cases, {seen:?}, 0 differ", all.len());
    assert!(seen["Ok(AfterReset)"] >= 50 && seen["Ok(LiveReading)"] >= 100 && seen.len() == 4);
}

fn entries(reason: QuotaReason, available: Option<bool>) -> Pools {
    let mut all = parse_usage(b"");
    all.gemini.available = available;
    all.gemini.reason = reason;
    all
}
fn after_the_reset(pools: &Pools) -> Quota<'_> {
    Quota {
        stop: StopKind::UsageLimit,
        blocked_pool: Pool::Gemini,
        conversation_pool: Pool::Gemini,
        pools: Some(pools),
        credits: CreditGuard::AfterResetOnly,
        live: None,
        newest_stop: Some(1.7599e9),
        detected_at: Some(1.7599e9),
        failed_at: Some(1.7599e9),
        now: 1.76e9,
        requires_live: false,
    }
}

/// The maintainer's decision of 2026-12-13: once the reset written in the stop has passed, the desktop is sent to
/// without any live reading, whether there is no `agy`, a reading that failed or one that is still being taken. The
/// credit setting cannot be read, and holds nothing back.
#[test]
fn after_the_reset_no_live_reading_is_needed() {
    let on = relay("on");
    let desktop = Client::Desktop {
        home_found: true,
        relay: &on,
        verdict: Verdict::Compatible,
    };
    let passed = entries(QuotaReason::QuotaStopReset, Some(true));
    let empty = parse_usage(b"");
    for live in [
        None,
        Some(Live {
            age: None,
            pools: None,
        }),
        Some(Live {
            age: Some(5.0),
            pools: None,
        }),
        Some(Live {
            age: Some(9000.0),
            pools: Some(&empty),
        }),
    ] {
        let quota = Quota {
            live,
            ..after_the_reset(&passed)
        };
        assert_eq!(
            readiness(desktop, Loaded::Loaded, &quota),
            Readiness::Offered(Basis::AfterReset)
        );
        // A temporary error is another matter: that reset says nothing of the quota now.
        let other = Quota {
            stop: StopKind::Temporary,
            ..quota
        };
        assert_eq!(
            readiness(desktop, Loaded::Loaded, &other),
            Readiness::Held(Reason::UsageUnknown)
        );
        // And `agy` is run on a live reading alone.
        let agy = Quota {
            requires_live: true,
            credits: CreditGuard::RunSetting { works: true },
            ..quota
        };
        let cli = Client::Cli(gate::EngineState::Checked);
        assert_eq!(
            readiness(cli, Loaded::Loaded, &agy),
            Readiness::Held(Reason::UsageUnknown)
        );
    }
    // Before the reset it is held, on the desktop as well.
    let ahead = entries(QuotaReason::QuotaStopReset, Some(false));
    let quota = after_the_reset(&ahead);
    assert_eq!(
        readiness(desktop, Loaded::Loaded, &quota),
        Readiness::Held(Reason::UsageUnavailable)
    );
}

#[test]
fn the_first_gate_that_holds_gives_the_reason() {
    let (on, off) = (relay("on"), relay("off"));
    let desktop = |relay, verdict| Client::Desktop {
        home_found: true,
        relay,
        verdict,
    };
    let ahead = entries(QuotaReason::QuotaStopReset, Some(false));
    let quota = after_the_reset(&ahead);
    let held = |client, loaded| match readiness(client, loaded, &quota) {
        Readiness::Held(why) => why.as_str(),
        Readiness::Offered(_) => "offered",
    };
    use Loaded::{Elsewhere, Loaded as Here, NotLoaded, Unknown};
    for (client, loaded, word) in [
        (
            desktop(&off, Verdict::Verified),
            NotLoaded,
            "engine_unknown",
        ),
        (
            desktop(&on, Verdict::Incompatible),
            NotLoaded,
            "engine_incompatible",
        ),
        (
            desktop(&on, Verdict::FailedHere),
            Here,
            "engine_incompatible",
        ),
        (desktop(&on, Verdict::Unknown), Here, "engine_unknown"),
        (desktop(&on, Verdict::Checked), NotLoaded, "notLoaded"),
        (
            desktop(&on, Verdict::Checked),
            Elsewhere,
            "held_by_other_session",
        ),
        (
            desktop(&on, Verdict::Checked),
            Unknown,
            "loaded_state_unknown",
        ),
        (desktop(&on, Verdict::Checked), Here, "usage_unavailable"),
        (
            Client::Cli(gate::EngineState::Incompatible),
            Here,
            "engine_incompatible",
        ),
        (
            Client::Cli(gate::EngineState::Unknown),
            Here,
            "engine_unknown",
        ),
        (
            Client::Cli(gate::EngineState::Checked),
            Elsewhere,
            "held_by_other_session",
        ),
    ] {
        assert_eq!(held(client, loaded), word);
    }
    // `agy` whose own credit setting was not seen to work has no quota to offer.
    let live = entries(QuotaReason::LiveReading, Some(true));
    let agy = |works| Quota {
        requires_live: true,
        credits: CreditGuard::RunSetting { works },
        live: Some(Live {
            age: Some(5.0),
            pools: Some(&live),
        }),
        ..after_the_reset(&live)
    };
    let cli = Client::Cli(gate::EngineState::Checked);
    assert_eq!(
        readiness(cli, Here, &agy(true)),
        Readiness::Offered(Basis::LiveReading)
    );
    assert_eq!(
        readiness(cli, Here, &agy(false)),
        Readiness::Held(Reason::UsageUnknown)
    );
    assert_eq!(CreditGuard::AfterResetOnly.as_str(), "after_reset_only");
    assert_eq!(READING_SECONDS, 300.0);
}
