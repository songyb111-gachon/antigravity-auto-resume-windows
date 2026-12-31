use super::*;

/// A home of the test's own with its two owned folders made, as `ensure()` leaves an installation.
fn owned(name: &str) -> (PathBuf, Paths) {
    let base = std::env::temp_dir().join(format!("car-bin-edfix-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("scratch");
    let home = base.join("home");
    let env = |name: &str| match name {
        "USERPROFILE" | "HOME" => Some(base.to_string_lossy().into_owned()),
        _ => None,
    };
    let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
    let paths = Paths::new(Some(&home.to_string_lossy()), "", &env, os).expect("paths");
    paths.ensure().expect("ensure");
    (base, paths)
}

fn noted(paths: &Paths, edition: &str) -> String {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut io = Io {
        out: &mut out,
        err: &mut err,
        silent: false,
    };
    note_edition_left(paths, &mut io, 4242, edition);
    String::from_utf8(out).expect("text")
}

/// `_note_edition_left`: the edition that ran, a word and the text mode's line ending, whichever edition it is.
#[test]
fn the_note_is_the_running_editions_word_and_the_windows_line_ending() {
    for edition in ["standard", "advanced"] {
        let (base, paths) = owned(edition);
        assert_eq!(noted(&paths, edition), "");
        assert_eq!(
            std::fs::read(&paths.edition_left_file).expect("note"),
            format!("{edition}\r\n").into_bytes()
        );
        assert!(
            !Path::new(&paths.state_dir)
                .join("edition-left.4242.tmp")
                .exists()
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// A note already there is replaced, not kept: the last uninstall's edition is the one that counts.
#[test]
fn a_note_already_there_is_replaced() {
    let (base, paths) = owned("replaced");
    std::fs::write(&paths.edition_left_file, b"standard\r\n").expect("old note");
    noted(&paths, "advanced");
    assert_eq!(
        std::fs::read(&paths.edition_left_file).expect("note"),
        format!("{}\r\n", car_policy::plug::Edition::Advanced.as_str()).as_bytes()
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// Where the note cannot be put in place the warning is said and the temporary file goes.
#[test]
fn a_note_that_cannot_be_put_in_place_is_said_and_leaves_no_temporary_file() {
    let (base, paths) = owned("warned");
    std::fs::create_dir_all(Path::new(&paths.edition_left_file).join("inside")).expect("folder");
    assert_eq!(
        noted(&paths, "advanced"),
        "warning: could not note which edition was uninstalled; reinstalling it starts its features off\r\n"
    );
    assert!(
        !Path::new(&paths.state_dir)
            .join("edition-left.4242.tmp")
            .exists()
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// A state folder that is not ours gets no note.
#[test]
fn a_state_folder_that_is_not_ours_gets_no_note() {
    let (base, paths) = owned("foreign");
    std::fs::remove_file(Path::new(&paths.state_dir).join(".owned-by-codex-auto-resume"))
        .expect("marker");
    assert_eq!(noted(&paths, "advanced"), "");
    assert!(!Path::new(&paths.edition_left_file).exists());
    let _ = std::fs::remove_dir_all(&base);
}

/// `edition.name()`: the advanced package's folder, with its `__init__.py`, beside core's `src` - and nothing else.
#[test]
fn the_edition_running_is_the_advanced_packages_presence_beside_src() {
    let base = std::env::temp_dir().join(format!("car-bin-edfix-name-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let package = base
        .join("app")
        .join("src")
        .join(car_policy::plug::edition::ADVANCED_PACKAGE);
    std::fs::create_dir_all(&package).expect("package");
    let machine = |root: &Path| Machine {
        host: Arc::new(car_control::host::SystemHost::new(&root.to_string_lossy())),
        outside: Arc::new(crate::seam::SystemOutside),
        project_root: root.to_string_lossy().into_owned(),
        env: Arc::new(|_| None),
        plugs: Plugs::null(),
    };
    let app = base.join("app");
    // A folder of that name with no `__init__.py` is a namespace package, which is no edition.
    assert_eq!(
        edition_running(&machine(&app)),
        car_policy::plug::Edition::Standard
    );
    std::fs::write(package.join("__init__.py"), "").expect("init");
    assert_eq!(
        edition_running(&machine(&app)),
        car_policy::plug::Edition::Advanced
    );
    assert_eq!(
        edition_running(&machine(&base.join("elsewhere"))),
        car_policy::plug::Edition::Standard
    );
    let _ = std::fs::remove_dir_all(&base);
}
