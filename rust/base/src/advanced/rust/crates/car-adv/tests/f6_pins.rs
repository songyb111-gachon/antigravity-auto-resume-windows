//! Seat f6one (STANDARDS F6): the advanced update check's PowerShell line, pinned as `run_check_with` built it before
//! the one builder (`car_platform::pwsh::argv`) took it over. The hands keep the argv and start nothing.

use std::cell::RefCell;
use std::ffi::OsString;

use car_adv::capabilities::Raised;
use car_adv::engine::updatecheck::{CheckHands, Checking, NOT_STARTED, run_check_with};

struct Keeps {
    shell: Option<String>,
    lines: RefCell<Vec<Vec<String>>>,
}

impl CheckHands for Keeps {
    fn executable(&self) -> Result<Option<String>, Raised> {
        Ok(self.shell.clone())
    }
    fn environment(&self) -> Result<Vec<(OsString, OsString)>, Raised> {
        Ok(vec![(
            OsString::from("SystemRoot"),
            OsString::from(r"C:\Windows"),
        )])
    }
    fn start(
        &self,
        argv: &[String],
        _environment: Vec<(OsString, OsString)>,
    ) -> Result<Box<dyn Checking>, Option<Raised>> {
        self.lines.borrow_mut().push(argv.to_vec());
        Err(None)
    }
}

#[test]
fn the_update_check_line_is_the_one_it_was() {
    let folder = std::env::temp_dir().join(format!("car-adv-f6one-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("scripts")).unwrap();
    let script = folder.join("scripts").join("bootstrap.ps1");
    std::fs::write(&script, b"#").unwrap();
    let shell = r"C:\Example Root\System32\WindowsPowerShell\v1.0\powershell.exe";
    let hands = Keeps {
        shell: Some(shell.to_owned()),
        lines: RefCell::new(Vec::new()),
    };
    let mut said = Vec::new();
    let answered = run_check_with(&hands, &script, r"C:\ExampleUser\home", 5.0, &mut said);
    assert!(matches!(answered, Ok(None)));
    assert_eq!(said, [NOT_STARTED]);
    let script = script.to_string_lossy().into_owned();
    assert_eq!(
        hands.lines.into_inner(),
        [[
            shell,
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            script.as_str(),
            "-CheckOnly",
        ]]
    );
    // No PowerShell: nothing is started.
    let none = Keeps {
        shell: None,
        lines: RefCell::new(Vec::new()),
    };
    let mut said = Vec::new();
    assert!(matches!(
        run_check_with(
            &none,
            folder.join("scripts").join("bootstrap.ps1").as_path(),
            "h",
            5.0,
            &mut said
        ),
        Ok(None)
    ));
    assert!(none.lines.borrow().is_empty());
    assert_eq!(said, [NOT_STARTED]);
    let _ = std::fs::remove_dir_all(&folder);
}
