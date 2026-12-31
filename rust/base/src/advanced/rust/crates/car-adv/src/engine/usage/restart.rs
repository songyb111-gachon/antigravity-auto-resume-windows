//! The wrap-up can be the first reader after restart. No core tick has populated process memory.

use super::*;
use car_codex::{rollout::SPAN, system::PolicyOs};
use rusqlite::Connection;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_waiting_wrap_up_keeps_the_running_parts_slot_on_first_read() {
    first_read("wrap");
}

#[test]
fn the_turn_reader_also_has_the_slot_before_core_reads_this_conversation() {
    first_read("turns");
}

fn first_read(first: &str) {
    let root = Scratch(
        std::env::temp_dir().join(format!("car-v0629-fixb3-{first}-{}", std::process::id())),
    );
    let home = root.0.to_str().unwrap();
    let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
    let paths = Paths::new(Some(home), home, &|_| None, os).unwrap();
    let sessions = root.0.join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::create_dir_all(&paths.state_dir).unwrap();
    let a = "0a1b2c3d-0001-7000-8000-00000000000a";
    let b = "0a1b2c3d-0001-7000-8000-00000000000b";
    let c = "0a1b2c3d-0001-7000-8000-00000000000c";
    let split = |day, id| {
        let path = sessions.join(format!("rollout-2026-12-{day:02}-{a}_{id}.jsonl"));
        std::fs::write(&path, format!("{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{a}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"user\"}}}}\n")).unwrap();
        path
    };
    split(1, b);
    let current = split(2, c);
    let state = Connection::open(root.0.join("state_5.sqlite")).unwrap();
    state.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,source TEXT,thread_source TEXT,archived INTEGER,history_mode TEXT)").unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
            [a, current.to_str().unwrap()],
        )
        .unwrap();
    let db = Connection::open(root.0.join("thread_history_1.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id,final_agent_item_id);
                      CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json,rollout_ordinal);
                      CREATE TABLE thread_history_projection_state(thread_id TEXT PRIMARY KEY,next_rollout_byte_offset)").unwrap();
    db.execute(
        "INSERT INTO thread_turns VALUES(?,?,'inProgress',NULL,1788627900,NULL,5,NULL,NULL)",
        [c, c],
    )
    .unwrap();
    // B returned after C was first seen. Seed the file directly so no reader has published its slots.
    let key = car_policy::settings::homes::key(&PolicyOs, &home.into()).unwrap();
    let saved =
        serde_json::json!({"format":1,"homes":{&key:{a:[b,c]}},"places":{&key:{a:[[1],[0]]}}});
    std::fs::write(&paths.split_chains_file, saved.to_string()).unwrap();
    let mut wrap = UsageWrapUp::new(paths, World::installed());
    wrap.home = Some(home.to_owned());
    let mut row = Row::new();
    let ordinal = Value::from(SPAN as i64 + 5);
    row.insert("thread_id".into(), Value::from(a));
    row.insert("ordinal".into(), ordinal.clone());
    let bound = Bound::new(Arc::new(|_| false));
    if first == "turns" {
        assert_eq!(
            wrap.world.codex.latest(home, a).unwrap().unwrap().ordinal,
            ordinal
        );
    }
    assert_eq!(wrap.still_due(&bound, vec![row.clone()]), vec![row]);
    assert_eq!(
        wrap.world.codex.latest(home, a).unwrap().unwrap().ordinal,
        ordinal
    );
}
