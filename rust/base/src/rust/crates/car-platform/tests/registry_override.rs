//! The Rust lane's registry guard (seat corefix): `registry::private_for_this_process`, which car-core-stub calls first,
//! puts this process's HKEY_CURRENT_USER and HKEY_LOCAL_MACHINE on private hives, so the product's real writers land
//! there and never in this PC's registry (brief rule 3).
//!
//! One test in a file of its own, so the process is its own: the override is the whole process's from the call on. It
//! proves the override before it writes anything: a key every real profile has (`Software\Microsoft\Windows\
//! CurrentVersion\Explorer`) must be gone first, so a guard that did not take hold ends the test before any write could
//! reach the real registry.

use car_platform::registry::{
    KEY_READ, KEY_SET_VALUE, NO_REAL_REGISTRY, Open, Root, TYPE_SZ, Value, WinRegistry,
    private_for_this_process,
};

const EVERY_PROFILE_HAS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer";
const PROBE: &str = "Software\\CodexAutoResumeCorefixProbe";

#[test]
fn the_stub_s_registry_is_a_private_one_and_the_real_one_is_never_opened() {
    let folder = std::env::temp_dir().join(format!("car-corefix-registry-{}", std::process::id()));
    // Unset, nothing is overridden.
    assert_eq!(private_for_this_process(), Ok(false));
    // SAFETY: this file's one test; the harness's thread is the only one that reads the environment here.
    unsafe { std::env::set_var(NO_REAL_REGISTRY, "relative\\folder") };
    assert!(
        private_for_this_process().is_err(),
        "a folder that is not absolute is refused"
    );
    // SAFETY: as above.
    unsafe { std::env::set_var(NO_REAL_REGISTRY, &folder) };
    assert_eq!(private_for_this_process(), Ok(true));
    let registry = WinRegistry::current_user();
    for root in [Root::CurrentUser, Root::LocalMachine] {
        assert!(
            Open::read(&registry, root, EVERY_PROFILE_HAS, KEY_READ).is_err(),
            "{root:?} is still this PC's registry: the override did not take hold"
        );
    }
    let key = Open::create(&registry, Root::CurrentUser, PROBE, KEY_SET_VALUE).expect("create");
    key.set("Value", &Value::Str("private".into()))
        .expect("set");
    drop(key);
    let key = Open::read(&registry, Root::CurrentUser, PROBE, KEY_READ).expect("read back");
    assert_eq!(
        key.query("Value"),
        Ok((Value::Str("private".into()), TYPE_SZ))
    );
    drop(key);
    // The hives are files of the folder named, two per process.
    let hives = std::fs::read_dir(&folder)
        .expect("the folder")
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".hive"))
        .count();
    assert_eq!(hives, 2);
}
