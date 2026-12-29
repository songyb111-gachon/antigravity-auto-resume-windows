//! Cross-check the three stores and the usage scan on a changing installation.
mod app;
mod world;
use antigravity_io::data::Home;
use antigravity_io::data::steps::Conversation;
use antigravity_io::meter::{Gauge, Reading};
use app::*;
use app_contract::error::{Answer, Coverage};
use app_contract::evidence::{Later, Look, QuotaKey};
use app_contract::ids::{Form, PoolId, Time};
use app_contract::spec::IdentitySpec;
use app_contract::traits::{HistoryRequest, Meter, Reader};
use std::fs;
use std::time::Instant;

fn newest(app: &App, talk: &Talk) -> Answer<Later> {
    app.desktop()
        .check(&[talk.request(NOW)])
        .remove(0)
        .unwrap()
        .later
}

fn messages(app: &App, talk: &Talk) -> Coverage {
    app.desktop()
        .history(&HistoryRequest {
            proof: None,
            conversation: talk.conversation(),
            after: anchor(&talk.id, talk.stop()),
            outcome_of: None,
        })
        .unwrap()
        .messages
        .coverage
}

#[test]
fn summary_already_names_a_new_user() {
    let app = App::new("ahead");
    let mut t = Talk::stopped(1);
    app.write(&t);
    assert_eq!(messages(&app, &t), Coverage::Whole);
    t.turn(EVENING + 30.0, MARK, None);
    app.put_summary(&app.summaries(), &t);
    assert!(newest(&app, &t).why_unknown().is_some());
    assert_ne!(messages(&app, &t), Coverage::Whole);
    app.put_steps(&app.steps(&t.id), &t.steps[4..]);
    app.put_lines(&t, &t.steps[4..]);
    assert_eq!(messages(&app, &t), Coverage::Whole);
}

#[test]
fn later_with_truncated_content_has_no_known_author() {
    let app = App::new("short");
    for i in 1..=3 {
        let mut t = Talk::stopped(i);
        app.write(&t);
        t.turn(EVENING + 30.0, if i == 3 { MARK } else { "please" }, None);
        app.put_summary(&app.summaries(), &t);
        app.put_steps(&app.steps(&t.id), &t.steps[4..]);
        let mut row = t.steps[4].line().unwrap();
        if i == 1 {
            row["truncated_fields"] = serde_json::json!(["content"]);
        }
        app.append(&t.id, format!("{row}\n").as_bytes());
        let answer = newest(&app, &t);
        match i {
            1 => {
                assert_ne!(messages(&app, &t), Coverage::Whole);
                assert!(answer.why_unknown().is_some(), "{answer:?}");
            }
            2 => assert!(matches!(answer, Answer::Known(Later::Other))),
            _ => assert!(matches!(answer, Answer::Known(Later::Ours))),
        }
    }
}

fn quota() -> QuotaKey {
    QuotaKey {
        owner: Answer::of(None, "unknown"),
        pool: PoolId::lit("gemini"),
    }
}

#[test]
fn a_damaged_new_limit_cannot_leave_an_old_reset_whole() {
    let app = App::new("limit");
    let mut t = Talk::stopped(1);
    t.turn(
        EVENING + 50.0,
        "continue",
        Some(Error::Limit(GEMINI, EVENING + 7200.0)),
    );
    app.write(&t);
    let gauge = || {
        Gauge::new(&app.desktop(), None)
            .usage(&scope(), &quota())
            .unwrap()
            .last_stop
    };
    assert_eq!(gauge().coverage, Coverage::Whole);
    let db = app.steps(&t.id);
    db.execute(
        "UPDATE steps SET step_payload = zeroblob(1048577) WHERE idx = 5",
        [],
    )
    .unwrap();
    let found = gauge();
    assert_ne!(found.coverage, Coverage::Whole, "{found:?}");
}

#[test]
fn anonymous_reading_cannot_answer_for_a_named_account() {
    let app = App::new("accounts");
    app.write(&Talk::stopped(1));
    let out = serde_json::json!({"command":{"data":{"groups":[{"buckets":[{"id":"gemini-5h",
        "window":"5h","remaining_fraction":0.8,"reset_time":"2027-01-01T00:00:00Z"}]}]}}});
    let desktop = app.desktop();
    let gauge = Gauge::new(
        &desktop,
        Some(Reading::from_output(
            out.to_string().as_bytes(),
            Time::new(NOW).unwrap(),
        )),
    );
    let mut key = quota();
    assert!(
        gauge
            .usage(&scope(), &key)
            .unwrap()
            .live
            .holds(|live| live.some_left().holds(|yes| *yes))
    );
    let names = IdentitySpec {
        product: P,
        roots: &[],
        account: Some(Form::Hex(8)),
        receipt: None,
    };
    key.owner = Answer::Known(names.account(&["12345678"]).unwrap());
    let usage = gauge.usage(&scope(), &key);
    assert!(!usage.is_ok_and(|u| u.live.holds(|l| l.some_left().holds(|yes| *yes))));
}

#[test]
fn swap_schema_and_corrupt_a_page_beside_a_healthy_stop() {
    let app = App::new("swap");
    let t = Talk::stopped(1);
    app.write(&t);
    app.write(&Talk::stopped(2));
    let path = app.database(&t.id);
    let old = app.home().join("old.db");
    let yes = || matches!(newest(&app, &t), Answer::Known(Later::Nothing));
    assert!(yes());
    app.steps(&t.id)
        .execute_batch(
            "ALTER TABLE steps ADD COLUMN extra TEXT; ALTER TABLE steps DROP COLUMN metadata;",
        )
        .unwrap();
    assert!(yes());
    fs::rename(&path, &old).unwrap();
    app.steps(&t.id)
        .execute_batch("ALTER TABLE steps DROP COLUMN status;")
        .unwrap();
    assert!(!yes());
    let mut bytes = fs::read(&old).unwrap();
    let page = usize::from(u16::from_be_bytes([bytes[16], bytes[17]]));
    bytes[page] = 255;
    fs::write(&path, bytes).unwrap();
    assert!(!yes());
    let scan = app
        .desktop()
        .scan(&scope(), Time::new(0.0).unwrap())
        .unwrap();
    assert!(
        scan.items
            .iter()
            .any(|s| s.conversation.id() == &id(1) && matches!(s.look, Look::Unread(_)))
    );
    assert!(
        scan.items
            .iter()
            .any(|s| s.conversation.id() == &id(2) && matches!(s.look, Look::Failure(_)))
    );
    fs::copy(old, path).unwrap();
    assert!(yes());
}

#[test]
fn large_steps_in_wal_and_checkpoint() {
    let app = App::new("long");
    let t = Talk::stopped(1);
    app.write(&t);
    let db = app.steps(&t.id);
    db.execute_batch("WITH RECURSIVE n(i) AS (SELECT 4 UNION ALL SELECT i+1 FROM n WHERE i<299999)
                      INSERT INTO steps(idx,step_type,status) SELECT i,CASE WHEN i=299999 THEN 14 ELSE 3 END,3 FROM n").unwrap();
    let home = Home::open(&app.home()).unwrap();
    let open = Conversation::open(&home, &t.id).unwrap();
    let version = open.version().unwrap();
    let start = Instant::now();
    let steps = open.steps().unwrap();
    println!("300k steps: {:?}", start.elapsed());
    assert_eq!(steps.all.len(), 300_000);
    assert_eq!(steps.latest_turn(), Some(299_999));
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    assert_eq!(open.steps().unwrap().latest_turn(), Some(299_999));
    db.execute_batch("INSERT INTO steps(idx,step_type,status) VALUES(300000,15,3)")
        .unwrap();
    assert_ne!(open.version().unwrap(), version);
    assert!(!matches!(newest(&app, &t), Answer::Known(Later::Nothing)));
}

#[test]
fn five_thousand_databases() {
    let app = App::new("five-k");
    let first = Talk::new(1, &[(EVENING, None)]);
    app.write(&first);
    let list = app.summaries();
    list.execute_batch("BEGIN").unwrap();
    for i in 2..5000 {
        let t = Talk::new(i, &[(EVENING, None)]);
        app.put_summary(&list, &t);
        fs::copy(app.database(&first.id), app.database(&t.id)).unwrap();
    }
    list.execute_batch("COMMIT").unwrap();
    app.write(&Talk::stopped(5000));
    let begin = Instant::now();
    let scan = app
        .desktop()
        .scan(&scope(), Time::new(0.0).unwrap())
        .unwrap();
    println!("5000 databases: {:?}", begin.elapsed());
    assert_eq!(scan.coverage, Coverage::Whole);
    assert_eq!(scan.items.len(), 1);
    assert!(matches!(scan.items[0].look, Look::Failure(_)));
    assert_eq!(scan.items[0].conversation.id(), &id(5000));
}

#[test]
fn a_text_bound_counts_bytes_and_embedded_nul() {
    use antigravity_io::data::summaries::Summaries;
    let app = App::new("embedded");
    let t = Talk::stopped(1);
    app.write(&t);
    let home = Home::open(&app.home()).unwrap();
    let rows = Summaries::open(&home).unwrap();
    for (value, fits) in [
        ("x".repeat(65536), true),
        ("x\\0".to_string() + &"y".repeat(65537), false),
        ("한".repeat(30000), false),
    ] {
        let value = value.replace("\\0", "\0");
        app.summaries()
            .execute("UPDATE conversation_summaries SET title=?1", [&value])
            .unwrap();
        let row = rows.one(&t.id).unwrap().unwrap().row.unwrap();
        assert_eq!(row.column("title").is_string(), fits);
    }
}
