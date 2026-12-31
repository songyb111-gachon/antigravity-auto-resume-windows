//! This binary has a single test because the desktop override is process-wide.
use car_platform::shortcut::{self, Ask, Contents, DESKTOP_ENV, NoAnswer, Shell, ShortcutError};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

struct Desktop(PathBuf);
impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Shell for Desktop {
    fn ask(&self, ask: &Ask, _: Duration) -> Result<i32, NoAnswer> {
        match ask {
            Ask::Make(Contents { link, target, .. }) => {
                assert!(Path::new(link).starts_with(&self.0));
                fs::write(link, target).unwrap();
                Ok(0)
            }
            Ask::Read { link, root } => {
                assert!(Path::new(link).starts_with(&self.0));
                Ok(
                    if Path::new(&fs::read_to_string(link).unwrap()).starts_with(root) {
                        0
                    } else {
                        3
                    },
                )
            }
        }
    }
}

#[test]
fn repeated_changes_preserve_the_other_installations_target() {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Desktop, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath},
    };
    // SAFETY: only this test runs in this binary. Read the shell's NUL-terminated
    // result before freeing its allocation, without writing to that folder.
    let expected = unsafe {
        std::env::remove_var(DESKTOP_ENV);
        SHGetKnownFolderPath(&FOLDERID_Desktop, KNOWN_FOLDER_FLAG(0), None)
            .ok()
            .map(|path| {
                let folder = PathBuf::from(std::ffi::OsString::from_wide(path.as_wide()));
                CoTaskMemFree(Some(path.0.cast()));
                folder
            })
    };
    assert_eq!(shortcut::desktop_dir(), expected);

    // By its long name: a link is written with that one where Windows gives the temporary folder's short name.
    let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
    let temp = temp.to_str().unwrap();
    let root = Path::new(temp.strip_prefix(r"\\?\").unwrap_or(temp)).join(format!(
        "car-desktop-changes-{}",
        car_platform::random::token_hex(8).unwrap()
    ));
    fs::create_dir(&root).unwrap();
    let desktop = Desktop(root.clone());
    let home = root.join("installation");
    fs::create_dir(&home).unwrap();
    let target = home.join("Dashboard.exe");
    fs::write(&target, b"stand-in").unwrap();
    // SAFETY: this integration binary has one test, with no worker threads or children.
    unsafe { std::env::set_var(DESKTOP_ENV, &root) }
    let link = root.join(shortcut::SHORTCUT_NAME);
    assert_eq!(shortcut::desktop_path().as_ref(), Some(&link));
    let make = || shortcut::install_desktop(&desktop, &home, &target, "", None, None, "Dashboard");
    let remove = || shortcut::uninstall_desktop(&desktop, &home);
    for _ in 0..2 {
        assert!(make().unwrap());
        assert_eq!(Path::new(&fs::read_to_string(&link).unwrap()), target);
    }
    assert!(remove().unwrap());
    assert!(!remove().unwrap());
    let other = root.join("other.exe");
    fs::write(&link, other.display().to_string()).unwrap();
    assert!(matches!(make(), Err(ShortcutError::DesktopTaken)));
    assert!(!remove().unwrap());
    assert_eq!(Path::new(&fs::read_to_string(link).unwrap()), other);
    assert_eq!(fs::read(target).unwrap(), b"stand-in");
}
