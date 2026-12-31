//! The stores the published Antigravity Auto Resume left (0.1.0 to 0.1.4, made-up records in every state), opened by the base.
use car_machine::json::Value;
use car_store::value::{get, integer, rows, text};
use car_store::{Options, Store};
use std::sync::Arc;

const PUBLISHED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/published");
/// When the samples were made, and a little later.
const LATER: f64 = 1_767_000_400.0;

fn all(db: &rusqlite::Connection) -> Vec<car_store::Row> {
    rows(
        db,
        "SELECT * FROM interruptions ORDER BY interruption_id",
        &[],
    )
    .expect("rows")
}

#[test]
fn a_published_store_opens_and_none_of_its_records_changes() {
    let scratch = crate::world::Scene::new("published");
    for tag in ["v0.1.0", "v0.1.1", "v0.1.2", "v0.1.3", "v0.1.4"] {
        let dump = std::fs::read_to_string(format!("{PUBLISHED}/{tag}/home-config/state.sql"))
            .expect("a dump");
        let folder = scratch.root.join(tag);
        std::fs::create_dir_all(&folder).expect("a folder");
        let file = folder.join("state.sqlite");
        let db = rusqlite::Connection::open(&file).expect("a file");
        db.execute_batch(&dump).expect("the dump");
        for line in dump
            .lines()
            .filter_map(|line| line.strip_prefix("-- PRAGMA "))
        {
            db.execute_batch(&format!("PRAGMA {line}"))
                .expect("a pragma");
        }
        let before = all(&db);
        drop(db);
        let options = Options {
            migrate: true,
            check: true,
            clock: Box::new(|| LATER),
            links: Arc::new(crate::evening::NoLinks),
        };
        let store = Store::open_with(&folder, options).map_err(|error| error.message().to_string());
        let store = store.expect(tag);
        assert_eq!(store.schema_version().expect("a number"), 6, "{tag}");
        for row in &before {
            let id = text(get(row, "interruption_id")).expect("an id");
            let read = store.get(id).expect("readable").expect("there");
            for (name, was) in row {
                let is = &read[name.as_str().expect("a name")];
                let same = is == was
                    || matches!((is, was), (Value::Bool(is), Value::Int(was)) if i64::from(*is) == was.as_i64().unwrap_or(9));
                assert!(same, "{tag} {id} {name:?}: {was:?} -> {is:?}");
            }
        }
        drop(store);
        let db = rusqlite::Connection::open(&file).expect("a file");
        assert_eq!(all(&db), before, "{tag}");
        assert_eq!(
            integer(&db, "PRAGMA application_id", &[]).expect("a mark"),
            0x4341_0605
        );
        println!("{tag}: {} records", before.len());
    }
}
