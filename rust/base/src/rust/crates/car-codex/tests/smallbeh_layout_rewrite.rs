//! Seat smallbeh (beta.2's acceptance V14 and finding 7): `config\codex-layout.json` named app 26.1120 while 26.1201 ran.
//! The file is v0.6.26's (`codex/layout.py` `Watch`): written at a look of the app's processes that differs from what it
//! keeps, and the watcher looks only where a record is checked. This holds the port to the same: a watcher started
//! after the app's update writes nothing before it looks, and its first look rewrites the file with the new version.
//! A scratch home of this process's own; nothing else of the machine is read.

use std::path::PathBuf;
use std::sync::Arc;

use car_codex::layout::{Watch, read};
use car_machine::json::{Value, from_str};

fn scratch() -> PathBuf {
    let base =
        std::env::temp_dir().join(format!("car-codex-smallbeh-layout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("config")).unwrap();
    base
}

fn look_of(app_version: &str) -> Arc<Value> {
    Arc::new(
        from_str(&format!(
            r#"{{"mains": 1, "helpers": 0, "renamed_main": false, "app_version": "{app_version}",
                "engines_under_main": 1, "engines_under_helper": 0, "engines_elsewhere": 0,
                "engine_in_package": true, "paired": true, "server_holds": true, "shape": "single_child"}}"#
        ))
        .unwrap(),
    )
}

fn watch(file: &str) -> Watch {
    Watch::new(
        file,
        &Value::from("0.6.27"),
        Box::new(|_: &str| {}),
        Box::new(|| 0.0),
        std::process::id(),
    )
}

fn app_version(file: &str) -> Value {
    let kept = read(file).expect("the file is kept");
    match &kept {
        Value::Object(map) => map.get("app_version").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

#[test]
fn the_first_look_after_the_apps_update_rewrites_the_kept_version() {
    let base = scratch();
    let file = base.join("config").join("codex-layout.json");
    let file = file.to_string_lossy().into_owned();
    let stamp = Value::from("1");
    let engine = Value::from("codex-cli 0.171.0");
    // The watcher before the update looked at 26.1120 and kept it.
    watch(&file)
        .look(Some(&look_of("26.1120.6357.0")), &stamp, &engine)
        .unwrap();
    assert_eq!(app_version(&file), Value::from("26.1120.6357.0"));
    let written = std::fs::read(&file).unwrap();
    // A watcher started after the app's update: no look yet (nothing waits), nothing written.
    let mut after = watch(&file);
    assert!(after.look(None, &stamp, &engine).unwrap().is_none());
    assert_eq!(std::fs::read(&file).unwrap(), written, "no look, no write");
    // Its first look rewrites the file with the version that runs now.
    let kept = after
        .look(Some(&look_of("26.1201.5006.0")), &stamp, &engine)
        .unwrap()
        .expect("a look keeps something");
    assert!(
        matches!(&kept, Value::Object(map) if map.get("app_version") == Some(&Value::from("26.1201.5006.0")))
    );
    assert_eq!(app_version(&file), Value::from("26.1201.5006.0"));
    let _ = std::fs::remove_dir_all(&base);
}
