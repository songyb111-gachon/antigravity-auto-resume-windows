#[path = "picture_versions.rs"]
mod picture_versions;

use super::AdvancedState;
use super::prompts::When;
use super::seam::Tokens;
use super::sql::{get, int, string};
use crate::images;
use car_machine::json::Value;
use std::{path::PathBuf, sync::Arc};

const THREAD: &str = "11111111-1111-4111-8111-111111111111";
const NOW: f64 = 1_800_000_000.0;
const PHOTO: &[u8] = b"GIF89a";
#[derive(Debug)]
struct Fixed;
impl Tokens for Fixed {
    fn hex(&self, count: usize) -> String {
        "a".repeat(2 * count)
    }
}
impl car_config::Links for Fixed {
    fn is_symlink(&self, _: &std::path::Path) -> bool {
        false
    }
}
struct Scratch(AdvancedState, PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        self.0.close();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}
fn scratch(name: &str) -> Scratch {
    let home = std::env::temp_dir().join(format!("car-hunt-{name}-{}", std::process::id()));
    std::fs::create_dir(&home).unwrap();
    let path = home.to_str().unwrap();
    let paths = car_config::Paths::new(
        Some(path),
        path,
        &|_| None,
        car_config::Os::here(false, Arc::new(Fixed)),
    )
    .unwrap();
    let state = AdvancedState::new(
        paths,
        Arc::new(crate::registry::shipped(false).unwrap()),
        Box::new(|| NOW),
        Arc::new(Fixed),
    );
    Scratch(state, home)
}

fn add(state: &AdvancedState, held: bool) -> Value {
    int(state
        .add_prompt(
            &string(THREAD),
            &string("original"),
            &string("after_turn"),
            &When {
                held: Value::Bool(held),
                ..When::default()
            },
        )
        .unwrap())
}

#[test]
fn an_interrupted_placement_cannot_be_released_by_go_on() {
    let home = scratch("interrupted");
    let s = &home.0;
    let id = add(s, true);
    s.close();
    assert!(!s.go_on_prompt(&id, &Value::Null).unwrap());
    assert_eq!(
        get(&s.prompt(&id).unwrap().unwrap(), "state"),
        &string("held")
    );
}

#[cfg(windows)]
#[test]
fn a_locked_picture_is_neither_removed_nor_replaced() {
    use std::os::windows::fs::OpenOptionsExt;
    let home = scratch("locked");
    let s = &home.0;
    add(s, true);
    let folder = s.folder();
    let image = images::stage(folder, &Fixed, PHOTO, "gif").unwrap();
    images::place(folder, "1", &[image]).unwrap();
    let old = &images::of(folder, "1")[0].1;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(old)
        .unwrap();
    assert!(images::place(folder, "1", &[]).is_err());
    drop(lock);
    images::place(folder, "1", &[]).unwrap();
    assert!(images::of(folder, "1").is_empty());
}

fn generation(s: &AdvancedState) -> Value {
    s.writing(|db| super::sql::scalar(db, "SELECT generation FROM meta", &[]))
        .unwrap()
}

fn series(s: &AdvancedState) -> Value {
    int(s
        .add_prompt(
            &string(THREAD),
            &string("repeat"),
            &string("recurring"),
            &times(3),
        )
        .unwrap())
}

fn times(n: i64) -> When {
    When {
        at: Value::Float(NOW),
        every: string("day"),
        occurrences: int(n),
        ..When::default()
    }
}

fn occur(s: &AdvancedState, id: &Value) -> bool {
    try_occur(s, id).unwrap()
}

fn try_occur(s: &AdvancedState, id: &Value) -> super::Result<bool> {
    super::scoped::Handle {
        state: s,
        capability: &string("prompt_queue"),
        on: Some(&|| true),
        armed: None,
    }
    .prompts_occur(
        id,
        &string(&"b".repeat(64)),
        &string(THREAD),
        &Value::Float(NOW),
    )
}

#[test]
fn no_occurrence_after_the_total_was_used() {
    let home = scratch("used");
    let s = &home.0;
    let id = series(s);
    s.change_prompt(&id, &[("sent_count".into(), int(3))])
        .unwrap();
    assert!(!occur(s, &id));
}

#[test]
fn editing_the_total_down_to_the_used_count_is_refused() {
    let home = scratch("equal");
    let s = &home.0;
    let id = series(s);
    s.change_prompt(&id, &[("sent_count".into(), int(1))])
        .unwrap();
    assert!(
        s.edit_prompt(
            &id,
            &generation(s),
            &string("edited"),
            &string("recurring"),
            &times(1)
        )
        .is_err()
    );
}

#[test]
fn a_postponed_prompt_cannot_take_yesterdays_record() {
    let home = scratch("postpone");
    let s = &home.0;
    let id = series(s);
    s.edit_prompt(
        &id,
        &generation(s),
        &string("later"),
        &string("recurring"),
        &When {
            at: Value::Float(NOW + 86400.),
            ..times(3)
        },
    )
    .unwrap();
    assert!(!occur(s, &id));
    assert_eq!(
        s.writing(|db| super::sql::number(db, "SELECT count(*) FROM records", &[]))
            .unwrap(),
        0
    );
}

fn moved(s: &AdvancedState, movement: &str) {
    s.prompt_moved(
        &string(&"b".repeat(64)),
        &string(movement),
        &Value::Null,
        &Value::Null,
        &Value::Null,
        &Value::Null,
    )
    .unwrap()
    .unwrap();
}

#[test]
fn cancellation_ends_the_series_even_if_this_turn_arrives() {
    for how in ["delivered", "withdraw_refused", "withdrawn"] {
        let home = scratch(how);
        let s = &home.0;
        let id = series(s);
        assert!(occur(s, &id));
        s.writing(|db| {
            super::sql::exec(
                db,
                "UPDATE records SET state='in_flight', claimed_at=?, claims=1",
                &[Value::Float(NOW)],
            )
        })
        .unwrap();
        moved(s, "sent");
        assert_eq!(s.cancel_prompt(&id, &Value::Null).unwrap(), "withdrawing");
        if how != "delivered" {
            moved(s, how);
        }
        if how != "withdrawn" {
            moved(s, "delivered");
        }
        assert!(
            s.prompts(&Value::Null, &Value::Bool(true))
                .unwrap()
                .is_empty(),
            "{how}"
        );
    }
}

#[test]
fn clearing_a_delivered_predecessor_preserves_success() {
    let home = scratch("clear");
    let s = &home.0;
    s.cancel_prompt(&add(s, false), &Value::Null).unwrap();
    let b = add(s, false);
    assert!(occur(s, &b));
    moved(s, "delivered");
    let c = int(s
        .add_prompt(
            &string(THREAD),
            &string("dependent"),
            &string("after_turn"),
            &When {
                depends: Value::Bool(true),
                ..When::default()
            },
        )
        .unwrap());
    s.clear_done(&Value::Array(vec![b]), &generation(s))
        .unwrap();
    assert_eq!(
        get(&s.prompt(&c).unwrap().unwrap(), "depends"),
        &Value::Bool(false)
    );
}

#[test]
fn losing_the_last_picture_is_not_a_text_only_message() {
    let home = scratch("missing");
    let s = &home.0;
    let image = Fixed.hex(16);
    let when = When {
        held: Value::Bool(true),
        pictures: Value::Array(vec![string(&image)]),
        ..When::default()
    };
    let id = int(s
        .add_prompt(
            &string(THREAD),
            &string("pictured"),
            &string("after_turn"),
            &when,
        )
        .unwrap());
    images::stage(s.folder(), &Fixed, PHOTO, "gif").unwrap();
    images::place(s.folder(), "1", &[image]).unwrap();
    assert!(s.placed_prompt(&id).unwrap());
    assert!(!s.pictures_missing("1"));
    std::fs::remove_file(&images::of(s.folder(), "1")[0].1).unwrap();
    s.close();
    assert!(s.pictures_missing("1"));
}

#[test]
fn a_sweep_does_not_delete_a_new_prompt() {
    let home = scratch("sweep");
    let s = &home.0;
    let old = vec![];
    let id = add(s, true);
    let image = images::stage(s.folder(), &Fixed, PHOTO, "gif").unwrap();
    images::place(s.folder(), "1", &[image]).unwrap();
    s.placed_prompt(&id).unwrap();
    s.sweep_images(&old);
    assert_eq!(images::count(s.folder(), "1"), 1);
    s.cancel_prompt(&id, &Value::Null).unwrap();
    s.sweep_images(&old);
    assert_eq!(images::count(s.folder(), "1"), 0);
}

#[test]
fn the_same_save_after_a_lost_reply_does_not_add_another_message() {
    let home = scratch("retry");
    let s = &home.0;
    let when = When {
        request: string(&"a".repeat(32)),
        ..When::default()
    };
    let save = || {
        s.add_prompt(
            &string(THREAD),
            &string("once"),
            &string("after_turn"),
            &when,
        )
    };
    let first = save().unwrap();
    s.close();
    assert_eq!(save().unwrap(), first);
    assert_eq!(s.prompts(&Value::Null, &Value::Null).unwrap().len(), 1);
}

#[test]
fn an_edit_from_an_older_window_is_refused() {
    let home = scratch("stale");
    let s = &home.0;
    let id = add(s, false);
    let stale = When {
        revision: Value::Object(s.prompt(&id).unwrap().unwrap()),
        ..When::default()
    };
    let edit = |words| {
        s.edit_prompt(
            &id,
            &generation(s),
            &string(words),
            &string("after_turn"),
            &stale,
        )
    };
    edit("new").unwrap();
    assert!(edit("old").is_err());
    assert_eq!(
        get(&s.prompt(&id).unwrap().unwrap(), "words"),
        &string("new")
    );
}

fn launch_checks(name: &str, chat: bool, wait: bool) {
    use crate::ledger::{Answer, ClaimLedger};
    let home = scratch(name);
    let s = &home.0;
    let key = string(&"b".repeat(64));
    let capability = if chat { "codex_chat" } else { "prompt_queue" };
    if chat {
        s.add_chat(&string(THREAD), &string("hello"), &key, &Value::Null)
            .unwrap();
    } else {
        let when = When {
            while_running: string(if wait { "wait" } else { "queue" }),
            ..times(3)
        };
        let id = int(s
            .add_prompt(
                &string(THREAD),
                &string("hello"),
                &string("recurring"),
                &when,
            )
            .unwrap());
        assert!(occur(s, &id));
        if !wait {
            let image = images::stage(s.folder(), &Fixed, PHOTO, "gif").unwrap();
            images::place(s.folder(), "1", &[image]).unwrap();
        }
    }
    s.writing(|db| {
        super::sql::exec(
            db,
            "INSERT INTO arming(capability,state,since,actor) VALUES (?,'armed',?,'dashboard')",
            &[string(capability), Value::Float(NOW)],
        )?;
        super::sql::exec(
            db,
            "UPDATE records SET state='in_flight',claims=1,claimed_at=?",
            &[Value::Float(NOW)],
        )
    })
    .unwrap();
    let core = rusqlite::Connection::open_in_memory().unwrap();
    let ledger = ClaimLedger { state: s };
    let ask = |opening, idle| {
        let mut fields = super::sql::Row::new();
        for (field, value) in [
            ("phase", string("launch")),
            ("record_id", key.clone()),
            ("thread_id", string(THREAD)),
            ("client_id", string("client")),
            ("opening", Value::Bool(opening)),
            ("turn_idle", Value::Bool(idle)),
        ] {
            fields.insert(field.into(), value);
        }
        ledger.record(&core, &Value::Object(fields), NOW).unwrap()
    };
    if wait {
        assert_eq!(ask(false, false), Answer::Hold);
    } else {
        assert_eq!(ask(true, true), Answer::Defer);
    }
    assert_eq!(ask(false, true), Answer::Defer);
    assert_eq!(ask(false, true), Answer::Hold);
    if chat {
        // Quiet hours can still refuse inside the guard after the ledger was asked.
        assert!(s.chat_released(&key).unwrap());
        let sent = s
            .writing(|db| super::sql::scalar(db, "SELECT sent_at FROM chat_messages", &[]))
            .unwrap();
        assert_eq!(sent, Value::Null);
    }
}

#[test]
fn opening_the_picture_channel_does_not_spend_its_launch() {
    launch_checks("picture", false, false)
}

#[test]
fn opening_chat_does_not_spend_its_launch() {
    launch_checks("chat", true, false)
}

#[test]
fn wait_is_checked_at_launch_too() {
    launch_checks("wait", false, true)
}

#[test]
fn cancellation_or_off_between_claim_and_launch_wins() {
    for how in ["cancel", "off"] {
        let home = scratch(how);
        let s = &home.0;
        let id = series(s);
        assert!(occur(s, &id));
        s.writing(|db| {
            super::sql::exec(
                db,
                "UPDATE records SET state='in_flight',claimed_at=?,claims=1",
                &[Value::Float(NOW)],
            )
        })
        .unwrap();
        if how == "cancel" {
            assert_eq!(s.cancel_prompt(&id, &Value::Null).unwrap(), "cancelled");
        } else {
            s.writing(|db| super::prompts::end_pending(db, &[string("prompt_queue")], NOW))
                .unwrap();
        }
        assert_eq!(
            get(&s.prompt(&id).unwrap().unwrap(), "state"),
            &string("cancelled")
        );
    }
}

#[test]
fn the_original_snapshot_is_required_even_when_the_due_time_is_unchanged() {
    let home = scratch("changed");
    let s = &home.0;
    let id = series(s);
    let old = s.prompt(&id).unwrap().unwrap();
    s.edit_prompt(
        &id,
        &generation(s),
        &string("revised"),
        &string("recurring"),
        &times(3),
    )
    .unwrap();
    let handle = super::scoped::Handle {
        state: s,
        capability: &string("prompt_queue"),
        on: Some(&|| true),
        armed: None,
    };
    assert!(
        !handle
            .occur_if_current(&old, &string(&"b".repeat(64)), &Value::Float(NOW), &int(0))
            .unwrap()
    );
    assert!(
        s.change_if_current(&id, &[("state".into(), string("done"))], Some(&old))
            .is_err()
    );
    assert_eq!(
        get(&s.prompt(&id).unwrap().unwrap(), "words"),
        &string("revised")
    );
}

#[cfg(windows)]
#[test]
fn an_edit_interrupted_at_the_first_rename_stays_held() {
    use std::os::windows::fs::OpenOptionsExt;
    struct Other;
    impl Tokens for Other {
        fn hex(&self, count: usize) -> String {
            "c".repeat(2 * count)
        }
    }
    let home = scratch("rename");
    let s = &home.0;
    let id = add(s, true);
    let folder = s.folder();
    let a = images::stage(folder, &Fixed, PHOTO, "gif").unwrap();
    images::place(folder, "1", std::slice::from_ref(&a)).unwrap();
    s.placed_prompt(&id).unwrap();
    let b = images::stage(folder, &Other, PHOTO, "gif").unwrap();
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(folder.join(format!("{}new-{b}.gif", images::PREFIX)))
        .unwrap();
    let when = When {
        held: Value::Bool(true),
        pictures: Value::Array(vec![string(&b)]),
        ..When::default()
    };
    s.edit_prompt(
        &id,
        &generation(s),
        &string("revised"),
        &string("after_turn"),
        &when,
    )
    .unwrap();
    assert!(images::place(folder, "1", &[b]).is_err());
    drop(lock);
    s.close();
    assert_eq!(images::of(folder, "1")[0].0, a);
    assert!(!s.placed_prompt(&id).unwrap());
    assert!(!s.go_on_prompt(&id, &Value::Null).unwrap());
    assert_eq!(
        get(&s.prompt(&id).unwrap().unwrap(), "state"),
        &string("held")
    );
}

/// An edit meant to mend a message whose save was cut off, and that fails too: it is held as it was, not let go without
/// its pictures.
#[test]
fn a_failed_recovery_edit_leaves_the_message_held() {
    let home = scratch("held-again");
    let s = &home.0;
    let when = |pictures: Vec<Value>| When {
        held: Value::Bool(true),
        pictures: Value::Array(pictures),
        ..When::default()
    };
    let after = string("after_turn");
    let id = int(s
        .add_prompt(
            &string(THREAD),
            &string("original"),
            &after,
            &when(vec![string(&"a".repeat(32))]),
        )
        .unwrap());
    let old = s.prompt(&id).unwrap().unwrap();
    let kept = s.pictures_kept(&id).unwrap();
    let edit = || {
        s.edit_prompt(
            &id,
            &generation(s),
            &string("new"),
            &after,
            &when(Vec::new()),
        )
        .unwrap()
    };
    edit();
    assert!(s.undo_edit(&old, &kept).unwrap());
    assert_eq!(s.prompt(&id).unwrap().unwrap(), old);
    assert_eq!(s.pictures_kept(&id).unwrap(), kept);
    assert!(!s.go_on_prompt(&id, &Value::Null).unwrap());
    assert!(!s.placed_prompt(&id).unwrap());
    // Edited once more, with none, it goes.
    edit();
    assert!(s.placed_prompt(&id).unwrap());
}

#[test]
fn an_older_editor_can_remove_or_replace_the_picture() {
    struct Other;
    impl Tokens for Other {
        fn hex(&self, count: usize) -> String {
            "b".repeat(2 * count)
        }
    }
    for replace in [false, true] {
        let home = scratch("legacy-edit");
        let s = &home.0;
        generation(s);
        let image = images::stage(s.folder(), &Fixed, PHOTO, "gif").unwrap();
        let when = When {
            held: Value::Bool(true),
            pictures: Value::Array(vec![string(&image)]),
            at: Value::Float(NOW),
            ..When::default()
        };
        let id = int(s
            .add_prompt(&string(THREAD), &string("old"), &string("at_time"), &when)
            .unwrap());
        images::place(s.folder(), "1", &[image]).unwrap();
        assert!(s.placed_prompt(&id).unwrap());
        // The old writer commits the edit and the copies without touching options.
        s.writing(|db| {
            super::sql::exec(db, "UPDATE prompts SET words='revised',state='held'", &[])
        })
        .unwrap();
        let next = if replace {
            vec![images::stage(s.folder(), &Other, PHOTO, "gif").unwrap()]
        } else {
            vec![]
        };
        images::place(s.folder(), "1", &next).unwrap();
        s.writing(|db| super::sql::exec(db, "UPDATE prompts SET state='waiting'", &[]))
            .unwrap();
        s.close();
        let before = s.pictures_kept(&id).unwrap();
        assert!(!s.pictures_missing("1"));
        assert_eq!(s.pictures_kept(&id).unwrap(), before, "a read never adopts");
        // Interrupt the transaction after the picture update but before the record.
        s.writing(|db| {
            super::sql::exec(
                db,
                "CREATE TEMP TRIGGER interrupted BEFORE INSERT ON records
                BEGIN SELECT RAISE(ABORT,'interrupted'); END",
                &[],
            )
        })
        .unwrap();
        assert!(try_occur(s, &id).is_err());
        s.close();
        assert_eq!(s.pictures_kept(&id).unwrap(), before);
        assert_eq!(s.prompt(&id).unwrap().unwrap()["record_id"], Value::Null);
        assert!(occur(s, &id));
        s.close();
        assert_ne!(s.pictures_kept(&id).unwrap(), before);
        assert!(!occur(s, &id));
        if replace {
            std::fs::remove_file(&images::of(s.folder(), "1")[0].1).unwrap();
            assert!(s.pictures_missing("1"));
        }
    }
}

#[path = "prompt_refund.rs"]
mod prompt_refund;
