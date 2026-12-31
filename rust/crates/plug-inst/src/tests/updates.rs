use super::*;

const V3: &str = "2.0.0";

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
            assert_ne!(event, "parked");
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

/// Stop at one step as a killed setup would.
fn cut(s: &Site, action: Action<'_>, at: &str) {
    let s = std::panic::AssertUnwindSafe(s);
    let action = std::panic::AssertUnwindSafe(action);
    let cut = std::panic::catch_unwind(move || {
        let (s, action) = (s, action);
        s.observe(action.0, None, |event| assert_ne!(event, at))
    });
    assert!(cut.is_err());
}

fn hold(path: &Path) -> File {
    File::options().read(true).share_mode(1).open(path).unwrap()
}

#[test]
fn the_last_move_waits_like_the_others() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 0);
    let plan = s.state.join("active/plan.json");
    let release = RefCell::new(None);
    let out = s.observe(install(&payload(s.product, V3)), None, |event| {
        if event == "published" {
            let held = hold(&plan);
            release.replace(Some(std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(1));
                drop(held);
            })));
        }
    });
    release.into_inner().unwrap().join().unwrap();
    let out = out.unwrap();
    assert!(out.kept.is_empty() && out.archive.unwrap().join("previous").exists());
    assert!(!s.state.join("active").exists());
}

#[test]
fn a_live_plugin_is_no_failure_and_is_tidied_later() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 0);
    let active = s.state.join("active");
    let held = RefCell::new(None);
    let new = payload(s.product, V3);
    let out = s
        .observe(install(&new), None, |event| {
            if event == "published" {
                held.replace(Some(hold(&active.join("plan.json"))));
            }
        })
        .unwrap();
    assert_eq!(out.archive.as_ref(), Some(&active));
    assert_eq!(out.kept, std::slice::from_ref(&active));
    let live = tree(&s.target());
    // Still held at the next start: nothing else is to be done, so that is no failure either.
    let again = s.apply(install(&new), None).unwrap();
    assert_eq!(again.kept, std::slice::from_ref(&active));
    // Another change needs the place.
    let newer = payload(s.product, "3.0.0");
    assert_eq!(
        cause(&s.apply(install(&newer), None).unwrap_err()),
        Cause::Held
    );
    assert_eq!(tree(&s.target()), live);
    drop(held);
    let last = s.apply(install(&new), None).unwrap();
    assert!(last.kept.is_empty() && last.recovered.unwrap().join("previous").exists());
    assert!(!active.exists());
    assert_eq!(tree(&s.target()), live);
}

#[test]
fn a_step_cut_after_the_last_move_is_done() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 0);
    let new = payload(s.product, V3);
    cut(&s, install(&new), "published");
    // Whatever a person does with the new plugin after that is not the unfinished step's to judge.
    fs::write(s.target().join("extra"), b"mine").unwrap();
    let live = tree(&s.target());
    assert_eq!(
        cause(&s.apply(install(&new), None).unwrap_err()),
        Cause::Foreign
    );
    assert_eq!(tree(&s.target()), live);
    assert!(!s.state.join("active").exists());

    cut(&s, Action::Uninstall, "parked");
    let out = s.apply(Action::Uninstall, None).unwrap();
    assert!(out.archive.unwrap().join("previous/extra").exists());
    assert!(!s.target().exists());
}

#[test]
fn a_new_plugin_that_was_taken_away_brings_the_old_one_back() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 0);
    let before = tree(&s.target());
    let new = payload(s.product, V3);
    cut(&s, install(&new), "parked");
    // A virus scanner took it before it was in its place.
    fs::remove_dir_all(s.state.join("active/next")).unwrap();
    let seen = RefCell::new(None);
    s.observe(install(&new), None, |event| {
        if event == "recovered" {
            seen.replace(Some(tree(&s.target())));
        }
    })
    .unwrap();
    assert_eq!(seen.into_inner(), Some(before));
}

#[test]
fn an_unfinished_step_that_no_longer_fits_is_set_aside() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 0);
    let before = tree(&s.target());
    let new = payload(s.product, V3);
    cut(&s, install(&new), "parked");
    // An older program put its plugin into the empty place meanwhile.
    let old = python(&s, V2);
    let out = s
        .with_originals(install(&new), None, &[hashes(&old)])
        .unwrap();
    let aside = out.recovered.unwrap();
    assert!(out.kept.contains(&aside));
    assert_eq!(tree(&aside.join("previous")), before);
    let previous = out.archive.unwrap().join("previous");
    assert_eq!(
        fs::read(previous.join("plugin.json")).unwrap(),
        old["plugin.json"]
    );
    // It holds the only copy, so it stays and is named again.
    let out = s.apply(Action::Uninstall, None).unwrap();
    assert!(out.archive.is_some() && out.kept.contains(&aside));
}

#[test]
fn a_journal_that_cannot_be_read_is_set_aside() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 0);
    let new = payload(s.product, V3);
    cut(&s, install(&new), "parked");
    fs::write(s.state.join("active/plan.json"), b"{").unwrap();
    let out = s.apply(install(&new), None).unwrap();
    let aside = out.recovered.unwrap();
    assert_eq!(out.kept, std::slice::from_ref(&aside));
    assert!(aside.join("previous/plugin.json").exists());
}

#[test]
fn a_folder_that_takes_the_place_is_left_and_the_old_copy_named() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 0);
    let before = tree(&s.target());
    let new = payload(s.product, V3);
    let error = s
        .observe(install(&new), None, |event| {
            if event == "parked" {
                fs::create_dir(s.target()).unwrap();
                fs::write(s.target().join("mine"), b"mine").unwrap();
            }
        })
        .unwrap_err();
    let aside = fs::read_dir(&s.state)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.join("previous").exists())
        .unwrap();
    assert!(
        error.to_string().contains(aside.to_str().unwrap()),
        "{error}"
    );
    assert_eq!(tree(&aside.join("previous")), before);
    assert_eq!(fs::read(s.target().join("mine")).unwrap(), b"mine");
    // Only that folder stands in the way of the next one.
    assert_eq!(
        cause(&s.apply(Action::Uninstall, None).unwrap_err()),
        Cause::Foreign
    );
    fs::remove_dir_all(s.target()).unwrap();
    s.apply(install(&new), None).unwrap();
}

#[test]
fn a_plugin_taken_away_before_its_settings_blocks_nothing() {
    let (_home, s) = home(Product::Claude);
    let old = payload(s.product, V1);
    let new = payload(s.product, V2);
    // The settings change with the first install, so its last move is theirs.
    cut(&s, install(&old), "published");
    fs::remove_dir_all(s.target()).unwrap();
    s.apply(install(&new), None).unwrap();
    s.apply(Action::Uninstall, None).unwrap();
    assert_eq!(fs::read(s.settings.as_ref().unwrap()).unwrap(), JSON);

    cut(&s, install(&old), "published");
    fs::remove_dir_all(s.target()).unwrap();
    fs::create_dir(s.target()).unwrap();
    fs::write(s.target().join("mine"), b"mine").unwrap();
    let error = s.apply(Action::Uninstall, None).unwrap_err();
    assert_eq!(cause(&error), Cause::Foreign);
    assert!(error.to_string().contains("reverted-"), "{error}");
    assert_eq!(fs::read(s.target().join("mine")).unwrap(), b"mine");
}

/// The folders of one kind in the state folder.
fn copies(s: &Site, kind: &str) -> Vec<PathBuf> {
    fs::read_dir(&s.state)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let name = p.file_name().unwrap().to_str().unwrap();
            name.starts_with(kind) && name.len() == kind.len() + 64
        })
        .collect()
}

#[test]
fn failed_and_cut_setups_keep_two_newest() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 0);
    let new = payload(s.product, V3);
    let mut first = [Vec::new(), Vec::new()];
    for n in 0..4 {
        // Refused at the last moment, and stopped while its files were being written.
        let refused = s.observe(install(&new), None, |event| {
            if event == "planned" {
                fs::write(s.target().join("extra"), b"mine").unwrap();
            }
        });
        assert!(refused.is_err());
        fs::remove_file(s.target().join("extra")).unwrap();
        cut(
            &s,
            install(&new),
            if n % 2 == 0 { "file" } else { "planned" },
        );
        if n == 0 {
            first = [copies(&s, "reverted-"), copies(&s, "draft-")];
        }
    }
    let foreign = s.state.join("draft-untouched");
    fs::create_dir(&foreign).unwrap();
    s.apply(install(&new), None).unwrap();
    for (kind, first) in ["reverted-", "draft-"].into_iter().zip(first) {
        let left = copies(&s, kind);
        assert_eq!(left.len(), 2, "{kind}");
        assert!(first.iter().all(|old| !left.contains(old)), "{kind}");
    }
    assert!(foreign.exists() && copies(&s, "done-").len() == 2);
}

#[test]
fn a_kept_copy_with_a_persons_file_stays_and_is_named() {
    let (_home, s) = home(Product::Claude);
    let (old, new) = (payload(s.product, V1), payload(s.product, V2));
    // The person changes the new plugin before the settings follow, so the way back takes it out again.
    cut(&s, install(&old), "published");
    fs::write(s.target().join("bin/readme"), b"mine").unwrap();
    let out = s.apply(install(&new), None).unwrap();
    let person = out.recovered.unwrap();
    assert_eq!(fs::read(person.join("next/bin/readme")).unwrap(), b"mine");
    assert_eq!(out.kept, std::slice::from_ref(&person));
    for _ in 0..4 {
        s.apply(Action::Uninstall, None).unwrap();
        cut(&s, install(&new), "armed");
        let out = s.apply(install(&new), None).unwrap();
        assert_eq!(out.kept, std::slice::from_ref(&person));
    }
    assert_eq!(fs::read(person.join("next/bin/readme")).unwrap(), b"mine");
    assert_eq!(copies(&s, "reverted-").len(), 3);
}

#[test]
fn a_change_that_a_cut_step_took_away_is_named() {
    let (_home, s) = home(Product::Antigravity);
    update(&s, 0);
    fs::write(s.target().join("extra"), b"mine").unwrap();
    let new = payload(s.product, V3);
    cut(&s, force(&new), "published");
    let out = s.apply(install(&new), None).unwrap();
    let done = out.recovered.unwrap();
    assert!(done.join("previous/extra").exists());
    assert_eq!(out.kept, [done]);
    assert_eq!(out.changed, ["extra"]);
}
