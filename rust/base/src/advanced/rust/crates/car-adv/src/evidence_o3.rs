//! Seat O3: every probe's prerequisites, row family by row family (the maintainer's audit answer O3; audit0 wrote the
//! table and its first rows). For each measurement: a blocked record the probe's asking branch writes is completed with
//! a PASS (taken), then each observation it must hold is made to contradict a pass - changed, or left out - and the PASS
//! is refused with `PASS_CONTRADICTED`, the file byte for byte as it was, while a FAIL is taken; `outcome` of the
//! contradicted completion settles nothing, of the allowed one the pass.

use super::*;

#[path = "evidence_o3_accounts.rs"]
mod accounts;

#[path = "evidence_o3_held.rs"]
mod held;

const CODEX: &str = "0.155.0";

fn folder(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("car-adv-o3-rows-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn parse(text: &str) -> Map {
    match car_machine::compat::loads(text) {
        Ok(value @ Value::Object(_)) => value.into_object().unwrap(),
        other => panic!("not an object: {text} ({other:?})"),
    }
}

/// A blocked record of `measurement` observing `observed`, as `write` would leave it.
fn blocked_record(measurement: Measurement, observed: &Map) -> Map {
    let mut record = Map::new();
    record.insert(Str::new("format"), text(MEASUREMENT_FORMAT));
    record.insert(Str::new("step"), text(measurement.as_str()));
    record.insert(Str::new("verdict"), text("blocked"));
    record.insert(Str::new("recorded_at"), text("2026-11-27T10:00Z"));
    record.insert(Str::new("product_version"), text("0.6.26"));
    record.insert(Str::new("codex_version"), text(CODEX));
    record.insert(Str::new("windows_build"), text("10.0.26100"));
    record.insert(Str::new("observed"), Value::Object(observed.clone()));
    record.insert(Str::new("note"), text("watch it"));
    record
}

fn seed(here: &Path, measurement: Measurement, observed: &Map) -> PathBuf {
    let target = path_for(measurement, Some(here));
    let written = dumps(&blocked_record(measurement, observed))
        .unwrap()
        .unwrap();
    write_text(&target, Some(&written)).unwrap();
    target
}

fn finish(here: &Path, measurement: Measurement, verdict: Verdict) -> Result<PathBuf, Fault> {
    let note = if verdict == Verdict::Pass {
        "as_expected"
    } else {
        "not_as_expected"
    };
    complete(
        measurement,
        verdict,
        note,
        &text(CODEX),
        "2026-12-01T10:00Z",
        Some(here),
    )
}

/// `outcome` of `observed`'s blocked record completed by a person with `verdict`.
fn settled(measurement: Measurement, observed: &Map, verdict: &str) -> Option<(Verdict, String)> {
    let mut record = blocked_record(measurement, observed);
    let mut completion = Map::new();
    completion.insert(Str::new("verdict"), text(verdict));
    record.insert(Str::new("completion"), Value::Object(completion));
    outcome(&Value::Object(record))
}

/// `allowed`: the observations of the probe's asking branch (a PASS is taken). `against`: each field and the JSON
/// value that contradicts a pass, or `None` for the field left out.
fn rows(name: &str, measurement: Measurement, allowed: &str, against: &[(&str, Option<&str>)]) {
    let here = folder(name);
    let allowed = parse(allowed);
    seed(&here, measurement, &allowed);
    let done = finish(&here, measurement, Verdict::Pass);
    assert!(done.is_ok(), "{name}: the allowed pass is taken: {done:?}");
    assert_eq!(
        settled(measurement, &allowed, "pass"),
        Some((Verdict::Pass, CODEX.to_owned())),
        "{name}: the allowed pass settles"
    );
    assert!(
        !against.is_empty(),
        "{name}: a row has something to contradict"
    );
    for (field, value) in against {
        let mut seen = allowed.clone();
        match value {
            Some(value) => {
                seen.insert(Str::new(field), car_machine::compat::loads(value).unwrap());
            }
            None => {
                seen.shift_remove(&Str::new(field));
            }
        }
        let path = seed(&here, measurement, &seen);
        let before = std::fs::read(&path).unwrap();
        assert_eq!(
            finish(&here, measurement, Verdict::Pass),
            Err(Fault::Evidence(PASS_CONTRADICTED)),
            "{name}: {field} = {value:?} contradicts a pass"
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "{name}: {field}: nothing written"
        );
        assert_eq!(
            settled(measurement, &seen, "pass"),
            None,
            "{name}: {field}: a contradicted pass settles nothing"
        );
        assert!(
            finish(&here, measurement, Verdict::Fail).is_ok(),
            "{name}: {field}: a FAIL is always taken"
        );
        assert_eq!(
            settled(measurement, &seen, "fail"),
            Some((Verdict::Fail, CODEX.to_owned())),
            "{name}: {field}: a fail settles"
        );
    }
    let _ = std::fs::remove_dir_all(&here);
}

/// A measurement of [`PERSON_ONLY`]: whatever its record observed, a person's PASS is taken.
fn person_only(name: &str, measurement: Measurement, odd: &str) {
    assert!(PERSON_ONLY.contains(&measurement), "{name}");
    assert!(prerequisites(measurement).is_empty(), "{name}");
    let here = folder(name);
    for observed in [odd, "{}", r#"{"thread_given": true}"#] {
        seed(&here, measurement, &parse(observed));
        let done = finish(&here, measurement, Verdict::Pass);
        assert!(done.is_ok(), "{name}: {observed}: {done:?}");
    }
    let _ = std::fs::remove_dir_all(&here);
}

// ------------------------------------------------------------------------------------------------ measure.rs's own
#[test]
fn m3_wants_its_own_pass() {
    rows(
        "m3",
        Measurement::M3,
        r#"{"queue_add_accepted": true, "correlatable": true, "thread_given": true}"#,
        &[
            ("queue_add_accepted", Some("false")),
            ("correlatable", Some("false")),
            ("correlatable", None),
            ("queue_add_accepted", Some("1")),
        ],
    );
    // The probe's "not reached" record (a session that could not be opened) carries nothing it wants.
    let here = folder("m3-not-reached");
    seed(&here, Measurement::M3, &parse(r#"{"thread_given": true}"#));
    assert_eq!(
        finish(&here, Measurement::M3, Verdict::Pass),
        Err(Fault::Evidence(PASS_CONTRADICTED))
    );
    let _ = std::fs::remove_dir_all(&here);
}

#[test]
fn m6_is_the_persons_alone() {
    person_only(
        "m6",
        Measurement::M6,
        r#"{"approvals_declined": 0, "turn_ended_by_itself": false, "unsubscribed": false, "thread_given": true}"#,
    );
}

// ------------------------------------------------------------------------------------------------ the wants themselves
#[test]
fn each_want_reads_its_field_as_the_probe_writes_it() {
    let seen = parse(
        r#"{"yes": true, "no": false, "none": null, "two": 2, "also_two": 2, "three": 3, "word": "reset", "float": 2.0,
            "text_two": "2"}"#,
    );
    let at = |name: &str| seen.get(&Str::new(name));
    let check = |want: Want, name: &str| holds(want, at(name), Some(&seen));
    assert!(
        check(Want::Is(true), "yes")
            && !check(Want::Is(true), "no")
            && !check(Want::Is(true), "gone")
    );
    assert!(!check(Want::Is(false), "none") && !check(Want::Is(true), "two"));
    assert!(
        check(Want::Isnt(false), "yes")
            && check(Want::Isnt(false), "none")
            && check(Want::Isnt(false), "gone")
    );
    assert!(!check(Want::Isnt(false), "no"));
    assert!(
        check(Want::AtLeast(2), "two")
            && !check(Want::AtLeast(3), "two")
            && !check(Want::AtLeast(0), "gone")
    );
    assert!(
        !check(Want::AtLeast(1), "yes")
            && !check(Want::AtLeast(1), "float")
            && !check(Want::AtLeast(1), "text_two")
    );
    assert!(
        check(Want::AtMost(2), "two")
            && !check(Want::AtMost(2), "three")
            && !check(Want::AtMost(9), "none")
    );
    assert!(check(Want::Word(&["reset"]), "word") && !check(Want::Word(&["Reset"]), "word"));
    assert!(!check(Want::Word(&["reset"]), "none") && !check(Want::Word(&["reset"]), "gone"));
    assert!(
        check(Want::WordOrNull(&["reset"]), "none") && check(Want::WordOrNull(&["reset"]), "gone")
    );
    assert!(
        check(Want::WordOrNull(&["reset"]), "word")
            && !check(Want::WordOrNull(&["usable"]), "word")
    );
    assert!(!check(Want::WordOrNull(&["usable"]), "two"));
    assert!(
        check(Want::OrTrue("yes"), "no")
            && check(Want::OrTrue("no"), "yes")
            && !check(Want::OrTrue("no"), "no")
    );
    assert!(!check(Want::OrTrue("gone"), "none"));
    assert!(check(Want::SameAs("also_two"), "two") && !check(Want::SameAs("three"), "two"));
    assert!(!check(Want::SameAs("gone"), "two") && !check(Want::SameAs("two"), "float"));
    assert!(check(Want::IsWhere("no", true), "none") && check(Want::IsWhere("yes", true), "yes"));
    assert!(!check(Want::IsWhere("yes", true), "no") && !check(Want::IsWhere("yes", true), "gone"));
    assert!(
        check(Want::IsntWhere("yes", false), "none") && !check(Want::IsntWhere("yes", false), "no")
    );
    assert!(check(Want::IsntWhere("no", false), "no"));
}

// ------------------------------------------------------------------------------------------------ measure_usage.rs
#[test]
fn usage_rows() {
    rows(
        "mp1",
        Measurement::Mp1,
        r#"{"servers": 1, "named_lookup": true, "server_listed": true, "template_kept": true,
            "entrypoint_kept": true, "thread_given": false}"#,
        &[
            ("server_listed", Some("false")),
            ("server_listed", None),
            ("entrypoint_kept", Some("false")),
            ("entrypoint_kept", None),
        ],
    );
    // No template to tell by: the person is asked whatever the entrypoint read.
    rows(
        "mp1-no-template",
        Measurement::Mp1,
        r#"{"servers": 1, "named_lookup": false, "server_listed": true, "template_kept": false,
            "entrypoint_kept": false, "thread_given": false}"#,
        &[("server_listed", Some("false"))],
    );
    rows(
        "mu",
        Measurement::Mu,
        r#"{"windows_read": true, "count_read": true, "details_with_full_read": true, "details_left_out": true,
            "running_windows": 1, "max_drift_seconds": 600, "thread_given": false}"#,
        &[
            ("running_windows", Some("0")),
            ("max_drift_seconds", Some("601")),
            ("windows_read", Some("false")),
            ("count_read", Some("false")),
            ("details_with_full_read", Some("false")),
            ("details_left_out", Some("false")),
            ("details_left_out", None),
        ],
    );
    rows(
        "mn",
        Measurement::Mn,
        r#"{"count_read": true, "has_credits": false, "first_outcome": "no_credit",
            "second_outcome": "nothing_to_reset", "count_unchanged": true, "thread_given": false}"#,
        &[
            ("has_credits", Some("true")),
            ("first_outcome", Some(r#""reset""#)),
            ("second_outcome", Some(r#""unknown""#)),
            ("count_unchanged", Some("false")),
            ("count_read", None),
        ],
    );
    rows(
        "mr",
        Measurement::Mr,
        r#"{"may_spend": true, "limit_reached": true, "has_credits": true, "first_outcome": "reset",
            "count_down_by_one": true, "five_hour_changed": false, "weekly_changed": false,
            "ordinary_usage_allowed": false, "second_outcome": "already_redeemed",
            "count_unchanged_on_retry": true, "thread_given": false}"#,
        &[
            ("may_spend", Some("false")),
            ("limit_reached", Some("false")),
            ("has_credits", Some("false")),
            ("first_outcome", Some(r#""no_credit""#)),
            ("count_down_by_one", Some("false")),
            ("second_outcome", Some(r#""reset""#)),
            ("count_unchanged_on_retry", Some("false")),
        ],
    );
    person_only(
        "mp2",
        Measurement::Mp2,
        r#"{"session_opened": false, "thread_given": false}"#,
    );
    person_only(
        "mp3",
        Measurement::Mp3,
        r#"{"session_opened": false, "thread_given": false}"#,
    );
}

// ------------------------------------------------------------------------------------------------ measure_looks.rs
#[test]
fn looks_are_the_persons_alone() {
    // Read-only looks whose one note asks the person to confirm against the app or Codex's documentation whatever the
    // look found: the pipe not there, the help unread or naming nothing, contradict no answer the person gives.
    person_only(
        "mipc",
        Measurement::Mipc,
        r#"{"pipe_exists": false, "pipe_opened": false, "frame_read": false, "no_answer": false,
            "thread_given": false}"#,
    );
    person_only(
        "maws",
        Measurement::Maws,
        r#"{"help_read": false, "ws_url_documented": false, "shared_switch_documented": false,
            "thread_given": false}"#,
    );
    person_only(
        "mcloud",
        Measurement::Mcloud,
        r#"{"cloud_help_read": false, "cloud_command_present": false, "state_read_present": false,
            "thread_given": false}"#,
    );
}

// ------------------------------------------------------------------------------------------------ measure_stage4.rs
#[test]
fn m6b_is_the_persons_alone() {
    // As M6: the turn is followed only to a bound, and what the person confirms - no window or console, the turn in
    // Codex afterwards, the app's view during a second run - is nothing the record sees; the shipped PASS has
    // approvals_declined 0.
    person_only(
        "m6b",
        Measurement::M6b,
        r#"{"sandbox": "other", "approval_policy": "other", "reviewer": "other", "permission_profile_set": false,
            "approvals_declined": 0, "turn_ended_by_itself": false, "unsubscribed": false,
            "app_running_after": false, "thread_given": true}"#,
    );
}

// ------------------------------------------------------------------------------------------------ measure_route.rs
/// MQR (seat nu11p): the schema listing the route and each of R1, R2 and R3 holding; R4 (the refused add) is no row.
#[test]
fn mqr_rows() {
    rows(
        "mqr",
        Measurement::Mqr,
        r#"{"schema_ok": true, "r1_ok": true, "r2_ok": true, "r3_ok": true, "ran_step": 3,
            "refusal_code": -32600, "error_row_holds": true, "thread_given": true}"#,
        &[
            ("schema_ok", Some("false")),
            ("schema_ok", None),
            ("r1_ok", Some("false")),
            ("r1_ok", None),
            ("r2_ok", Some("false")),
            ("r3_ok", Some("false")),
            ("r3_ok", None),
        ],
    );
    // R4 decides only design 1.3's error row: whatever it saw, a person's PASS is not contradicted by it.
    let here = folder("mqr-r4");
    for observed in [
        r#"{"schema_ok": true, "r1_ok": true, "r2_ok": true, "r3_ok": true, "refusal_code": -32000, "error_row_holds": false}"#,
        r#"{"schema_ok": true, "r1_ok": true, "r2_ok": true, "r3_ok": true, "queued_after_refusal": true, "error_row_holds": false}"#,
    ] {
        seed(&here, Measurement::Mqr, &parse(observed));
        assert!(
            finish(&here, Measurement::Mqr, Verdict::Pass).is_ok(),
            "{observed}"
        );
    }
    let _ = std::fs::remove_dir_all(&here);
}

// ------------------------------------------------------------------------------------------------ measure_history.rs
#[test]
fn history_rows() {
    // What the turn held is the person's to say: a final agent item or other kinds contradict nothing.
    rows(
        "me",
        Measurement::Me,
        r#"{"history_read": true, "turn_found": true, "completed": false, "final_agent": true,
            "empty_kinds_only": false, "thread_given": true}"#,
        &[
            ("history_read", Some("false")),
            ("turn_found", Some("false")),
            ("turn_found", None),
        ],
    );
    rows(
        "ms",
        Measurement::Ms,
        r#"{"edges_read": true, "edge_present": true, "child_classified": false, "thread_given": true}"#,
        &[
            ("edges_read", Some("false")),
            ("edge_present", Some("false")),
        ],
    );
    rows(
        "mk",
        Measurement::Mk,
        r#"{"plan_read": true, "plan_found": true, "steps_completed": 0, "steps_in_progress": 0,
            "steps_pending": 0, "steps_unknown": 0, "thread_given": true}"#,
        &[("plan_read", Some("false")), ("plan_found", Some("false"))],
    );
    rows(
        "mxa",
        Measurement::Mxa,
        r#"{"history_read": true, "compaction_only": false, "user_item_present": true, "thread_given": true}"#,
        &[("history_read", Some("false")), ("history_read", None)],
    );
    rows(
        "mo",
        Measurement::Mo,
        r#"{"row_read": false, "first_line_read": false, "holder": "session", "thread_given": true}"#,
        &[
            ("holder", Some(r#""none""#)),
            ("holder", Some(r#""app""#)),
            ("holder", None),
        ],
    );
    rows(
        "mo-unknown",
        Measurement::Mo,
        r#"{"row_read": true, "first_line_read": true, "holder": "unknown", "thread_given": true}"#,
        &[("holder", Some(r#""other""#))],
    );
    rows(
        "mx",
        Measurement::Mx,
        r#"{"compact_accepted": true, "compaction_item_seen": false, "turn_ended": false, "seconds": "over_600s",
            "latest_compaction_only": false, "unsubscribed": false, "thread_given": true}"#,
        &[("compact_accepted", Some("false"))],
    );
    rows(
        "mc2",
        Measurement::Mc2,
        r#"{"history_read": true, "started_first": "rollout", "finished_first": "neither",
            "reply_item_ready_at_final": false, "approval_wait_seen_db": false,
            "approval_wait_seen_rollout": false, "thread_given": true}"#,
        &[
            ("history_read", Some("false")),
            ("started_first", Some(r#""neither""#)),
            ("started_first", None),
        ],
    );
    rows(
        "m3b",
        Measurement::M3b,
        r#"{"turn_started": true, "turn_ended_by_itself": true, "client_id_recorded": false,
            "unsubscribed": true, "turn_in_history": true, "turn_status": "completed", "thread_given": true}"#,
        &[
            ("turn_started", Some("false")),
            ("turn_in_history", Some("false")),
        ],
    );
    rows(
        "mtok",
        Measurement::Mtok,
        r#"{"rollout_read": true, "token_events": 2, "keys_present": true, "totals_monotone": true,
            "tokens_used_column": false, "tokens_used_matches": false, "schema_read": false,
            "thread_token_read_listed": false, "thread_given": true}"#,
        &[
            ("rollout_read", Some("false")),
            ("token_events", Some("1")),
            ("keys_present", Some("false")),
            ("totals_monotone", Some("false")),
        ],
    );
    rows(
        "mgave",
        Measurement::Mgave,
        r#"{"history_read": true, "failed_turns": 3, "days_read": 90, "overloaded_after_capacity_retries": 1,
            "gave_up_after_capacity_retries": 0, "retries_seen": 4, "thread_given": false}"#,
        &[
            ("history_read", Some("false")),
            ("overloaded_after_capacity_retries", Some("0")),
            ("gave_up_after_capacity_retries", Some("1")),
            ("gave_up_after_capacity_retries", None),
        ],
    );
}

// ------------------------------------------------------------------------------------------------ measure_scratch.rs
#[test]
fn scratch_rows() {
    rows(
        "mb",
        Measurement::Mb,
        r#"{"write_accepted": true, "read_back": true, "removal_restores": true, "version_conflict_refused": true,
            "scratch_home": true, "thread_given": false}"#,
        &[
            ("write_accepted", Some("false")),
            ("read_back", Some("false")),
            ("removal_restores", Some("false")),
            ("version_conflict_refused", Some("false")),
        ],
    );
    rows(
        "mf",
        Measurement::Mf,
        r#"{"default_found": true, "default_differs": true, "resume_override_session_only": false,
            "restore_read_back": true, "thread_given": true}"#,
        &[
            ("default_differs", Some("false")),
            ("restore_read_back", Some("false")),
            ("restore_read_back", None),
        ],
    );
    rows(
        "mhk",
        Measurement::Mhk,
        r#"{"features_read": true, "plugin_hooks_listed": true, "plugin_hooks_on": null, "schema_read": true,
            "scratch_home": true, "stop_event": true, "decision_block": false, "thread_given": false}"#,
        &[
            ("features_read", Some("false")),
            ("schema_read", Some("false")),
            ("plugin_hooks_listed", Some("false")),
            ("stop_event", Some("false")),
        ],
    );
    rows(
        "mwake",
        Measurement::Mwake,
        r#"{"wake_timers_ac": 1, "wake_timers_dc": 0, "power_source": "ac", "modern_standby": true,
            "lid_present": true, "timer_set": true, "timer_fired": true, "slept": true, "woke_on_time": true,
            "thread_given": false}"#,
        &[
            ("timer_set", Some("false")),
            ("slept", Some("false")),
            ("woke_on_time", Some("false")),
        ],
    );
    rows(
        "mb2",
        Measurement::Mb2,
        r#"{"scratch_home": true, "override_in_force": true, "retries_read": false, "nothing_written": true,
            "signed_in_chatgpt": true, "listed_under_ours": false, "turn_completed": true,
            "thread_kept_openai": true, "listed_after": true, "thread_given": true}"#,
        &[
            ("override_in_force", Some("false")),
            ("nothing_written", Some("false")),
            ("signed_in_chatgpt", None),
            ("turn_completed", Some("false")),
            ("thread_kept_openai", Some("false")),
            ("listed_after", Some("false")),
        ],
    );
    // What the person sees of the hook's block is theirs: Codex not listing our command contradicts nothing.
    rows(
        "m4b",
        Measurement::M4b,
        r#"{"hooks_listed": false, "declared": true, "ours_listed": false, "thread_given": true}"#,
        &[("declared", Some("false"))],
    );
    rows(
        "manchor",
        Measurement::Manchor,
        r#"{"windows_read": true, "idle_before": true, "request_exit_zero": true, "window_started": true,
            "reset_near_five_hours": true, "folder_empty_after": false, "input_tokens": null,
            "cached_tokens": null, "output_tokens": null, "thread_given": false}"#,
        &[
            ("idle_before", Some("false")),
            ("request_exit_zero", Some("false")),
            ("window_started", Some("false")),
            ("reset_near_five_hours", Some("false")),
        ],
    );
    // The shipped PASS: the oversize answer, so no count of queued pictures was read.
    rows(
        "mimg",
        Measurement::Mimg,
        r#"{"add_calls": 1, "pictures_sent": 10, "local_image_accepted": true, "add_answer_oversize": true,
            "taken": true, "taken_seconds": "under_10s", "turn_started": true, "client_id_on_user_item": true,
            "thread_given": true}"#,
        &[
            ("local_image_accepted", Some("false")),
            ("taken", Some("false")),
            ("turn_started", Some("false")),
            ("queued_keeps_all", Some("false")),
        ],
    );
    rows(
        "mimg-data-address",
        Measurement::Mimg,
        r#"{"add_calls": 2, "pictures_sent": 10, "local_image_accepted": false, "local_image_refusal_code": -32600,
            "data_address_accepted": true, "queued_input_items": 11, "queued_keeps_image": true,
            "queued_images": 10, "queued_keeps_all": true, "taken": true, "taken_seconds": "under_10s",
            "turn_started": true, "client_id_on_user_item": false, "thread_given": true}"#,
        &[
            ("data_address_accepted", Some("false")),
            ("queued_keeps_all", Some("false")),
        ],
    );
}

// ------------------------------------------------------------------------------------------------ the table as a whole
/// Every field a row names, and every field a want names beside it.
fn named(measurement: Measurement) -> Vec<&'static str> {
    let mut names = Vec::new();
    for (field, want) in prerequisites(measurement) {
        names.push(*field);
        match want {
            Want::OrTrue(other)
            | Want::SameAs(other)
            | Want::IsWhere(other, _)
            | Want::IsntWhere(other, _) => names.push(*other),
            _ => {}
        }
    }
    names
}

#[test]
fn every_measurement_has_a_row_or_is_the_persons_alone() {
    for measurement in Measurement::all() {
        let empty = prerequisites(*measurement).is_empty();
        assert_eq!(
            empty,
            PERSON_ONLY.contains(measurement),
            "{}: a row, or PERSON_ONLY with its reason in GROUNDWORK (never both, never neither)",
            measurement.as_str()
        );
    }
}

#[test]
fn every_field_a_row_names_is_one_its_probe_writes() {
    let sources = [
        include_str!("measure.rs"),
        include_str!("measure_usage.rs"),
        include_str!("measure_looks.rs"),
        include_str!("measure_stage4.rs"),
        include_str!("measure_held.rs"),
        include_str!("measure_route.rs"),
        include_str!("measure_route_refusals.rs"),
        include_str!("measure_history.rs"),
        include_str!("measure_history_tokens.rs"),
        include_str!("measure_scratch.rs"),
        include_str!("measure_accounts.rs"),
    ]
    .concat();
    for measurement in Measurement::all() {
        for field in named(*measurement) {
            // MIMG's two shapes write `<shape>_accepted` through format!.
            let written = match field {
                "local_image_accepted" | "data_address_accepted" => {
                    sources.contains("\"{name}_accepted\"")
                        && sources.contains(&format!("\"{}\"", field.trim_end_matches("_accepted")))
                }
                _ => sources.contains(&format!("\"{field}\"")),
            };
            assert!(written, "{}: no probe writes {field}", measurement.as_str());
        }
    }
}

#[test]
fn every_word_a_row_wants_is_a_closed_word() {
    for measurement in Measurement::all() {
        for (field, want) in prerequisites(*measurement) {
            if let Want::Word(words) | Want::WordOrNull(words) = want {
                for word in *words {
                    assert!(
                        closed(word),
                        "{} {field}: {word} is no closed word",
                        measurement.as_str()
                    );
                }
            }
        }
    }
}

/// Every record the repository keeps under docs/evidence (the tag's measurements of each Codex): a person's completion
/// of it still settles as it did - none of them is contradicted by the rows.
#[test]
fn the_shipped_records_settle_as_before() {
    fn walk(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("measurement-") && name.ends_with(".json"))
            {
                found.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../docs/evidence");
    let mut found = Vec::new();
    walk(&root, &mut found);
    assert!(
        found.len() > 40,
        "the shipped records are read: {}",
        found.len()
    );
    let mut completed = 0;
    for path in found {
        let text = std::fs::read_to_string(&path).unwrap();
        let Ok(Value::Object(record)) = &car_machine::compat::loads(&text) else {
            panic!("{}", path.display());
        };
        let Some(Value::Object(completion)) = record.get(&Str::new("completion")) else {
            continue;
        };
        let Some(step) = measured_step(record) else {
            continue;
        };
        completed += 1;
        let said = completion.get(&Str::new("verdict"));
        assert!(
            outcome(&Value::Object(record.clone())).is_some(),
            "{}: its {said:?} settles nothing now",
            path.display()
        );
        assert!(
            !contradicts_pass(step, record)
                || !matches!(said, Some(Value::Str(word)) if word.as_bytes() == b"pass"),
            "{}: a shipped pass is contradicted",
            path.display()
        );
    }
    assert!(completed > 20, "completed records read: {completed}");
}
