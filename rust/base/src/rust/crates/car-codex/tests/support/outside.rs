//! Outside writers must prove a relationship separate from their writer lock.
use super::{
    THREAD,
    desktop::{Stand, main_path, row},
};
use car_codex::{system::System, transport::Backend};
use car_machine::json::Value;
use std::{path::Path, sync::Arc};

pub fn check(home: &Path, path: &str) {
    let renamed = home.join("writer.exe");
    std::fs::copy(path, &renamed).unwrap();
    let renamed = renamed.to_string_lossy();
    let main = main_path("26.1218.6710.0");
    let ide = home.join(r".vscode\extensions\openai.chatgpt-1\writer.exe");
    std::fs::create_dir_all(ide.parent().unwrap()).unwrap();
    std::fs::copy(path, &ide).unwrap();
    let ide = ide.to_string_lossy();
    let mut failures = vec![];
    let mut cached = None;
    for (case, expected) in [
        ("service", true),
        ("renamed IDE", false),
        ("untrusted main", false),
        ("broker", true),
        ("two servers", true),
        ("renamed", true),
        ("package and databases", true),
        ("other account", false),
        ("other session", false),
        ("low integrity", false),
        ("wrong main", false),
        ("writable", false),
        ("no lock", false),
        ("two holders", false),
        ("reused", false),
        ("impostor", false),
        ("unrelated cli", false),
        ("competing database", false),
        ("no database", false),
        ("second main", false),
        ("different home", false),
        ("own helper", false),
        ("new process", false),
        ("changed main", false),
    ] {
        let package = matches!(
            case,
            "package and databases" | "competing database" | "no database"
        );
        let image = if case == "renamed IDE" {
            ide.as_ref()
        } else if package || case == "renamed" {
            renamed.as_ref()
        } else {
            path
        };
        let parent = if package {
            10
        } else if case == "broker" {
            33
        } else if case == "own helper" {
            4242
        } else {
            1
        };
        // The app starts its own writer, any other may have been there first.
        let since = if package { 105 } else { 90 };
        let mut rows = vec![
            row(10, 1, &main, 100, true),
            row(20, parent, image, since, package),
        ];
        if case == "broker" {
            rows[1] = row(20, 33, image, 130, false);
            rows.push(row(33, 10, r"C:\broker.exe", 110, false));
        }
        if case == "two servers" {
            rows.push(row(21, 10, path, 110, false));
        }
        if case == "second main" {
            rows.push(row(40, 1, &main, 120, true));
        }
        let mut stand = Stand::new(
            rows,
            match case {
                "competing database" => &[20, 21],
                "no database" => &[],
                "two servers" => &[21],
                _ => &[20],
            },
        );
        if case == "competing database" {
            stand.rows.push(row(21, 1, path, 110, false));
        }
        if case != "impostor" {
            stand.signed_engines.push(image.into());
        }
        if !package && case != "unrelated cli" {
            stand.client_listener = Some((if case == "wrong main" { 11 } else { 10 }, 20));
        }
        if case == "renamed" {
            stand.unlisted = Some(20);
        }
        if matches!(case, "other account" | "other session" | "low integrity") {
            stand.refused = Some(20);
        }
        if case == "untrusted main" {
            stand.refused = Some(10);
        }
        stand.profile = Some(home.to_string_lossy().into_owned());
        stand.writable = case == "writable";
        let lock = if case == "different home" {
            home.join("another home.lock")
        } else {
            home.join("thread-writer-locks")
                .join(format!("{THREAD}.lock"))
        };
        stand.set_lock(
            &lock.to_string_lossy(),
            match case {
                "no lock" => vec![],
                "two holders" => vec![(20, 90), (21, 110)],
                "reused" => vec![(20, 91)],
                "broker" => vec![(20, 130)],
                _ => vec![(20, since)],
            },
        );
        if case == "changed main" {
            *stand.switch.lock().unwrap() = Some((10, row(10, 1, &main, 101, true)));
        }
        if case == "new process" {
            *stand.switch.lock().unwrap() = Some((20, row(20, 1, image, 91, false)));
        }
        let app = stand.process_identity(&10.into()).unwrap();
        let stand = Arc::new(stand);
        let mut backend = if image == path { cached.take() } else { None }.unwrap_or_else(|| {
            Backend::new(stand.clone(), &home.to_string_lossy(), image, true, "1")
        });
        backend.system = stand.clone();
        let answer = backend.loaded(THREAD, &app).unwrap();
        if (answer == "loaded") != expected || answer == "notLoaded" {
            failures.push((case, answer));
        }
        if !matches!(case, "new process" | "changed main")
            && (backend.recovery_identity(Some(THREAD)).unwrap() != Value::Null) != expected
        {
            failures.push((case, "identity"));
        }
        if image == path {
            cached = Some(backend);
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[derive(Debug)]
struct NoLinks;
impl car_config::Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

pub fn discovery(home: &Path, current: &str) {
    let lock = home
        .join("thread-writer-locks")
        .join(format!("{THREAD}.lock"))
        .to_string_lossy()
        .into_owned();
    let writer = home.join("writer.exe").to_string_lossy().into_owned();
    let main = main_path("26.1218.6710.0");
    let mut stand = Stand::new(
        vec![row(10, 1, &main, 100, true), row(20, 1, &writer, 90, false)],
        &[20],
    );
    stand.signed_engines = vec![writer.clone(), current.into()];
    stand.client_listener = Some((10, 20));
    stand.unlisted = Some(20);
    let os = car_config::Os::here(false, Arc::new(NoLinks));
    let choose = |hint: Option<&str>, explicit: Option<&str>, pass: bool| {
        car_codex::compat::probes::discover_for_recovery(
            (&stand, &home.to_string_lossy()),
            explicit,
            &|_| {
                if pass {
                    Ok(())
                } else {
                    Err("incompatible".into())
                }
            },
            hint,
            &|_| None,
            &os,
        )
        .0
        .ok()
        .map(|s| s.to_lowercase())
    };
    let expected = writer.to_lowercase();
    assert_eq!(
        choose(Some(&expected), None, true),
        None,
        "a stale hint is no proof"
    );
    stand.set_lock(&lock, vec![(20, 90)]);
    assert_eq!(
        choose(None, None, true),
        Some(expected.clone()),
        "cold start"
    );
    assert_eq!(
        choose(Some(&expected), None, true),
        Some(expected.clone()),
        "moved"
    );
    assert_eq!(
        choose(Some(&expected), Some(current), true),
        Some(current.to_lowercase())
    );
    assert_eq!(choose(None, None, false), None);
    stand.set_lock(&lock, vec![(20, 90), (30, 110)]);
    assert_eq!(choose(None, None, true), None);
    stand.set_lock(&lock, vec![(20, 90)]);
    let stand = Arc::new(stand);
    let mut backend = Backend::new(stand, &home.to_string_lossy(), current, false, "1");
    assert_eq!(
        backend.recovery_identity(Some(THREAD)).unwrap(),
        Value::Null
    );
    assert_eq!(backend.served_elsewhere, vec![expected.clone()]);
    assert_eq!(backend.recovery_identity(None).unwrap(), Value::Null);
    assert_eq!(backend.served_elsewhere, vec![expected]);
}

pub fn refreshed_descendants(home: &Path, current: &str, updated: &str) {
    let main = main_path("26.1218.6710.0");
    let desktop = |running: bool| {
        let mut rows = vec![
            row(10, 1, &main, 100, true),
            row(20, 10, current, 110, false),
        ];
        if running {
            rows.push(row(21, 10, updated, 120, false));
        }
        let mut stand = Stand::new(rows, &[20]);
        stand.signed_engines = vec![current.into(), updated.into()];
        if running {
            let lock = home
                .join("thread-writer-locks")
                .join(format!("{THREAD}.lock"));
            stand.set_lock(&lock.to_string_lossy(), vec![(21, 120)]);
        }
        Arc::new(stand)
    };
    let mut backend = Backend::new(desktop(true), &home.to_string_lossy(), current, false, "1");
    let app = backend.app_identity().unwrap().unwrap();
    assert_eq!(backend.loaded(THREAD, &app).unwrap(), "unknown");
    assert_eq!(backend.served_elsewhere, [updated]);
    assert_eq!(backend.app_identity().unwrap(), Some(app.clone()));
    assert_eq!(backend.served_elsewhere, [updated]);
    backend.system = desktop(false);
    car_codex::pairing::forget_inventory();
    assert!(Path::new(updated).is_file());
    assert_eq!(backend.app_identity().unwrap(), Some(app));
    assert!(
        backend.served_elsewhere.is_empty(),
        "stopped descendant survived the new inventory"
    );
}
