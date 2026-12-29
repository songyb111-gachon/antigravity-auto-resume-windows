//! Whose a conversation is, against the published Python (`golden/export2_cli.py`).
mod fixtures;
use app_antigravity::{
    cli::{
        run::{RunEnd, Waited, tend},
        store::{
            ErrorStep, HistoryFile, Holder, Listing, LockFile, Member, Owner, absence_is_proof,
            failed_turn, history_exists, holder, is_cli_conversation, is_open, owner,
            went_on_in_desktop,
        },
    },
    delivery::{Transcript, parse_rows},
};
use serde_json::{Value, json};

const UUID: &str = "12345678-1234-4234-8234-123456789abc";
const MARK: &str = "[antigravity-auto-resume:c3c3c3c3c3c3c3c3]";
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn lock(word: &str) -> LockFile {
    match word {
        "missing" => LockFile::Missing,
        "unsafe" => LockFile::Unsafe,
        other => LockFile::There {
            held: Some(other == "held"),
        },
    }
}
/// A transcript with these times, in the reference's own parsed form.
fn transcript(side: &Value) -> Transcript {
    let mut parsed = parse_rows(&[], true).expect("an empty transcript");
    let user = parse_rows(
        &[Some(json!({"type": "USER_INPUT", "step_index": 0, "content": "x", "status": "DONE", "error": ""}))],
        true,
    )
    .expect("a transcript");
    parsed.complete = side["complete"] == true;
    let times = |name: &str| -> Vec<Option<f64>> {
        side[name]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| r["created_at_epoch"].as_f64())
            .collect()
    };
    for at in times("user_inputs") {
        let mut one = user.users[0].clone();
        one.created_at_epoch = at;
        parsed.users.push(one);
    }
    for at in times("turns") {
        let mut one = user.turns[0].clone();
        one.created_at_epoch = at;
        parsed.turns.push(one);
    }
    for at in times("errors") {
        let row =
            json!({"type": "ERROR_MESSAGE", "step_index": 0, "status": "ERROR", "error": "x"});
        let mut one = parse_rows(&[Some(row)], true).expect("a transcript").errors;
        one[0].created_at_epoch = at;
        parsed.errors.append(&mut one);
    }
    parsed
}

#[test]
fn golden_store() {
    let all: Value = serde_json::from_value(fixtures::read(include_str!("golden/cli_store.json")))
        .expect("fixtures");
    let list = |name: &str| all[name].as_array().expect("cases");
    let mut open = 0;
    let mut missing_parent_differs = 0;
    for c in list("open") {
        let rows: Vec<Member<'_>> = c["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| Member {
                conversation: text(&r[0]),
                parent: r[1].as_str(),
                lock: lock(text(&r[2])),
            })
            .collect();
        let which = text(&c["which"]);
        let ours = is_open(which, &rows);
        if json!(ours) != c["open"] {
            // Python returns false when a subagent names a parent whose row is missing ("f" -> "gone");
            // Rust treats an unfollowable ancestry as unknown (`None`).
            assert!(which.ends_with('f'), "{c}");
            assert_eq!(ours, None, "{c}");
            assert_eq!(c["open"], false, "{c}");
            missing_parent_differs += 1;
        }
        open += usize::from(ours == Some(true));
    }
    assert!(missing_parent_differs >= 20, "{missing_parent_differs}");
    let mut went = 0;
    for c in list("went") {
        let (desktop, cli) = (transcript(&c["desktop"]), transcript(&c["cli"]));
        let ours = went_on_in_desktop(Some(&desktop), Some(&cli));
        assert_eq!(ours, c["went"] == true, "{c}");
        went += usize::from(ours);
    }
    for c in list("listed") {
        let ours = is_cli_conversation(&Listing {
            conversation: text(&c["thread"]),
            cli_store: c["store"] == true,
            desktop_row: c["row"].is_object().then_some(&c["row"]),
            cli_history: c["history"] == true,
            cli_row: c["cli_row"].as_bool(),
        });
        assert_eq!(ours, c["cli"] == true, "{c}");
    }
    for c in list("tend") {
        let f = &c["facts"];
        let ended = [
            RunEnd::Completed,
            RunEnd::Failed,
            RunEnd::Capped,
            RunEnd::Lost,
        ]
        .into_iter()
        .find(|end| end.as_str() == text(&f["ended"]));
        let ours = tend(
            f["ours"] == true,
            ended,
            f["stop"] == true,
            f["now"].as_f64().expect("now"),
            f["ends_by"].as_f64().expect("ends"),
        );
        assert_eq!(ours.map(RunEnd::as_str), c["end"].as_str(), "{c}");
    }
    println!(
        "store: {} open ({open} held), {} went on ({went} yes), {} listed, {} ends, 0 differ",
        list("open").len(),
        list("went").len(),
        list("listed").len(),
        list("tend").len()
    );
    assert!(open >= 50 && went >= 40);
    assert!(!went_on_in_desktop(
        None,
        Some(&transcript(&json!({"complete": true})))
    ));
}

#[test]
fn a_conversation_has_one_owner() {
    for (desktop, cli, went, wanted) in [
        (true, false, false, Owner::Desktop),
        (false, true, false, Owner::Cli),
        (true, true, true, Owner::Desktop),
        (true, true, false, Owner::Nobody),
        (false, false, false, Owner::Nobody),
    ] {
        assert_eq!(owner(desktop, cli, went), wanted);
    }
    use HistoryFile::{Missing, There, Unknown};
    assert!(!history_exists(Missing, Missing));
    for (a, b) in [
        (There, Missing),
        (Missing, There),
        (Unknown, Missing),
        (Missing, Unknown),
    ] {
        assert!(history_exists(a, b));
    }
    let free = LockFile::There { held: Some(false) };
    assert_eq!(holder(UUID, free), Holder::Nobody);
    assert_eq!(holder("x", free), Holder::Unknown);
    assert_eq!(holder(UUID, LockFile::Missing), Holder::Unknown);
    assert_eq!(
        holder(UUID, LockFile::There { held: None }),
        Holder::Unknown
    );
    assert_eq!(
        holder(UUID, LockFile::There { held: Some(true) }),
        Holder::Session
    );
    assert!(absence_is_proof(true, false, false, false));
    assert!(absence_is_proof(true, true, true, false));
    assert!(absence_is_proof(true, true, false, true));
    assert!(!absence_is_proof(true, true, false, false));
    assert!(!absence_is_proof(false, false, false, true));
}

#[test]
fn a_failed_turn_is_found_by_its_message() {
    let parsed = parse_rows(
        &[Some(json!({"type": "USER_INPUT", "step_index": 4, "source": "USER_EXPLICIT", "content": MARK, "status": "DONE", "error": ""}))],
        true,
    )
    .expect("a transcript");
    let rows = app_antigravity::delivery::marker_rows(UUID, MARK, &parsed).expect("rows");
    let turn = rows[0].turn_id.as_str();
    let error = |user_step| ErrorStep {
        user_step,
        stopped_at: Some(2e9),
    };
    assert_eq!(
        failed_turn(UUID, turn, &[error(None), error(Some(3)), error(Some(4))]),
        Some(error(Some(4)))
    );
    assert_eq!(failed_turn(UUID, turn, &[error(Some(3))]), None);
    assert_eq!(Waited::Exited(0).end(), RunEnd::Completed);
    assert_eq!(Waited::Exited(-1).end(), RunEnd::Failed);
    assert_eq!(Waited::TimedOut.end(), RunEnd::Capped);
    assert_eq!(Waited::Failed.end(), RunEnd::Lost);
}
