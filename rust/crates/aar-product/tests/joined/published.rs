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

#[test]
#[ignore = "run by crates/aar-bin/tests/upgrade.py"]
fn upgrade_reader() {
    let root = std::path::PathBuf::from(std::env::var_os("AAR_UPGRADE_TEST").unwrap());
    let scratch = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch");
    assert!(
        root.canonicalize()
            .unwrap()
            .starts_with(scratch.canonicalize().unwrap())
    );
    let config = root.join("installed product/config");
    registration(&root);
    let path = config.join("settings.json");
    let settings = car_policy::settings::read(&crate::evening::Paths, &path).unwrap();
    let source = std::fs::read_to_string(&path).unwrap();
    let original = car_machine::json::from_str(&source)
        .unwrap()
        .into_object()
        .unwrap();
    assert_eq!(
        original["config_version"],
        Value::from(car_policy::settings::CONFIG_VERSION)
    );
    // These historical fields stay on disk for Python. Rust has no such controls.
    let hidden = [
        "codex_exe",
        "recover_network_transient",
        "custom_message_network_transient",
        "recover_stream_interrupted",
        "custom_message_stream_interrupted",
    ];
    for key in original.keys() {
        let name = key.as_str().unwrap();
        if !hidden.contains(&name) && !matches!(name, "start_with_codex" | "config_version") {
            assert!(settings.contains_key(name), "{name}");
        }
    }
    assert!(settings.contains_key("start_with_app"));
    for (key, value) in &settings {
        let name = key.as_str().unwrap();
        let old = if name == "start_with_app" {
            "start_with_codex"
        } else {
            name
        };
        assert_eq!(&original[old], value, "{name}");
    }
    let db = rusqlite::Connection::open(config.join("state.sqlite")).unwrap();
    let before = all(&db);
    assert!(!before.is_empty());
    drop(db);
    let options = Options {
        migrate: true,
        check: true,
        clock: Box::new(|| LATER),
        links: Arc::new(crate::evening::NoLinks),
    };
    let store = Store::open_with(&config, options)
        .map_err(|e| e.message().to_string())
        .unwrap();
    for row in &before {
        let id = text(get(row, "interruption_id")).unwrap();
        let read = store.get(id).unwrap().unwrap();
        assert_eq!(&read["state"], get(row, "state"));
    }
    assert_eq!(store.schema_version().unwrap(), 6);
}

// Compare command lines as data in both directions. No registry or shortcut API.
fn registration(root: &std::path::Path) {
    use car_platform::{addremove, registry::Value::Str, startup};
    use std::fs;

    let home = root.join("installed product");
    let path = home.to_str().unwrap();
    let edition = root.file_name().unwrap().to_str().unwrap();
    let read = |name| fs::read_to_string(root.join(name)).unwrap();
    assert_eq!(read("run-name"), startup::VALUE_NAME);
    assert_eq!(read("apps-key"), addremove::key_path(edition));
    assert!(startup::run_belongs_to(&read("python-run"), path));
    let entry = [
        ("InstallLocation".into(), Str(path.to_owned())),
        ("UninstallString".into(), Str(read("python-remove"))),
    ];
    assert!(addremove::owned(Some(&entry), &home));
    fs::write(root.join("native-run"), startup::host_command(path)).unwrap();
    let command = addremove::uninstall_command(&home, false);
    fs::write(root.join("native-remove"), command).unwrap();
}
