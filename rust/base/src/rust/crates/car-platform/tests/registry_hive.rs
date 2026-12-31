//! The real registry writer, on a private hive (brief rule 3: never HKCU).
//!
//! `PrivateHive` loads a scratch file as an application hive (`RegLoadAppKey`): a registry of its own that only this
//! process sees, which `WinRegistry` is pointed at in place of HKEY_CURRENT_USER and HKEY_LOCAL_MACHINE. The same
//! steps then run on the real Win32 writer and on the in-memory stand-in, and the answers (and every value read back)
//! must be equal: the stand-in the differential tests use is the real thing's behaviour.

use car_platform::addremove;
use car_platform::registry::{FakeRegistry, PrivateHive, Registry, Value};
use car_platform::startup;

/// Two editions by invented names: this crate names no real edition (the standard workspace names none).
const EDITIONS: [&str; 2] = ["standard", "second"];

#[test]
fn a_repair_completes_each_interrupted_first_registration_only_for_its_home() {
    use car_platform::registry::{Call, Root};
    let base = std::env::temp_dir().join(format!("car-hunt-entry-{}", std::process::id()));
    let home = base.join("home");
    let other = base.join("other");
    for path in [&home, &other] {
        std::fs::create_dir_all(path.join("uninstall")).unwrap();
        std::fs::write(addremove::kept_script(path), "# kept").unwrap();
    }
    let register = |reg: &FakeRegistry, path: &std::path::Path| {
        addremove::register(reg, path, "standard", &EDITIONS, "1", None).unwrap()
    };
    let full = FakeRegistry::new();
    register(&full, &home);
    let writes: Vec<_> = full
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::SetValueEx {
                name, value, kind, ..
            } => Some((name, value, kind)),
            _ => None,
        })
        .collect();
    assert!(writes.len() >= 8);
    let key = addremove::key_path("standard");
    let repaired = (1..writes.len())
        .map(|cut| {
            let reg = FakeRegistry::new();
            for (name, value, kind) in &writes[..cut] {
                reg.seed(Root::CurrentUser, &key, &[(name, value.clone(), *kind)]);
            }
            let before = reg.dump();
            assert!(register(&reg, &other).is_empty());
            assert_eq!(reg.dump(), before);
            register(&reg, &home);
            reg.dump() == full.dump()
        })
        .collect::<Vec<_>>();
    let foreign = FakeRegistry::new();
    foreign.seed(
        Root::CurrentUser,
        &key,
        &[("DisplayName", Value::Str("Codex Auto Resume".into()), 1)],
    );
    assert!(register(&foreign, &home).is_empty());
    std::fs::remove_dir_all(base).unwrap();
    assert!(repaired.iter().all(|ok| *ok), "{repaired:?}");
}

fn steps(registry: &dyn Registry, home: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut note = |text: String| out.push(text);
    let command = "\"C:\\Program Files\\Codex Auto Resume\\runtime\\pythonw.exe\" \"C:\\x\\auto_resume.py\" run";
    note(format!("{:?}", startup::current_value(registry)));
    note(format!("{:?}", startup::install(registry, command)));
    note(format!("{:?}", startup::current_value(registry)));
    note(format!("{:?}", startup::install(registry, command)));
    note(format!("{:?}", startup::uninstall(registry)));
    note(format!("{:?}", startup::uninstall(registry)));
    note(format!("{:?}", startup::aumid_registration(registry)));
    note(format!("{:?}", startup::register_aumid(registry, None)));
    note(format!("{:?}", startup::register_aumid(registry, None)));
    note(format!("{:?}", startup::aumid_registration(registry)));
    note(format!("{:?}", startup::unregister_aumid(registry)));
    note(format!("{:?}", startup::protocol_value(registry)));
    note(format!(
        "{:?}",
        startup::install_protocol(registry, "x.exe \"%1\"")
    ));
    note(format!("{:?}", startup::protocol_value(registry)));
    note(format!("{:?}", startup::uninstall_protocol(registry)));
    note(format!("{:?}", startup::protocol_value(registry)));
    note(format!(
        "{:?}",
        startup::write_key(
            registry,
            "Software\\Example\\Key",
            &[
                ("A".to_string(), Value::Str("two".into())),
                ("B".to_string(), Value::Int(7))
            ]
        )
    ));
    note(format!(
        "{:?}",
        startup::read_key(registry, "Software\\Example\\Key", &["A", "B", "Missing"])
    ));
    note(format!(
        "{:?}",
        startup::delete_key(registry, "Software\\Example\\Key")
    ));
    note(format!(
        "{:?}",
        startup::delete_key(registry, "Software\\Example\\Key")
    ));
    note(format!(
        "{:?}",
        addremove::register(
            registry,
            home,
            "standard",
            &EDITIONS,
            "0.6.27",
            Some("Codex Auto Resume")
        )
    ));
    note(format!("{:?}", addremove::read(registry, "standard")));
    note(format!(
        "{:?}",
        addremove::register(registry, home, "second", &EDITIONS, "0.6.27", None)
    ));
    note(format!("{:?}", addremove::read(registry, "standard")));
    note(format!(
        "{:?}",
        addremove::unregister(registry, home, &EDITIONS)
    ));
    // A Unicode value, a value with a quote and an empty value survive the real writer.
    note(format!(
        "{:?}",
        startup::write_key(
            registry,
            "Software\\Example\\Text",
            &[
                ("한국어".to_string(), Value::Str("한국어 \"x\" 😀".into())),
                ("Empty".to_string(), Value::Str(String::new())),
            ]
        )
    ));
    note(format!(
        "{:?}",
        startup::read_key(registry, "Software\\Example\\Text", &["한국어", "Empty"])
    ));
    out
}

#[test]
fn the_real_writer_on_a_private_hive_does_what_the_stand_in_does() {
    let scratch = std::env::temp_dir().join(format!("car-platform-hive-{}", std::process::id()));
    std::fs::create_dir_all(scratch.join("home").join("uninstall")).unwrap();
    std::fs::write(
        scratch.join("home").join("uninstall").join("install.ps1"),
        "# kept",
    )
    .unwrap();
    let home = scratch.join("home");
    let hive_file = scratch.join("private.hiv");
    let hive =
        PrivateHive::load(&hive_file).expect("RegLoadAppKey: Windows refused a private hive");
    let real = hive.registry();
    let fake = FakeRegistry::new();
    let want = steps(&fake, &home);
    let got = steps(&real, &home);
    assert_eq!(got, want);
    // The writer was over the hive's own handles; HKCU is never opened by this test.
    drop(hive);
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn a_cut_before_the_first_value_can_only_be_finished_by_the_creator() {
    use car_platform::registry::{Open, Root};
    let base = std::env::temp_dir().join(format!("car-empty-entry-{}", std::process::id()));
    let home = base.join("home");
    let other = base.join("other");
    for path in [&home, &other] {
        std::fs::create_dir_all(path.join("uninstall")).unwrap();
        std::fs::write(addremove::kept_script(path), "# kept").unwrap();
    }
    let hive = PrivateHive::load(&base.join("private.hiv")).unwrap();
    let reg = hive.registry();
    let path = addremove::key_path("standard");
    let register = |home: &std::path::Path| {
        addremove::register(&reg, home, "standard", &EDITIONS, "1", None).unwrap()
    };
    let root = Root::CurrentUser;
    drop(Open::create(&reg, root, &path, 2).unwrap());
    assert!(register(&home).is_empty());
    reg.delete_key(root, &path).unwrap();
    assert!(!register(&home).is_empty());
    let full = addremove::read(&reg, "standard").unwrap().unwrap();
    // A legacy first write is enough for repair, never for deletion on its own.
    reg.delete_key(root, &path).unwrap();
    let first = full
        .iter()
        .find(|(name, _)| name == "UninstallString")
        .unwrap();
    startup::write_key(&reg, &path, std::slice::from_ref(first)).unwrap();
    assert!(!addremove::remove_edition(&reg, "standard", &home).unwrap());
    assert!(!register(&home).is_empty());
    reg.delete_key(root, &path).unwrap();
    assert!(!register(&home).is_empty());
    let key = Open::read(&reg, root, &path, 2).unwrap();
    // Leave only what Windows persisted at key creation.
    for (name, _) in &full {
        key.delete_value(name).unwrap();
    }
    drop(key);
    assert!(register(&other).is_empty());
    assert_eq!(addremove::read(&reg, "standard").unwrap(), Some(vec![]));
    let result = register(&home);
    let after = addremove::read(&reg, "standard").unwrap();
    let key = Open::read(&reg, root, &path, 2).unwrap();
    for (name, _) in full.iter().filter(|(name, _)| name != "UninstallString") {
        key.delete_value(name).unwrap();
    }
    drop(key);
    assert!(!addremove::remove_edition(&reg, "standard", &other).unwrap());
    assert!(addremove::remove_edition(&reg, "standard", &home).unwrap());
    drop(hive);
    let _ = std::fs::remove_dir_all(base);
    assert!(!result.is_empty());
    assert_eq!(after, Some(full));
}
