use super::*;

#[test]
fn edited_owned_trees_are_saved_on_removal_only() {
    for native in [true, false] {
        let c = Case::new();
        let target = c.site.target();
        if native {
            c.publish();
        } else {
            put(
                &target,
                &payload::python(&c.home, &target, Standard).unwrap(),
            );
        }
        write(&target.join("personal"), b"mine");
        let saved = tree(&target);
        assert_eq!(c.run(Publish(Standard, true, ID)), Err("edited"));
        c.run(Check(None, false)).unwrap();
        c.run(Remove).unwrap();
        assert!(!target.exists());
        for _ in 0..3 {
            c.publish();
            c.run(Remove).unwrap();
        }
        assert!(
            fs::read_dir(&c.site.state)
                .unwrap()
                .flatten()
                .map(|e| e.path().join("previous"))
                .any(|p| p.is_dir() && tree(&p) == saved)
        );
    }
}

#[test]
fn uninstall_skips_other_occupants_even_if_held() {
    for name in ["", "foreign", "plugin.json"] {
        let c = Case::new();
        let mut path = c.site.target();
        if !name.is_empty() {
            path.push(name);
        }
        write(&path, b"unrelated");
        assert!(c.check().is_err());
        assert!(c.run(Publish(Standard, true, ID)).is_err());
        for task in [Check(None, false), Remove] {
            execute(&c.site, &c.home, &c.app, task, || false, || Err("held")).unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"unrelated");
        }
    }
}

#[test]
fn plugin_follows_the_application_back() {
    let c = Case::new();
    let target = c.site.target();
    let mut later = release(&c.app, &c.home, &target, Standard).unwrap();
    let descriptor = later.get_mut("plugin.json").unwrap();
    *descriptor = String::from_utf8(descriptor.clone())
        .unwrap()
        .replace("0.1.4", "2.0.0")
        .into_bytes();
    c.site
        .publish_reviewed(c.site.review(&[]).unwrap(), Some((&later, ID)), |_| {})
        .unwrap();
    let saved = tree(&target);
    c.check().unwrap();
    c.run(Publish(Standard, false, OTHER)).unwrap();
    assert_ne!(tree(&target), saved);
    c.run(Restore(OTHER)).unwrap();
    assert_eq!(tree(&target), saved);
}

#[test]
fn bindings_compare_existing_directories() {
    let c = Case::new();
    let target = c.site.target();
    for (path, expected) in [
        (c.home.clone(), Err("edited")),
        (c.home.join("missing"), Err("another")),
    ] {
        let mut files = payload::python(&path, &target, Standard).unwrap();
        let name = "sidecars/relay/sidecar.json";
        let mut v = document(&files[name]).unwrap();
        v["env"]["ANTIGRAVITY_AUTO_RESUME_RELAY_HOME"] =
            format!("{}/", path.to_str().unwrap().replace('\\', "/")).into();
        files.insert(name.into(), serde_json::to_vec(&v).unwrap());
        put(&target, &files);
        assert_eq!(c.check(), expected);
    }
}

#[test]
fn ownership_does_not_depend_on_edition_or_version_at_removal() {
    let c = Case::new();
    c.publish();
    let target = c.site.target();
    let descriptor = serde_json::json!({"name":PLUGIN_NAME});
    write(
        &target.join("plugin.json"),
        &serde_json::to_vec(&descriptor).unwrap(),
    );
    let binding = serde_json::json!({"env":{"ANTIGRAVITY_AUTO_RESUME_RELAY_HOME":c.home}});
    write(&target.join(SIDE), &serde_json::to_vec(&binding).unwrap());
    assert_eq!(c.check(), Err("version"));
    c.run(Check(None, false)).unwrap();
    c.run(Remove).unwrap();
    assert!(!target.exists());
}
