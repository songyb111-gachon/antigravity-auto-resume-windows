//! Before placement and between two renames, with each version writing first.
use super::*;
use car_store::downgrade::{Outgoing, outgoing};

impl car_store::session::Links for Fixed {
    fn is_symlink(&self, path: &std::path::Path) -> bool {
        path.is_symlink()
    }
}

fn interrupted(legacy: bool, first: bool) {
    struct Other;
    impl Tokens for Other {
        fn hex(&self, n: usize) -> String {
            "c".repeat(n * 2)
        }
    }
    let home = scratch(&format!("picture-cut-{legacy}-{first}"));
    let s = &home.0;
    generation(s);
    let a = images::stage(s.folder(), &Fixed, PHOTO, "gif").unwrap();
    let b = images::stage(s.folder(), &Other, PHOTO, "gif").unwrap();
    let when = When {
        held: Value::Bool(true),
        at: Value::Float(NOW + 3600.),
        pictures: Value::Array(vec![string(&a), string(&b)]),
        ..When::default()
    };
    let id = int(s
        .add_prompt(
            &string(THREAD),
            &string("with both pictures"),
            &string("at_time"),
            &when,
        )
        .unwrap());
    if legacy {
        // The old writer committed the held row without either option.
        s.writing(|db| {
            super::super::sql::exec(
                db,
                "DELETE FROM options WHERE capability='prompt_queue'",
                &[],
            )
        })
        .unwrap();
    }
    if first {
        std::fs::rename(
            s.folder().join(format!("{}new-{a}.gif", images::PREFIX)),
            s.folder().join(format!("{}1-1-2-{a}.gif", images::PREFIX)),
        )
        .unwrap();
    }
    s.close();
    let state = || outgoing(s.folder().parent().unwrap(), &Fixed, true).unwrap();
    // beta.4 had no reason check. Only the placement option protected a held row.
    let db = rusqlite::Connection::open(s.folder().join(car_config::names::ADVANCED_DB)).unwrap();
    let releasable = super::super::sql::exists(
        &db,
        "SELECT 1 FROM prompts WHERE prompt_id=? AND state='held' AND NOT EXISTS
        (SELECT 1 FROM options WHERE capability='prompt_queue' AND choice='placing:'||prompt_id)",
        std::slice::from_ref(&id),
    )
    .unwrap();
    drop(db);
    assert_eq!(releasable, legacy);
    if legacy {
        assert_eq!(state(), Outgoing::Blocked);
        assert!(!s.go_on_prompt(&id, &Value::Null).unwrap());
        assert!(!s.placed_prompt(&id).unwrap());
    } else {
        assert_eq!(state(), Outgoing::Blocked);
    }
    assert_eq!(
        get(&s.prompt(&id).unwrap().unwrap(), "state"),
        &string("held")
    );
    s.edit_prompt(
        &id,
        &generation(s),
        &string("with both pictures"),
        &string("at_time"),
        &when,
    )
    .unwrap();
    images::place(s.folder(), "1", &[a, b]).unwrap();
    assert!(s.placed_prompt(&id).unwrap());
    assert_eq!(state(), Outgoing::Idle);
}

#[test]
fn a_legacy_save_before_placement_is_not_a_releasable_hold() {
    interrupted(true, false)
}
#[test]
fn a_legacy_save_after_one_rename_is_not_a_releasable_hold() {
    interrupted(true, true)
}
#[test]
fn a_cut_before_placement_refuses_the_old_reader() {
    interrupted(false, false)
}
#[test]
fn a_cut_after_one_rename_refuses_the_old_reader() {
    interrupted(false, true)
}

#[test]
fn an_unused_older_ledger_has_records_but_no_prompts() {
    use super::super::schema::{STATEMENTS_V2, STATEMENTS_V3};
    for (version, statements) in [(2, STATEMENTS_V2), (3, STATEMENTS_V3)] {
        let home = scratch(&format!("old-ledger-{version}"));
        let folder = home.0.folder();
        std::fs::create_dir_all(folder).unwrap();
        let db = rusqlite::Connection::open(folder.join("advanced.sqlite")).unwrap();
        for sql in statements {
            db.execute_batch(sql).unwrap();
        }
        let check = || outgoing(folder.parent().unwrap(), &Fixed, true);
        assert_eq!(check().unwrap(), Outgoing::Idle);
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            version
        );
        db.execute_batch("DROP TABLE records").unwrap();
        assert!(check().is_err());
    }
}
