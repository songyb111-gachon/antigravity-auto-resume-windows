use super::*;

fn changed(name: &str) -> Home {
    let home = Home::new(name);
    home.write("vscode", "user", "Codex Desktop", "future", 0);
    home
}

fn activity(home: &Home, author: &str, status: &str, when: i64) {
    let id = "0a1b2c3d-0001-7000-8000-000000000099";
    let path = home.0.join("sessions").join(format!("rollout-{id}.jsonl"));
    let meta = json!({"type":"session_meta","payload":{"id":id,"source":"vscode","thread_source":"user","originator":author}});
    std::fs::write(&path, format!("{meta}\n")).unwrap();
    home.state()
        .execute(
            "INSERT INTO threads VALUES (?,?,'vscode','user',0,'paginated')",
            rusqlite::params![id, path.to_str().unwrap()],
        )
        .unwrap();
    home.history()
        .execute(
            "INSERT INTO thread_turns VALUES (?,?,?,NULL,?,?,1,NULL)",
            rusqlite::params![
                id,
                NEXT,
                status,
                when,
                (status == "completed").then_some(when + 1)
            ],
        )
        .unwrap();
}

#[test]
fn a_later_desktop_turn_withdraws_the_warning_even_without_a_failure() {
    for status in ["completed", "inProgress"] {
        let h = changed(status);
        let s = h.source();
        assert_eq!(h.run(&s, &[], true), (Value::Null, vec![]));
        activity(&h, "Codex Desktop", status, NOW - 30);
        assert_eq!(h.run(&s, &[60, 60], true), (Value::Null, vec![]));
    }
}

#[test]
fn an_older_desktop_turn_or_a_later_ide_turn_does_not_hide_the_change() {
    for (author, when) in [("Codex Desktop", NOW - 500), ("codex_vscode", NOW - 10)] {
        let h = changed("activity");
        activity(&h, author, "completed", when);
        h.warning(&h.source());
    }
}

#[test]
fn a_cached_owner_cannot_prove_current_archive_state() {
    let h = changed("archive");
    let s = h.source();
    assert_eq!(h.run(&s, &[], true), (Value::Null, vec![]));
    h.state()
        .execute("UPDATE threads SET archived=1", [])
        .unwrap();
    assert_eq!(h.run(&s, &[60, 60], true), (Value::Null, vec![]));
    assert_eq!(s.0.owners_looked_up(), 1);
}

#[test]
fn a_changed_form_does_not_replace_a_real_due_cause() {
    let h = Home::new("due");
    h.accept();
    h.write("vscode", "user", "Codex Desktop", "future", 0);
    let db = Connection::open(h.0.join("config/state.sqlite")).unwrap();
    db.execute("UPDATE interruptions SET state='waiting_for_loaded_thread',last_error='projection_stale',next_retry_at=0,hold=NULL,reset_at=NULL",[]).unwrap();
    let (wait, notices) = h.run(&h.source(), &[60, 60, 1680], true);
    let wait = wait.into_object().unwrap();
    assert_eq!(wait["cause"], Value::from("projection_stale"));
    assert_eq!(wait["count"], Value::from(1));
    assert_eq!(notices, ["all_wait"]);
}

#[test]
fn unrelated_activity_does_not_cover_a_first_label() {
    let h = Home::new("label-current");
    h.write("vscode", "future", "Codex Desktop", "paginated", 0);
    activity(&h, "Codex Desktop", "completed", NOW - 30);
    let s = h.source();
    let since = (NOW - 86400) as f64;
    let run = || {
        let rows = s
            .passed_over_remembered(since, since, &Default::default())
            .unwrap();
        Home::watch(&h.0, NOW, rows["passed"].clone(), &[60, 60], true, true)
    };
    assert_eq!(run(), (Value::Null, vec!["unknown_label".into()]));
    assert_eq!(run(), (Value::Null, vec![]));
}

#[test]
fn equal_first_failures_keep_one_notice_despite_newer_activity() {
    let h = Home::new("tied-label");
    h.write("vscode", "future", "Codex Desktop", "paginated", 0);
    let id = "0a1b2c3d-0001-7000-8000-000000000007";
    let path = h.0.join("sessions").join(format!("rollout-{id}.jsonl"));
    let original = h.0.join("sessions").join(format!("rollout-{ID}.jsonl"));
    std::fs::write(
        &path,
        std::fs::read_to_string(original).unwrap().replace(ID, id),
    )
    .unwrap();
    h.state().execute("INSERT INTO threads SELECT ?,?,source,thread_source,archived,history_mode FROM threads WHERE id=?",
        rusqlite::params![id,path.to_str().unwrap(),ID]).unwrap();
    h.history().execute("INSERT INTO thread_turns SELECT ?,?,status,error_json,started_at,completed_at,rollout_ordinal,NULL FROM thread_turns WHERE thread_id=?",
        rusqlite::params![id,"0a1b2c3d-0001-7000-8000-000000000008",ID]).unwrap();
    activity(&h, "Codex Desktop", "completed", NOW - 30);
    let s = h.source();
    let since = (NOW - 86400) as f64;
    let run = || {
        let rows = s
            .passed_over_remembered(since, since, &Default::default())
            .unwrap();
        Home::watch(&h.0, NOW, rows["passed"].clone(), &[60, 60], true, true)
    };
    assert_eq!(run(), (Value::Null, vec!["unknown_label".into()]));
    assert_eq!(run(), (Value::Null, vec![]));
}
