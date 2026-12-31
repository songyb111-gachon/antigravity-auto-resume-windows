//! The store is laid out for the product the names table is of: schema 5, or 6 where the records name two pools.
#[path = "reservation/common.rs"]
mod common;

use car_machine::{domain::ids, json::Str};
use car_store::codec::ProductCodec;
use car_store::downgrade::{TARGETS, downgrade_after};
use car_store::records::Register;
use car_store::schema::{MARK, SCHEMA_VERSION};
use car_store::value::{get, integer, string, text};
use common::*;

const POOLS: [&str; 2] = ["conversation_pool", "blocked_pool"];

fn registered(name: &str) -> (Home, car_store::Row) {
    let home = Home::new(name);
    let options = Register {
        pools: ["gemini".into(), "claude_gpt".into()],
        ..Register::default()
    };
    let mut detection = record(0, "usage_limit");
    // The way back reckons the id again, so it has to be the record's own.
    let id = ids::interruption_id(
        &detection["thread_id"],
        &detection["turn_id"],
        &detection["completed_at"],
        &detection["ordinal"],
        &string(""),
    )
    .unwrap();
    detection.insert(Str::lit("interruption_id"), string(&id));
    let store = home.store();
    assert!(store.register(&detection, NOW, &options).unwrap());
    let row = store.get(&id).unwrap().unwrap();
    drop(store);
    (home, row)
}

#[test]
fn a_new_store_has_the_columns_and_the_number_of_its_product() {
    let (home, row) = registered("layout");
    let two = ProductCodec::THIS == ProductCodec::Antigravity;
    assert_eq!(SCHEMA_VERSION, if two { 6 } else { 5 });
    for (name, pool) in POOLS.iter().zip(["gemini", "claude_gpt"]) {
        assert_eq!(row.get(*name), two.then(|| string(pool)).as_ref(), "{name}");
    }
    let db = home.raw();
    let number = |sql| integer(&db, sql, &[]).unwrap();
    assert_eq!(number("PRAGMA user_version"), SCHEMA_VERSION);
    assert_eq!(
        number("PRAGMA application_id"),
        MARK | (SCHEMA_VERSION << 8) | 5
    );
    assert_eq!(
        number("SELECT count(*) FROM pragma_table_info('interruptions')"),
        ProductCodec::THIS.columns().len() as i64
    );
}

#[test]
fn folders_of_records_come_and_go_without_a_change_to_the_records() {
    let (home, before) = registered("folders");
    let store = home.store();
    store.prepare_folders().unwrap();
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION + 1);
    let id = text(get(&before, "interruption_id")).unwrap().to_owned();
    assert_eq!(store.get(&id).unwrap().unwrap(), before);
    drop(store);
    let back = |target| downgrade_after(&home.0, target, NOW, &StdLinks, true, || true);
    if TARGETS.is_empty() {
        assert!(back(SCHEMA_VERSION - 1).is_err());
    }
    back(SCHEMA_VERSION).unwrap();
    let store = home.store();
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    assert_eq!(store.get(&id).unwrap().unwrap(), before);
}
