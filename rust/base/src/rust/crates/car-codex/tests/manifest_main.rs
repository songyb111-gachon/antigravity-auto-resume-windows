//! Only the registered package's own application may move the desktop main.
#[path = "support/desktop.rs"]
mod desktop;
#[path = "support/package_looks.rs"]
mod package_looks;

use car_codex::{pairing, system::PackageRecord};
use desktop::{Stand, home, main_path, row};
use std::{fs, path::PathBuf};

struct Scratch(PathBuf);
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn only_the_store_application_is_a_main_after_a_move() {
    let _guard = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let scratch = Scratch(home());
    let root = scratch
        .0
        .join(r"WindowsApps\OpenAI.Codex_26.1229.1.0_x64__2p2nqsd0c76g0");
    let manifest = root.join("AppxManifest.xml");
    let image = |path: &str| {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, []).unwrap();
        file.to_str().unwrap().to_owned()
    };
    let original = image(r"app\ChatGPT.exe");
    let engine = image(r"app\resources\codex.exe");
    let moved = image(r"desktop\bin\New & Better.exe");
    let renamed = image(r"desktop\bin\Codex.exe");
    let helper = image(r"app\BrowserHost.exe");
    let deep = image(r"app\plugins\extension-host.exe");
    let package = PackageRecord {
        name: "OpenAI.Codex".into(),
        root: root.to_str().unwrap().into(),
        from_store: true,
    };
    let write = |entries: &str| {
        // Each mutation simulates a fresh installation. A real package
        // version never replaces its own manifest in place.
        pairing::reset();
        fs::write(
            &manifest,
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
          <Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
            <Identity Name="OpenAI.Codex" />
            <!-- <Application Id="App" Executable="app\BrowserHost.exe" /> -->
            <Applications>{entries}</Applications>
          </Package>"#
            ),
        )
        .unwrap();
    };
    let mut stand = Stand::new(vec![], &[]);
    stand.packages = Some(vec![package.clone()]);
    let is_main = |stand: &Stand, path: &str, family: bool| {
        let rows = [
            row(10, 1, path, 100, family),
            row(20, 10, &engine, 200, true),
        ];
        pairing::server_engines(stand, &rows).ok() == Some(vec![engine.clone()])
    };
    write(r#"<Application Id="App" Executable="app\ChatGPT.exe"/>"#);
    assert!(is_main(&stand, &original, true));
    assert!(!is_main(&stand, &original, false), "no package family");
    let entry = r#"<Application Executable='desktop\bin\New &amp; Better.exe' Id='App'>
        <Extensions><Extension Executable="app\plugins\extension-host.exe"/></Extensions>
        </Application>"#;
    write(entry);
    assert!(is_main(&stand, &moved, true));
    stand.rows = vec![
        row(10, 1, &moved, 100, true),
        row(20, 10, &engine, 200, true),
    ];
    stand.set_lock("thread.lock", vec![(20, 200)]);
    let paired = pairing::desktop_pair(&stand, &stand.rows, &engine, None, false, None).unwrap();
    assert_eq!(
        pairing::conversation_writer(&stand, &stand.rows, &paired, "thread.lock")
            .unwrap()
            .0
            .as_ref(),
        Some(&engine)
    );

    // The same application in two installed builds. No database holder
    // can choose a main globally or transfer this proof to the other tree.
    let second = root.with_file_name("OpenAI.Codex_26.1229.2.0_arm64__2p2nqsd0c76g0");
    fs::create_dir_all(second.join(r"desktop\bin")).unwrap();
    fs::copy(&manifest, second.join("AppxManifest.xml")).unwrap();
    let other = second.join(r"desktop\bin\New & Better.exe");
    fs::write(&other, []).unwrap();
    stand.packages = Some(vec![
        package.clone(),
        PackageRecord {
            root: second.to_str().unwrap().into(),
            ..package.clone()
        },
    ]);
    stand
        .rows
        .push(row(30, 1, other.to_str().unwrap(), 120, true));
    stand.rows.push(row(40, 30, &engine, 210, true));
    stand.elapsed += 3;
    pairing::forget_inventory();
    assert_eq!(pairing::app_mains(&stand, &stand.rows).unwrap().len(), 2);
    assert!(pairing::server_engines(&stand, &stand.rows).is_err());
    assert!(pairing::app_running(&stand, &stand.rows).unwrap());
    assert_eq!(
        pairing::conversation_writer(&stand, &stand.rows, &paired, "thread.lock")
            .unwrap()
            .0
            .as_ref(),
        Some(&engine)
    );
    stand.set_lock("thread.lock", vec![(40, 210)]);
    assert!(pairing::conversation_writer(&stand, &stand.rows, &paired, "thread.lock").is_err());
    stand.packages = Some(vec![package.clone()]);
    assert!(!is_main(&stand, &moved, false));
    for path in [
        &original,
        &helper,
        &deep,
        &engine,
        &main_path("26.1229.1.0").replace(r"app\ChatGPT.exe", r"desktop\bin\New & Better.exe"),
    ] {
        assert!(!is_main(&stand, path, true), "{path}");
    }
    write(r#"<Application Id="App" Executable="desktop\bin\Codex.exe"/>"#);
    assert!(is_main(&stand, &renamed, true));
    assert!(!pairing::engine_row(
        &stand,
        &row(10, 1, &renamed, 100, true)
    ));
    assert_eq!(
        pairing::package_engines(&stand).unwrap(),
        std::slice::from_ref(&engine)
    );
    // A helper in the main image must not get a second chance as a renamed writer.
    stand.rows = vec![
        row(10, 1, &renamed, 100, true),
        row(11, 10, &renamed, 110, true),
    ];
    stand.signed_engines.push(renamed.clone());
    *stand.holders.lock().unwrap() = vec![11];
    let lock = scratch.0.join(r"thread-writer-locks\thread.lock");
    let lock = lock.to_str().unwrap();
    stand.set_lock(lock, vec![(11, 110)]);
    let live = car_codex::system::System::process_identity(&stand, &10.into()).unwrap();
    assert!(
        pairing::conversation_writer(&stand, &stand.rows, &live, lock)
            .unwrap()
            .0
            .is_none()
    );
    let conflict = format!(r#"{entry}<Application Id="Other" Executable="app\BrowserHost.exe"/>"#);
    write(&conflict);
    assert!(is_main(&stand, &moved, true));
    assert!(!is_main(&stand, &helper, true));
    for bad in [
        conflict.replace("Id='App'", "Id='Another'"),
        entry.replace("desktop", r"app\..\desktop"),
        entry.replace("Application ", "Extension "),
        entry.replace("Application ", "Application xmlns='urn:another' "),
        entry.replace("desktop", r"C:\desktop"),
        entry.replace(" Id='App'", ""),
        format!("{entry}<"),
    ] {
        write(&bad);
        assert!(!is_main(&stand, &moved, true), "{bad}");
    }
    write(entry);
    for packages in [
        vec![],
        vec![PackageRecord {
            from_store: false,
            ..package.clone()
        }],
        vec![PackageRecord {
            name: "Other".into(),
            ..package.clone()
        }],
        vec![PackageRecord {
            root: package.root.replace("2p2nqsd0c76g0", "other"),
            ..package.clone()
        }],
    ] {
        pairing::reset();
        stand.packages = Some(packages);
        assert!(!is_main(&stand, &moved, true));
    }
    stand.packages = Some(vec![package]);
    pairing::reset();
    fs::write(&manifest, vec![b' '; 1024 * 1024 + 1]).unwrap();
    assert!(!is_main(&stand, &moved, true));

    // An empty registration cannot prove even the historical place.
    let app = main_path("26.1229.1.0");
    let mut stand = Stand::new(vec![row(10, 1, &app, 100, true)], &[]);
    stand.packages = Some(vec![]);
    assert!(pairing::app_mains(&stand, &stand.rows).unwrap().is_empty());
}
