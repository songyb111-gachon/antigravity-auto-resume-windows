use super::*;
use car_codex::pairing;
use car_codex::system::{System, object};
use car_machine::json::Value;
use std::path::Path;

pub fn check(home: &Path, path: &str, updated: &str) {
    let first = main_path("26.1201.0.0");
    let next = main_path("26.1229.0.0").replace("_x64_", "_arm64_");
    let lock = home.join(format!(r"thread-writer-locks\{THREAD}.lock"));
    let lock = lock.to_str().unwrap();
    let home = home.to_str().unwrap();
    let mut rows = vec![row(10, 1, &first, 100, true), row(20, 10, path, 120, true)];
    let setup = |rows: Vec<Value>| {
        let mut stand = Stand::new(rows, &[20]);
        stand.signed_engines = vec![path.into(), updated.into()];
        let stand = Arc::new(stand);
        let backend = Backend::new(stand.clone(), home, path, false, "test");
        (stand, backend)
    };
    let app = |stand: &Stand, pid: i64| {
        let mut live = stand
            .process_identity(&pid.into())
            .unwrap()
            .into_object()
            .unwrap();
        live.insert("server".into(), Value::Null);
        Value::Object(live)
    };
    let (one, mut backend) = setup(rows.clone());
    one.set_lock(lock, vec![(20, 120)]);
    assert_eq!(backend.recovery_identity(None).unwrap(), app(&one, 10));
    assert_eq!(backend.loaded(THREAD, &app(&one, 10)).unwrap(), "loaded");

    rows.extend([
        row(30, 1, &next, 150, true),
        row(31, 30, &next, 160, true),
        row(40, 31, path, 170, true),
        row(41, 31, updated, 180, true),
        row(50, 1, path, 200, false),
    ]);
    let (stand, mut backend) = setup(rows.clone());
    let selected = app(&stand, 30);
    stand.set_lock(lock, vec![(40, 170)]);
    assert!(pairing::app_running(&*stand, &rows).unwrap());
    assert!(pairing::server_engines(&*stand, &rows).is_err());
    assert_eq!(backend.recovery_identity(None).unwrap(), Value::Null);
    assert_eq!(backend.recovery_identity(Some(THREAD)).unwrap(), selected);
    assert_eq!(backend.loaded(THREAD, &selected).unwrap(), "loaded");
    assert_eq!(backend.loaded(THREAD, &app(&stand, 10)).unwrap(), "unknown");
    stand.set_lock(lock, vec![(20, 120)]);
    assert_eq!(backend.loaded(THREAD, &selected).unwrap(), "unknown");
    assert_eq!(
        backend.recovery_identity(Some(THREAD)).unwrap(),
        app(&stand, 10)
    );
    for users in [
        vec![],
        vec![(20, 120), (40, 170)],
        vec![(50, 200)],
        vec![(99, 100)],
        vec![(40, 171)],
    ] {
        stand.set_lock(lock, users);
        assert_eq!(
            backend.recovery_identity(Some(THREAD)).unwrap(),
            Value::Null
        );
        assert_eq!(backend.loaded(THREAD, &selected).unwrap(), "unknown");
    }
    stand.set_lock(lock, vec![(40, 170)]);
    *stand.switch.lock().unwrap() = Some((
        30,
        object(vec![
            ("pid", 30.into()),
            ("created", 151.into()),
            ("path", next.to_lowercase().as_str().into()),
        ]),
    ));
    assert_eq!(
        backend.recovery_identity(Some(THREAD)).unwrap(),
        Value::Null
    );
    stand.set_lock(lock, vec![(41, 180)]);
    assert_eq!(
        backend.recovery_identity(Some(THREAD)).unwrap(),
        Value::Null
    );
    assert_eq!(backend.served_elsewhere, vec![updated.to_owned()]);
    // A remains discoverable in bin even though the second main owns the lock.
    let ordinary = Path::new(home).join(r"OpenAI\Codex\bin\abc\codex.exe");
    std::fs::create_dir_all(ordinary.parent().unwrap()).unwrap();
    std::fs::write(&ordinary, []).unwrap();
    let config = car_config::Os::here(false, Arc::new(NoLinks));
    let choose = |previous| {
        car_codex::compat::probes::discover_for_recovery(
            (stand.as_ref(), home),
            None,
            &|_| Ok(()),
            previous,
            &|name| (name == "LOCALAPPDATA").then(|| home.to_owned()),
            &config,
        )
        .0
        .unwrap()
        .to_lowercase()
    };
    assert_eq!(choose(None), ordinary.to_string_lossy().to_lowercase());
    let hint = backend.served_elsewhere[0].to_lowercase();
    let chosen = choose(Some(&hint));
    assert_eq!(chosen, hint);
    assert_eq!(choose(Some(updated)), hint);
    assert_eq!(choose(Some(&hint.replace('\\', "/"))), hint);
    // Keep this backend and its actual hint across both rediscoveries.
    let again = || {
        car_codex::compat::probes::recorded_recovery(
            (stand.as_ref(), home),
            None,
            |_: &str| (Ok(()), Value::Null),
            Some((&hint, backend.writer_for(&hint))),
            &|name| (name == "LOCALAPPDATA").then(|| home.to_owned()),
            &config,
        )
        .0
        .0
        .unwrap()
        .to_lowercase()
    };
    let folder = Path::new(home).join("thread-writer-locks");
    let unrelated = folder.join("0a1b2c3d-0001-7000-8000-000000000002.lock");
    std::fs::write(&unrelated, []).unwrap();
    stand.set_lock(&unrelated.to_string_lossy(), vec![(20, 120)]);
    let mixed = again();
    stand.set_lock(&unrelated.to_string_lossy(), vec![]);
    for i in 0..257 {
        std::fs::write(folder.join(format!("other-{i}")), []).unwrap();
    }
    let full = again();
    assert_eq!([mixed, full], [hint.clone(), hint.clone()]);
    stand.set_lock(lock, vec![(41, 181)]);
    assert_eq!(again(), ordinary.to_string_lossy().to_lowercase());
    stand.set_lock(lock, vec![(41, 180)]);
    for i in 0..257 {
        std::fs::remove_file(folder.join(format!("other-{i}"))).unwrap();
    }
    // The preferred conversation closed. The only remaining lock still
    // proves the same writer, even when the ordinary executable is gone.
    stand.set_lock(lock, vec![]);
    stand.set_lock(&unrelated.to_string_lossy(), vec![(41, 180)]);
    std::fs::remove_file(lock).unwrap();
    let remaining = car_codex::compat::probes::recorded_recovery(
        (stand.as_ref(), home),
        None,
        |_| (Ok(()), Value::Null),
        Some((&hint, backend.writer_for(&hint))),
        &|_| None,
        &config,
    );
    assert_eq!(remaining.0.0.unwrap().to_lowercase(), hint);
    std::fs::write(lock, []).unwrap();
    stand.set_lock(lock, vec![(41, 180)]);
    std::fs::remove_file(unrelated).unwrap();
    let mut other = Backend::new(stand.clone(), home, updated, true, "test");
    assert_eq!(other.recovery_identity(Some(THREAD)).unwrap(), selected);
    rows.push(row(30, 1, &next, 151, true));
    let (duplicate, mut backend) = setup(rows);
    duplicate.set_lock(lock, vec![(40, 170)]);
    assert_eq!(
        backend.recovery_identity(Some(THREAD)).unwrap(),
        Value::Null
    );
}

#[derive(Debug)]
struct NoLinks;
impl car_config::Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}
