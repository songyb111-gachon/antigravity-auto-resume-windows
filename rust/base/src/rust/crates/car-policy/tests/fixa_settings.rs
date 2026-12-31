//! F4 (AUDIT-v0628, seat fixa): a settings file nested past the JSON depth is unreadable - `load` gives the defaults, so
//! the watcher starts - and not a RecursionError out of `read`.

use std::path::{Path, PathBuf};

use car_policy::settings::os::Os;
use car_policy::settings::{SettingsError, load, read};

struct Plain;

impl Os for Plain {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
    fn is_junction(&self, _path: &Path) -> bool {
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

fn scratch() -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-fixa-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn a_settings_file_nested_past_the_depth_is_unreadable_and_the_defaults_stand() {
    let folder = scratch();
    let target = folder.join("settings.json");
    std::fs::write(
        &target,
        format!("{}{}", "[".repeat(20_000), "]".repeat(20_000)),
    )
    .unwrap();
    match read(&Plain, &target) {
        Err(SettingsError::Unreadable { reason, transient }) => {
            assert_eq!(reason, "RecursionError");
            assert!(!transient);
        }
        other => panic!("not unreadable: {other:?}"),
    }
    // `load` falls back to the defaults for an unreadable file: the watcher starts on them.
    let loaded = load(&Plain, &target).expect("the defaults, not an exception");
    assert!(!loaded.is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}
