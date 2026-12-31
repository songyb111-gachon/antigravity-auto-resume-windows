//! The three replies read the original SQLite generation, including words.
//! Only the test's detached, reduced rows ever go to the comparison generation.
use super::script::open;
use super::*;
use rusqlite::params;

pub(super) const MARK: &str = "[codex-auto-resume:0123456789abcdef]";
pub(super) const SECOND: &str = "[codex-auto-resume:fedcba9876543210]";
pub(super) const OUR: &str = "00000000-0000-7000-9000-000000000001";
pub(super) const FOREIGN: &str = "00000000-0000-7000-9000-000000000002";
pub(super) const BASE: i64 = 1_780_000_000;
pub(super) const START: i64 = 2309;
pub(super) fn turn(n: i64) -> String {
    format!("00000000-0000-7000-8000-{n:012}")
}
pub(super) fn create(home: &Path, g: u32, status: &str, tag: Option<&str>, count: i64) {
    let path = home.join("sessions").join(format!("rollout-{ID}.jsonl"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path,format!(r#"{{"type":"session_meta","payload":{{"id":"{ID}","source":"vscode","originator":"Codex Desktop","thread_source":"user"}}}}
"#)).unwrap();
    let state = open(home, "state", g);
    state
        .execute_batch(
            "CREATE TABLE threads(id,rollout_path,source,thread_source,archived,history_mode)",
        )
        .unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
            params![ID, path.to_str().unwrap()],
        )
        .unwrap();
    let queue = open(home, "queue", g);
    queue
        .execute_batch("CREATE TABLE queued_items(id,thread_id,payload_json)")
        .unwrap();
    for (id, mark) in [(OUR, MARK), (FOREIGN, "")] {
        let json = format!(
            r#"{{"UserInput":{{"client_id":null,"content":[{{"type":"text","text":"{PRIVATE} {mark}"}}]}}}}"#
        );
        queue
            .execute("INSERT INTO queued_items VALUES(?,?,?)", [id, ID, &json])
            .unwrap();
    }
    let history = open(home, "history", g);
    history.execute_batch("CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id);
        CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json,rollout_ordinal); BEGIN").unwrap();
    for n in 1..=count {
        let number = START + n - 1;
        let id = turn(n);
        let last = n == count;
        let state = if last { status } else { "completed" };
        let hook = state == "hook";
        let state = if hook { "interrupted" } else { state };
        let error=tag.filter(|_|last).map(|tag|format!(r#"{{"message":"{PRIVATE}","codexErrorInfo":{tag},"additionalDetails":"{PRIVATE}"}}"#));
        let first = (!hook).then(|| format!("item-{n}-0"));
        let start = BASE + 2 * n;
        let end = (state != "inProgress").then_some(start + 1);
        history
            .execute(
                "INSERT INTO thread_turns VALUES(?,?,?,?,?,?,?,?)",
                params![ID, id, state, error, start, end, number, first],
            )
            .unwrap();
        if hook {
            continue;
        }
        let mut rows = vec![("userMessage", if last { MARK } else { "" })];
        if last {
            rows.extend([
                ("agentMessage", ""),
                ("userMessage", SECOND),
                ("commandExecution", ""),
            ]);
        }
        for (i, (kind, mark)) in rows.iter().enumerate() {
            let key = format!("item-{n}-{i}");
            let json = format!(
                r#"{{"type":"{kind}","id":"{key}","clientId":null,"content":[{{"type":"text","text":"{PRIVATE} {mark}"}}],"output":"{PRIVATE}"}}"#
            );
            history
                .execute(
                    "INSERT INTO thread_items VALUES(?,?,?,?,?,?)",
                    params![ID, id, key, kind, json, i as i64],
                )
                .unwrap();
        }
    }
    history.execute_batch("COMMIT").unwrap();
}
