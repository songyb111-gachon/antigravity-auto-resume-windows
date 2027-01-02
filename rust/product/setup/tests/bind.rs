//! Exercise exactly the watcher operation that introduces the marked layout.
use car_store::{Store, session::Links};
use std::{path::Path, sync::Arc};

struct Scratch;
impl Links for Scratch {
    fn is_symlink(&self, path: &Path) -> bool {
        path.is_symlink()
    }
}

fn main() {
    let config = std::env::current_dir()
        .unwrap()
        .join("installed product/config");
    let root = Path::new(env!("CARGO_TARGET_DIR")).join("scratch");
    assert!(
        config
            .canonicalize()
            .unwrap()
            .starts_with(root.canonicalize().unwrap())
    );
    let store = Store::open(&config, Arc::new(Scratch)).unwrap();
    store.bind_home(&"a".repeat(64), &"b".repeat(64)).unwrap();
}
