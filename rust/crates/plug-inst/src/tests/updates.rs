use super::*;

fn python(s: &Site, version: &str) -> Payload {
    let mut files = payload(s.product, version);
    files.remove("bin/readme");
    files.insert("hooks.json".into(), encode(&s.target()).unwrap());
    fs::create_dir(s.target()).unwrap();
    for (name, bytes) in &files {
        disk::put(&s.target(), name, bytes).unwrap();
    }
    files
}

fn hashes(files: &Payload) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(k, v)| (k.clone(), windows::digest(v).unwrap()))
        .collect()
}

#[test]
fn adopts_only_exact_python_releases() {
    for version in ["0.1.0-alpha", "0.1.0", "0.1.4"] {
        let (_home, s) = home(Product::Antigravity);
        let mut old = python(&s, version);
        if version.ends_with("alpha") {
            // The first releases had no tools and no skill.
            for name in ["mcp_config.json", "mcp", "skills"] {
                let path = s.target().join(name);
                if path.is_dir() {
                    fs::remove_dir_all(path).unwrap();
                } else {
                    fs::remove_file(path).unwrap();
                }
                old.retain(|file, _| !file.starts_with(name));
            }
        }
        let mut other = old.clone();
        other.insert("hooks.json".into(), b"another installation".to_vec());
        let new = payload(s.product, "0.1.4");
        let before = tree(&s.target());
        let err = s
            .with_originals(force(&new), None, &[hashes(&other)])
            .unwrap_err();
        assert!(err.to_string().contains("hooks.json"));
        assert_eq!(before, tree(&s.target()));
        let originals = [hashes(&other), hashes(&old)];
        let older = payload(s.product, "0.0.9");
        assert!(s.with_originals(install(&older), None, &originals).is_err());
        let out = s.with_originals(install(&new), None, &originals).unwrap();
        assert_eq!(tree(&out.archive.unwrap().join("previous")), before);
        assert!(s.target().join(package::MARK).exists());
    }
}

#[test]
fn recovery_needs_no_release_catalogue() {
    let (_home, s) = home(Product::Antigravity);
    let old = python(&s, V2);
    let before = tree(&s.target());
    let new = payload(s.product, "0.1.4");
    let cut = std::panic::catch_unwind(|| {
        transaction::run(&s, install(&new), None, &[hashes(&old)], |event| {
            assert_ne!(event, "published");
        })
    });
    assert!(cut.is_err());
    assert!(s.state.join("active/previous").exists());
    assert!(s.apply(install(&new), None).is_err());
    assert!(!s.state.join("active").exists());
    assert_eq!(tree(&s.target()), before);
}

#[test]
fn unmarked_edits_are_named_even_with_force() {
    let (_home, s) = home(Product::Antigravity);
    let old = python(&s, V2);
    fs::write(s.target().join("extra"), b"mine").unwrap();
    fs::write(s.target().join("hooks.json"), b"edit").unwrap();
    fs::remove_file(s.target().join("plugin.json")).unwrap();
    let before = tree(&s.target());
    let err = s
        .with_originals(force(&old), None, &[hashes(&old)])
        .unwrap_err();
    for name in ["plugin.json", "hooks.json", "extra"] {
        assert!(err.to_string().contains(name), "{err}");
    }
    assert_eq!(tree(&s.target()), before);
}

fn update(s: &Site, n: u32) -> PathBuf {
    s.apply(install(&payload(s.product, &format!("1.0.{n}"))), None)
        .unwrap()
        .archive
        .unwrap()
}

#[test]
fn retains_two_newest_and_skips_foreign_work() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 0);
    let first = update(&s, 1);
    let fake = s.state.join(format!("done-{}", "f".repeat(64)));
    fs::create_dir(&fake).unwrap();
    fs::copy(first.join("plan.json"), fake.join("plan.json")).unwrap();
    let draft = s.state.join("draft-untouched");
    fs::create_dir(&draft).unwrap();
    fs::copy(first.join("plan.json"), draft.join("plan.json")).unwrap();
    let second = update(&s, 2);
    assert!(first.exists());
    let third = update(&s, 3);
    assert!(!first.exists());
    assert!(second.exists() && third.exists());
    assert!(fake.join("plan.json").exists() && draft.join("plan.json").exists());
}

#[test]
fn edits_during_staging_stay_in_place() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 1);
    let path = s.target().join("hooks.json");
    let result = s.observe(install(&payload(s.product, "2.0.0")), None, |event| {
        if event == "staged" {
            fs::write(&path, b"edit").unwrap();
        }
    });
    assert!(result.unwrap_err().to_string().contains("hooks.json"));
    assert_eq!(fs::read(path).unwrap(), b"edit");
}

#[test]
fn locked_archive_is_left_and_named() {
    let (_root, s) = home(Product::Antigravity);
    update(&s, 0);
    let first = update(&s, 1);
    update(&s, 2);
    let held = File::options()
        .read(true)
        .share_mode(1)
        .open(first.join("previous/bin/readme"))
        .unwrap();
    let out = s
        .apply(install(&payload(s.product, "2.0.0")), None)
        .unwrap();
    assert!(out.kept.contains(&first));
    assert!(first.join("previous/plugin.json").exists());
    drop(held);
    s.apply(install(&payload(s.product, "2.0.1")), None)
        .unwrap();
    assert!(!first.exists());
}

#[test]
fn junction_is_left_and_named() {
    let (root, s) = home(Product::Antigravity);
    update(&s, 0);
    let second = update(&s, 1);
    update(&s, 2);
    let outside = root.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), b"mine").unwrap();
    let link = second.join("previous/link");
    windows::junction(&link, &outside).unwrap();
    update(&s, 3);
    let out = s
        .apply(install(&payload(s.product, "2.0.0")), None)
        .unwrap();
    assert!(out.kept.contains(&second));
    assert!(link.exists());
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"mine");
    fs::remove_dir(link).unwrap();
    s.apply(install(&payload(s.product, "2.0.1")), None)
        .unwrap();
    assert!(!second.exists());
}

#[test]
fn antigravity_edition_enforces_advanced_skill_presence() {
    let (_root, s) = home(Product::Antigravity);
    let mut std_files = payload(Product::Antigravity, V2);
    std_files.insert(
        "sidecars/relay/sidecar.json".into(),
        br#"{"env":{"ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION":"standard"}}"#.to_vec(),
    );
    let mut bad_std = std_files.clone();
    bad_std.insert(
        "skills/antigravity-auto-resume-advanced/SKILL.md".into(),
        b"adv".to_vec(),
    );
    assert!(s.apply(install(&bad_std), None).is_err());
    s.apply(install(&std_files), None).unwrap();

    let mut adv_files = payload(Product::Antigravity, V2);
    adv_files.insert(
        "sidecars/relay/sidecar.json".into(),
        br#"{"env":{"ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION":"advanced"}}"#.to_vec(),
    );
    assert!(s.apply(install(&adv_files), None).is_err());
    adv_files.insert(
        "skills/antigravity-auto-resume-advanced/SKILL.md".into(),
        b"adv".to_vec(),
    );
    s.apply(install(&adv_files), None).unwrap();
}

#[test]
fn remove_empty_dir_removes_only_empty_plain_directory() {
    let root = Home::new();
    let base = root.0.join("antigravity");
    let parent = base.join("sidecar_data");
    let target = parent.join("antigravity-auto-resume");
    assert!(!remove_empty_dir(&[&base, &parent], &target).unwrap());

    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("keep.txt"), b"x").unwrap();
    assert!(remove_empty_dir(&[&base, &parent], &target).is_err());
    assert!(target.join("keep.txt").exists());

    fs::remove_file(target.join("keep.txt")).unwrap();
    assert!(remove_empty_dir(&[&base, &parent], &target).unwrap());
    assert!(!target.exists());
}

#[test]
fn remove_empty_dir_leaves_junction_untouched() {
    let root = Home::new();
    let base = root.0.join("antigravity");
    let parent = base.join("sidecar_data");
    let target = parent.join("antigravity-auto-resume");
    fs::create_dir_all(&parent).unwrap();
    let outside = root.0.join("outside");
    fs::create_dir(&outside).unwrap();
    windows::junction(&target, &outside).unwrap();
    assert!(remove_empty_dir(&[&base, &parent], &target).is_err());
    assert!(target.exists());
    fs::remove_dir(&target).unwrap();
}
