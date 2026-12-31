//! What tests/test_gui_decisions.py, test_window_core.py and test_gui_update.py held of the C# window's Repair
//! (ledger LED4). Nothing is started: the run of the core's setup is stood in for.
use super::{answer::Repair, worker};
use crate::bootstrap::{End, Output};
use car_platform::{
    spawn::{CREATE_NO_WINDOW, Spawn},
    sync::KeptMutex,
};
use std::path::PathBuf;

/// A scratch account folder with an installation's home under it.
struct Account(PathBuf);
impl Account {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("car-window-gaps-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn home(&self) -> PathBuf {
        self.0.join(".codex-auto-resume")
    }
    fn core(&self) {
        let core = crate::start::core(&self.home());
        std::fs::create_dir_all(core.parent().unwrap()).unwrap();
        std::fs::write(core, "a stand-in, never run").unwrap();
    }
    fn repair(&self, lock: &str, run: impl FnOnce(&Spawn) -> std::io::Result<Output>) -> Repair {
        worker::repair_with(
            &self.home(),
            lock,
            Some(self.0.clone().into()),
            |plan, _held| run(plan),
        )
    }
}
impl Drop for Account {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn lock(name: &str) -> String {
    format!(
        "Local\\CodexAutoResume.Install-gaps-{name}-{}",
        std::process::id()
    )
}
fn ended(code: i32, printed: &str) -> std::io::Result<Output> {
    Ok(Output {
        end: End::Done(code),
        printed: printed.into(),
        errors: String::new(),
    })
}

#[test]
fn a_missing_setup_is_an_incomplete_installation_and_nothing_runs() {
    let account = Account::new("missing");
    let answer = account.repair(&lock("missing"), |_| panic!("nothing to run"));
    assert_eq!(answer.key, "diag.repair_incomplete");
}

#[test]
fn repair_runs_the_cores_setup_under_the_install_lock() {
    let account = Account::new("lock");
    account.core();
    let name = lock("lock");
    let (held, holding) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let owner = name.clone();
    // An installer is another owner: a named mutex is granted again to the thread that holds it.
    let installer = std::thread::spawn(move || {
        let gate = KeptMutex::new(&owner);
        gate.take().unwrap();
        held.send(()).unwrap();
        released.recv().unwrap();
        gate.give();
    });
    holding.recv().unwrap();
    let answer = account.repair(&name, |_| panic!("an installer is running"));
    assert_eq!(answer.key, "diag.repair_busy");
    release.send(()).unwrap();
    installer.join().unwrap();
    let answer = account.repair(&name, |plan| {
        assert_eq!(&plan.argv()[1..], ["setup", "--keep-state"]);
        assert_eq!(plan.flags() & CREATE_NO_WINDOW, CREATE_NO_WINDOW);
        assert!(
            plan.env()
                .unwrap()
                .iter()
                .any(|(key, value)| key == "CODEX_AUTO_RESUME_SETUP_REPAIR" && value == "1")
        );
        // Held for as long as setup runs.
        std::thread::scope(|scope| {
            scope.spawn(|| assert!(KeptMutex::new(&name).take().is_err()));
        });
        ended(0, "state: ok")
    });
    assert_eq!(answer.key, "diag.repair_done");
    // And let go after it.
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let gate = KeptMutex::new(&name);
            assert!(gate.take().is_ok());
            gate.give();
        });
    });
}

#[test]
fn repair_says_which_of_the_five_things_happened() {
    let account = Account::new("five");
    account.core();
    let name = lock("five");
    for (code, printed, key) in [
        (0, "state: ok", "diag.repair_done"),
        (2, "state: starting", "msg.setup_unconfirmed"),
        (
            2,
            "unrecognized arguments: --keep-state",
            "diag.repair_failed",
        ),
        (1, "something went wrong", "diag.repair_failed"),
        (1, "", "diag.repair_failed"),
    ] {
        let answer = account.repair(&name, |_| ended(code, printed));
        assert_eq!(answer.key, key, "{code} {printed:?}");
    }
}

#[test]
fn a_finished_repair_says_when_it_could_write_no_entry_in_settings_apps() {
    let account = Account::new("entry");
    account.core();
    let name = lock("entry");
    let answer = account.repair(&name, |_| ended(0, "state: ok"));
    assert!(answer.no_entry, "no kept uninstaller, so no entry");
    let uncertain = account.repair(&name, |_| ended(2, "state: kept"));
    assert!(uncertain.no_entry);
    let w = crate::display::Words {
        locale: "en",
        data: &crate::data::Data::new(),
    };
    assert_eq!(
        uncertain.words(&w),
        format!(
            "{}\r\n\r\n{}",
            w.s("msg.setup_unconfirmed"),
            w.s("diag.repair_no_entry")
        )
    );
    // A repair that failed says nothing about the entry, nor does one of another installation.
    assert!(!account.repair(&name, |_| ended(1, "no")).no_entry);
    let elsewhere = worker::repair_with(&account.home(), &name, None, |_, _held| {
        ended(0, "state: ok")
    });
    assert!(!elsewhere.no_entry);
    let kept = car_platform::addremove::kept_script(&account.home());
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    assert!(account.repair(&name, |_| ended(0, "state: ok")).no_entry);
    let home = PathBuf::from(account.home().as_os_str().to_ascii_uppercase()).join("");
    let profile = account.0.clone().into_os_string();
    let check = |home: &std::path::Path, profile| {
        worker::repair_with(home, &name, Some(profile), |_, _held| ended(0, "state: ok")).no_entry
    };
    assert!(!check(&home, std::ffi::OsString::new()));
    assert!(!check(&home, account.0.join("another").into_os_string()));
    assert!(check(&home, profile));
    std::fs::write(kept, "a stand-in").unwrap();
    assert!(!account.repair(&name, |_| ended(0, "state: ok")).no_entry);
}

impl super::Maintenance {
    /// The page's check answers from here, at once: no bootstrap is started.
    pub(crate) fn answer_checks_at_once(&mut self) {
        self.launch = Some(|_| {
            let (tx, rx) = std::sync::mpsc::channel();
            let answer = super::answer::Update::parse(0, "update: current", "");
            tx.send(worker::Event::Checked(answer)).unwrap();
            rx
        });
    }
}
