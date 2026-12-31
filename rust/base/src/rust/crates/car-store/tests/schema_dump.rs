//! Opening, migrating, downgrading and refusing states do not change their SQLite schema contract.

use std::path::Path;
use std::sync::Arc;

use car_store::downgrade::downgrade_state_at;
use car_store::schema::{MARK, create_schema};
use car_store::session::Links;
use car_store::{Options, Store};
use rusqlite::Connection;

struct NoLinks;
impl Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

fn options(migrate: bool) -> Options {
    Options {
        migrate,
        check: true,
        clock: Box::new(|| 1_700_000_100.0),
        links: Arc::new(NoLinks),
    }
}

fn dump(connection: &Connection) -> Vec<(String, String, String, Option<String>)> {
    connection
        .prepare("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY type, name")
        .unwrap()
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn schema_dumps_survive_open_and_migration() {
    let root = std::env::temp_dir().join(format!("car-v0629-r3-schema-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let fresh = Connection::open_in_memory().unwrap();
    create_schema(&fresh).unwrap();
    let current = car_store::SCHEMA_VERSION;
    let future = current + 1;
    let older: &[i64] = if current == 5 { &[2, 3, 4] } else { &[] };
    assert_eq!(car_store::downgrade::TARGETS, older);
    for version in older.iter().copied().chain([current, future]) {
        let home = root.join(version.to_string());
        drop(Store::open_with(&home, options(false)).unwrap());
        let raw = || Connection::open(home.join("state.sqlite")).unwrap();
        assert_eq!(dump(&raw()), dump(&fresh));
        if version < current {
            downgrade_state_at(&home, version, 1_700_000_100.0, &NoLinks).unwrap();
            let before = dump(&raw());
            assert!(Store::open_with(&home, options(false)).is_err());
            assert_eq!(dump(&raw()), before);
            // An independent copy runs only the migration DDL and journal, without Store's transaction.
            let copy = root.join(format!("{version}-expected.sqlite"));
            std::fs::copy(home.join("state.sqlite"), &copy).unwrap();
            let expected = Connection::open(copy).unwrap();
            car_store::migrations::migrate(&expected, version, &|| 1_700_000_100.0).unwrap();
            let expected = dump(&expected);
            drop(Store::open_with(&home, options(true)).unwrap());
            assert_eq!(dump(&raw()), expected);
        } else if version == future {
            raw().execute_batch(&format!("ALTER TABLE interruptions ADD COLUMN future TEXT; PRAGMA user_version={future}; PRAGMA application_id={}", MARK | (future << 8) | 5)).unwrap();
        }
        let before = dump(&raw());
        drop(Store::open_with(&home, options(false)).unwrap());
        assert_eq!(dump(&raw()), before);
    }
    std::fs::remove_dir_all(root).unwrap();
}
