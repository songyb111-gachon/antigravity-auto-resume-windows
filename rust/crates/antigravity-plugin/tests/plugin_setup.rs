//! Row 13 end to end: `plugin_files`, edition switching and `remove_antigravity_plugin`.
mod support;
use antigravity_plugin::{
    RemoveOutcome, SidecarData,
    payload::{self, ADVANCED_PLUGIN_SKILL, Edition, PLUGIN_NAME, PLUGIN_SKILL},
    remove_antigravity_plugin,
};
use plug_inst::{Action, Product, Site};
use std::{
    fs::{self, File},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
use support::*;

fn junction(link: &Path, to: &Path) {
    // cmd reads a forward slash as a switch.
    let plain = |path: &Path| path.to_str().unwrap().replace('/', "\\");
    let made = hidden("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(plain(link))
        .arg(plain(to))
        .output()
        .unwrap();
    assert!(made.status.success(), "mklink /J failed: {made:?}");
}

#[test]
fn plugin_files_and_edition_switching_match_python_golden() {
    let golden: serde_json::Value = serde_json::from_slice(
        &fs::read(repo().join("rust/crates/app-antigravity/tests/golden/plugin_relay.json"))
            .unwrap(),
    )
    .unwrap();
    for (role, edition) in [
        ("standard", Edition::Standard),
        ("advanced", Edition::Advanced),
    ] {
        let expected: Vec<&str> = golden["plugin_files"][role]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(payload::plugin_files(edition), expected.as_slice());
    }
    assert!(!payload::plugin_files(Edition::Standard).contains(&ADVANCED_PLUGIN_SKILL));
    assert!(payload::plugin_files(Edition::Advanced).contains(&ADVANCED_PLUGIN_SKILL));

    let test = Scratch::new();
    let product = test.0.join("product");
    let site = Site {
        product: Product::Antigravity,
        parent: test.0.join(r".gemini\config\plugins"),
        state: test.0.join("private"),
        settings: None,
    };
    fs::create_dir_all(&product).unwrap();
    fs::create_dir_all(&site.parent).unwrap();
    fs::create_dir_all(&site.state).unwrap();
    let target = site.target();
    let relay = fs::read(RELAY).unwrap();
    let stop = fs::read(STOP).unwrap();

    // Standard -> Advanced -> Standard: the advanced skill appears and then disappears cleanly.
    let std_files = payload::payload(
        &product,
        &target,
        Edition::Standard,
        &relay,
        &stop,
        b"server",
    )
    .unwrap();
    let adv_files = payload::payload(
        &product,
        &target,
        Edition::Advanced,
        &relay,
        &stop,
        b"server",
    )
    .unwrap();
    site.apply(
        Action::Install {
            files: &std_files,
            force: false,
        },
        None,
    )
    .unwrap();
    assert!(target.join(PLUGIN_SKILL).is_file());
    assert!(!target.join(ADVANCED_PLUGIN_SKILL).exists());

    site.apply(
        Action::Install {
            files: &adv_files,
            force: false,
        },
        None,
    )
    .unwrap();
    assert!(target.join(PLUGIN_SKILL).is_file());
    assert!(target.join(ADVANCED_PLUGIN_SKILL).is_file());

    site.apply(
        Action::Install {
            files: &std_files,
            force: false,
        },
        None,
    )
    .unwrap();
    assert!(target.join(PLUGIN_SKILL).is_file());
    assert!(!target.join(ADVANCED_PLUGIN_SKILL).exists());

    // plug-inst itself rejects a standard payload smuggling the advanced skill, or an advanced
    // payload missing it.
    let mut smuggled = std_files.clone();
    smuggled.insert(
        ADVANCED_PLUGIN_SKILL.into(),
        adv_files[ADVANCED_PLUGIN_SKILL].clone(),
    );
    assert!(
        site.apply(
            Action::Install {
                files: &smuggled,
                force: true,
            },
            None,
        )
        .is_err()
    );
    let mut missing = adv_files.clone();
    missing.remove(ADVANCED_PLUGIN_SKILL);
    assert!(
        site.apply(
            Action::Install {
                files: &missing,
                force: true,
            },
            None,
        )
        .is_err()
    );
    assert!(!target.join(ADVANCED_PLUGIN_SKILL).exists());
}

#[test]
fn remove_antigravity_plugin_handles_owned_foreign_held_and_sidecar_data() {
    let golden: serde_json::Value = serde_json::from_slice(
        &fs::read(repo().join("rust/crates/app-antigravity/tests/golden/plugin_relay.json"))
            .unwrap(),
    )
    .unwrap();
    let py_cases = golden["remove_plugin"].as_array().unwrap();
    let py_case = |name: &str| {
        py_cases
            .iter()
            .find(|c| c["case"].as_str() == Some(name))
            .unwrap()
    };
    let relay = fs::read(RELAY).unwrap();
    let stop = fs::read(STOP).unwrap();

    // 1. Owned plugin + non-empty sidecar_data -> plugin removed, non-empty sidecar_data and siblings kept;
    //    then once emptied, another remove takes away the empty sidecar_data folder.
    {
        let test = Scratch::new();
        let product = test.0.join("product");
        let home = test.0.join(r".gemini\antigravity");
        let site = Site {
            product: Product::Antigravity,
            parent: test.0.join(r".gemini\config\plugins"),
            state: test.0.join("private"),
            settings: None,
        };
        fs::create_dir_all(&product).unwrap();
        fs::create_dir_all(&site.parent).unwrap();
        fs::create_dir_all(&site.state).unwrap();
        let target = site.target();
        let files = payload::payload(
            &product,
            &target,
            Edition::Advanced,
            &relay,
            &stop,
            b"server",
        )
        .unwrap();
        site.apply(
            Action::Install {
                files: &files,
                force: false,
            },
            None,
        )
        .unwrap();

        let sibling = site.parent.join("another-plugin/plugin.json");
        let cfg = test.0.join(".gemini/config/config.json");
        let data = home.join("sidecar_data").join(PLUGIN_NAME);
        for file in [&sibling, &cfg, &data.join("keep.txt")] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"keep these bytes").unwrap();
        }

        let got = remove_antigravity_plugin(&site, &home, None, &[]);
        assert!(matches!(
            got,
            RemoveOutcome::Removed {
                sidecar_data: SidecarData::Left,
                ..
            }
        ));
        assert!(!target.exists());
        assert_eq!(py_case("owned_nonempty_data")["plugin_after"], false);
        assert_eq!(py_case("owned_nonempty_data")["sidecar_data_after"], true);
        for file in [&sibling, &cfg, &data.join("keep.txt")] {
            assert_eq!(fs::read(file).unwrap(), b"keep these bytes");
        }

        fs::remove_file(data.join("keep.txt")).unwrap();
        let again = remove_antigravity_plugin(&site, &home, None, &[]);
        assert!(matches!(
            again,
            RemoveOutcome::NotInstalled {
                sidecar_data: SidecarData::Removed,
                ..
            }
        ));
        assert!(!data.exists());
        assert_eq!(py_case("missing_empty_data")["sidecar_data_after"], false);
    }

    // 2. Owned Python-installed copy (adopted via originals) + empty sidecar_data -> both removed.
    {
        let test = Scratch::new();
        let product = test.0.join("product");
        let home = test.0.join(r".gemini\antigravity");
        let site = Site {
            product: Product::Antigravity,
            parent: test.0.join(r".gemini\config\plugins"),
            state: test.0.join("private"),
            settings: None,
        };
        fs::create_dir_all(&product).unwrap();
        fs::create_dir_all(&site.parent).unwrap();
        fs::create_dir_all(&site.state).unwrap();
        let target = site.target();
        assert!(
            test.reference("standard")
                .arg(&product)
                .arg(&target)
                .status()
                .unwrap()
                .success()
        );
        let data = home.join("sidecar_data").join(PLUGIN_NAME);
        fs::create_dir_all(&data).unwrap();
        let originals = payload::originals(&product, &target).unwrap();
        let got = remove_antigravity_plugin(&site, &home, None, &originals);
        assert!(matches!(
            got,
            RemoveOutcome::Removed {
                sidecar_data: SidecarData::Removed,
                ..
            }
        ));
        assert!(!target.exists());
        assert!(!data.exists());
        assert_eq!(py_case("owned_empty_data")["plugin_after"], false);
        assert_eq!(py_case("owned_empty_data")["sidecar_data_after"], false);
    }

    // 3. Foreign folder is left in place and sidecar_data is NOT touched.
    {
        let test = Scratch::new();
        let home = test.0.join(r".gemini\antigravity");
        let site = Site {
            product: Product::Antigravity,
            parent: test.0.join(r".gemini\config\plugins"),
            state: test.0.join("private"),
            settings: None,
        };
        fs::create_dir_all(&site.state).unwrap();
        let target = site.target();
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("plugin.json"), br#"{"name":"foreign"}"#).unwrap();
        fs::write(target.join("mine.txt"), b"do not touch").unwrap();
        let data = home.join("sidecar_data").join(PLUGIN_NAME);
        fs::create_dir_all(&data).unwrap();

        let got = remove_antigravity_plugin(&site, &home, None, &[]);
        assert!(matches!(got, RemoveOutcome::Foreign { .. }));
        assert_eq!(fs::read(target.join("mine.txt")).unwrap(), b"do not touch");
        assert!(data.exists());
        assert_eq!(py_case("foreign_empty_data")["plugin_after"], true);
        assert_eq!(py_case("foreign_empty_data")["sidecar_data_after"], true);
    }

    // 4. Held file inside owned plugin: reported as Held, never forced, plugin and sidecar_data stay;
    //    releasing the handle allows the next removal to succeed cleanly.
    {
        let test = Scratch::new();
        let product = test.0.join("product");
        let home = test.0.join(r".gemini\antigravity");
        let site = Site {
            product: Product::Antigravity,
            parent: test.0.join(r".gemini\config\plugins"),
            state: test.0.join("private"),
            settings: None,
        };
        fs::create_dir_all(&product).unwrap();
        fs::create_dir_all(&site.parent).unwrap();
        fs::create_dir_all(&site.state).unwrap();
        let target = site.target();
        let files = payload::payload(
            &product,
            &target,
            Edition::Standard,
            &relay,
            &stop,
            b"server",
        )
        .unwrap();
        site.apply(
            Action::Install {
                files: &files,
                force: false,
            },
            None,
        )
        .unwrap();
        let data = home.join("sidecar_data").join(PLUGIN_NAME);
        fs::create_dir_all(&data).unwrap();

        let held = File::options()
            .read(true)
            .share_mode(0)
            .open(target.join("plugin.json"))
            .unwrap();
        let got = remove_antigravity_plugin(&site, &home, None, &[]);
        assert!(matches!(got, RemoveOutcome::Held { .. }));
        assert!(target.join("plugin.json").exists());
        assert!(data.exists());
        assert_eq!(py_case("held_winerror_32")["plugin_after"], true);
        assert_eq!(py_case("held_winerror_32")["sidecar_data_after"], true);
        drop(held);

        let retry = remove_antigravity_plugin(&site, &home, None, &[]);
        assert!(matches!(
            retry,
            RemoveOutcome::Removed {
                sidecar_data: SidecarData::Removed,
                ..
            }
        ));
        assert!(!target.exists());
        assert!(!data.exists());
    }
}

#[test]
fn remove_antigravity_plugin_leaves_sidecar_data_junction() {
    let test = Scratch::new();
    let home = test.0.join(".gemini/antigravity");
    let site = Site {
        product: Product::Antigravity,
        parent: test.0.join(r".gemini\config\plugins"),
        state: test.0.join("private"),
        settings: None,
    };
    fs::create_dir_all(&site.state).unwrap();
    let outside = test.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    let sidecar_root = home.join("sidecar_data");
    fs::create_dir_all(&sidecar_root).unwrap();
    let link = sidecar_root.join(PLUGIN_NAME);
    junction(&link, &outside);

    let got = remove_antigravity_plugin(&site, &home, None, &[]);
    assert!(matches!(
        got,
        RemoveOutcome::NotInstalled {
            sidecar_data: SidecarData::Left,
            ..
        }
    ));
    assert!(link.exists() && outside.exists());
    fs::remove_dir(&link).unwrap();
}

#[test]
fn what_stands_in_the_way_is_told_apart() {
    let test = Scratch::new();
    let product = test.0.join("product");
    let home = test.0.join(r".gemini\antigravity");
    let site = Site {
        product: Product::Antigravity,
        parent: test.0.join(r".gemini\config\plugins"),
        state: test.0.join("private"),
        settings: None,
    };
    for folder in [&product, &site.parent, &site.state] {
        fs::create_dir_all(folder).unwrap();
    }
    let target = site.target();
    let files = payload::payload(
        &product,
        &target,
        Edition::Standard,
        b"relay",
        b"stop",
        b"server",
    )
    .unwrap();
    let install = || {
        let action = Action::Install {
            files: &files,
            force: false,
        };
        site.apply(action, None).unwrap()
    };
    install();
    let index = target.join(".resume-files.json");
    let listed = fs::read(&index).unwrap();
    let foreign = |what: &str| {
        let got = remove_antigravity_plugin(&site, &home, None, &[]);
        assert!(
            matches!(got, RemoveOutcome::Foreign { .. }),
            "{what}: {got:?}"
        );
        assert!(target.join("plugin.json").exists());
    };
    fs::remove_file(&index).unwrap();
    foreign("no file list");
    fs::write(&index, b"{").unwrap();
    foreign("a broken file list");
    fs::write(&index, &listed).unwrap();
    fs::write(target.join("notes~"), b"mine").unwrap();
    foreign("a person's file with a name no release has");
    fs::remove_file(target.join("notes~")).unwrap();

    // A second setup holds the lock, and no program holds the plugin.
    let lock = File::options()
        .write(true)
        .share_mode(0)
        .open(site.state.join("publisher.lock"))
        .unwrap();
    let got = remove_antigravity_plugin(&site, &home, None, &[]);
    assert!(matches!(got, RemoveOutcome::Busy), "{got:?}");
    drop(lock);
    let got = remove_antigravity_plugin(&site, &home, None, &[]);
    assert!(matches!(got, RemoveOutcome::Removed { .. }), "{got:?}");
}
