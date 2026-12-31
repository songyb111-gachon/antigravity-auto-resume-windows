//! The request files of `usage-checks/` are taken and read as Python's `Path.unlink` and `float` do (bug hunt CORE-2, CORE-7).

use std::path::Path;
use std::sync::Arc;

use car_store::Store;
use car_store::schedule::{EARLY_CHECK, USAGE_BY_RESCAN, USAGE_CHECKS};

struct Plain;
impl car_store::session::Links for Plain {
    fn is_symlink(&self, path: &Path) -> bool {
        path.is_symlink()
    }
}

fn store(name: &str) -> (std::path::PathBuf, Store) {
    let dir = std::env::temp_dir().join(format!("car-requests-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir(&dir).unwrap();
    let store = Store::open(&dir, Arc::new(Plain)).unwrap();
    (dir, store)
}

#[test]
fn a_read_only_request_is_not_taken_and_stays() {
    let (dir, store) = store("readonly");
    let id = "a".repeat(64);
    assert!(store.ask_usage_check(&id, 1000.0, USAGE_BY_RESCAN).unwrap());
    assert!(store.ask_early_check(1000.0).unwrap());
    let files = [&*id, EARLY_CHECK].map(|name| dir.join(USAGE_CHECKS).join(name));
    let set = |on: bool| {
        for file in &files {
            let mut mode = file.metadata().unwrap().permissions();
            mode.set_readonly(on);
            std::fs::set_permissions(file, mode).unwrap();
        }
    };
    set(true);
    let taken = store.usage_check_taken(&id);
    store.early_check_taken();
    let stayed = files.each_ref().map(|file| file.exists());
    if stayed == [true, true] {
        set(false);
    }
    assert_eq!((taken, stayed), (None, [true, true]));
    assert_eq!(
        store.usage_check_taken(&id).as_deref(),
        Some(USAGE_BY_RESCAN)
    );
    store.early_check_taken();
    assert_eq!(files.each_ref().map(|file| file.exists()), [false, false]);
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_damaged_time_opens_no_early_check() {
    let (dir, store) = store("time");
    assert!(store.ask_early_check(1000.0).unwrap());
    assert!(store.early_check_asked(1001.0));
    std::fs::write(dir.join(USAGE_CHECKS).join(EARLY_CHECK), "1000\x1e").unwrap();
    assert!(!store.early_check_asked(1001.0));
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}
