use super::*;

fn trusted() -> Trust {
    Trust::fixture(|path, _| {
        let name = path.file_name()?.to_str()?;
        Some(Some(("Google LLC".into(), name.into())))
    })
}
#[test]
fn version_block() {
    let mut block = [0u8; 52];
    block[..4].copy_from_slice(&0xFEEF04BDu32.to_le_bytes());
    assert_eq!(win::fixed_version(&block), None);
    block[8..16].copy_from_slice(&[2, 0, 1, 0, 0, 0, 3, 0]);
    assert_eq!(win::fixed_version(&block).as_deref(), Some("1.2.3"));
    block[12] = 4;
    assert_eq!(win::fixed_version(&block).as_deref(), Some("1.2.3.4"));
    assert_eq!(win::fixed_version(&block[..51]), None);
    block[0] = 0;
    assert_eq!(win::fixed_version(&block), None);
}

#[test]
fn version_held() {
    let h = Home::new();
    let path = h.0.join("Programs/Antigravity/Antigravity.exe");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let notepad =
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\notepad.exe");
    let version = win::file_version(&notepad).unwrap();
    assert!(matches!(version.split('.').count(), 3 | 4));
    fs::copy(notepad, &path).unwrap();
    // Windows can report a different major version for the System32 path.
    // Compare the held reading with the version at the same fixture path.
    let version = win::file_version(&path).unwrap();
    let choice = discover_held(&Snapshot(HashMap::new()), &trusted(), &h.0);
    assert_eq!(choice.installation(), &Installation::Default(path.clone()));
    assert!(fs::rename(&path, h.0.join("other.exe")).is_err());
    assert_eq!(choice.file_version(), Some(version));
    drop(choice);
    fs::write(&path, helper()).unwrap();
    let empty = discover_held(&Snapshot(HashMap::new()), &trusted(), &h.0);
    assert_eq!(empty.installation(), &Installation::Default(path));
    assert_eq!(empty.file_version(), None);
}

#[test]
fn discovery() {
    let h = Home::new();
    let trusted = trusted();
    let default = h.copy("Programs/Antigravity/Antigravity.exe");
    let extra = h.copy("custom/ANTIGRAVITY.exe");
    assert_eq!(
        discover(&selected(&[]), &trusted, &h.0),
        Installation::Default(default.clone())
    );
    let a = h.tree("a", &[&extra], &[]);
    let b = h.tree("b", &[&extra], &[]);
    let snap = selected(&[&a, &b]);
    assert_eq!(
        discover(&snap, &trusted, &h.0),
        Installation::Running(extra)
    );
    assert_eq!(
        discover(&snap, &Trust::default(), &h.0),
        Installation::Unknown
    );
    let c = h.tree("c", &[&default], &[]);
    assert_eq!(
        discover(&selected(&[&a, &b, &c]), &trusted, &h.0),
        Installation::Ambiguous
    );
    win::deny_child(&a.child);
    assert_eq!(discover(&snap, &trusted, &h.0), Installation::Unknown);
}
