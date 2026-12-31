//! The private process seam below never starts an app. Everything else,
//! including the WAL file, belongs to the current test.
use super::*;
use crate::{
    source::Views,
    system::PolicyOs,
    transport::{self, plans},
    usage::parse_usage,
};
use car_machine::{
    app::{
        kit,
        spec::{self, Edition, RouteSpec},
    },
    json::from_str,
};
use rusqlite::Connection;
use std::{fs, path::PathBuf, sync::Arc};

mod callers;
mod changes;
mod edges;
mod joined;
mod routes;
mod scenarios;

const STATE: &str = "state_5.sqlite";
const HISTORY: &str = "thread_history_1.sqlite";
const QUEUE: &str = "queue_1.sqlite";
const DONE: i64 = 1788628000;
const MARK: &str = "[codex-auto-resume:0123456789abcdef]";
const CLIENT: &str = "00000000-0000-5000-8000-00000000c11e";

fn at(n: i64) -> Time {
    Time::new(n as f64).unwrap()
}
fn now() -> Time {
    at(DONE + 600)
}
fn id(n: i64) -> String {
    format!("0a1b2c3d-0001-7000-8000-{n:012x}")
}
fn turn(n: i64) -> String {
    id(n + 100)
}
fn json(s: &str) -> Value {
    from_str(s).unwrap()
}

struct Disk(PathBuf);
impl Drop for Disk {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}
impl Disk {
    fn db(&self, name: &str) -> Connection {
        Connection::open(self.0.join(name)).unwrap()
    }
    fn path(&self, n: i64) -> PathBuf {
        self.0
            .join("sessions")
            .join(format!("rollout-{}.jsonl", id(n)))
    }
    fn new(tag: &str) -> (Self, LocalSource) {
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../.target/tmp");
        fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!("app-codex-{}-{}", std::process::id(), tag));
        fs::create_dir(&path).unwrap();
        let disk = Self(path);
        fs::create_dir(disk.0.join("sessions")).unwrap();
        disk.db(STATE).execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,source TEXT,thread_source TEXT,archived INTEGER,history_mode TEXT,name TEXT,tokens_used INTEGER,project_id TEXT)").unwrap();
        disk.db(HISTORY).execute_batch("CREATE TABLE thread_turns(thread_id TEXT,turn_id TEXT,status TEXT,error_json TEXT,started_at INTEGER,completed_at INTEGER,rollout_ordinal INTEGER,first_user_item_id TEXT,rollout_end_byte_offset INTEGER);
        CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json,rollout_ordinal INTEGER,created_at_ms INTEGER);
        CREATE TABLE thread_history_projection_state(thread_id TEXT PRIMARY KEY,next_rollout_byte_offset)").unwrap();
        disk.db(QUEUE).execute_batch("CREATE TABLE queued_items(thread_id TEXT,id TEXT,payload_json TEXT,created_at_ms INTEGER)").unwrap();
        let source = LocalSource::new(Arc::new(PolicyOs), disk.0.to_str().unwrap(), None).unwrap();
        (disk, source)
    }
    fn stopped(&self, n: i64, code: &str) {
        let thread = id(n);
        let event = turn(n);
        let error = if code == "usageLimitExceeded" {
            "usage_limit_exceeded"
        } else {
            "weekly_limit_reached"
        };
        let line = format!(
            r#"{{"type":"session_meta","payload":{{"id":"{thread}","originator":"Codex Desktop","source":"vscode","thread_source":"user"}}}}
{{"type":"event_msg","payload":{{"type":"token_count","rate_limits":{{"limit_id":"codex","primary":{{"used_percent":100,"resets_at":1788631000}},"secondary":{{"used_percent":105,"resets_at":1788633000}}}}}}}}
{{"type":"event_msg","payload":{{"type":"task_complete","turn_id":"{event}","error":{{"codex_error_info":"{error}"}}}}}}
"#
        );
        let path = self.path(n);
        fs::write(&path, &line).unwrap();
        self.db(STATE).execute("INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated','Safe label',123,'project')",(&thread,path.to_str().unwrap())).unwrap();
        let db = self.db(HISTORY);
        db.execute(
            "INSERT INTO thread_history_projection_state VALUES(?,?)",
            (&thread, line.len() as i64),
        )
        .unwrap();
        db.execute(
            "INSERT INTO thread_turns VALUES(?,?,'failed',?,?,?,5,NULL,?)",
            (
                &thread,
                event,
                format!(r#"{{"codexErrorInfo":"{code}"}}"#),
                DONE - 100,
                DONE,
                line.len() as i64,
            ),
        )
        .unwrap();
    }
    fn later(&self, n: i64, status: &str) {
        self.db(HISTORY)
            .execute(
                "INSERT INTO thread_turns VALUES(?,?,?,NULL,?,?,6,'first',NULL)",
                (id(n), turn(n + 10), status, DONE + 1, DONE + 5),
            )
            .unwrap();
    }
    fn queue(&self, n: i64, item: i64, words: &str) {
        let body = format!(
            r#"{{"UserInput":{{"content":[{{"type":"text","text":"{words}"}}],"client_id":"{CLIENT}"}}}}"#
        );
        self.db(QUEUE)
            .execute(
                "INSERT INTO queued_items VALUES(?,?,?,?)",
                (id(n), id(item), body, DONE * 1000),
            )
            .unwrap();
    }
}

struct Replies;
impl Endpoint for Replies {
    fn look(&mut self, key: Option<&str>) -> Read<Pair> {
        let owner = if key == Some(&id(4)) {
            unknown()
        } else {
            Answer::Known(Ownership::Exact)
        };
        Ok(Pair {
            build: Answer::Known(BuildId::lit("1.2.3")),
            process: Answer::Known(ProcessStamp::new(1, at(DONE))),
            companion: Answer::Known(ProcessStamp::with_ticks(2, at(DONE), 134000000000000001)),
            route: Some(Route::Cli),
            owner,
        })
    }
    fn limits(&mut self) -> Read<Map> {
        parse_usage(&json(
            r#"{"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":10},"secondary":null}}}"#,
        ))
        .map_err(|_| malformed())
    }
    fn plan(&mut self, id: &str, route: Route) -> Read<Plan> {
        match route {
            Route::Cli => plans::cli_plan(
                [
                    "test.exe",
                    "queue",
                    "--thread",
                    id,
                    "--message=CAR_APPROVED_WORDS",
                ]
                .map(String::from)
                .to_vec(),
                "scratch",
            ),
            Route::AppServer => plans::rpc_plan(2, id, None, CLIENT),
        }
    }
    fn deletion(&mut self, id: &str, item: &str) -> Read<Plan> {
        plans::rpc_plan(2, id, Some(item), CLIENT)
    }
}

fn bind<'a>(source: &'a LocalSource, replies: &'a mut Replies) -> Codex<'a> {
    Codex::bind(source, RootId::standard(PRODUCT), replies, &now).unwrap()
}
fn q(app: &Codex<'_>, n: i64) -> CheckRequest {
    CheckRequest {
        conversation: app.conversation(&id(n)).unwrap(),
        stop: Anchor {
            event: EventId::read(PRODUCT, &turn(n)).unwrap(),
            index: Sequence::new(5).unwrap(),
        },
        not_older_than: at(DONE - 1000),
    }
}
fn history(q: &CheckRequest, n: i64) -> HistoryRequest {
    HistoryRequest {
        proof: None,
        conversation: q.conversation.clone(),
        after: q.stop.clone(),
        outcome_of: TurnId::read(PRODUCT, &turn(n + 10)),
    }
}
fn check(app: &Codex<'_>, req: &CheckRequest) -> Read<Check> {
    app.check(std::slice::from_ref(req)).pop().unwrap()
}

#[test]
fn one_batch_and_a_fresh_next_look() {
    let (disk, s) = Disk::new("batch");
    disk.stopped(1, "serverOverloaded");
    disk.stopped(2, "usageLimitExceeded");
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let requests = [q(&app, 1), q(&app, 2), q(&app, 1)];
    let before = Views::opens();
    let answers = app.check(&requests);
    assert_eq!(Views::opens() - before, 2);
    for (request, answer) in requests.iter().zip(answers) {
        let answer = answer.unwrap();
        assert_eq!(answer.conversation, request.conversation);
        assert!(answer.still_stopped().holds(|b| *b));
    }
    let req = q(&app, 2);
    disk.later(2, "inProgress");
    let next = check(&app, &req).unwrap();
    assert!(next.running.holds(|b| *b));
    assert!(next.still_stopped().holds(|b| !*b));
    assert!(
        check(&app, &q(&app, 1))
            .unwrap()
            .still_stopped()
            .holds(|b| *b)
    );
}

#[test]
fn a_change_during_the_look_does_not_authorize() {
    for change in ["schema", "generation", "growth", "replace", "wal"] {
        let (disk, s) = Disk::new(change);
        disk.stopped(1, "serverOverloaded");
        let mut replies = Replies;
        let app = bind(&s, &mut replies);
        let req = q(&app, 1);
        assert!(check(&app, &req).unwrap().still_stopped().holds(|b| *b));
        let db = disk.db(HISTORY);
        if change == "wal" {
            db.execute_batch("PRAGMA journal_mode=WAL;PRAGMA wal_autocheckpoint=0;")
                .unwrap();
        }
        let mut views = Views::new(&s);
        let result = views.look(&id(1), |_, _, _, _| {
            match change {
                "schema" => db
                    .execute_batch("ALTER TABLE thread_turns DROP COLUMN error_json")
                    .unwrap(),
                "generation" => {
                    disk.db("thread_history_2.sqlite")
                        .execute_batch("CREATE TABLE migrating(id)")
                        .unwrap();
                }
                "growth" => fs::write(disk.path(1), b"{").unwrap(),
                "replace" => {
                    let temporary = disk.0.join("swap.jsonl");
                    fs::copy(disk.path(1), &temporary).unwrap();
                    fs::rename(temporary, disk.path(1)).unwrap();
                }
                _ => db
                    .execute_batch(
                        "UPDATE thread_history_projection_state SET next_rollout_byte_offset=0",
                    )
                    .unwrap(),
            }
            Ok(())
        });
        assert!(result.is_err(), "{change}");
        drop(views);
        if change == "replace" {
            assert!(check(&app, &req).unwrap().still_stopped().holds(|b| *b));
        } else {
            assert!(check(&app, &req).is_err(), "{change}");
        }
    }
}

#[test]
fn replaced_file_and_wrong_question() {
    let (disk, s) = Disk::new("replaced");
    disk.stopped(1, "serverOverloaded");
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let mut req = q(&app, 1);
    assert!(check(&app, &req).is_ok());
    req.stop.index = Sequence::new(4).unwrap();
    assert!(check(&app, &req).is_err());
    req = q(&app, 1);
    let new = disk.0.join("other.sqlite");
    fs::copy(disk.0.join(HISTORY), &new).unwrap();
    Connection::open(&new)
        .unwrap()
        .execute_batch("UPDATE thread_history_projection_state SET next_rollout_byte_offset=1")
        .unwrap();
    fs::rename(new, disk.0.join(HISTORY)).unwrap();
    assert!(check(&app, &req).is_err());
    assert!(app.history(&history(&req, 1)).is_err());
}
