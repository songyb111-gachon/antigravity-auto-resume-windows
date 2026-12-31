//! v0.6.28 (seat line): the watcher's `numbers.log` and its one rotation are this installation's log files, so an uninstall
//! that deletes the logs deletes them too - and no file of another name with them.

use std::path::Path;
use std::sync::Arc;

use car_config::{Links, Os, Paths};

#[derive(Debug)]
struct NoLinks;

impl Links for NoLinks {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
}

#[test]
fn the_number_log_goes_with_the_other_logs() {
    let home = std::env::temp_dir().join(format!("car-number-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a scratch home");
    let root = home.join("app").to_string_lossy().into_owned();
    let env = |_: &str| None;
    let os = Os::here(false, Arc::new(NoLinks));
    let paths = Paths::new(home.to_str(), &root, &env, os).expect("the scratch home's paths");
    assert!(paths.ensure().is_ok(), "its folders");
    let logs = Path::new(&paths.logs_dir);
    for name in [
        "numbers.log",
        "numbers.log.1",
        "auto-resume.log",
        "numbers.log.old",
        "numbers.txt",
        "my-numbers.log",
    ] {
        std::fs::write(logs.join(name), b"x").expect("a file");
    }
    let mut owned: Vec<String> = paths
        .owned_log_files()
        .iter()
        .filter_map(|path| Path::new(path).file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    owned.pop(); // the folder's marker, last
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(owned, ["auto-resume.log", "numbers.log", "numbers.log.1"]);
}
