//! The status and doctor probes are meaningful only for a product with an engine.
use super::*;
use car_config::names::lacks;

pub(super) fn status(machine: &Machine, app: &App, io: &mut Io) -> Result<(), CliError> {
    if !lacks("engine") {
        let found = machine.outside.backend(app);
        for line in machine.outside.backend_logged() {
            app.info(io, &line);
        }
        match found {
            Ok(backend) => {
                io.say(&format!("{ENGINE_LABEL:<17}: {}", backend.codex_exe));
                if !lacks("compatibility") {
                    let word = machine.outside.engine_word(app, &backend.engine_version);
                    io.say(&format!(
                        "engine version   : {}  ({})",
                        backend.engine_version,
                        engine_words(word.as_deref(), machine.outside.engine_on_app_server()).0
                    ));
                } else {
                    io.say(&format!("engine version   : {}", backend.engine_version));
                }
                let paired = machine.outside.app_paired(app, &backend);
                for line in machine.outside.backend_logged() {
                    app.info(io, &line);
                }
                let elsewhere =
                    if paired.identity.is_some() && paired.looked.codex_exe != backend.codex_exe {
                        format!("; {ELSEWHERE_SHORT}")
                    } else {
                        String::new()
                    };
                io.say(&format!(
                    "{APP_LABEL:<17}: {}",
                    match paired.identity {
                        Some((pid, server)) => format!(
                            "running (pid {pid}, {SERVER_LABEL} server pid {server}{elsewhere})"
                        ),
                        None if paired.app_look == "unmatched" => UNMATCHED_APP.to_owned(),
                        None => "not running / not paired".to_owned(),
                    }
                ));
            }
            Err(raised) => io.say(&format!(
                "{ENGINE_LABEL:<17}: unavailable ({})",
                raised.message
            )),
        }
    }
    if !lacks("compatibility") {
        let view = compat_view(app);
        let overall = index(&view, "overall")?;
        io.say(&format!(
            "compatibility    : {} ({})",
            text_of(Some(&overall)),
            view_status(app, &view)
        ));
    }
    Ok(())
}

pub(super) fn doctor(
    machine: &Machine,
    app: &App,
    io: &mut Io,
    failed: &mut Vec<String>,
) -> Result<bool, CliError> {
    if lacks("engine") {
        return Ok(true);
    }
    let fail = |failed: &mut Vec<String>, io: &mut Io, line: String| {
        io.say(&line);
        failed.push(line);
    };
    let outside = &machine.outside;
    let found = outside.backend(app);
    for line in outside.backend_logged() {
        app.info(io, &line);
    }
    let backend = match found {
        Ok(backend) => {
            io.say(&format!("{EXE_LABEL:<17}: {}", backend.codex_exe));
            if !lacks("compatibility") {
                let word = outside.engine_word(app, &backend.engine_version);
                io.say(&format!(
                    "engine version   : {} ({})",
                    backend.engine_version,
                    engine_words(word.as_deref(), outside.engine_on_app_server()).1
                ));
            } else {
                io.say(&format!("engine version   : {}", backend.engine_version));
            }
            Some(backend)
        }
        Err(raised) => {
            if outside.app_running_now() != Some(false) {
                let line = format!("{EXE_LABEL:<17}: FAIL ({})", raised.message);
                fail(failed, io, line);
                io.say(&format!("{PROBLEM}{}", words_joined(&failed[0])));
                return Ok(false);
            }
            io.say(&format!("{EXE_LABEL:<17}: {CLOSED_ENGINE}"));
            None
        }
    };
    if let Some(backend) = &backend {
        if !lacks("compatibility") {
            progress(machine, io, "check", 1, DOCTOR_CHECKS);
            let live = match outside.doctor_live_view(app, backend) {
                Ok(Value::Null) => None,
                Ok(view) => Some(view),
                Err(raised) => {
                    io.say(&format!(
                        "compatibility    : unavailable ({})",
                        raised.class
                    ));
                    None
                }
            };
            if let Some(live) = &live {
                let overall = text_of(Some(&index(live, "overall")?));
                io.say(&format!("compatibility    : {overall} (checked now)"));
                for line in capability_lines(live, true)? {
                    io.say(&line);
                }
                if overall == "incompatible" || overall == "failed_here" {
                    failed.push(format!("compatibility    : {overall} (checked now)"));
                }
            }
            progress(machine, io, "check", 2, DOCTOR_CHECKS);
            let report = compat_view(app);
            io.say(&format!(
                "watcher's report : {} ({})",
                text_of(Some(&index(&report, "overall")?)),
                view_status(app, &report)
            ));
            io.say(&format!(
                "reported         : {}",
                reported_words(live.as_ref().unwrap_or(&report))
            ));
        }
        progress(machine, io, "check", 3, DOCTOR_CHECKS);
        io.say(&format!("{HOME_LABEL:<17}: {}", app.codex_home));
        let paired = outside.app_paired(app, backend);
        for line in outside.backend_logged() {
            app.info(io, &line);
        }
        match paired.identity {
            Some((pid, server)) => {
                io.say(&format!(
                    "{APP_LABEL:<17}: main pid {pid}, {SERVER_LABEL} app-server pid {server}"
                ));
                if paired.looked.codex_exe != backend.codex_exe {
                    io.say(&format!(
                        "                   {ELSEWHERE_SHORT}: {} ({})",
                        paired.looked.codex_exe, paired.looked.engine_version
                    ));
                }
            }
            None if paired.app_look == "closed" => {
                io.say(&format!("{APP_LABEL:<17}: {CLOSED_APP}"))
            }
            None => {
                let line = format!(
                    "{APP_LABEL:<17}: {}",
                    if paired.app_look == "unmatched" {
                        UNMATCHED_APP
                    } else {
                        "not running or not paired with the configured engine"
                    }
                );
                fail(failed, io, line);
            }
        }
        progress(machine, io, "check", 4, DOCTOR_CHECKS);
    }
    Ok(true)
}
