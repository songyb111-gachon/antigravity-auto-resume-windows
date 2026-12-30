//! The plan, the progress and the parent, from databases as the app leaves them.
mod app;
mod world;
use antigravity_io::data::{Home, steps::Conversation, summaries::Summaries};
use antigravity_io::files::Fault;
use app::*;
use app_antigravity::parent::{Obstacle, Parent, Telling};
use app_antigravity::plan::{Plan, Status};
use rusqlite::{Connection, params};
use serde_json::json;

fn put(db: &Connection, index: i64, kind: i64, payload: &[u8]) {
    db.execute(
        "INSERT INTO steps (idx, step_type, status, step_payload) VALUES (?, ?, 3, ?)",
        params![index, kind, payload],
    )
    .unwrap();
}
fn plan(word: &str) -> Vec<u8> {
    let input = json!({"any": [{"status": word}]}).to_string();
    let call = [bytes(2, b"update_steps"), bytes(3, input.as_bytes())].concat();
    bytes(5, &bytes(4, &call))
}

#[test]
fn the_newest_plan_and_turn_are_read_from_the_database() {
    let app = App::new("plan");
    let db = app.steps(&id(1));
    let home = Home::open(&app.home()).unwrap();
    let open = Conversation::open(&home, &id(1)).unwrap();
    assert_eq!(open.plan(), Ok(Plan::Absent));
    assert_eq!(open.progress(), Ok(None));
    put(&db, 0, 14, &[]);
    put(&db, 1, 132, &plan("pending"));
    assert_eq!(open.plan(), Ok(Plan::Steps(vec![Status::Pending])));
    assert_eq!(open.progress(), Ok(Some(false)));
    put(&db, 2, 132, &plan("done"));
    put(&db, 3, 15, &bytes(20, &bytes(1, b"ok")));
    assert_eq!(open.plan(), Ok(Plan::Steps(vec![Status::Done])));
    assert_eq!(open.progress(), Ok(Some(true)));
    // Too large to be read: it may have been a newer plan.
    put(&db, 4, 132, &vec![0; app_antigravity::wire::MAX_BYTES + 1]);
    assert_eq!(open.plan(), Ok(Plan::Unreadable));
    assert_eq!(open.progress(), Ok(Some(true)));
    // A row that cannot be placed is a fault, and not the end of the rows.
    db.execute("UPDATE steps SET step_type = 'x' WHERE idx = 4", [])
        .unwrap();
    assert_eq!(open.plan(), Err(Fault::Malformed));
    assert_eq!(open.progress(), Err(Fault::Malformed));
}

#[test]
fn the_parent_is_read_from_the_list() {
    let app = App::new("parent");
    let list = app.summaries();
    let of_first = |number| {
        let mut talk = Talk::stopped(number);
        talk.over = json!({"parent_conversation_id": id(1).as_str(), "nesting_depth": 1});
        talk
    };
    let telling = || {
        let home = Home::open(&app.home()).unwrap();
        match Summaries::open(&home)
            .unwrap()
            .parent_of(&id(2), NOW)
            .unwrap()
        {
            Parent::Found { id: found, telling } => {
                assert_eq!(found, id(1).as_str());
                telling
            }
            other => panic!("{other:?}"),
        }
    };
    app.put_summary(&list, &of_first(2));
    assert_eq!(telling(), Telling::No(Obstacle::NotListed));
    app.put_summary(&list, &Talk::new(1, &[(EVENING, None)]));
    assert_eq!(telling(), Telling::Now);
    let mut other = of_first(3);
    other.over["not_fully_idle"] = json!(1);
    app.put_summary(&list, &other);
    assert_eq!(telling(), Telling::No(Obstacle::ChildAtWork));
    // Damaged: nobody can say whose child it is.
    other.over = json!({"nesting_depth": "deep"});
    app.put_summary(&list, &other);
    assert_eq!(telling(), Telling::Unknown(Obstacle::ChildAtWork));
}
