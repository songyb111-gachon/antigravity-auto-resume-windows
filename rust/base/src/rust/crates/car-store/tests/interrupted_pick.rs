//! Loss of power between downgrade-state and replacement of the installed app.
use car_store::{Options, Store};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Plain;
impl car_store::session::Links for Plain {
    fn is_symlink(&self, path: &Path) -> bool {
        path.is_symlink()
    }
}

struct Pick(PathBuf);
impl Drop for Pick {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Pick {
    fn converted(name: &str) -> Self {
        let home =
            std::env::temp_dir().join(format!("car-v0629-lset2-{name}-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let pick = Self(home);
        let app = pick.0.join("app/.codex-plugin");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("plugin.json"), r#"{"version":"9.0.0"}"#).unwrap();
        let state = pick.0.join("config");
        let store = Store::open(&state, Arc::new(Plain)).unwrap();
        store.set_observe_only(true).unwrap();
        drop(store);
        let bytes = fs::read(state.join("state.sqlite")).unwrap();
        let change = u32::from_be_bytes(bytes[24..28].try_into().unwrap()) + 1;
        let record =
            format!(r#"{{"installed":"9.0.0","stopped":true,"before":[],"change":{change}}}"#);
        fs::write(pick.0.join(".codex-auto-resume-pick.json"), record).unwrap();
        car_store::downgrade::downgrade_state(&state, 3, &Plain).unwrap();
        pick
    }

    fn start(&self) -> car_store::Result<Store> {
        let mut options = Options::new(Arc::new(Plain));
        options.migrate = true;
        Store::open_with(&self.0.join("config"), options)
    }
}

#[test]
fn sign_in_recovers_the_copy_before_any_automatic_migration() {
    if car_store::SCHEMA_VERSION > 5 {
        return;
    }
    let pick = Pick::converted("sign-in");
    let store = pick.start().unwrap();
    assert_eq!(store.migrated_from, None);
    assert!(store.settings_facts().unwrap().observe_only);
    drop(store);
    assert_eq!(pick.start().unwrap().migrated_from, None);
}

#[test]
fn a_write_after_conversion_blocks_both_restore_and_automatic_upgrade() {
    if car_store::SCHEMA_VERSION > 5 {
        return;
    }
    let pick = Pick::converted("newer-write");
    let state = pick.0.join("config/state.sqlite");
    rusqlite::Connection::open(&state)
        .unwrap()
        .execute_batch("PRAGMA application_id=1")
        .unwrap();
    let before = fs::read(&state).unwrap();
    assert!(pick.start().is_err());
    assert_eq!(fs::read(&state).unwrap(), before);
}

#[test]
fn a_second_power_cut_during_the_copy_can_be_recovered() {
    if car_store::SCHEMA_VERSION > 5 {
        return;
    }
    let pick = Pick::converted("twice");
    let partial = pick.0.join("config/state.sqlite.restoring");
    fs::write(&partial, b"cut short").unwrap();
    let store = pick.start().unwrap();
    assert_eq!(store.migrated_from, None);
    assert!(store.settings_facts().unwrap().observe_only);
    assert!(!partial.exists());
}

#[test]
fn a_different_installation_must_not_be_rolled_back() {
    if car_store::SCHEMA_VERSION > 5 {
        return;
    }
    let pick = Pick::converted("different");
    let state = pick.0.join("config/state.sqlite");
    let before = fs::read(&state).unwrap();
    fs::write(
        pick.0.join("app/.codex-plugin/plugin.json"),
        r#"{"version":"8.0.0"}"#,
    )
    .unwrap();
    assert!(pick.start().is_err());
    assert_eq!(fs::read(&state).unwrap(), before);
}
