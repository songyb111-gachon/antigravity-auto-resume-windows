use super::*;

/// The two programs of one uninstall, from the command Windows keeps to the folder that goes last.
#[test]
fn the_first_program_starts_its_copy_and_the_copy_waits_shows_and_tidies() {
    #[derive(Default)]
    struct Told {
        said: Vec<String>,
        copy: Vec<String>,
        blocked: bool,
        code: Option<i32>,
    }
    impl Acts for Told {
        fn refuse(&mut self, home: &Path, where_: &str) -> i32 {
            let w = refusal(observed_window(home, |_| false), where_);
            assert_eq!((w.page, w.code), (crate::Page::Finish, Some(NOT_STARTED)));
            assert!(!w.closed && !w.running());
            assert_eq!(w.log, format!("{NOT_OURS}\n{where_}"));
            self.said
                .push(format!("refuse {} {where_}", home.display()));
            1
        }
        fn start(&mut self, copy: &Spawn) -> io::Result<()> {
            if self.blocked {
                return Err(io::Error::from_raw_os_error(5));
            }
            self.copy = copy.argv().to_vec();
            let folder = Path::new(&copy.argv()[0]).parent().unwrap();
            assert!(format!("{copy:?}").contains(&format!("cwd: Some({folder:?})")));
            Ok(())
        }
        fn wait(&mut self, parent: u32) {
            self.said.push(format!("wait {parent}"))
        }
        fn show(&mut self, _: &Path, script: &Path) -> io::Result<Option<i32>> {
            self.said.push(format!("show {}", script.display()));
            Ok(self.code)
        }
        fn tidy(&mut self, folder: &Path, _: &Path) {
            self.said.push(format!("tidy {}", folder.display()))
        }
    }
    let temp = Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-hand-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let home = temp.path.join("home folder");
    let (exe, script) = (home.join(crate::dashboard::PROGRAM), home.join(SCRIPT));
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(&exe, b"program").unwrap();
    fs::write(&script, b"").unwrap();
    let place = home.to_str().unwrap();
    let copies = || {
        fs::read_dir(&temp.path)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name() != "home folder")
            .count()
    };

    // A script that is not this installation's, or a copy Windows would not start: said, code 1, nothing left behind.
    let mut pc = Told::default();
    let other = temp.path.join("install.ps1");
    let other = other.to_str().unwrap();
    assert_eq!(entry(&exe, other, None, &temp.path, &mut pc), 1);
    assert_eq!(pc.said, [format!("refuse {place} {other}")]);
    let named = script.to_str().unwrap();
    let mut pc = Told {
        blocked: true,
        ..Told::default()
    };
    assert_eq!(entry(&exe, named, None, &temp.path, &mut pc), 1);
    let why = crate::lines::windows(&io::Error::from_raw_os_error(5));
    assert!(!why.is_empty() && !why.contains("os error") && !why.ends_with('.'));
    assert_eq!(pc.said, [format!("refuse {place} {why}")]);
    assert_eq!(copies(), 0);

    let mut pc = Told::default();
    assert_eq!(entry(&exe, named, None, &temp.path, &mut pc), 0);
    assert!(pc.said.is_empty());
    let own = std::process::id().to_string();
    assert_eq!(pc.copy[1..], ["--uninstall-from", place, &own]);
    let copied = PathBuf::from(&pc.copy[0]);
    assert_eq!(copied.file_name(), exe.file_name());
    assert_eq!(fs::read(&copied).unwrap(), b"program");

    // The copy, given just those words. It ends on the script's code, and on 0 where the person put it off.
    let folder = copied.parent().unwrap().display();
    for (code, ends) in [(Some(0), 0), (Some(14), 14), (Some(-2), -2), (None, 0)] {
        let mut pc = Told {
            code,
            ..Told::default()
        };
        assert_eq!(entry(&copied, place, Some(71), &temp.path, &mut pc), ends);
        let steps = [
            "wait 71".to_owned(),
            format!("show {named}"),
            format!("tidy {folder}"),
        ];
        assert_eq!(pc.said, steps);
    }
    // Anywhere else, it is no copy, and the installation's own program never removes itself.
    let mut pc = Told::default();
    assert_eq!(entry(&exe, place, Some(71), &temp.path, &mut pc), 1);
    assert_eq!(pc.said, [format!("refuse {place} {place}")]);
}

#[test]
fn copied_entry_uses_windows_temp_and_the_installed_script() {
    let temp = std::env::temp_dir();
    let name = format!(
        "{PREFIX}car-v0629-w2c-{}",
        car_platform::random::token_hex(8).unwrap()
    );
    let copy = Folder::fresh(&temp, &name).unwrap();
    let exe = copy.path.join("Settings.exe");
    let beside = exe.parent().unwrap();
    let home = copy.path.join("Édition");
    fs::create_dir_all(home.join("uninstall")).unwrap();
    fs::write(home.join(SCRIPT), b"").unwrap();
    assert!(kept(&home, &home.join(SCRIPT)).is_some());
    for location in [
        beside.to_owned(),
        car_platform::setup::short_path(beside).unwrap(),
        beside.canonicalize().unwrap(),
        temp.join(name.to_lowercase()),
        beside.join(""),
    ] {
        assert_eq!(
            copied_script(1, &location, &temp, &home),
            Some(home.join(SCRIPT))
        );
        assert_eq!(copy_folder(&location, &temp).unwrap(), copy.path);
    }
    assert!(copied_script(-1, beside, &temp, &home).is_none());
    assert!(!ours(&home, &temp));
}

#[test]
fn kept_script_accepts_windows_unicode_case() {
    let dir = Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-w2c-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let home = dir.path.join("Édition");
    fs::create_dir_all(home.join("uninstall")).unwrap();
    fs::write(home.join(SCRIPT), b"").unwrap();
    assert_eq!(
        kept(&home, &dir.path.join("édition").join(SCRIPT)),
        Some(home.join(SCRIPT))
    );
    assert_eq!(
        kept(&home, &home.join(SCRIPT).canonicalize().unwrap()),
        Some(home.join(SCRIPT))
    );
}
#[test]
fn only_the_kept_script_and_the_direct_copy_qualify() {
    let dir = Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-w4a-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let home = &dir.path;
    let file = home.join(SCRIPT);
    assert!(kept(home, &file).is_none());
    fs::create_dir(home.join("uninstall")).unwrap();
    fs::write(&file, b"").unwrap();
    assert!(kept(home, &file).is_some());
    assert!(kept(home, &home.join("other/install.ps1")).is_none());
    let nested = home.join(format!("{PREFIX}sample"));
    fs::create_dir(&nested).unwrap();
    assert!(ours(&nested, home));
    assert!(!ours(&nested, &std::env::temp_dir()));
    assert!(!ours(&home.join("uninstall"), home));
    let w = Flow::new(Mode::Uninstall, crate::Facts::default());
    let plan = plan(home, &file, &w).unwrap();
    assert_eq!(
        Path::new(&plan.argv()[0]),
        car_platform::setup::system_directory()
            .unwrap()
            .join(r"WindowsPowerShell\v1.0\powershell.exe")
    );
    assert_eq!(plan.flags() & 0x08000018, 0x08000000);
    assert_ne!(plan.flags() & 0x08000000, 0);
    assert!(plan.argv().ends_with(&[
        file.to_string_lossy().to_string(),
        "-Uninstall".into(),
        "-Silent".into()
    ]));
    let env = plan.env().unwrap();
    assert!(env.contains(&(crate::progress::VARIABLE.into(), "1".into())));
    assert!(env.contains(&(HOME.into(), home.into())));
}

#[test]
fn cleanup_only_passes_the_direct_copy_through_the_environment() {
    let folder = crate::contracts::scratch("tidy");
    let temp = &folder.path;
    let copy = temp.join(format!("{PREFIX}reader's copy"));
    let foreign = temp.join("other");
    let nested = foreign.join(format!("{PREFIX}copy"));
    fs::create_dir(&copy).unwrap();
    fs::create_dir_all(&nested).unwrap();
    assert!(cleanup(&nested, temp).is_none());
    assert!(cleanup(&foreign, temp).is_none());
    let plan = cleanup(&copy, temp).unwrap();
    assert_eq!(
        Path::new(&plan.argv()[0]),
        car_platform::setup::system_directory()
            .unwrap()
            .join(r"WindowsPowerShell\v1.0\powershell.exe")
    );
    assert_eq!(plan.flags() & 0x08000018, 0x08000000);
    assert_ne!(plan.flags() & car_platform::spawn::CREATE_NO_WINDOW, 0);
    assert_eq!(plan.argv().last().unwrap(), TIDY);
    assert!(TIDY.contains(&format!("(Split-Path -Leaf $f) -like '{PREFIX}*'")));
    assert!(TIDY.contains("(Split-Path -Parent $f) -eq $t"));
    assert!(plan.argv().iter().all(|s| !s.contains("reader's copy")));
    let env = plan.env().unwrap();
    assert!(env.contains(&(
        car_brand::names::ENV_CODEX_AR_UNINSTALL_FOLDER.into(),
        copy.into_os_string()
    )));
    assert!(env.contains(&(
        car_brand::names::ENV_CODEX_AR_UNINSTALL_PID.into(),
        std::process::id().to_string().into()
    )));
}

#[test]
fn only_the_started_copy_gets_foreground_rights() {
    let folder = crate::contracts::scratch("foreground");
    let temp = &folder.path;
    let exe = temp.join("setup.exe");
    fs::write(&exe, "sample").unwrap();
    for blocked in [false, true] {
        let mut grant = None;
        let result = copy(&exe, temp, temp, |plan| {
            start_copy(
                plan,
                |p| {
                    assert_eq!(p.argv()[1], "--uninstall-from");
                    if blocked {
                        Err(io::ErrorKind::PermissionDenied.into())
                    } else {
                        Ok(1234)
                    }
                },
                |pid| grant = Some(pid),
            )
        });
        assert_eq!(result.is_err(), blocked);
        assert_eq!(grant, (!blocked).then_some(1234));
    }
}
