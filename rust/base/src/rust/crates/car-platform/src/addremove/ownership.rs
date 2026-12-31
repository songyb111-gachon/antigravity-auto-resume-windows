use super::*;

#[test]
fn ownership_is_the_command_and_not_just_an_argument() {
    let home = Path::new(r"C:\ExampleUser\one");
    let root = text(home);
    assert!(startup::belongs_to(&startup::host_command(&root), &root));
    for command in [
        r"C:\ExampleUser\two\app\bin\CodexAutoResume.exe --home C:\ExampleUser\one run",
        r"C:\ExampleUser\one\app\bin\CodexAutoResume.exe --home C:\ExampleUser\two run",
        r"other.exe --home C:\ExampleUser\one activate %1",
        r"other.exe C:\ExampleUser\one\watcher-launcher.py run",
    ] {
        assert!(!startup::belongs_to(command, &root), "{command}");
    }
    for command in [
        r"C:\ExampleUser\one\runtime\pythonw.exe C:\ExampleUser\one\watcher-launcher.py run",
        r"C:\ExampleUser\one\runtime\pythonw.exe -X disable-remote-debug C:\ExampleUser\one\watcher-launcher.py activate %1",
        r"C:\ExampleUser\one\app\bin\codex-auto-resume-link.exe --home C:\ExampleUser\one activate %1",
    ] {
        assert!(startup::belongs_to(command, &root), "{command}");
    }
    let registry = crate::registry::FakeRegistry::new();
    let old =
        r"C:\ExampleUser\two\app\bin\codex-auto-resume.exe --home C:\ExampleUser\one activate %1";
    startup::install_protocol(&registry, old).unwrap();
    let desired =
        r"C:\ExampleUser\one\app\bin\codex-auto-resume.exe --home C:\ExampleUser\one activate %1";
    assert!(startup::install_protocol(&registry, desired).is_err());
    assert_eq!(
        startup::protocol_value(&registry).unwrap().as_deref(),
        Some(old)
    );
    let mut values = entry_values(home, "Example", "1");
    assert!(owned(Some(&values), home));
    values[0].1 = Value::Str(format!("other.exe -File {}", text(&kept_script(home))));
    assert!(!owned(Some(&values), home));
}

#[test]
fn published_entries_survive_a_redirected_or_non_ascii_profile() {
    for root in [
        "D:\\Example User.\\copy",
        "E:\\\u{d55c}\u{ae00} \u{540d}\\copy",
    ] {
        let home = Path::new(root);
        let launcher = text(&home.join(startup::BUNDLED_PYTHONW.join("\\")));
        let script = home.join(r"app\src\auto_resume.py");
        let run = startup::command_line(&script, Some(home), &launcher, &[]);
        assert!(startup::run_belongs_to(&run, root));
        assert!(!startup::run_belongs_to(&format!("{run} extra"), root));
        for switches in [&[][..], &startup::NO_REMOTE_DEBUG[..]] {
            let protocol = startup::protocol_command_line(&script, home, &launcher, switches);
            assert!(startup::protocol_belongs_to(&protocol, root));
            assert!(!startup::protocol_belongs_to(
                &format!("{protocol} extra"),
                root
            ));
        }
        let mut values = entry_values(home, "Example", "1");
        assert!(owned(Some(&values), home));
        let file = text(&kept_script(home));
        let shell = text(&powershell());
        values[0].1 = Value::Str(quote_all(&[
            shell,
            "-NoLogo".into(),
            "-File".into(),
            file,
            "-Uninstall".into(),
        ]));
        assert!(owned(Some(&values), home));
        if let Value::Str(command) = &mut values[0].1 {
            command.push_str(" extra");
        }
        assert!(!owned(Some(&values), home));
    }
}

#[test]
fn ownership_before_an_edition_switch() {
    use crate::registry::{FakeRegistry, Root};
    let home = std::env::temp_dir().join(format!("car-register-{}", std::process::id()));
    let script = kept_script(&home);
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, b"# test").unwrap();
    let editions = ["standard", "second"];
    let write =
        |registry: &FakeRegistry| register(registry, &home, editions[0], &editions, "1", None);
    for foreign in [true, false] {
        let registry = FakeRegistry::new();
        let key = key_path(editions[1]);
        let owner = if foreign {
            home.join("other")
        } else {
            home.clone()
        };
        startup::write_key(&registry, &key, &entry_values(&owner, "Example", "1")).unwrap();
        if !foreign {
            registry.seed(Root::CurrentUser, &format!("{key}\\child"), &[]);
        }
        let before = registry.dump();
        let result = write(&registry);
        assert_eq!(before, registry.dump());
        assert!(result.is_err());
    }
    let registry = FakeRegistry::new();
    let _ = write(&registry).unwrap();
    startup::write_key(
        &registry,
        &key_path(editions[1]),
        &entry_values(&home, "Example", "1"),
    )
    .unwrap();
    assert_eq!(write(&registry).unwrap().len(), 1);
    assert!(read(&registry, editions[1]).unwrap().is_none());
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn an_existing_entry_can_be_updated_beside_somebody_elses() {
    use crate::registry::{FakeRegistry, Root};
    let home = std::env::temp_dir().join(format!("car-setup-stale-{}", std::process::id()));
    let script = kept_script(&home);
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, b"# test").unwrap();
    let editions = ["standard", "second"];
    for (edition, other) in [("standard", "second"), ("second", "standard")] {
        let registry = FakeRegistry::new();
        let ours = key_path(edition);
        let theirs = key_path(other);
        startup::write_key(&registry, &ours, &entry_values(&home, "Old", "1")).unwrap();
        startup::write_key(
            &registry,
            &theirs,
            &entry_values(&home.join("elsewhere"), "Other", "1"),
        )
        .unwrap();
        let before = read(&registry, other).unwrap();
        let update = |version| register(&registry, &home, edition, &editions, version, Some("New"));
        let result = update("2");
        assert_eq!(read(&registry, other).unwrap(), before);
        assert!(result.is_ok(), "{result:?}");
        let written = read(&registry, edition).unwrap().unwrap();
        assert!(same_values(&written, &entry_values(&home, "New", "2")));
        let saved = registry.dump();
        registry.deny_key(Root::CurrentUser, &ours);
        assert!(update("3").is_err());
        assert_eq!(registry.dump(), saved);
    }
    std::fs::remove_dir_all(home).unwrap();
}
