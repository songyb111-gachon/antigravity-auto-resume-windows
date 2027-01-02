//! Never wait for an installer, drain a pipe, or hold Install on the UI thread.
use super::answer::{Repair, Update};
use crate::bootstrap::{self, End, Hearing, Output, Request};
use car_platform::{
    spawn::{Spawn, Stream, SystemStarter},
    sync::KeptMutex,
};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
    time::Duration,
};
#[derive(Debug, PartialEq)]
pub(super) enum Job {
    Repair,
    Check,
}
pub(super) enum Event {
    Repaired(Repair),
    Checked(Update),
}
pub(super) type Launch = fn(Job) -> Receiver<Event>;
pub(super) fn logs() -> Result<(), String> {
    if let Some(path) = bootstrap::home()
        .map(|p| p.join(car_brand::names::LOGS_DIR))
        .filter(|p| p.is_dir())
    {
        SystemStarter
            .launch(&shown(&path))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
/// By its full path: a bare name is looked for in the folder this program was started from before Windows' own.
fn shown(folder: &Path) -> Spawn {
    let explorer = car_surface::codex_link::explorer(std::env::var("SystemRoot").ok().as_deref());
    Spawn::new([explorer.to_string_lossy(), folder.to_string_lossy()]).with_program_quoted()
}
pub(super) fn launch(
    job: Job,
    complete: Option<car_platform::ui::r#loop::Sender<crate::page::Key>>,
) -> Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    let _ = bootstrap::worker("dashboard maintenance", move || {
        let Some(root) = bootstrap::home() else {
            return;
        };
        let event = match job {
            Job::Repair => Event::Repaired(repair(&root)),
            Job::Check => {
                Event::Checked(Update::of(bootstrap::run(&root, &Request::check(), None)))
            }
        };
        if tx.send(event).is_ok()
            && let Some(complete) = complete
        {
            let _ = complete.send("diagnostics");
        }
    });
    rx
}
/// InstallUpdate's run, on the setup window's worker: the bootstrap, asked to show what is new before it installs.
pub(super) fn update(
    root: &Path,
    request: &Request,
    version: &str,
    locale: &str,
    window: &dyn Hearing,
) -> Update {
    let notes = |docs: &Path| car_installer::look::notes(docs, locale, version);
    Update::of(bootstrap::run(root, request, Some((window, &notes))))
}

pub(super) struct Held(KeptMutex);
impl Drop for Held {
    fn drop(&mut self) {
        self.0.give()
    }
}
pub(super) fn setup(root: &Path, core: &Path) -> Spawn {
    const HOME: &str = car_installer::start::HOME;
    const REPAIR: &str = car_brand::names::ENV_SETUP_REPAIR;
    let mut env: Vec<_> = std::env::vars_os()
        .filter(|(key, _)| !key.eq_ignore_ascii_case(HOME) && !key.eq_ignore_ascii_case(REPAIR))
        .collect();
    env.push((HOME.into(), root.into()));
    env.push((REPAIR.into(), "1".into()));
    Spawn::new([core.to_string_lossy().as_ref(), "setup", "--keep-state"])
        .with_program_quoted()
        .with_env(env)
        .with_streams(Stream::Null, Stream::Piped, Stream::Piped)
}
pub(super) fn plugin_repair() -> bool {
    !car_brand::names::IS_CODEX && matches!(car_brand::product_text!(setup_plugin, ""), "yes")
}
fn repair(root: &Path) -> Repair {
    repair_with(
        root,
        car_platform::names::INSTALL_LOCK,
        std::env::var_os("USERPROFILE"),
        |plan, limit, held| {
            // The setup process takes the lock itself before touching the installation.
            // It must still own it if we stop listening or the Dashboard exits.
            let child = bootstrap::launch(plan);
            drop(held);
            child.and_then(|child| bootstrap::follow(child, limit, None))
        },
    )
}
/// The installer's lock, this account's folder and the run of the core's setup are given: a test has its own.
pub(super) fn repair_with(
    root: &Path,
    lock: &str,
    profile: Option<std::ffi::OsString>,
    run: impl FnOnce(&Spawn, Duration, Held) -> std::io::Result<Output>,
) -> Repair {
    let core = crate::start::core(root);
    if !core.is_file() {
        return Repair::new("diag.repair_incomplete");
    }
    let gate = KeptMutex::new(lock);
    if gate.take().is_err() {
        return Repair::new("diag.repair_busy");
    }
    let held = Held(gate);
    let (plan, limit) = if plugin_repair() {
        let Some(plan) = bootstrap::repair_plan(root) else {
            return Repair::new("diag.repair_incomplete");
        };
        plan
    } else {
        (setup(root, &core), Duration::from_secs(120))
    };
    let result = run(&plan, limit, held);
    let mut answer = match result {
        Ok(Output {
            end: End::Done(code),
            printed,
            errors,
        }) => Repair::parse(code, &printed, &errors),
        Ok(_) => Repair::new("diag.repair_running"),
        Err(error) => Repair {
            detail: car_installer::lines::windows(&error),
            ..Repair::new("diag.repair_failed")
        },
    };
    if matches!(answer.key, "diag.repair_done" | "msg.setup_unconfirmed")
        && profile.is_some_and(|s| {
            !s.is_empty()
                && Path::new(&s)
                    .join(car_brand::names::INSTALL_ROOT)
                    .as_os_str()
                    .eq_ignore_ascii_case(root.components().as_path().as_os_str())
        })
    {
        answer.no_entry = !car_platform::addremove::kept_uninstaller_present(root);
    }
    answer
}

#[test]
fn the_logs_are_shown_by_windows_own_explorer_and_no_other() {
    let plan = shown(Path::new(r"X:\Example Folder\logs"));
    let root = std::env::var("SystemRoot").unwrap();
    assert_eq!(
        Path::new(&plan.argv()[0]),
        Path::new(&root).join("explorer.exe")
    );
    assert_eq!(plan.argv()[1..], [r"X:\Example Folder\logs"]);
}
