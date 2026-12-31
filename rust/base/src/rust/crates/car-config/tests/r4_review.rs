//! The review of v0.6.29 step R4: `Paths::path` for homes that are relative, long, missing or not ASCII.

use std::path::Path;
use std::sync::Arc;

use car_config::{Links, Os, Paths, Which};

#[derive(Debug)]
struct NoLinks;
impl Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

#[test]
fn a_selected_path_is_the_field_for_any_home() {
    let root = std::env::temp_dir().join("car-config-r4-review-없음");
    let root = root.to_str().unwrap();
    let long = format!("{root}\\{}", ["가나다 long folder"; 20].join("\\"));
    for (home, env_home) in [
        (Some(root), None),
        (Some(long.as_str()), None),
        (Some("관련 folder\\..\\x."), None),
        (Some("~\\한글 home"), None),
        (Some(""), Some(root)),
        (None, Some("rel ative")),
        (None, Some("")),
        (None, None),
    ] {
        let env = |name: &str| match name {
            "USERPROFILE" => Some("C:\\Users\\ExampleUser".to_owned()),
            "CODEX_AUTO_RESUME_HOME" => env_home.map(str::to_owned),
            _ => None,
        };
        let os = Os::here(true, Arc::new(NoLinks));
        let paths = Paths::new(home, "C:\\루트 root", &env, os).unwrap();
        assert_eq!(
            paths.project_root(),
            Some(std::path::Path::new("C:\\루트 root"))
        );
        for (which, field) in [
            (Which::Home, &paths.home),
            (Which::SettingsFile, &paths.settings_file),
            (Which::StatusFile, &paths.status_file),
            (Which::AccountsDir, &paths.accounts_dir),
            (Which::LogFile, &paths.log_file),
            (Which::EntryScript, &paths.entry_script),
            (Which::IconFile, &paths.icon_file),
        ] {
            assert_eq!(paths.path(which).to_str(), Some(field.as_str()), "{home:?}");
        }
        assert!(paths.path(Which::SettingsFile).is_absolute(), "{home:?}");
        assert!(paths.path(Which::SettingsFile).starts_with(&paths.home));
    }
}
