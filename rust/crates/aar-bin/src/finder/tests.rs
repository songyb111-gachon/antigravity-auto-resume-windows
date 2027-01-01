use super::*;
use std::fs;

#[test]
fn command_then_environment_and_neither_falls_through() {
    let cli = Path::new("command");
    assert_eq!(
        choice(Some(cli), Some("configured".into())).as_deref(),
        Some(cli)
    );
    assert_eq!(
        choice(None, Some("configured".into())).as_deref(),
        Some(Path::new("configured"))
    );
    assert_eq!(choice(None, Some(OsString::new())), None);
}

#[test]
fn only_the_programs_finder_selects_and_approval_is_required() {
    let scratch = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join("target/scratch");
    let root = scratch.join(format!(
        "finder-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let profile = root.join("profile");
    let state = root.join("product/config");
    let local = root.join("local");
    let folder = root.join("other");
    for dir in [&profile, &state, &folder, &local.join("agy/bin")] {
        fs::create_dir_all(dir).unwrap();
    }
    let first = local.join("agy/bin/agy.exe");
    let second = folder.join("agy.exe");
    fs::write(&second, b"test only").unwrap();
    let find = |named| {
        select(
            named,
            &state,
            &profile,
            &local,
            folder.clone().into_os_string(),
            |_, _| true,
        )
    };
    assert_eq!(find(None).unwrap().path(), second);
    fs::write(&first, b"test only").unwrap();
    assert_eq!(find(None).unwrap().path(), first);
    assert_eq!(find(Some(&second)).unwrap().path(), second);
    assert!(find(Some(&root.join("missing.exe"))).is_none());
    assert!(
        select(
            None,
            &state,
            &profile,
            &local,
            folder.clone().into_os_string(),
            approved_image
        )
        .is_none()
    );
    assert!(approved(Some(first))(&state).is_none());
}
