//! Application entries supplied for OpenAI.Codex 26.1218.6710.0.
use super::{PackageRecord, SERIAL, Scratch, Stand, fs, home, pairing, row};
use car_platform::appxstatus::application_executable;
use std::path::Path;

const APPLICATIONS: &str = r#"<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
<Applications>
  <Application Id="App" Executable="app/ChatGPT.exe"/>
  <Application Id="Skydive" Executable="app/ChatGPT.exe"/>
  <Application Id="CodexChromeNativeHost" Executable="app\resources\plugins\openai-bundled\plugins\chrome\extension-host\windows\x64\extension-host.exe"/>
  <Application Id="CodexCoreCommandRunner" Executable="app/resources/codex-command-runner.exe"/>
</Applications>
</Package>"#;

fn manifest(path: &str) -> String {
    APPLICATIONS.replace("app/ChatGPT.exe", path)
}

fn install(parent: &Path, version: &str, path: &str) -> PackageRecord {
    let root = parent.join(format!(
        r"WindowsApps\OpenAI.Codex_{version}_x64__2p2nqsd0c76g0"
    ));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("AppxManifest.xml"), manifest(path)).unwrap();
    PackageRecord {
        name: "OpenAI.Codex".into(),
        root: root.to_str().unwrap().into(),
        from_store: true,
    }
}

fn fixture(parent: &Path, path: &str) -> Stand {
    let package = install(parent, "26.1218.6710.0", path);
    let main = format!(r"{}\{}", package.root, path.replace('/', "\\"));
    let server = format!(r"{}\app\resources\codex.exe", package.root);
    let mut stand = Stand::new(
        vec![
            row(10, 1, &main, 100, true),
            row(11, 10, &main, 110, true),
            row(20, 11, &server, 120, true),
            row(21, 10, &server, 130, true),
            row(
                30,
                1,
                &format!(r"{}\app\resources\codex-command-runner.exe", package.root),
                140,
                true,
            ),
        ],
        &[20],
    );
    stand.native = Some(parent.to_str().unwrap().into());
    stand.packages = Some(vec![package]);
    stand.set_lock("thread.lock", vec![(20, 120)]);
    stand
}

fn look(stand: &Stand) {
    pairing::forget_inventory();
    let rows = pairing::inventory(stand).unwrap();
    let engine = format!(
        r"{}\app\resources\codex.exe",
        stand.packages.as_ref().unwrap()[0].root
    );
    assert!(pairing::app_running(stand, &rows).unwrap());
    let mut seen = Default::default();
    let app = pairing::bind_desktop(
        stand,
        &rows,
        &engine,
        stand.native.as_deref().unwrap(),
        false,
        &mut seen,
    )
    .unwrap();
    car_codex::layout::snapshot(stand, Some(&rows), Some(&engine), Some(&seen));
    let writer = pairing::conversation_writer(stand, &rows, &app, "thread.lock")
        .unwrap()
        .0;
    assert_eq!(writer.as_deref(), Some(engine.as_str()));
}

#[test]
fn ordinary_looks_never_ask_about_packages() {
    let _guard = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let scratch = Scratch(home());
    let mut stand = fixture(&scratch.0, "app/ChatGPT.exe");
    for n in 0..1000 {
        stand.elapsed = n * 30;
        look(&stand);
        assert_eq!(*stand.questions.lock().unwrap(), [0; 4], "look {n}");
    }
}

#[test]
fn a_deeper_bundled_engine_needs_no_package_look() {
    let _guard = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let scratch = Scratch(home());
    let mut stand = fixture(&scratch.0, "app/ChatGPT.exe");
    let root = &stand.packages.as_ref().unwrap()[0].root;
    let server = format!(r"{root}\app\resources\bin\Codex.exe");
    stand.rows.truncate(2);
    stand.rows.push(row(20, 11, &server, 120, true));
    assert_eq!(
        pairing::server_engines(&stand, &stand.rows).unwrap(),
        [server]
    );
    assert_eq!(*stand.questions.lock().unwrap(), [0; 4]);
}

#[test]
fn an_unknown_version_does_not_delay_the_next_one() {
    let _guard = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let scratch = Scratch(home());
    let mut stand = fixture(&scratch.0, "desktop/New.exe");
    stand.packages = Some(vec![]);
    for at in [0, 3, 9, 21] {
        stand.elapsed = at;
        assert!(pairing::app_mains(&stand, &stand.rows).unwrap().is_empty());
    }
    let next = install(&scratch.0, "26.1229.1.0", "other/New.exe");
    stand.rows = vec![row(
        90,
        1,
        &format!(r"{}\other\New.exe", next.root),
        200,
        true,
    )];
    stand.packages = Some(vec![next]);
    stand.elapsed = 24;
    assert_eq!(pairing::app_mains(&stand, &stand.rows).unwrap().len(), 1);
    assert_eq!(stand.questions.lock().unwrap()[..2], [5, 1]);
}

#[test]
fn a_signer_check_does_not_parse_the_same_manifest_again() {
    let _guard = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let scratch = Scratch(home());
    let stand = fixture(&scratch.0, "desktop/New.exe");
    look(&stand);
    assert!(!pairing::app_signed_by(&stand, "unrelated"));
    assert_eq!(stand.questions.lock().unwrap()[1], 1);
}

#[test]
fn moved_looks_keep_the_entry_across_inventories() {
    let _guard = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    for path in ["desktop/ChatGPT.exe", "app/New.exe", "desktop/bin/New.exe"] {
        let scratch = Scratch(home());
        let mut stand = fixture(&scratch.0, path);
        for n in 0..if path == "desktop/bin/New.exe" {
            1000
        } else {
            2
        } {
            stand.elapsed = n * 30;
            look(&stand);
            let questions = *stand.questions.lock().unwrap();
            assert_eq!(
                questions[..3],
                [1 + (n / 120) as usize, 1, 0],
                "{path} look {n}"
            );
        }
    }
}

#[test]
fn missing_records_and_unreadable_manifests_back_off_then_recover() {
    let _guard = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    for failure in ["empty", "error", "manifest"] {
        let scratch = Scratch(home());
        let mut stand = fixture(&scratch.0, "desktop/New.exe");
        let records = stand.packages.clone();
        let file = Path::new(&records.as_ref().unwrap()[0].root).join("AppxManifest.xml");
        match failure {
            "empty" => stand.packages = Some(Vec::new()),
            "error" => stand.packages = None,
            _ => fs::write(&file, "<").unwrap(),
        }
        let due = [0, 3, 9, 21, 45, 93, 189, 381, 765, 1365];
        for (i, at) in due.into_iter().enumerate() {
            if i != 0 {
                stand.elapsed = at - 1;
                pairing::forget_inventory();
                assert!(pairing::app_mains(&stand, &stand.rows).unwrap().is_empty());
                assert_eq!(
                    stand.questions.lock().unwrap()[0],
                    i,
                    "{failure} before {at}"
                );
            }
            stand.elapsed = at;
            pairing::forget_inventory();
            assert!(pairing::app_mains(&stand, &stand.rows).unwrap().is_empty());
            assert_eq!(
                stand.questions.lock().unwrap()[0],
                i + 1,
                "{failure} at {at}"
            );
        }
        stand.packages = records;
        fs::write(file, manifest("desktop/New.exe")).unwrap();
        stand.elapsed = 1965;
        look(&stand);
        let questions = *stand.questions.lock().unwrap();
        assert_eq!(
            questions[..2],
            [11, if failure == "manifest" { 11 } else { 1 }]
        );
    }
}

#[test]
fn a_new_folder_refreshes_records_but_keeps_the_previous_image() {
    let _guard = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let scratch = Scratch(home());
    let mut stand = fixture(&scratch.0, "desktop/New.exe");
    look(&stand);
    let next = install(&scratch.0, "26.1229.1.0", "other/New.exe");
    stand.rows.push(row(
        90,
        1,
        &format!(r"{}\other\New.exe", next.root),
        200,
        true,
    ));
    stand.packages.as_mut().unwrap().push(next);
    for (at, count) in [(2, 1), (3, 2), (10, 2)] {
        stand.elapsed = at;
        pairing::forget_inventory();
        assert_eq!(
            pairing::app_mains(&stand, &stand.rows).unwrap().len(),
            count
        );
        assert_eq!(stand.questions.lock().unwrap()[..2], [count, count]);
    }
}

#[test]
fn application_aliases_and_resource_helpers() {
    for path in [
        "app/ChatGPT.exe",
        "desktop/ChatGPT.exe",
        "app/New.exe",
        "desktop/bin/New.exe",
    ] {
        assert_eq!(
            application_executable(&manifest(path)),
            Some(path.replace('/', "\\"))
        );
    }
    let aliases = APPLICATIONS.replace("Id=\"App\"", "Id=\"Other\"").replacen(
        "app/ChatGPT.exe",
        r"APP\chatgpt.exe",
        1,
    );
    assert!(
        application_executable(&aliases)
            .unwrap()
            .eq_ignore_ascii_case(r"app\chatgpt.exe")
    );
    let split = aliases.replace("app/ChatGPT.exe", "app/Other.exe");
    assert_eq!(application_executable(&split), None);
    let explicit = split.replace("Id=\"Skydive\"", "Id=\"App\"");
    assert_eq!(
        application_executable(&explicit),
        Some(r"app\Other.exe".into())
    );
    assert_eq!(
        application_executable(&manifest("app/RESOURCES/host.exe")),
        None
    );
    assert_eq!(
        application_executable(&manifest("app/resources2/UI.exe")),
        Some(r"app\resources2\UI.exe".into())
    );
}
