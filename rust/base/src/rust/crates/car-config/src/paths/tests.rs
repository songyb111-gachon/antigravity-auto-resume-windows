//! The paths' own tests, beside the file they hold.

use super::*;

fn env(name: &str) -> Option<String> {
    (name == "USERPROFILE").then(|| "C:\\Users\\ExampleUser".to_owned())
}

/// A probe that says nothing is a symbolic link; the real one is car-platform's.
#[derive(Debug)]
struct NoLinks;

impl Links for NoLinks {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
}

#[test]
fn names_are_the_pythons() {
    let scratch = std::env::temp_dir().join("car-config-paths-test");
    let _ = std::fs::create_dir_all(&scratch);
    let os = Os::here(false, Arc::new(NoLinks));
    let paths = Paths::new(scratch.to_str(), "C:\\root", &env, os).unwrap();
    which::assert_all(&paths);
    assert!(paths.settings_file.ends_with("config\\settings.json"));
    assert!(paths.log_file.ends_with("logs\\auto-resume.log"));
    assert!(paths.entry_script.ends_with("root\\src\\auto_resume.py"));
    assert_eq!(installed_home("C:\\x\\app").as_deref(), Some("C:\\x"));
    assert_eq!(installed_home("C:\\x\\y"), None);
    assert!(
        log_name("auto-resume.log.3")
            && log_name("errors.log")
            && !log_name("errors.log.")
            && !log_name("x.log")
    );
    let _ = std::fs::remove_dir_all(&scratch);
}

/// portfixc (AUDIT-v0628 88): a `runtime.json` nested past what `json.loads` reads raises RecursionError out of
/// `owns_home` (the reference's `except` takes OSError, ValueError and AttributeError); one below the limit is
/// read, and says whose it is.
#[test]
fn a_runtime_json_past_the_reader_s_depth_leaves_owns_home() {
    car_machine::stack::run_deep(|| {
        let scratch = std::env::temp_dir().join("car-config-owns-deep-test");
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).unwrap();
        let os = Os::here(false, Arc::new(NoLinks));
        let paths = Paths::new(scratch.to_str(), "C:\\root", &env, os).unwrap();
        let record = scratch.join("runtime.json");
        let write = |text: &str| std::fs::write(&record, text).unwrap();
        let named = paths.home.replace('\\', "\\\\");
        for levels in [20_000_usize, 40_000] {
            write(&format!("{}{}", "[".repeat(levels), "]".repeat(levels)));
            assert_eq!(paths.owns_home(), Err("RecursionError"), "{levels} levels");
            write(&format!(
                "{{\"home\": \"{named}\", \"x\": {}1{}}}",
                "{\"a\": ".repeat(levels),
                "}".repeat(levels)
            ));
            assert_eq!(paths.owns_home(), Err("RecursionError"), "{levels} objects");
        }
        // Below the limit the file is read: ours where it names this home, not ours where it does not or is no object.
        let nested = format!("{}{}", "[".repeat(5_000), "]".repeat(5_000));
        write(&format!("{{\"home\": \"{named}\", \"x\": {nested}}}"));
        assert_eq!(paths.owns_home(), Ok(true));
        write(&format!(
            "{{\"home\": \"Z:\\\\elsewhere\", \"x\": {nested}}}"
        ));
        assert_eq!(paths.owns_home(), Ok(false));
        write(&nested);
        assert_eq!(paths.owns_home(), Ok(false));
        let _ = std::fs::remove_dir_all(&scratch);
    });
}

/// A probe that holds the folder named `junction` to be a junction: a name surrogate that `is_symlink` is not.
#[derive(Debug)]
struct JunctionAt(String);

impl Links for JunctionAt {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
    fn is_name_surrogate(&self, path: &Path) -> bool {
        path.file_name().is_some_and(|name| name == self.0.as_str())
    }
}

#[cfg(windows)]
#[test]
fn an_older_installation_can_reclaim_its_root_while_a_scanner_holds_the_markers() {
    use std::os::windows::fs::OpenOptionsExt;
    let home = std::env::temp_dir().join(format!("car-config-held-{}", std::process::id()));
    let os = Os::here(false, Arc::new(NoLinks));
    let paths = Paths::new(home.to_str(), "root", &env, os).unwrap();
    paths.ensure().unwrap();
    assert!(paths.owns_home().unwrap());
    assert!(paths.claim_home());
    let markers = [home.clone(), home.join("config"), home.join("logs")].map(|dir| {
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.join(OWNER_MARKER))
            .unwrap()
    });
    let accepts = paths.claim_home() && paths.ensure().is_ok();
    drop(markers);
    std::fs::remove_dir_all(home).unwrap();
    assert!(accepts);
}

#[test]
fn ownership_requires_a_file_for_each_marker() {
    let home = std::env::temp_dir().join(format!("car-config-owner-{}", std::process::id()));
    std::fs::create_dir_all(home.join("config").join(OWNER_MARKER)).unwrap();
    std::fs::create_dir_all(home.join(OWNER_MARKER)).unwrap();
    let os = Os::here(false, Arc::new(JunctionAt(String::new())));
    let paths = Paths::new(home.to_str(), "root", &env, os).unwrap();
    let refused = paths.ensure().is_err() && !paths.claim_home();
    std::fs::remove_dir_all(home).unwrap();
    assert!(refused);
}

/// F1 (AUDIT-v0628): an owned folder that is a junction is refused as a symbolic link is, and nothing is made in it.
#[test]
fn ensure_refuses_a_junction_at_config_or_logs() {
    for name in ["config", "logs"] {
        let scratch =
            std::env::temp_dir().join(format!("car-config-junction-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(scratch.join(name)).unwrap();
        let os = Os::here(false, Arc::new(JunctionAt(name.to_owned())));
        let paths = Paths::new(scratch.to_str(), "C:\\root", &env, os).unwrap();
        assert!(
            matches!(paths.ensure(), Err(EnsureError::Config(_))),
            "{name}: a junction passed ensure()"
        );
        assert!(
            !scratch.join(name).join(OWNER_MARKER).exists(),
            "{name}: marked"
        );
        let _ = std::fs::remove_dir_all(&scratch);
    }
    // Nothing a link: both folders are made and marked, as ever.
    let scratch = std::env::temp_dir().join(format!("car-config-nolink-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let paths = Paths::new(
        scratch.to_str(),
        "C:\\root",
        &env,
        Os::here(false, Arc::new(NoLinks)),
    )
    .unwrap();
    assert!(paths.ensure().is_ok());
    assert!(scratch.join("config").join(OWNER_MARKER).is_file());
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn product_contract_purge_requires_owned_plain_files_and_exact_temp_names() {
    let root = std::env::temp_dir().join(format!("car-owned-{}", std::process::id()));
    let paths = Paths::new(
        root.to_str(),
        "C:/root",
        &env,
        Os::here(false, Arc::new(NoLinks)),
    )
    .unwrap();
    paths.ensure().unwrap();
    let names = [
        "desktop-compat.json",
        "relay-seen.json",
        "desktop-compat.abc123_4.json.tmp",
        "relay-seen.abc123_4.json.tmp",
        "relay-seen.mine.tmp",
        "desktop-compat.json.save",
    ];
    let paths_of = names.map(|name| child(&paths.state_dir, name));
    for path in &paths_of {
        std::fs::write(path, b"{}").unwrap();
    }
    let folder = child(&paths.state_dir, "relay-seen.abc123_5.json.tmp");
    std::fs::create_dir(&folder).unwrap();
    let found = paths.owned_state_files();
    std::fs::remove_file(child(&paths.state_dir, OWNER_MARKER)).unwrap();
    let foreign = paths.owned_state_files();
    std::fs::remove_dir_all(root).unwrap();
    assert!(foreign.is_empty());
    assert!(!found.contains(&folder));
    for (i, path) in paths_of.iter().enumerate() {
        assert_eq!(
            found.contains(path),
            i < 4 && crate::names::ID == "antigravity",
            "{path}"
        );
    }
}

#[test]
fn purge_recognizes_only_an_empty_report_marker() {
    let scratch = std::env::temp_dir().join(format!("car-config-marker-{}", std::process::id()));
    let paths = Paths::new(
        scratch.to_str(),
        "C:\\root",
        &env,
        Os::here(false, Arc::new(NoLinks)),
    )
    .unwrap();
    paths.ensure().unwrap();
    let marker = format!("{}.unavailable", paths.compat_report_file);
    std::fs::write(&marker, b"").unwrap();
    assert!(paths.owned_state_files().contains(&marker));
    std::fs::write(&marker, b"other").unwrap();
    assert!(!paths.owned_state_files().contains(&marker));
    std::fs::remove_dir_all(scratch).unwrap();
}
