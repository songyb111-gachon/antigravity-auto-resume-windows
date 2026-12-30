//! Whether the parent of a stopped subagent can be told now, over rows in the measured shape (M4, 2026-12-31).
use app_antigravity::{
    listing::{Read, Row},
    parent::{Obstacle::*, Parent, Telling, of},
    steps::summary_facts,
};
use serde_json::{Value, json};

const NOW: f64 = 1_797_768_600.0;
fn id(number: u32) -> String {
    format!("0a1b2c3d-0001-4000-8000-{number:012x}")
}
/// A finished conversation: raw status 1 and termination reason 4, the columns of `over` written over its own.
fn row(number: u32, over: Value) -> Row {
    with_raw(number, over, Some(&[0x28, 1, 0xe0, 1, 4]))
}
fn with_raw(number: u32, over: Value, raw: Option<&[u8]>) -> Row {
    let mut columns = json!({"conversation_id": id(number), "parent_conversation_id": "", "nesting_depth": 0,
        "status": "CASCADE_RUN_STATUS_IDLE", "step_count": 4, "last_user_input_step_index": 0,
        "not_fully_idle": 0, "killed": 0, "last_modified_time": "2026-12-20T11:00:00Z"});
    for (name, value) in over.as_object().unwrap() {
        columns[name.as_str()] = value.clone();
    }
    let kind = if raw.is_some() { "blob" } else { "null" };
    match Row::read(columns, summary_facts(kind, raw), true) {
        Read::Row(row) => *row,
        other => panic!("{other:?}"),
    }
}
fn child(number: u32, over: Value) -> Row {
    let mut all = json!({"parent_conversation_id": id(1), "nesting_depth": 1});
    for (name, value) in over.as_object().unwrap() {
        all[name.as_str()] = value.clone();
    }
    row(number, all)
}
fn ask(rows: &[Row], whole: bool) -> Parent {
    of(&id(2), &rows.iter().collect::<Vec<_>>(), whole, NOW)
}
fn telling(rows: &[Row]) -> Telling {
    match ask(rows, true) {
        Parent::Found { id: found, telling } => {
            assert_eq!(found, id(1));
            telling
        }
        other => panic!("{other:?}"),
    }
}
fn stopped() -> Row {
    child(2, json!({}))
}

#[test]
fn a_parent_at_rest_can_be_told() {
    let other = child(3, json!({}));
    assert_eq!(
        telling(&[row(1, json!({})), stopped(), other]),
        Telling::Now
    );
}

#[test]
fn a_child_at_work_keeps_the_parent_back() {
    // The parent's own row looks quiet, so only the child's says it.
    for busy in [
        json!({"status": "CASCADE_RUN_STATUS_RUNNING"}),
        json!({"not_fully_idle": 1}),
    ] {
        let rows = [row(1, json!({})), stopped(), child(3, busy.clone())];
        assert_eq!(telling(&rows), Telling::No(ChildAtWork));
        // The one that stopped went on.
        assert_eq!(
            telling(&[row(1, json!({})), child(2, busy.clone())]),
            Telling::No(ChildAtWork)
        );
        // Another parent's child is nothing to it.
        let mut strangers = busy;
        strangers["parent_conversation_id"] = json!(id(9));
        assert_eq!(
            telling(&[row(1, json!({})), stopped(), child(3, strangers)]),
            Telling::Now
        );
    }
}

#[test]
fn a_child_nobody_can_judge_is_unknown() {
    for odd in [
        json!({"status": "SOMETHING"}),
        json!({"not_fully_idle": null}),
        json!({"killed": null}),
        json!({"killed": 1}),
    ] {
        let rows = [row(1, json!({})), stopped(), child(3, odd.clone())];
        assert_eq!(telling(&rows), Telling::Unknown(ChildAtWork), "{odd}");
    }
    let over = json!({"parent_conversation_id": id(1), "nesting_depth": 1});
    let torn = with_raw(3, over, Some(&[0x2a, 9]));
    assert_eq!(
        telling(&[row(1, json!({})), stopped(), torn]),
        Telling::Unknown(ChildAtWork)
    );
}

#[test]
fn a_parent_at_work_is_not_told() {
    let busy = [
        // A command that became a background task: IDLE, and not fully idle.
        row(1, json!({"not_fully_idle": 1})),
        row(1, json!({"status": "CASCADE_RUN_STATUS_RUNNING"})),
        // `has_running_subagents`.
        with_raw(1, json!({}), Some(&[0xe0, 1, 4, 0xf0, 1, 1])),
    ];
    for parent in busy {
        assert_eq!(telling(&[parent, stopped()]), Telling::No(AtWork));
    }
    for odd in [
        json!({"status": "SOMETHING"}),
        json!({"not_fully_idle": null}),
        json!({"killed": 1}),
    ] {
        let rows = [row(1, odd.clone()), stopped()];
        assert_eq!(telling(&rows), Telling::Unknown(AtWork), "{odd}");
    }
}

#[test]
fn a_parent_that_is_not_listed_cannot_be_told() {
    assert_eq!(telling(&[stopped()]), Telling::No(NotListed));
    // Twice is not once.
    let rows = [row(1, json!({})), row(1, json!({})), stopped()];
    assert_eq!(telling(&rows), Telling::Unknown(NotListed));
}

#[test]
fn only_a_persons_conversation_is_told() {
    let nested = json!({"parent_conversation_id": id(8), "nesting_depth": 1});
    let grandchild = child(2, json!({"nesting_depth": 2}));
    assert_eq!(
        telling(&[row(1, nested), grandchild]),
        Telling::No(NotAPersons)
    );
    // Trajectory type 22, a side question; and a row whose summary says nothing of it.
    let side = with_raw(1, json!({}), Some(&[0xb0, 1, 22, 0xe0, 1, 4]));
    assert_eq!(telling(&[side, stopped()]), Telling::No(NotAPersons));
    let torn = with_raw(1, json!({}), Some(&[0x2a, 9]));
    assert_eq!(telling(&[torn, stopped()]), Telling::Unknown(NotAPersons));
}

#[test]
fn a_list_with_gaps_never_says_now() {
    let found = |rows: &[Row]| match ask(rows, false) {
        Parent::Found { telling, .. } => telling,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        found(&[row(1, json!({})), stopped()]),
        Telling::Unknown(ChildAtWork)
    );
    assert_eq!(found(&[stopped()]), Telling::Unknown(NotListed));
}

#[test]
fn whose_child_it_is_must_be_clear() {
    assert_eq!(ask(&[row(2, json!({}))], true), Parent::Absent);
    assert_eq!(ask(&[row(1, json!({}))], true), Parent::Unknown);
    assert_eq!(ask(&[stopped(), stopped()], true), Parent::Unknown);
    for odd in [
        json!({"nesting_depth": 0}),
        json!({"nesting_depth": null, "parent_conversation_id": ""}),
        json!({"parent_conversation_id": ""}),
        json!({"parent_conversation_id": "nobody"}),
        json!({"parent_conversation_id": id(2)}),
        json!({"parent_conversation_id": 7}),
    ] {
        let rows = [row(1, json!({})), child(2, odd.clone())];
        assert_eq!(ask(&rows, true), Parent::Unknown, "{odd}");
    }
}
