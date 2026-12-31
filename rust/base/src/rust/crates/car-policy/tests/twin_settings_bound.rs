//! Rust twin of tests/test_settings_size.py BoundTests `test_a_save_past_the_bound_is_refused_and_writes_nothing`
//! (docs/rust/LEDGER-DIFFS-REVIEW.md C10), which the core proxy cannot carry: it patches `settings.MAX_SETTINGS_BYTES` down
//! to 4096. Exercise the same save with that bound, including an absent destination folder.

use car_machine::json::{Map, Value};
use car_policy::settings::{SettingsError, os::Os, save_within};
use std::path::Path;

struct Plain;
impl Os for Plain {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
    fn is_junction(&self, _: &Path) -> bool {
        false
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        Ok(text.to_vec())
    }
}

#[path = "../../car-brand/tests/data/spelled.rs"]
mod spelled;

use car_policy::settings::MAX_SETTINGS_BYTES;

#[test]
fn the_bound_is_four_mebibytes_and_the_windows_too() {
    assert_eq!(MAX_SETTINGS_BYTES, 4 * 1024 * 1024);
    let window = spelled::spelled(
        include_str!("../../car-window/src/app/preferences.rs"),
        include!("../../car-brand/src/product.in").entries(),
    );
    assert!(window.contains(r#"stored(root.join("config/settings.json"))"#));
    let line = window
        .split_once("m.len() <= ")
        .expect("the window's bound")
        .1
        .split_once(')')
        .unwrap()
        .0;
    let product: u64 = line
        .split('*')
        .map(|factor| factor.trim().parse::<u64>().unwrap())
        .product();
    assert_eq!(product, MAX_SETTINGS_BYTES);
}

#[test]
fn a_save_past_the_bound_is_refused_before_anything_is_written() {
    let root = std::env::temp_dir().join(format!("car-v0629-fixr4-save-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let folder = root.join("config");
    let target = folder.join("settings.json");
    let mut values = Map::new();
    values.insert("custom_message".into(), Value::from("가".repeat(2000)));
    let values = Value::Object(values);
    let refused = || {
        let error = save_within(&Plain, &target, &values, 4096).unwrap_err();
        assert!(matches!(error, SettingsError::Refused(_)));
        let message = error.message();
        assert!(
            message
                .as_str()
                .unwrap()
                .ends_with("bytes, past the 4096 allowed")
        );
    };
    refused();
    let made = folder.exists();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&target, b"original").unwrap();
    refused();
    assert_eq!(std::fs::read(&target).unwrap(), b"original");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    std::fs::remove_dir_all(root).unwrap();
    assert!(!made, "a refused first save created the folder");
}
