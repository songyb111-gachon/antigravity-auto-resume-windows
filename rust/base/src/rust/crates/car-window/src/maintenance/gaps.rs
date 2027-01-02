//! What tests/test_gui_decisions.py, test_window_core.py and test_gui_update.py held of the C# window's Repair
//! (ledger LED4). Nothing is started: the run of the core's setup is stood in for.
use super::{answer::Repair, worker};
use crate::bootstrap::{self, End, Output};
use car_brand::{names, product_text};
use car_platform::{
    spawn::{CREATE_NO_WINDOW, Spawn, Stream},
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
        self.0.join(names::INSTALL_ROOT)
    }
    fn core(&self) {
        let core = crate::start::core(&self.home());
        std::fs::create_dir_all(core.parent().unwrap()).unwrap();
        std::fs::write(core, "a stand-in, never run").unwrap();
    }
    fn installed(&self) {
        self.core();
        let script = bootstrap::script(&self.home());
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(script, "throw 'never run'").unwrap();
    }
    fn repair(&self, lock: &str, run: impl FnOnce(&Spawn) -> std::io::Result<Output>) -> Repair {
        worker::repair_with(
            &self.home(),
            lock,
            Some(self.0.clone().into()),
            |plan, _, _held| run(plan),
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
fn repair_starts_the_selected_command_under_the_install_lock() {
    let account = Account::new("lock");
    account.installed();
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
    let root = account.home();
    let answer = worker::repair_with(&root, &name, None, |plan, limit, _held| {
        assert_eq!(plan.flags() & CREATE_NO_WINDOW, CREATE_NO_WINDOW);
        assert!(matches!(plan.stdin, Stream::Null));
        assert!(matches!(plan.stdout, Stream::Piped));
        assert!(matches!(plan.stderr, Stream::Piped));
        let values = |name: &str| {
            plan.env()
                .unwrap()
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_os_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(values(car_installer::start::HOME), [root.as_os_str()]);
        if names::IS_CODEX || !matches!(product_text!(setup_plugin, ""), "yes") {
            assert_eq!(limit.as_secs(), 120);
            assert_eq!(PathBuf::from(&plan.argv()[0]), crate::start::core(&root));
            assert_eq!(&plan.argv()[1..], ["setup", "--keep-state"]);
            assert_eq!(values(names::ENV_SETUP_REPAIR), ["1"]);
        } else {
            assert_eq!(limit.as_secs(), 300);
            let shell = car_platform::pwsh::executable().unwrap();
            let script = bootstrap::script(&root);
            assert_eq!(
                plan.argv(),
                [
                    shell.to_str().unwrap(),
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                    script.to_str().unwrap(),
                    "-Repair",
                ]
            );
            assert!(values(names::ENV_SETUP_REPAIR).is_empty());
            assert_eq!(values(car_installer::start::OWNER).len(), 1);
        }
        // Still held at process creation.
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
fn repair_only_needs_the_script_for_a_plugin_and_leaves_a_slow_child_alone() {
    let account = Account::new("script");
    account.core();
    let name = lock("script");
    let slow = |_: &Spawn| {
        Ok(Output {
            end: End::Running,
            ..Output::default()
        })
    };
    let needs_script = !names::IS_CODEX && matches!(product_text!(setup_plugin, ""), "yes");
    let expected = if needs_script {
        "diag.repair_incomplete"
    } else {
        "diag.repair_running"
    };
    assert_eq!(account.repair(&name, slow).key, expected);
    account.installed();
    assert_eq!(account.repair(&name, slow).key, "diag.repair_running");
}

#[test]
fn repair_translates_only_the_products_held_line() {
    let prefix = Some(product_text!(setup_held, "")).filter(|p| !p.is_empty());
    let word = Some(product_text!(setup_held_word, "")).filter(|w| !w.is_empty());
    let text = prefix
        .unwrap_or("Files held")
        .trim_start_matches("[x]")
        .trim();
    let w = crate::display::Words {
        locale: "en",
        data: &crate::data::Data::new(),
    };
    for mark in ["[!]", "[x]"] {
        let line = format!("  {mark}  {text}. Close the app.");
        let answer = Repair::parse(1, &line, "extra");
        if names::IS_CODEX
            || !matches!(product_text!(setup_plugin, ""), "yes")
            || prefix.is_none()
            || word.is_none()
        {
            assert_eq!(answer.key, "diag.repair_failed");
            assert_eq!(answer.detail, format!("{}\r\nextra", line.trim()));
        } else {
            assert_eq!(Some(answer.key), word);
            assert_eq!(answer.words(&w), w.s(answer.key));
            assert!(answer.detail.is_empty());
        }
        let other = Repair::parse(1, &format!("earlier {line}"), "");
        assert_eq!(other.key, "diag.repair_failed");
    }
}

#[test]
fn repair_says_which_of_the_five_things_happened() {
    let account = Account::new("five");
    account.installed();
    let name = lock("five");
    for (code, printed, key) in [
        (0, "state: ok", "diag.repair_done"),
        (2, "state: starting", "msg.setup_unconfirmed"),
        (4, "left stopped\nstate: ok", "diag.repair_failed"),
        (5, "started again\nstate: ok", "diag.repair_failed"),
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
        if matches!(code, 4 | 5) {
            assert_eq!(answer.detail, printed.lines().next().unwrap());
        }
    }
}

#[test]
fn a_finished_repair_says_when_it_could_write_no_entry_in_settings_apps() {
    let account = Account::new("entry");
    account.installed();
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
    let elsewhere = worker::repair_with(&account.home(), &name, None, |_, _, _held| {
        ended(0, "state: ok")
    });
    assert!(!elsewhere.no_entry);
    let kept = car_platform::addremove::kept_script(&account.home());
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    assert!(account.repair(&name, |_| ended(0, "state: ok")).no_entry);
    let home = PathBuf::from(account.home().as_os_str().to_ascii_uppercase()).join("");
    let profile = account.0.clone().into_os_string();
    let check = |home: &std::path::Path, profile| {
        worker::repair_with(home, &name, Some(profile), |_, _, _held| {
            ended(0, "state: ok")
        })
        .no_entry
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
