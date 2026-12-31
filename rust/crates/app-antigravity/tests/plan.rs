//! The newest plan and the progress of the newest turn, over payloads in the measured shape (M4, 2026-12-31).
use Status::{Done, InProgress, Pending};
use app_antigravity::plan::{Plan, Recorded, Status, has_progress, newest};
use serde_json::{Value, json};

type Step = Recorded<Vec<u8>>;

fn field(number: u8, raw: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    for mut n in [usize::from(number) << 3 | 2, raw.len()] {
        while n >= 128 {
            out.push(n as u8 | 128);
            n >>= 7;
        }
        out.push(n as u8);
    }
    [out, raw.to_vec()].concat()
}
fn step(index: u64, step_type: u64, payload: Vec<u8>) -> Step {
    Recorded {
        index,
        step_type,
        status: Some(3),
        payload: Some(payload),
    }
}
fn tool(index: u64, name: &str, input: &str) -> Step {
    let call = [field(2, name.as_bytes()), field(3, input.as_bytes())].concat();
    step(index, 132, field(5, &field(4, &call)))
}
/// The key of the list is made up: the real one was not recorded.
fn plan(index: u64, words: &[&str]) -> Step {
    let items: Vec<Value> = words
        .iter()
        .map(|w| json!({"x": "y", "status": w}))
        .collect();
    tool(index, "update_steps", &json!({"any": items}).to_string())
}
fn answer(index: u64, words: &str) -> Step {
    step(index, 15, field(20, &field(1, words.as_bytes())))
}
fn user(index: u64) -> Step {
    step(index, 14, vec![])
}
fn of_input(input: &str) -> Plan {
    newest([tool(1, "update_steps", input)])
}

#[test]
fn the_newest_plan_wins() {
    let old = plan(2, &["done", "done"]);
    let new = plan(5, &["done", "in_progress", "pending"]);
    let steps = [answer(7, "ok"), tool(6, "other", "{}"), new, old, user(0)];
    assert_eq!(newest(steps), Plan::Steps(vec![Done, InProgress, Pending]));
}

#[test]
fn a_conversation_without_a_plan_has_none() {
    let steps = [answer(2, "ok"), tool(1, "other", "{\"status\":1}"), user(0)];
    assert_eq!(newest(steps), Plan::Absent);
    assert_eq!(newest(Vec::<Step>::new()), Plan::Absent);
}

#[test]
fn an_older_plan_never_stands_in_for_what_cannot_be_read() {
    let old = || plan(2, &["done"]);
    let missing = Step {
        payload: None,
        ..answer(5, "")
    };
    let nameless = step(5, 132, field(5, &field(4, &field(3, b"{}"))));
    let twice = step(5, 132, [field(5, b""), field(5, b"")].concat());
    let torn = step(5, 132, vec![0x2a, 9, 1]);
    for new in [missing, nameless, twice, torn, plan(5, &["paused"])] {
        assert_eq!(newest([new, old()]), Plan::Unreadable);
    }
    // Below the plan it says nothing about it.
    let torn = step(1, 132, vec![0x2a, 9, 1]);
    assert_eq!(newest([old(), torn]), Plan::Steps(vec![Done]));
}

#[test]
fn a_plan_that_was_cut_off_is_unreadable() {
    // Running, cancelled, interrupted, and no status at all.
    for status in [Some(2), Some(6), Some(12), None] {
        let cut = Step {
            status,
            ..plan(5, &["done"])
        };
        assert_eq!(newest([cut, plan(2, &["done"])]), Plan::Unreadable);
    }
}

#[test]
fn an_input_of_another_shape_is_unreadable() {
    let good = r#"{"a":[{"status":"done"}],"notes":["x"],"n":1}"#;
    assert_eq!(of_input(good), Plan::Steps(vec![Done]));
    for bad in [
        "",
        r#"{"a":[{"status":"done"}]"#,
        r#"[{"status":"done"}]"#,
        r#"{"a":1}"#,
        r#"{"a":[]}"#,
        // An unknown word, and one in other letters.
        r#"{"a":[{"status":"done"},{"status":"skipped"}]}"#,
        r#"{"a":[{"status":"Done"}]}"#,
        r#"{"a":[{"status":"pending","status":"done"}]}"#,
        // One item without a status, or with one that is no text.
        r#"{"a":[{"status":"done"},{"x":1}]}"#,
        r#"{"a":[{"status":"done"},{"status":3}]}"#,
        r#"{"a":[{"status":"done"},"x"]}"#,
        // Two lists, side by side and one in the other.
        r#"{"a":[{"status":"done"}],"b":[{"status":"pending"}]}"#,
        r#"{"a":[{"status":"done","b":[{"status":"pending"}]}]}"#,
        // A half-readable list or a lone status beside the list.
        r#"{"a":[{"status":"done"}],"b":[{"status":"pending"},{}]}"#,
        r#"{"a":[{"status":"done"}],"status":"pending"}"#,
    ] {
        assert_eq!(of_input(bad), Plan::Unreadable, "{bad}");
    }
    let without = step(1, 132, field(5, &field(4, &field(2, b"update_steps"))));
    assert_eq!(newest([without]), Plan::Unreadable);
}

#[test]
fn an_empty_list_beside_the_plan_says_nothing() {
    let input = r#"{"other": [], "list": [{"status": "done", "more": []}]}"#;
    assert_eq!(of_input(input), Plan::Steps(vec![Done]));
}

#[test]
fn steps_without_an_order_have_no_newest() {
    for (first, second) in [(2, 2), (2, 3)] {
        assert_eq!(
            newest([answer(first, "ok"), plan(second, &["done"])]),
            Plan::Unreadable
        );
        assert_eq!(has_progress([answer(first, "ok"), user(second)]), None);
    }
}

#[test]
fn done_is_every_step_and_unchanged_is_every_status() {
    let of = |all: &[Status]| Plan::Steps(all.to_vec());
    assert_eq!(of(&[Done, Done]).is_done(), Some(true));
    assert_eq!(of(&[Done, InProgress]).is_done(), Some(false));
    assert_eq!(of(&[]).is_done(), Some(false));
    assert_eq!(Plan::Absent.is_done(), Some(false));
    assert_eq!(Plan::Unreadable.is_done(), None);

    let before = of(&[Done, Pending]);
    assert_eq!(before.is_unchanged(&before), Some(true));
    assert_eq!(of(&[Pending, Done]).is_unchanged(&before), Some(false));
    assert_eq!(of(&[Done]).is_unchanged(&before), Some(false));
    for other in [Plan::Unreadable, Plan::Absent] {
        assert_eq!(other.is_unchanged(&before), None);
        assert_eq!(before.is_unchanged(&other), None);
        assert_eq!(other.is_unchanged(&other), None);
    }
}

#[test]
fn an_answer_with_words_is_progress() {
    let turn =
        |above: Vec<Step>| has_progress(above.into_iter().chain([user(3), answer(2, "old")]));
    assert_eq!(turn(vec![answer(4, "ok")]), Some(true));
    assert_eq!(turn(vec![]), Some(false));
    assert_eq!(turn(vec![answer(4, "")]), Some(false));
    assert_eq!(turn(vec![step(4, 15, vec![])]), Some(false));
    let others = vec![
        step(6, 17, vec![]),
        step(5, 23, vec![]),
        step(4, 101, vec![]),
    ];
    assert_eq!(turn(others), Some(false));
    // A plan and a subagent's start are none, and a tool nobody recorded is not known to be any.
    assert_eq!(turn(vec![plan(4, &["done"])]), Some(false));
    assert_eq!(turn(vec![tool(4, "invoke_subagent", "{}")]), Some(false));
    assert_eq!(turn(vec![tool(4, "other", "{}")]), None);
    assert_eq!(
        turn(vec![answer(5, "ok"), tool(4, "other", "{}")]),
        Some(true)
    );
    assert_eq!(turn(vec![answer(5, ""), tool(4, "other", "{}")]), None);
}

#[test]
fn what_is_not_known_to_be_progress_is_unknown() {
    let cut = Step {
        status: Some(6),
        ..answer(4, "ok")
    };
    let gone = Step {
        payload: None,
        ..answer(4, "ok")
    };
    for odd in [cut, gone, step(4, 15, vec![0x2a, 9, 1])] {
        assert_eq!(has_progress([odd, user(3)]), None);
    }
    // A type nobody recorded. An answer beside it is progress all the same.
    let other = || step(4, 77, vec![]);
    assert_eq!(has_progress([other(), user(3)]), None);
    assert_eq!(has_progress([answer(5, ""), other(), user(3)]), None);
    assert_eq!(
        has_progress([answer(5, "ok"), other(), user(3)]),
        Some(true)
    );
    assert_eq!(has_progress([answer(5, "ok")]), None);
}

#[test]
fn completed_command_and_file_tools_are_progress() {
    let turn =
        |above: Vec<Step>| has_progress(above.into_iter().chain([user(3), answer(2, "old")]));
    for name in ["run_command", "write_file", "edit_file"] {
        assert_eq!(turn(vec![tool(4, name, "{}")]), Some(true), "{name}");
        // Known progress beside an unknown tool or an empty answer still counts as progress.
        assert_eq!(
            turn(vec![tool(5, "other", "{}"), tool(4, name, "{}")]),
            Some(true),
            "{name} beside other"
        );
        assert_eq!(
            turn(vec![answer(5, ""), tool(4, name, "{}")]),
            Some(true),
            "{name} beside empty answer"
        );
    }
    // Plan and subagent calls stay non-progress; any other tool stays unknown.
    assert_eq!(turn(vec![plan(4, &["done"])]), Some(false));
    assert_eq!(turn(vec![tool(4, "invoke_subagent", "{}")]), Some(false));
    assert_eq!(turn(vec![tool(4, "read_file", "{}")]), None);
}

#[test]
fn unfinished_progress_tool_is_unknown() {
    let cancelled = Step {
        status: Some(6),
        ..tool(4, "write_file", "{}")
    };
    assert_eq!(has_progress([cancelled.clone(), user(3)]), None);
    for (name, status) in [
        ("run_command", Some(2)),
        ("edit_file", Some(6)),
        ("write_file", None),
    ] {
        let step = Step {
            status,
            ..tool(4, name, "{}")
        };
        assert_eq!(has_progress([step, user(3)]), None, "{name} {status:?}");
    }
    // A cancelled write_file does not take away progress from a completed edit_file beside it.
    assert_eq!(
        has_progress([tool(5, "edit_file", "{}"), cancelled, user(3)]),
        Some(true)
    );
}
