//! The link probe: a junction is a folder, as CPython's `Path.is_symlink()` has it, and a real symbolic link is a link.
//!
//! A junction cannot be made without starting `cmd /c mklink /J` (`CREATE_NO_WINDOW`); the golden test that holds
//! process starting to `spawn.rs` reads `src/` and `examples/`, not this folder.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use car_platform::links::{MOUNT_POINT_TAG, SYMLINK_TAG, is_symlink, reparse_tag};

#[test]
fn unusable_home_never_takes_a_path_lock() {
    use car_platform::homelock::HomeLock;
    let base = std::env::temp_dir().join(format!("car-lock-owner-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    let wrong = base.join("not-a-folder");
    std::fs::write(&wrong, b"keep").unwrap();
    let locks = base.join("locks");
    let mut lock = HomeLock::new(wrong.to_str().unwrap(), locks.to_str(), false).unwrap();
    let result = lock.enter();
    lock.exit();
    let untouched = !locks.exists();
    std::fs::remove_dir_all(base).unwrap();
    assert!(result.is_err() && untouched);
}

#[test]
fn a_late_junction_needs_the_targets_lock_before_a_send() {
    use car_platform::homelock::HomeLock;
    let base = std::env::temp_dir().join(format!("car-hunt-lock-{}", std::process::id()));
    let target = base.join("target");
    let alias = base.join("alias");
    std::fs::create_dir_all(&target).unwrap();
    let locks = base.join("locks");
    let mut first = HomeLock::new(alias.to_str().unwrap(), locks.to_str(), false).unwrap();
    first.enter().unwrap();
    // Restricted test hosts can deny junction creation. Give the first lock
    // the resolved target directly there, keeping its original path lock.
    let linked = mklink(&["/J"], &alias, &target);
    if !linked {
        first.home = target.clone();
    }
    let mut second = HomeLock::new(target.to_str().unwrap(), locks.to_str(), true).unwrap();
    second.enter().unwrap();
    let allowed = first.held();
    let built = first.ready();
    second.exit();
    assert!(first.ready() && first.held());
    assert_eq!(second.enter().unwrap_err().0, "home_lock_busy");
    if linked {
        std::fs::remove_dir(&alias).unwrap();
    }
    first.home = alias.clone();
    std::fs::create_dir(&alias).unwrap();
    assert!(!first.held() && !first.ready());
    first.exit();
    std::fs::remove_dir_all(base).unwrap();
    assert!(!allowed && !built);
}

fn mklink(arguments: &[&str], link: &Path, target: &Path) -> bool {
    Command::new("cmd")
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .args(["/c", "mklink"])
        .args(arguments)
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|made| made.status.success())
}

#[test]
fn a_junction_is_a_folder_and_a_folder_is_not_a_link() {
    let base = std::env::temp_dir().join(format!("car-platform-links-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("target")).unwrap();
    std::fs::write(base.join("target").join("file.txt"), "x").unwrap();
    assert!(
        mklink(&["/J"], &base.join("junction"), &base.join("target")),
        "mklink /J failed"
    );
    assert!(
        std::fs::symlink_metadata(base.join("junction"))
            .unwrap()
            .file_type()
            .is_symlink(),
        "std counts a junction as a link"
    );
    assert_eq!(reparse_tag(&base.join("junction")), Some(MOUNT_POINT_TAG));
    assert!(
        !is_symlink(&base.join("junction")),
        "Python's is_symlink() is false for a junction"
    );
    assert!(!is_symlink(&base.join("target")));
    assert!(!is_symlink(&base.join("target").join("file.txt")));
    assert!(!is_symlink(&base.join("missing")));
    assert_eq!(reparse_tag(&base.join("target")), None);
    // A symbolic link needs a privilege (or Developer Mode) on Windows; where it is refused there is nothing to prove.
    if mklink(&["/D"], &base.join("symlink"), &base.join("target")) {
        assert_eq!(reparse_tag(&base.join("symlink")), Some(SYMLINK_TAG));
        assert!(is_symlink(&base.join("symlink")));
        std::fs::remove_dir(base.join("symlink")).unwrap();
    }
    std::fs::remove_dir(base.join("junction")).unwrap();
    std::fs::remove_dir_all(&base).unwrap();
}

/// F1 (AUDIT-v0628): the question a state folder asks - a symbolic link or a junction, any name-surrogate reparse point
/// - where `is_symlink` is false for a junction. A plain folder and a file are neither.
#[test]
fn a_junction_is_a_name_surrogate_and_a_plain_folder_is_not() {
    let base = std::env::temp_dir().join(format!("car-platform-surrogate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("target")).unwrap();
    std::fs::write(base.join("target").join("file.txt"), "x").unwrap();
    assert!(mklink(
        &["/J"],
        &base.join("junction"),
        &base.join("target")
    ));
    assert!(car_platform::links::is_name_surrogate(
        &base.join("junction")
    ));
    assert!(!car_platform::links::is_name_surrogate(
        &base.join("target")
    ));
    assert!(!car_platform::links::is_name_surrogate(
        &base.join("target").join("file.txt")
    ));
    assert!(!car_platform::links::is_name_surrogate(
        &base.join("missing")
    ));
    if mklink(&["/D"], &base.join("symlink"), &base.join("target")) {
        assert!(car_platform::links::is_name_surrogate(
            &base.join("symlink")
        ));
        std::fs::remove_dir(base.join("symlink")).unwrap();
    }
    std::fs::remove_dir(base.join("junction")).unwrap();
    std::fs::remove_dir_all(&base).unwrap();
}
