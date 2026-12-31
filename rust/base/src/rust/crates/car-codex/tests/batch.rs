//! Mutate real SQLite files between successive observations of one batch.
use car_codex::{LocalSource, system::PolicyOs};
use car_machine::json::Value;
use rusqlite::Connection;
use std::{fs, path::PathBuf, sync::Arc};

const A: &str = "0a1b2c3d-0001-7000-8000-00000000000a";
const B: &str = "0a1b2c3d-0001-7000-8000-00000000000b";
const HISTORY: &str = "thread_history_1.sqlite";
const STATE: &str = "state_5.sqlite";
struct World(PathBuf);
impl Drop for World {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
impl World {
    fn db(&self, name: &str) -> Connection {
        Connection::open(self.0.join(name)).unwrap()
    }
    fn file(&self, id: &str) -> PathBuf {
        self.0.join("sessions").join(format!("rollout-{id}.jsonl"))
    }
    fn new(tag: &str) -> (Self, LocalSource) {
        let home =
            Self(std::env::temp_dir().join(format!("car-batch-{}-{tag}", std::process::id())));
        fs::create_dir_all(home.0.join("sessions")).unwrap();
        let state = home.db(STATE);
        state.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,source TEXT,thread_source TEXT,archived INTEGER,history_mode TEXT)").unwrap();
        let history = home.db(HISTORY);
        history.execute_batch("CREATE TABLE thread_turns(thread_id TEXT,turn_id TEXT,status TEXT,error_json TEXT,started_at INTEGER,completed_at INTEGER,rollout_ordinal INTEGER,first_user_item_id TEXT);
        CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json);
        CREATE TABLE thread_history_projection_state(thread_id TEXT PRIMARY KEY,next_rollout_byte_offset)").unwrap();
        for id in [A, B] {
            let line = format!(
                "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"user\"}}}}\n"
            );
            fs::write(home.file(id), &line).unwrap();
            state
                .execute(
                    "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
                    [id, home.file(id).to_str().unwrap()],
                )
                .unwrap();
            history
                .execute(
                    "INSERT INTO thread_history_projection_state VALUES(?,?)",
                    (id, line.len() as i64),
                )
                .unwrap();
            history.execute("INSERT INTO thread_turns VALUES(?,?,'failed','{\"codexErrorInfo\":\"serverOverloaded\"}',1788627900,1788628000,5,NULL)",(id,id)).unwrap();
        }
        let reader = LocalSource::new(Arc::new(PolicyOs), home.0.to_str().unwrap(), None).unwrap();
        (home, reader)
    }
}

#[test]
fn changing_world_matches_scalar_in_order() {
    for change in [
        "generation",
        "replace",
        "column",
        "table",
        "growth",
        "archive",
        "owner",
        "offset",
        "row",
        "corrupt",
        "state",
    ] {
        let (w, r) = World::new(change);
        let ids = [A, B, B, "bad", A].map(String::from);
        let mut batch = r.projections(&ids);
        let first = r.projection(A).unwrap();
        assert_eq!(first.get("fresh"), Some(&Value::Bool(true)));
        assert_eq!(batch.next(), Some(Ok(first)));
        let path = w.0.join(HISTORY);
        match change {
            "generation" | "replace" => {
                let other = "thread_history_2.sqlite";
                fs::copy(&path, w.0.join(other)).unwrap();
                w.db(other).execute("UPDATE thread_history_projection_state SET next_rollout_byte_offset=0 WHERE thread_id=?",[B]).unwrap();
                if change == "replace" {
                    fs::rename(w.0.join(other), path).unwrap();
                }
            }
            "column" => w
                .db(HISTORY)
                .execute_batch("ALTER TABLE thread_turns DROP COLUMN error_json")
                .unwrap(),
            "table" => w
                .db(HISTORY)
                .execute_batch("DROP TABLE thread_history_projection_state")
                .unwrap(),
            "growth" => {
                use std::io::Write;
                fs::OpenOptions::new()
                    .append(true)
                    .open(w.file(B))
                    .unwrap()
                    .write_all(b"{}\n")
                    .unwrap();
            }
            "archive" => w
                .db(STATE)
                .execute_batch("UPDATE threads SET archived=1")
                .unwrap(),
            "owner" => w
                .db(STATE)
                .execute_batch("UPDATE threads SET rollout_path=NULL")
                .unwrap(),
            "offset" => w
                .db(HISTORY)
                .execute_batch(
                    "UPDATE thread_history_projection_state SET next_rollout_byte_offset='bad'",
                )
                .unwrap(),
            "row" => w
                .db(HISTORY)
                .execute_batch("DELETE FROM thread_history_projection_state")
                .unwrap(),
            "corrupt" => fs::write(w.0.join("thread_history_2.sqlite"), "broken").unwrap(),
            "state" => fs::write(w.0.join("state_6.sqlite"), "broken").unwrap(),
            _ => unreachable!(),
        }
        for id in &ids[1..] {
            assert_eq!(batch.next(), Some(r.projection(id)), "{change} {id}");
        }
        assert!(batch.next().is_none());
    }
}

#[test]
fn listing_rechecks_owner_and_newer_turns() {
    let (w, r) = World::new("owners");
    let list = || {
        r.latest_failures(&Value::from(1788624400), &Default::default(), false, false)
            .unwrap()
            .into_iter()
            .map(|row| row.get("thread_id").unwrap().clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(list(), vec![Value::from(A), Value::from(B)]);
    w.db(STATE)
        .execute("UPDATE threads SET archived=1 WHERE id=?", [B])
        .unwrap();
    assert_eq!(list(), vec![Value::from(A)]);
    w.db(STATE)
        .execute_batch("UPDATE threads SET archived=0")
        .unwrap();
    w.db(HISTORY)
        .execute(
            "INSERT INTO thread_turns(thread_id,rollout_ordinal,status) VALUES(?,6,'completed')",
            [A],
        )
        .unwrap();
    assert_eq!(list(), vec![Value::from(B)]);
    fs::write(w.file(B), "{}\n").unwrap();
    assert!(list().is_empty());
}

#[test]
fn duplicates_and_chunk_edges_keep_order() {
    let (_w, r) = World::new("order");
    let ids = (0..66)
        .map(|i| [A, "?", B][i % 3].to_owned())
        .collect::<Vec<_>>();
    let wanted = [r.projection(A), r.projection("?"), r.projection(B)];
    assert_eq!(
        r.projections(&ids).collect::<Vec<_>>(),
        wanted
            .into_iter()
            .cycle()
            .take(ids.len())
            .collect::<Vec<_>>()
    );
}

#[test]
fn split_and_collision_change_the_current_id() {
    let (w, r) = World::new("split");
    let ids = [A, A, A].map(String::from);
    let mut batch = r.projections(&ids);
    assert_eq!(batch.next(), Some(r.projection(A)));
    let split = w.0.join("sessions").join(format!("{A}_{B}.jsonl"));
    fs::rename(w.file(A), &split).unwrap();
    w.db(STATE)
        .execute("DELETE FROM threads WHERE id=?", [B])
        .unwrap();
    w.db(STATE)
        .execute(
            "UPDATE threads SET rollout_path=?",
            [split.to_str().unwrap()],
        )
        .unwrap();
    w.db(HISTORY).execute("UPDATE thread_history_projection_state SET next_rollout_byte_offset=0 WHERE thread_id=?",[B]).unwrap();
    assert_eq!(
        batch.next().unwrap().unwrap().get("fresh"),
        Some(&Value::Bool(false))
    );
    assert_eq!(r.owner_of(B).unwrap().as_deref(), Some(A));
    w.db(STATE)
        .execute(
            "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
            (B, w.file(B).to_str().unwrap()),
        )
        .unwrap();
    assert_eq!(batch.next(), Some(r.projection(A)));
    assert_eq!(r.owner_of(B).unwrap().as_deref(), Some(B));
}

#[test]
fn wal_changes_are_not_detached_and_a_refusal_is_not_remembered() {
    let (w, r) = World::new("wal");
    let writer = w.db(HISTORY);
    writer.execute_batch("PRAGMA journal_mode=WAL").unwrap();
    let ids = [A, B, B, B].map(String::from);
    let mut batch = r.projections(&ids);
    assert_eq!(batch.next(), Some(r.projection(A)));
    writer
        .execute_batch("UPDATE thread_history_projection_state SET next_rollout_byte_offset=1")
        .unwrap();
    assert_eq!(batch.next(), Some(r.projection(B)));
    let bad = w.0.join("state_7.sqlite");
    fs::write(&bad, "bad").unwrap();
    assert_eq!(batch.next(), Some(r.projection(B)));
    fs::rename(bad, w.0.join("retired")).unwrap();
    assert_eq!(batch.next(), Some(r.projection(B)));
}

/// `passed_over` reads its failures' conversations together: what it says of each is what `owner` says of it alone,
/// over more of them than one read takes, whatever is odd about some.
#[test]
fn passed_over_says_of_each_failure_what_its_owner_does() {
    let (w, r) = World::new("passed");
    let id = |n: usize| format!("0a1b2c3d-0002-7000-8000-{n:012}");
    let (state, history) = (w.db(STATE), w.db(HISTORY));
    for n in 0..150 {
        let (id, turn) = (id(n), format!("0a1b2c3d-0003-7000-8000-{n:012}"));
        let line = format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"user\"}}}}\n"
        );
        fs::write(w.file(&id), line).unwrap();
        // Archived, of a kind not taken up, unknown to the state, or recorded under the id before its own.
        let path = if n % 7 == 4 {
            w.0.join("sessions").join(format!("{id}_{}.jsonl", self::B))
        } else {
            w.file(&id)
        };
        if n % 7 != 3 {
            let kind = if n % 7 == 2 { "exec" } else { "user" };
            state
                .execute(
                    "INSERT INTO threads VALUES(?,?,'vscode',?,?,'paginated')",
                    (&id, path.to_str().unwrap(), kind, i64::from(n % 7 == 1)),
                )
                .unwrap();
        }
        let under = if n % 7 == 5 { "not an id" } else { &id };
        for each in 0..1 + usize::from(n % 11 == 0) {
            history.execute("INSERT INTO thread_turns VALUES(?,?,'failed','{\"codexErrorInfo\":\"badRequest\"}',1788627900,1788628000,5,NULL)",(under,format!("{turn}{}", if each == 0 { "" } else { "0" }))).unwrap();
        }
    }
    let since = Value::from(1788624400);
    let read = r
        .passed_over(&since, &since, false, &Default::default(), None, None)
        .unwrap();
    let Some(Value::Array(passed)) = read.get("passed") else {
        panic!("{read:?}");
    };
    assert!(passed.len() > 140, "{}", passed.len());
    let mut alone = 0;
    for each in passed {
        let Value::Object(each) = each else {
            panic!("{each:?}");
        };
        let text = |name: &str| match each.get(name) {
            Some(Value::Str(text)) => text.as_str().map(str::to_owned),
            _ => None,
        };
        let turn = text("turn_id").unwrap();
        let under = text("turns_id").or_else(|| text("thread_id")).unwrap();
        let (owner, why, _) = r.owner(Some(&under), Some(&turn)).unwrap();
        assert_eq!(text("thread_id"), owner.or(Some(under)), "{each:?}");
        if let Some(why) = why {
            alone += 1;
            assert_eq!(text("reason").as_deref(), Some(why.reason), "{each:?}");
            assert_eq!(text("kind"), why.kind, "{each:?}");
        }
    }
    assert!(alone > 60, "{alone}");
}
