//! usage_analytics' runtime check, beta.6 (seat ntc; NARROW-TRY-DESIGN 2.6 "for an idle conversation the last total
//! equal to its `tokens_used`"): when a read's conversation counts as idle ([`tokens::Check::idle`]), when a pass compares
//! it ([`compares`]), what the comparison makes of the check ([`tokens::Check::compare_used`]) - MTOK's own
//! `tokens_used_matches` - and that the reader's numbers never move with it. The pass's wiring (the source asked only
//! for an idle file of an unsettled engine) is held by diffs_advtime_analytics_ntc's four NTC6 cases.

use super::*;

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const FOUR: &str =
    r#""input_tokens":5,"cached_input_tokens":5,"output_tokens":5,"reasoning_output_tokens":5"#;

fn first() -> String {
    format!(
        r#"{{"timestamp":"2026-11-20T00:00:00Z","type":"session_meta","payload":{{"id":"{THREAD}","cwd":"C:\\Work\\Example"}}}}"#
    )
}

fn count(total: i64) -> String {
    format!(
        r#"{{"timestamp":"2026-11-20T01:00:00Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{{FOUR},"total_tokens":{total}}}}}}}}}"#
    )
}

fn started() -> String {
    r#"{"timestamp":"2026-11-20T02:00:00Z","type":"event_msg","payload":{"type":"task_started"}}"#
        .into()
}

fn ended() -> String {
    r#"{"timestamp":"2026-11-20T03:00:00Z","type":"event_msg","payload":{"type":"task_complete","last_agent_message":"done"}}"#.into()
}

/// One rollout's bytes read from the start, as a pass reads a new file: the read and the rollout read.
fn read(name: &str, lines: &[String]) -> (tokens::Read, tokens::Rollout) {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-ntc-used-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("scratch folder");
    let path = folder.join("rollout.jsonl");
    let mut data = std::iter::once(first())
        .chain(lines.iter().cloned())
        .collect::<Vec<_>>()
        .join("\n");
    data.push('\n');
    std::fs::write(&path, data.as_bytes()).expect("rollout");
    let rollout = tokens::Rollout {
        home: folder.to_string_lossy().into_owned(),
        path: path.to_string_lossy().into_owned(),
        key: "k".into(),
        size: data.len() as i64,
        changed_ns: 1_000_000_000_000_000_000,
    };
    let found = tokens::read(
        &rollout,
        None,
        tokens::PASS_BYTES,
        &car_platform::localclock::Crt,
    )
    .expect("read");
    let _ = std::fs::remove_dir_all(&folder);
    (found, rollout)
}

#[test]
fn a_turn_that_ended_after_its_last_count_is_idle() {
    let (idle, _) = read("idle", &[started(), count(20), count(36), ended()]);
    assert!(idle.check.idle());
    assert_eq!(idle.check.last, Some(36));
    assert!(idle.check.clean(), "not compared yet: still clean");
    // A count after the end, or a turn begun again: running.
    let (after, _) = read("after", &[count(20), ended(), count(36)]);
    assert!(!after.check.idle() && after.check.last == Some(36));
    let (again, _) = read("again", &[count(20), ended(), started()]);
    assert!(!again.check.idle());
    // No end at all, or an end with no count read: nothing to compare.
    let (running, _) = read("running", &[started(), count(20)]);
    assert!(!running.check.idle());
    let (bare, _) = read("bare", &[started(), ended()]);
    assert!(!bare.check.idle() && bare.check.last.is_none());
    // A task_complete that is no event_msg, or a text holding the word, is no end.
    let (word, _) = read(
        "word",
        &[
            count(20),
            r#"{"timestamp":"2026-11-20T03:00:00Z","type":"response_item","payload":{"type":"task_complete"}}"#.into(),
        ],
    );
    assert!(!word.check.idle());
}

#[test]
fn the_end_changes_nothing_the_reader_keeps() {
    let (with, _) = read("with-end", &[started(), count(20), count(36), ended()]);
    let (without, _) = read("without-end", &[started(), count(20), count(36)]);
    assert_eq!(with.days, without.days);
    assert_eq!(with.thread_id, without.thread_id);
    assert_eq!(with.outcome, without.outcome);
    assert!(!with.days.is_empty());
}

#[test]
fn tokens_used_is_compared_as_mtok_compares_it() {
    let (idle, _) = read("compare", &[count(20), count(36), ended()]);
    let mut same = idle.check;
    same.compare_used(Some(36));
    assert_eq!(same.used_matches, Some(true));
    assert!(same.clean());
    let mut other = idle.check;
    other.compare_used(Some(35));
    assert_eq!(other.used_matches, Some(false));
    assert!(
        !other.clean(),
        "a stored count unequal to the last total does not hold up"
    );
    // A count that cannot be read compares nothing: the check stands on its other halves.
    let mut unread = idle.check;
    unread.compare_used(None);
    assert_eq!(unread.used_matches, None);
    assert!(unread.clean());
    // A pass whose only file's count differs fails (UNKNOWN, then CONTRADICTED); a matching one verifies.
    assert_eq!(pass_outcome(&[other], None), Outcome::Unknown);
    assert_eq!(pass_outcome(&[same], None), Outcome::Verified);
}

#[test]
fn only_an_idle_file_read_to_its_end_and_left_a_minute_is_compared() {
    let (idle, rollout) = read("when", &[count(20), count(36), ended()]);
    let written = rollout.changed_ns as f64 / 1e9;
    assert!(compares(
        &idle.check,
        idle.offset,
        &rollout,
        written + IDLE_SECONDS
    ));
    assert!(!compares(
        &idle.check,
        idle.offset,
        &rollout,
        written + IDLE_SECONDS - 1.0
    ));
    assert!(!compares(
        &idle.check,
        rollout.size - 1,
        &rollout,
        written + 3600.0
    ));
    let (running, rolled) = read("when-running", &[count(20), count(36)]);
    assert!(!compares(
        &running.check,
        running.offset,
        &rolled,
        written + 3600.0
    ));
}
