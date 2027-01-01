//! The local command line can name the home and the relay process.
//! Neither belongs in logs or in the compatibility summary.
use crate::{
    Antigravity,
    compat::{self, Desktop},
    history::History,
};
use antigravity_io::{
    clock::{Clock, SystemClock},
    compat::{Reports, desktop_data},
    data::summaries::Summaries,
    files::Fault,
};
use app_antigravity::{
    readiness::{
        CreditGuard,
        compat::{Executable, Verdict},
        plugin::relay_word,
        reported::{Counts, State},
    },
    relay::document::RelayStatus,
};
use car_machine::{json::Value, pyval};
use car_policy::plug::Guarded;
use car_watcher::{
    cliengine::{Found, Pairing, Refusal},
    clock::{LogClock, wall},
    parts::{CommandApp, CommandLine, Lines, Report},
};
use std::{path::Path, time::Duration};

const NO_RELAY: &str = "Antigravity is running without it: restart Antigravity, and check that the plugin is turned on there";
const UNSURE: &str =
    "Antigravity seems to run, but Windows did not say which one, or whether it is the real one";
const CLOSED: &str = "not a problem while Antigravity is closed: recoveries wait until it opens";
const NO_AGY: &str = "Without agy, tasks stopped by temporary errors (rate limits, server errors, timeouts) are not continued. Tasks stopped by a usage limit still are, after the reset.";
const NO_HISTORY: &str = "conversations are there, but the list of them is missing";

fn read(app: &CommandApp<'_>) -> Desktop {
    Desktop::read(
        compat::discover(),
        app.state_dir,
        app.home,
        app.engine,
        wall(),
    )
}

fn waited(desktop: &mut Desktop, clock: &dyn Clock, mut look: impl FnMut() -> Option<RelayStatus>) {
    let start = clock.steady();
    while desktop.source == Executable::Running
        && !matches!(desktop.relay, Some(RelayStatus::On(_)))
        && clock.steady().saturating_sub(start) < Duration::from_secs(15)
    {
        clock.sleep(Duration::from_millis(500));
        desktop.relay = look();
    }
}

fn doctor(app: &CommandApp<'_>) -> Desktop {
    let mut found = read(app);
    waited(&mut found, &SystemClock, || {
        compat::relay(app.state_dir, wall())
    });
    found
}

/// What a person is told of the relay (`compat/views.py` `relay_word`).
pub(crate) fn relay(desktop: &Desktop) -> &'static str {
    // "none" is a version source in views.py, distinct from a missing key.
    desktop.relay.as_ref().map_or("unknown", |status| {
        relay_word(status, desktop.runs()).as_str()
    })
}

fn history(home: &str) -> Result<(), String> {
    let folder = History(home.to_owned()).open().map_err(|_| "OSError")?;
    match folder.index_written() {
        Ok(None) => return Err("HistoryNotYet".into()),
        Err(Fault::Malformed) => return Err(NO_HISTORY.into()),
        Err(_) => return Err("OSError".into()),
        Ok(Some(_)) => (),
    }
    let (all, whole) = Summaries::open(&folder)
        .and_then(|db| db.all())
        .map_err(|_| "DatabaseError")?;
    if !whole || all.iter().any(|one| one.row.is_none()) {
        return Err("ValueError".into());
    }
    Ok(())
}

fn reported((standing, counts): (State, Counts)) -> String {
    let said = match standing {
        State::Unavailable => return "-".into(),
        State::Rejected => "could not be read".to_owned(),
        State::NoneYet => "none yet".to_owned(),
        State::Reported => {
            let mut line = format!(
                "worked {}, failed {}, neither {}",
                counts.worked, counts.failed, counts.neither
            );
            if counts.both > 0 {
                line.push_str(&format!(", counted in both {}", counts.both));
            }
            line
        }
    };
    format!("{said} (others' reports; changes nothing)")
}

fn safety(guard: CreditGuard) -> &'static str {
    if guard.prevented() {
        "after the recorded quota reset"
    } else {
        "unknown; recovery waits"
    }
}

/// What an import came to (`cmd_compat`).
fn imported(result: &Value) -> String {
    let word = |key| car_machine::pytext::py_str(pyval::get(result, key).unwrap_or(&Value::Null));
    if pyval::get(result, "imported") == Ok(&Value::Bool(true)) {
        format!("imported compatibility data #{}", word("sequence"))
    } else {
        format!(
            "refused: {}; the compatibility data was left as it was",
            word("reason")
        )
    }
}

/// The four Desktop checks of commands/status.py, in progress order.
fn lines(app: &CommandApp<'_>, found: &Desktop) -> Lines {
    let home = found.home.as_deref().and_then(Path::to_str);
    let line = format!("Antigravity home : {}", home.unwrap_or("unavailable"));
    let mut out = vec![(line.clone(), home.is_none().then_some(line))];
    let beat = found.relay.as_ref();
    let id = beat.and_then(RelayStatus::identity);
    let runs = found.runs();
    let missing = id.is_none() && runs != Some(false);
    let reach = match (id, runs) {
        (Some(_), _) => "reachable".into(),
        (_, Some(true)) => format!("not reachable; {NO_RELAY}"),
        (_, Some(false)) => format!("not reachable; {CLOSED}"),
        (_, None) => format!("not reachable; {UNSURE}"),
    };
    let raw = beat.map_or("unknown", RelayStatus::as_str);
    let line = format!("Desktop relay    : {raw} ({reach})");
    out.push((line.clone(), missing.then_some(line)));
    let identity = id.map_or_else(
        || "unavailable".into(),
        |id| {
            let at = car_config::logbook::format_local(&id.started_at.into(), &LogClock::here());
            format!("pid {}, started {at}", id.pid)
        },
    );
    let origin = match found.source {
        Executable::Running => "running app",
        Executable::DefaultFolder => "default folder",
        Executable::NotFound => "not found",
    };
    let version = found.version.as_deref();
    let app_name = version.map_or_else(|| "unavailable".into(), |v| format!("Antigravity {v}"));
    let cli = if found.agy {
        "found".into()
    } else {
        format!("not found\n                   {NO_AGY}")
    };
    let folder = compat::data(app.project_root);
    let selected = desktop_data(
        &folder.join(product_names::COMPAT_DATA),
        &compat::cache(app.state_dir),
    );
    let word = selected.verdict(version);
    let data = selected.source.as_str();
    let seq = selected
        .sequence()
        .map_or_else(String::new, |s| format!(" #{s}"));
    let reports =
        reported(Reports::default().lookup(&folder.join(product_names::REPORTED), version));
    let held = matches!(word, Verdict::FailedHere | Verdict::Incompatible);
    let word = word.as_str();
    let line = format!(
        "relay identity   : {identity}\nAntigravity app  : {app_name} ({origin})\nQuota CLI (agy)  : {cli}\ncompatibility    : {word} (data {data}{seq})\nreported         : {reports}"
    );
    out.push((
        line,
        held.then(|| format!("compatibility    : {word} (nothing is sent to this version)")),
    ));
    let (history, failed) = match home.map(history) {
        None => ("unavailable".into(), false),
        Some(Ok(())) => ("readable".into(), false),
        Some(Err(class)) if class == "HistoryNotYet" => (
            "not created yet (Antigravity makes it with the first conversation)".into(),
            false,
        ),
        Some(Err(class)) => (format!("FAIL ({class})"), true),
    };
    let line = format!("local history    : {history}");
    out.push((line.clone(), failed.then_some(line)));
    out
}

fn backend(found: &Desktop) -> Result<Found, Refusal> {
    if found.source == Executable::NotFound {
        return Err(Refusal {
            class: "AdapterError".into(),
            message: "unavailable (not found)".into(),
        });
    }
    // The core prints this field verbatim. Never pass it the image path.
    Ok(Found {
        codex_exe: "Antigravity".into(),
        engine_version: found
            .version
            .clone()
            .unwrap_or_else(|| "unavailable".into()),
    })
}

impl CommandLine for Antigravity {
    fn lines(&self, app: &CommandApp<'_>, report: Report<'_>) -> Option<Lines> {
        let said = |line| Some(vec![(line, None)]);
        match report {
            // The view the core has read names neither the folder nor the relay's process, and Python reads once more too.
            Report::Status | Report::Compatibility(_) => Some(lines(app, &read(app))),
            Report::Doctor => Some(lines(app, &doctor(app))),
            Report::CreditSafety => said(format!(
                "credit safety    : {}",
                safety(CreditGuard::AfterResetOnly)
            )),
            Report::Import(result) => said(imported(result)),
        }
    }
    fn backend(&self, app: &CommandApp<'_>, _: &Guarded) -> (Result<Found, Refusal>, Vec<String>) {
        (backend(&read(app)), vec![])
    }
    fn paired(&self, app: &CommandApp<'_>, _: &Guarded, backend: &Found) -> (Pairing, Vec<String>) {
        // A relay's start time is not a server pid.
        (
            Pairing {
                identity: None,
                looked: backend.clone(),
                app_look: Some(relay(&read(app))),
            },
            vec![],
        )
    }
    fn history(&self, app: &CommandApp<'_>, _: f64) -> Result<(), String> {
        history(app.home)
    }
    fn engine_word(&self, app: &CommandApp<'_>, version: &str, _: bool) -> Option<String> {
        let bundled = compat::data(app.project_root).join(product_names::COMPAT_DATA);
        Some(
            desktop_data(&bundled, &compat::cache(app.state_dir))
                .verdict(Some(version))
                .gate_word()
                .into(),
        )
    }
    fn on_app_server(&self) -> bool {
        false
    }
    fn official_engine(&self, path: &str) -> (bool, String) {
        if host_proc::antigravity::installed_version(Path::new(path)).is_some() {
            (true, "google_signature".into())
        } else {
            (false, "unknown".into())
        }
    }
    fn live_view(&self, app: &CommandApp<'_>, _: &str) -> Result<Value, String> {
        Ok(doctor(app).view(app.project_root, app.state_dir, true))
    }
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod more_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Scratch, facts};
    use car_watcher::parts::AppParts;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[derive(Default)]
    struct Timer(AtomicU64);
    impl Clock for Timer {
        fn steady(&self) -> Duration {
            Duration::from_millis(self.0.load(Ordering::Relaxed))
        }
        fn wall(&self) -> f64 {
            1760000000.0
        }
        fn sleep(&self, amount: Duration) {
            assert_eq!(amount, Duration::from_millis(500));
            assert!(self.0.fetch_add(500, Ordering::Relaxed) < 15000);
        }
    }

    fn example() -> Desktop {
        Desktop {
            home: None,
            relay: Some(RelayStatus::Off),
            version: Some("2.3.4".into()),
            source: Executable::Running,
            unsure: false,
            agy: true,
        }
    }

    #[test]
    fn doctor_waits_only_beside_a_running_app() {
        let timer = Timer::default();
        let mut desktop = example();
        waited(&mut desktop, &timer, || Some(RelayStatus::Stale));
        assert_eq!(timer.steady(), Duration::from_secs(15));
        assert_eq!(desktop.relay, Some(RelayStatus::Stale));
        desktop.source = Executable::DefaultFolder;
        waited(&mut desktop, &timer, || panic!());
        desktop.source = Executable::Running;
        let timer = Timer::default();
        waited(&mut desktop, &timer, || {
            Some(RelayStatus::On(app_antigravity::relay::document::Beat {
                identity: app_antigravity::relay::document::Identity {
                    pid: 42,
                    started_at: timer.wall(),
                },
                version: None,
                takes_model: false,
                takes_records: false,
                drop_folder: "requests",
            }))
        });
        assert_eq!(timer.steady(), Duration::from_millis(500));
        assert_eq!(relay(&desktop), "on");
    }

    #[test]
    fn an_app_nobody_could_check_is_not_called_closed() {
        let dir = Scratch::new("unsure");
        let mut desktop = example();
        desktop.source = Executable::NotFound;
        let said = |desktop: &Desktop| lines(&app(&dir), desktop).swap_remove(1);
        let (line, problem) = said(&desktop);
        assert!(line.contains(CLOSED) && problem.is_none(), "{line}");
        desktop.unsure = true;
        let (line, problem) = said(&desktop);
        assert!(line.contains(UNSURE), "{line}");
        assert_eq!(problem, Some(line));
        assert_eq!(relay(&desktop), "off");
    }

    #[test]
    fn relay_words() {
        let mut desktop = example();
        let fixture = facts();
        for (word, source) in [
            ("running", Executable::Running),
            ("default_folder", Executable::DefaultFolder),
            ("none", Executable::NotFound),
        ] {
            desktop.source = source;
            for beat in [None, Some(RelayStatus::Off), Some(RelayStatus::Stale)] {
                desktop.relay = beat;
                let state = desktop
                    .relay
                    .as_ref()
                    .map_or("unknown", RelayStatus::as_str);
                assert_eq!(
                    relay(&desktop),
                    fixture["relay_words"][format!("{word}.{state}")]
                );
            }
        }
        assert!(backend(&desktop).is_err());
    }

    fn app(dir: &Scratch) -> CommandApp<'_> {
        let root = dir.0.to_str().unwrap();
        CommandApp {
            state_dir: &dir.0,
            project_root: root,
            chains_file: "",
            engine: None,
            home: root,
        }
    }

    #[test]
    fn before_and_after_the_first_conversation() {
        let dir = Scratch::new("first");
        let product = Antigravity::default();
        let history = || product.commands().unwrap().history(&app(&dir), 0.);
        assert_eq!(history(), Err("HistoryNotYet".into()));
        std::fs::create_dir(dir.0.join("conversations")).unwrap();
        std::fs::write(dir.0.join("conversations/example.db"), []).unwrap();
        assert_eq!(history(), Err(NO_HISTORY.into()));
        std::fs::write(dir.0.join("conversation_summaries.db"), b"broken").unwrap();
        assert_eq!(history(), Err("DatabaseError".into()));
    }

    #[test]
    fn python_lines_and_gate_word() {
        let dir = Scratch::new("status");
        let app = app(&dir);
        let folder = compat::data(app.project_root);
        let fixture = facts();
        std::fs::create_dir_all(&folder).unwrap();
        for (key, file) in [
            ("data", product_names::COMPAT_DATA),
            ("table", product_names::REPORTED),
        ] {
            std::fs::write(folder.join(file), fixture[key].to_string()).unwrap();
        }
        rusqlite::Connection::open(dir.0.join("conversation_summaries.db"))
            .unwrap()
            .execute_batch(fixture["sql"].as_str().unwrap())
            .unwrap();
        let mut desktop = example();
        desktop.home = Some(dir.0.clone());
        let version = backend(&desktop).unwrap().engine_version;
        let product = Antigravity::default();
        assert_eq!(
            product.engine_word(&app, &version, false).as_deref(),
            Some("incompatible")
        );
        assert_eq!(
            product.engine_word(&app, "", false).as_deref(),
            Some("unknown")
        );
        for key in ["lines_running", "lines_closed"] {
            let said = lines(&app, &desktop);
            assert_eq!(serde_json::json!(&said[1..]), fixture[key]);
            desktop.source = Executable::DefaultFolder;
            desktop.agy = false;
        }
    }

    #[test]
    fn the_core_is_given_whole_lines() {
        let dir = Scratch::new("reports");
        let app = app(&dir);
        let product = Antigravity::default();
        fn said(product: &Antigravity, app: &CommandApp<'_>, report: Report<'_>) -> Lines {
            product.commands().unwrap().lines(app, report).unwrap()
        }
        let ask = |report: Report<'_>| said(&product, &app, report);
        let status = ask(Report::Status);
        assert_eq!(status.len(), 4);
        assert!(status[0].0.starts_with("Antigravity home : "));
        assert_eq!(ask(Report::Compatibility(&Value::Null)), status);
        assert_eq!(
            ask(Report::CreditSafety),
            [(
                "credit safety    : after the recorded quota reset".into(),
                None
            )]
        );
        let import = |result: &str| {
            let result = car_machine::json::from_str(result).unwrap();
            ask(Report::Import(&result)).swap_remove(0)
        };
        assert_eq!(
            import(r#"{"imported":true,"reason":null,"sequence":7}"#),
            ("imported compatibility data #7".into(), None)
        );
        assert_eq!(
            import(r#"{"imported":false,"reason":"rollback","sequence":null}"#),
            (
                "refused: rollback; the compatibility data was left as it was".into(),
                None
            )
        );
    }

    #[test]
    fn credit_guard() {
        assert_eq!(
            safety(CreditGuard::RunSetting { works: false }),
            "unknown; recovery waits"
        );
    }
}
