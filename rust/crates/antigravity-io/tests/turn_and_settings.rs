//! Turn end progress, `/compact` recognition, and `config.json` queued-delivery reading.
mod app;
mod world;
use antigravity_io::data::{
    Home,
    settings::{config_path, queued_delivery, read_queued_delivery},
};
use app::*;
use app_antigravity::settings::{MAX_CONFIG_BYTES, QueuedDelivery};
use app_contract::error::Answer;
use app_contract::evidence::{TurnEnd, TurnOutcome};
use app_contract::ids::TurnId;
use app_contract::traits::{HistoryRequest, Reader};
use serde_json::json;
use std::fs;
use std::os::windows::process::CommandExt;

fn outcome_at(app: &App, talk: &Talk, after_step: u64, turn_step: u64) -> Answer<TurnEnd> {
    let turn = TurnId::read(P, event(&talk.id, turn_step).as_str());
    app.desktop()
        .history(&HistoryRequest {
            proof: None,
            conversation: talk.conversation(),
            after: anchor(&talk.id, after_step),
            outcome_of: turn,
        })
        .unwrap()
        .outcome
}

#[test]
fn failed_turn_progress_is_false_when_clean_and_unknown_otherwise() {
    let app = App::new("turn-progress");
    let ours = format!("Go on. {MARK}");

    // 1: Failed turn with only 14 and 17 -> progress Known(false), only_compacted Known(false).
    let mut clean = Talk::stopped(1);
    clean.turn(
        EVENING + 60.0,
        &ours,
        Some(Error::Limit(GEMINI, EVENING + 7200.0)),
    );
    app.write(&clean);
    let end = outcome_at(&app, &clean, 3, 4);
    assert!(
        end.holds(|end| {
            end.outcome == TurnOutcome::Failed
                && end.progress.holds(|p| !p)
                && end.only_compacted.holds(|c| !c)
        }),
        "{end:?}"
    );

    // 1b: 14, 23, 101 and 17 -> still progress Known(false), only_compacted Known(false).
    let mut with_meta = Talk::stopped(2);
    with_meta.push(14, EVENING + 60.0, &ours, None);
    with_meta.push(23, EVENING + 60.5, "", None);
    with_meta.push(101, EVENING + 61.0, "", None);
    with_meta.push(
        17,
        EVENING + 62.0,
        "",
        Some(Error::Limit(GEMINI, EVENING + 7200.0)),
    );
    with_meta.summary[2] = Some(1);
    app.write(&with_meta);
    let end = outcome_at(&app, &with_meta, 3, 4);
    assert!(
        end.holds(|end| {
            end.outcome == TurnOutcome::Failed
                && end.progress.holds(|p| !p)
                && end.only_compacted.holds(|c| !c)
        }),
        "{end:?}"
    );

    // 2: Same failed turn, but the transcript is behind (a later DB user step missing from transcript) -> unknown.
    let mut behind = Talk::stopped(3);
    behind.turn(
        EVENING + 60.0,
        &ours,
        Some(Error::Limit(GEMINI, EVENING + 7200.0)),
    );
    app.write(&behind);
    let extra = Entry {
        index: 6,
        kind: 14,
        status: 3,
        at: EVENING + 120.0,
        content: "Later".to_owned(),
        error: None,
    };
    app.put_steps(&app.steps(&behind.id), &[extra]);
    let end = outcome_at(&app, &behind, 3, 4);
    assert!(
        end.holds(|end| {
            end.outcome == TurnOutcome::Failed
                && end.progress.why_unknown().is_some()
                && end.only_compacted.why_unknown().is_some()
        }),
        "{end:?}"
    );

    // 3: Failed turn with a tool call (132) -> progress Unknown, only_compacted Known(false).
    let mut with_tool = Talk::stopped(4);
    with_tool.push(14, EVENING + 60.0, &ours, None);
    with_tool.push(132, EVENING + 61.0, "", None);
    with_tool.push(
        17,
        EVENING + 62.0,
        "",
        Some(Error::Limit(GEMINI, EVENING + 7200.0)),
    );
    with_tool.summary[2] = Some(1);
    app.write(&with_tool);
    let end = outcome_at(&app, &with_tool, 3, 4);
    assert!(
        end.holds(|end| {
            end.outcome == TurnOutcome::Failed
                && end.progress.why_unknown().is_some()
                && end.only_compacted.holds(|c| !c)
        }),
        "{end:?}"
    );

    // 4: Failed turn with an unfinished answer (RUNNING in transcript + step 17 in DB) -> progress Unknown.
    let mut unfinished = Talk::stopped(5);
    unfinished.push(14, EVENING + 60.0, &ours, None);
    unfinished.push(15, EVENING + 61.0, "Half...", None);
    unfinished.steps.last_mut().unwrap().status = 2;
    unfinished.push(
        17,
        EVENING + 62.0,
        "",
        Some(Error::Limit(GEMINI, EVENING + 7200.0)),
    );
    unfinished.summary[2] = Some(1);
    app.put_steps(&app.steps(&unfinished.id), &unfinished.steps);
    app.put_lines(&unfinished, &unfinished.steps[..5]);
    app.append(
        &unfinished.id,
        format!(
            "{}\n",
            json!({
                "type": "PLANNER_RESPONSE",
                "source": "MODEL",
                "status": "RUNNING",
                "step_index": 5,
                "created_at": iso(EVENING + 61.0),
                "content": "Half...",
                "model": GEMINI,
                "input_tokens": 5
            })
        )
        .as_bytes(),
    );
    app.put_summary(&app.summaries(), &unfinished);
    let end = outcome_at(&app, &unfinished, 3, 4);
    assert!(
        end.holds(|end| {
            end.outcome == TurnOutcome::Failed
                && end.progress.why_unknown().is_some()
                && end.only_compacted.holds(|c| !c)
        }),
        "{end:?}"
    );

    // 5: Still running (only step 14) -> progress Unknown, only_compacted Unknown.
    let mut running = Talk::stopped(6);
    running.push(14, EVENING + 60.0, &ours, None);
    running.over = json!({"status": "CASCADE_RUN_STATUS_RUNNING"});
    app.write(&running);
    let end = outcome_at(&app, &running, 3, 4);
    assert!(
        end.holds(|end| {
            end.outcome == TurnOutcome::Running
                && end.progress.why_unknown().is_some()
                && end.only_compacted.why_unknown().is_some()
        }),
        "{end:?}"
    );

    // 6: The failed turn of 1 while the list says that the conversation works, or does not say that it is over -> the app
    // may try again: not known.
    let states = [
        json!({"status": "CASCADE_RUN_STATUS_RUNNING"}),
        json!({"status": "CASCADE_RUN_STATUS_NEW"}),
        json!({"killed": null}),
        json!({"not_fully_idle": null}),
    ];
    for (n, over) in (7..).zip(states) {
        let mut retried = Talk::stopped(n);
        retried.turn(
            EVENING + 60.0,
            &ours,
            Some(Error::Limit(GEMINI, EVENING + 7200.0)),
        );
        retried.over = over;
        app.write(&retried);
        let end = outcome_at(&app, &retried, 3, 4);
        assert!(
            end.holds(|end| {
                end.outcome == TurnOutcome::Failed && end.progress.why_unknown().is_some()
            }),
            "{}: {end:?}",
            retried.over
        );
    }
}

#[test]
fn compact_turn_alone_and_followed_by_continuation() {
    let app = App::new("compact-turn");
    let ours = format!("Go on. {MARK}");

    // 1: `/compact` turn alone: step 14, then step 23, IDLE, not_fully_idle 0, termination reason 9.
    let mut compacted = Talk::stopped(1);
    compacted.push(14, EVENING + 60.0, "/compact", None);
    compacted.push(23, EVENING + 61.0, "", None);
    compacted.summary = [Some(1), Some(0), Some(9), None];
    app.write(&compacted);
    let end = outcome_at(&app, &compacted, 3, 4);
    assert!(
        end.holds(|end| {
            end.outcome == TurnOutcome::Completed
                && end.progress.holds(|p| !p)
                && end.only_compacted.holds(|c| *c)
        }),
        "{end:?}"
    );

    // 1b: Still running `/compact` (or wrong termination reason) -> Running, both progress and only_compacted Unknown.
    let mut compact_running = Talk::stopped(2);
    compact_running.push(14, EVENING + 60.0, "/compact", None);
    compact_running.push(23, EVENING + 61.0, "", None);
    compact_running.over = json!({"status": "CASCADE_RUN_STATUS_RUNNING"});
    compact_running.summary = [Some(2), Some(1), None, None];
    app.write(&compact_running);
    let end = outcome_at(&app, &compact_running, 3, 4);
    assert!(
        end.holds(|end| {
            end.outcome == TurnOutcome::Running
                && end.progress.why_unknown().is_some()
                && end.only_compacted.why_unknown().is_some()
        }),
        "{end:?}"
    );

    // 2: `/compact` followed by a completed continuation: each turn judged by itself.
    let mut continued = Talk::stopped(3);
    continued.push(14, EVENING + 60.0, "/compact", None);
    continued.push(23, EVENING + 61.0, "", None);
    continued.turn(EVENING + 120.0, &ours, None);
    app.write(&continued);
    let compact_end = outcome_at(&app, &continued, 3, 4);
    assert!(
        compact_end.holds(|end| {
            end.outcome == TurnOutcome::Completed
                && end.progress.holds(|p| !p)
                && end.only_compacted.holds(|c| *c)
        }),
        "{compact_end:?}"
    );
    let cont_end = outcome_at(&app, &continued, 3, 6);
    assert!(
        cont_end.holds(|end| {
            end.outcome == TurnOutcome::Completed
                && end.progress.holds(|p| *p)
                && end.only_compacted.holds(|c| !c)
        }),
        "{cont_end:?}"
    );

    // 3: `/compact` followed by a continuation that failed at once: each judged by itself.
    let mut cont_failed = Talk::stopped(4);
    cont_failed.push(14, EVENING + 60.0, "/compact", None);
    cont_failed.push(23, EVENING + 61.0, "", None);
    cont_failed.turn(
        EVENING + 120.0,
        &ours,
        Some(Error::Limit(GEMINI, EVENING + 7200.0)),
    );
    app.write(&cont_failed);
    let compact_end = outcome_at(&app, &cont_failed, 3, 4);
    assert!(
        compact_end.holds(|end| {
            end.outcome == TurnOutcome::Completed
                && end.progress.holds(|p| !p)
                && end.only_compacted.holds(|c| *c)
        }),
        "{compact_end:?}"
    );
    let failed_end = outcome_at(&app, &cont_failed, 3, 6);
    assert!(
        failed_end.holds(|end| {
            end.outcome == TurnOutcome::Failed
                && end.progress.holds(|p| !p)
                && end.only_compacted.holds(|c| !c)
        }),
        "{failed_end:?}"
    );

    // 4: `/compact` with a step 101 beside step 23 is not only type 23 -> only_compacted Unknown.
    let mut mixed = Talk::stopped(5);
    mixed.push(14, EVENING + 60.0, "/compact", None);
    mixed.push(23, EVENING + 61.0, "", None);
    mixed.push(101, EVENING + 61.5, "", None);
    mixed.turn(EVENING + 120.0, &ours, None);
    app.write(&mixed);
    let mixed_end = outcome_at(&app, &mixed, 3, 4);
    assert!(
        mixed_end.holds(|end| end.only_compacted.why_unknown().is_some()),
        "{mixed_end:?}"
    );
}

#[test]
fn config_json_reader_enforces_missing_bounds_and_links() {
    let app = App::new("config-json");
    let home = Home::open(&app.home()).unwrap();
    let cfg = config_path(home.root()).unwrap();

    // Missing config.json -> Unknown, and nothing is created on disk.
    assert_eq!(queued_delivery(&home), QueuedDelivery::Unknown);
    assert!(!cfg.exists());
    assert!(!cfg.parent().unwrap().exists());

    fs::create_dir_all(cfg.parent().unwrap()).unwrap();
    fs::write(&cfg, b"{}").unwrap();
    assert_eq!(queued_delivery(&home), QueuedDelivery::WhenIdle);

    fs::write(
        &cfg,
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION"}}"#,
    )
    .unwrap();
    assert_eq!(queued_delivery(&home), QueuedDelivery::NextInvocation);

    fs::write(
        &cfg,
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_WHEN_IDLE"}}"#,
    )
    .unwrap();
    assert_eq!(queued_delivery(&home), QueuedDelivery::WhenIdle);

    fs::write(
        &cfg,
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":"UNKNOWN_MODE"}}"#,
    )
    .unwrap();
    assert_eq!(queued_delivery(&home), QueuedDelivery::Unknown);

    fs::write(
        &cfg,
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_WHEN_IDLE","queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION"}}"#,
    )
    .unwrap();
    assert_eq!(queued_delivery(&home), QueuedDelivery::Unknown);

    // Oversized file -> Unknown.
    let mut big = vec![b' '; MAX_CONFIG_BYTES];
    big.extend_from_slice(b"{}");
    fs::write(&cfg, &big).unwrap();
    assert_eq!(queued_delivery(&home), QueuedDelivery::Unknown);

    // Directory at config.json -> Unknown.
    fs::remove_file(&cfg).unwrap();
    fs::create_dir(&cfg).unwrap();
    assert_eq!(queued_delivery(&home), QueuedDelivery::Unknown);
    fs::remove_dir(&cfg).unwrap();

    // Forbidden path under `.gemini` -> Unknown.
    let bad_dir = app.scene.root.join(".gemini").join("tokens");
    fs::create_dir_all(&bad_dir).unwrap();
    let bad_cfg = bad_dir.join("config.json");
    fs::write(&bad_cfg, b"{}").unwrap();
    assert_eq!(read_queued_delivery(&bad_cfg), QueuedDelivery::Unknown);

    // Junction at `config` folder -> Unknown (when junctions are permitted in this sandbox).
    let real_cfg_dir = app.scene.root.join("elsewhere");
    fs::create_dir_all(&real_cfg_dir).unwrap();
    fs::write(real_cfg_dir.join("config.json"), b"{}").unwrap();
    fs::remove_dir_all(cfg.parent().unwrap()).unwrap();
    let link = std::process::Command::new("cmd")
        .creation_flags(0x0800_0000)
        .args(["/c", "mklink", "/J"])
        .arg(cfg.parent().unwrap())
        .arg(&real_cfg_dir)
        .output()
        .unwrap();
    if link.status.success() {
        assert_eq!(queued_delivery(&home), QueuedDelivery::Unknown);
        fs::remove_dir(cfg.parent().unwrap()).unwrap();
    }
}
