//! The remote reach sees the default Codex home's recoveries alone (docs/GUIDE.md, "The advanced edition acts on the
//! default home only"). Its list names no home, so one of an extra home stood there as "task 1" and could be cancelled by a
//! person who took it for their own. Only the scratch state is real; nothing is sent.
use car_adv::product::courier::CoreLayer;
use car_adv_courier::courier::remote::{self, Layer};
use car_config::Paths;
use car_machine::json::{Map, Str, Value};
use car_store::records::Register;
use car_store::session::Store;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug)]
struct Links;
impl car_config::Links for Links {
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
}
impl car_store::session::Links for Links {
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
    fn is_name_surrogate(&self, path: &Path) -> bool {
        car_platform::links::is_name_surrogate(path)
    }
    fn file_identity(&self, path: &Path) -> Option<(u32, u64)> {
        car_platform::files::file_identity(path)
    }
}

struct Folder(std::path::PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn found(key: char, at: f64) -> Map {
    let id = key.to_string().repeat(64);
    let turn = format!("0a1b2c3d-000{key}-7000-8000-00000000000{key}");
    Map::from(
        [
            ("thread_id", Value::from(turn.replace("0a1b", "1a1b"))),
            ("turn_id", Value::from(turn)),
            ("completed_at", Value::Float(at)),
            ("started_at", Value::Float(at - 5.0)),
            ("ordinal", Value::from(2)),
            ("interruption_id", Value::from(id)),
            ("reset_at", Value::Float(at + 40.0)),
            ("limit_type", Value::from("codex.primary")),
            ("uncertain", Value::Bool(false)),
            ("category", Value::from("usage_limit")),
        ]
        .map(|(name, value)| (Str::new(name), value)),
    )
}

#[test]
fn a_remote_list_and_its_count_offer_no_recovery_of_an_extra_home() {
    let folder =
        Folder(std::env::temp_dir().join(format!("car-remote-home-{}", std::process::id())));
    std::fs::create_dir_all(&folder.0).unwrap();
    let root = folder.0.to_str().unwrap();
    let os = car_config::Os::here(false, Arc::new(Links));
    let paths = Paths::new(Some(root), root, &|_| None, os).unwrap();
    let layer = CoreLayer::new(paths.clone(), &folder.0);
    layer.set_enabled(true).unwrap();
    let extra = Register {
        home_key: Value::from("c".repeat(64)),
        ..Register::default()
    };
    {
        let store = Store::open(Path::new(&paths.state_dir), Arc::new(Links)).unwrap();
        // The extra home's is the older, so a list of both has it first.
        assert!(store.register(&found('a', 100.0), 110.0, &extra).unwrap());
        assert!(
            store
                .register(&found('b', 200.0), 210.0, &Register::default())
                .unwrap()
        );
        assert_eq!(store.pending().unwrap().len(), 2);
    }
    let rows = layer.pending_rows().unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    let Value::Object(status) = &layer.status_document(300.0).unwrap() else {
        panic!("an object")
    };
    assert_eq!(status.get("pending"), Some(&Value::from(1)), "{status:?}");

    let listed = Value::from(remote::snapshot(&rows));
    assert!(remote::cancel(&layer, &Value::from("task 2"), &listed).is_err());
    remote::cancel(&layer, &Value::from("task 1"), &listed).unwrap();
    let store = Store::open(Path::new(&paths.state_dir), Arc::new(Links)).unwrap();
    let left = store.pending().unwrap();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].get("home_key"), Some(&Value::from("c".repeat(64))));
}
