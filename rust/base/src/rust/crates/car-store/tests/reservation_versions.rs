//! v0.6.26 through v0.6.28 share the same record layout. Exercise both
//! directions against the schema-5 fixture and its original read projection.
#[path = "reservation/common.rs"]
mod common;
use car_machine::json::{Value, from_str};
use car_store::{
    Options, Store,
    claims::Claim,
    downgrade::downgrade_state_at,
    records::Register,
    schema::{self, table_info},
    value::{integer, rows, text},
};
use common::*;
use rusqlite::Connection;
use std::sync::Arc;

fn map(value: &Value) -> &car_store::Row {
    let Value::Object(row) = value else {
        panic!("object")
    };
    row
}

fn pinned_layout(db: &Connection) {
    let shape = from_str(include_str!("../../../../../tests/fixtures/schema.json")).unwrap();
    let tables = map(&map(&map(&shape)["fresh"])["tables"]);
    assert_eq!(
        schema::tables(db).unwrap(),
        schema::table_set(schema::TABLES_V5)
    );
    for (name, desc) in tables {
        let name = name.as_str().unwrap();
        let Value::Array(columns) = &map(desc)["columns"] else {
            panic!("columns")
        };
        let actual = table_info(db, name).unwrap();
        assert_eq!(columns.len(), actual.len());
        for (column, (field, pk)) in columns.iter().zip(actual) {
            assert_eq!(text(&map(column)["name"]), Some(field.as_str()));
            assert_eq!(map(column)["primary_key"], Value::from(pk));
        }
    }
}

fn indexed(home: &Home) -> Store {
    Store::open_indexed(&home.0, Options::new(Arc::new(StdLinks))).unwrap()
}

fn open(home: &Home) -> Store {
    let mut options = Options::new(Arc::new(StdLinks));
    options.migrate = true;
    Store::open_indexed(&home.0, options).unwrap()
}

/// The releases that are upgraded and the shape they pin are Codex's.
#[test]
fn three_releases_one_shape() {
    if car_store::SCHEMA_VERSION != 5 {
        return;
    }
    for (tag, target) in [("v0.6.26", 2), ("v0.6.27", 3), ("v0.6.28", 4)] {
        let home = Home::new(tag);
        let s = indexed(&home);
        s.set_enabled(true, NOW).unwrap();
        assert!(
            s.register(&record(0, "server_5xx"), NOW, &Register::default())
                .unwrap()
        );
        assert!(
            s.register(&record(1, "usage_limit"), NOW, &Register::default())
                .unwrap()
        );
        drop(s);
        let db = home.raw();
        db.execute_batch("DROP TABLE sqlite5_one_open_reservation; PRAGMA user_version=5; PRAGMA application_id=0x43410505").unwrap();
        pinned_layout(&db);
        let before = rows(&db, "SELECT * FROM interruptions", &[]).unwrap();
        let s = indexed(&home);
        assert_eq!(s.migrated_from, None);
        assert_eq!(s.schema_version().unwrap(), 5);
        assert_eq!(
            integer(&db, "SELECT count(*) FROM pragma_index_list('sqlite5_one_open_reservation') WHERE [unique]=1 AND origin='pk'", &[]).unwrap(),
            1
        );
        assert_eq!(schema::readable_from(&db, 5).unwrap(), 5);
        assert!(schema::table_set(schema::TABLES_V5).is_subset(&schema::tables(&db).unwrap()));
        schema::validate_schema(&db, true).unwrap();
        assert_eq!(
            rows(&db, &car_store::columns::record_select(), &[]).unwrap(),
            before
        );
        drop(s);
        // Old code updates only its own ledger. The next startup must see it.
        db.execute(
            "UPDATE interruptions SET state='submitting',submitted_at=100 WHERE interruption_id=?",
            [key(0)],
        )
        .unwrap();
        let s = indexed(&home);
        assert!(!s.reserve(&key(1), NOW, &Claim::default()).unwrap());
        drop(s);
        db.execute("UPDATE interruptions SET state='waiting_retry',submitted_at=NULL WHERE interruption_id=?",[key(0)]).unwrap();
        let s = indexed(&home);
        assert!(s.reserve(&key(1), NOW, &Claim::default()).unwrap());
        assert!(
            s.release_claim(&key(1), "waiting_retry", "test", NOW, None, "engine")
                .unwrap()
        );
        drop(s);
        downgrade_state_at(&home.0, target, NOW, &StdLinks).unwrap();
        assert_eq!(integer(&db, "PRAGMA user_version", &[]).unwrap(), target);
        assert_eq!(open(&home).migrated_from, Some(target));
    }
}

#[test]
fn a_forged_index_or_an_alien_table_is_not_a_migration() {
    for sql in [
        "DROP TABLE sqlite5_one_open_reservation; CREATE TABLE sqlite5_one_open_reservation(thread_id TEXT, ledger TEXT, owner TEXT, generation INTEGER); CREATE INDEX one_open_conversation ON sqlite5_one_open_reservation(thread_id)",
        "DROP TABLE sqlite5_one_open_reservation; CREATE TABLE other(x); PRAGMA user_version=5",
    ] {
        let home = Home::new("forged");
        drop(indexed(&home));
        let db = home.raw();
        db.execute_batch(sql).unwrap();
        let mut options = Options::new(Arc::new(StdLinks));
        options.migrate = true;
        assert!(Store::open_indexed(&home.0, options).is_err());
    }
}

#[test]
fn inaccessible_ledger_cannot_mean_no_owner() {
    let home = Home::new("unavailable");
    let s = indexed(&home);
    s.set_enabled(true, NOW).unwrap();
    assert!(
        s.register(&record(0, "server_5xx"), NOW, &Register::default())
            .unwrap()
    );
    let advanced = home.0.join("advanced");
    std::fs::create_dir(&advanced).unwrap();
    let path = advanced.join("advanced.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE records(thread_id TEXT,record_id TEXT,state TEXT,claims INTEGER); BEGIN EXCLUSIVE").unwrap();
    assert!(s.reserve(&key(0), NOW, &Claim::default()).is_err());
    db.execute_batch("ROLLBACK").unwrap();
    assert!(s.reserve(&key(0), NOW, &Claim::default()).unwrap());
    drop((s, db));
    struct Junction;
    impl car_store::session::Links for Junction {
        fn is_symlink(&self, _: &std::path::Path) -> bool {
            false
        }
        fn is_name_surrogate(&self, name: &std::path::Path) -> bool {
            name.ends_with("advanced")
        }
    }
    assert!(Store::open_indexed(&home.0, Options::new(Arc::new(Junction))).is_err());
    assert!(indexed(&home).submission_guard(&key(0), |ok| ok).unwrap());
}

#[test]
fn folder_owners_keep_their_version_and_downgrade_to_the_products() {
    const PLAIN: i64 = car_store::SCHEMA_VERSION;
    let home = Home::new("folders");
    let s = indexed(&home);
    s.prepare_folders().unwrap();
    assert_eq!(s.schema_version().unwrap(), PLAIN + 1);
    drop(s);
    let s = indexed(&home);
    assert_eq!(s.schema_version().unwrap(), PLAIN + 1);
    assert_eq!(s.readable_from().unwrap(), PLAIN);
    drop(s);
    car_store::downgrade::downgrade_after(&home.0, PLAIN, NOW, &StdLinks, true, || true).unwrap();
    let s = indexed(&home);
    assert_eq!(s.schema_version().unwrap(), PLAIN);
    if PLAIN == 5 {
        pinned_layout(&home.raw());
    }
}

#[test]
fn a_refunded_launch_frees_the_reservation() {
    let home = Home::new("refund");
    let s = indexed(&home);
    s.set_enabled(true, NOW).unwrap();
    s.register(&record(0, "server_5xx"), NOW, &Register::default())
        .unwrap();
    let before = s.get(&key(0)).unwrap().unwrap();
    assert!(s.reserve(&key(0), NOW, &Claim::default()).unwrap());
    assert!(
        s.refund_launch(
            &before,
            &Value::Float(NOW),
            "waiting_retry",
            "test",
            NOW,
            NOW
        )
        .unwrap()
    );
    assert!(s.reserve(&key(0), NOW, &Claim::default()).unwrap());
}

#[test]
fn the_build_selects_the_reservation_table() {
    let home = Home::new("product");
    drop(home.store());
    let owners = || {
        integer(
            &home.raw(),
            "SELECT count(*) FROM sqlite_master WHERE name='sqlite5_one_open_reservation'",
            &[],
        )
        .unwrap()
    };
    let expected =
        i64::from(car_store::codec::ProductCodec::THIS != car_store::codec::ProductCodec::Codex);
    assert_eq!(owners(), expected);
    if schema::SCHEMA_VERSION == 5 {
        downgrade_state_at(&home.0, 4, NOW, &StdLinks).unwrap();
        let mut options = Options::new(Arc::new(StdLinks));
        options.migrate = true;
        let migrated = Store::open_with(&home.0, options).unwrap();
        assert_eq!(migrated.migrated_from, Some(4));
        assert_eq!(owners(), expected);
    }
}
