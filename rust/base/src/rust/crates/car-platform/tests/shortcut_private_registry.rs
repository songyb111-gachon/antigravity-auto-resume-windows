//! The Desktop shortcut on the Rust lane's private registry: car-core-stub runs its uninstall with HKEY_CURRENT_USER and
//! HKEY_LOCAL_MACHINE on private, empty hives (`registry::private_for_this_process`), and on the CI runner's Windows the
//! shell then answered no path for this installation's own shortcut, so the uninstall left it (dev CI 50715923177,
//! tests/test_desktop_shortcut.py EngineTests). Here the shortcut is written first on this PC's registry, as the
//! reference's script wrote it, then the override is made and the same uninstall must still know it and remove it, and
//! still leave it to another installation.
//!
//! One test in a file of its own: the override is the whole process's from the call on. Every path is the test's own
//! folder; the hives stay in it until the process ends (their files are left there, as registry_override.rs leaves its).

use car_platform::registry::{NO_REAL_REGISTRY, private_for_this_process};
use car_platform::shortcut::{
    DESKTOP_ENV, SHORTCUT_NAME, SystemShell, inside, install_desktop, uninstall_desktop,
};

#[test]
fn on_a_private_registry_this_installations_desktop_shortcut_is_still_known_and_removed() {
    let folder = std::env::temp_dir().join(format!("car-private-shortcut-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let desktop = folder.join("Desktop");
    let home = folder.join("home");
    let other = folder.join("other");
    for each in [&desktop, &home, &other] {
        std::fs::create_dir_all(each).unwrap();
    }
    let target = home.join("CodexAutoResumeSettings.exe");
    std::fs::write(&target, b"MZ").unwrap();
    // SAFETY: this file's one test; the harness's thread is the only one that reads the environment here.
    unsafe { std::env::set_var(DESKTOP_ENV, &desktop) };
    assert!(
        matches!(
            install_desktop(&SystemShell, &home, &target, "", None, None, "d"),
            Ok(true)
        ),
        "made on this PC's registry"
    );
    let link = desktop.join(SHORTCUT_NAME);
    assert!(link.is_file());

    // SAFETY: as above.
    unsafe { std::env::set_var(NO_REAL_REGISTRY, folder.join("registry")) };
    assert_eq!(private_for_this_process(), Ok(true));
    assert!(
        matches!(inside(&SystemShell, &link, &other), Ok(false)),
        "another installation's uninstall leaves it"
    );
    assert!(
        matches!(uninstall_desktop(&SystemShell, &other), Ok(false)),
        "and removes nothing"
    );
    assert!(link.is_file());
    assert!(
        matches!(inside(&SystemShell, &link, &home), Ok(true)),
        "this installation's own, on the private registry"
    );
    assert!(matches!(uninstall_desktop(&SystemShell, &home), Ok(true)));
    assert!(!link.exists(), "removed");
}
