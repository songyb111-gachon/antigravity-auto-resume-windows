//! `compat`: the command that prints the engine's compatibility verdict and its checks.

use super::*;
use car_watcher::parts::Report;

/// `" ".join(text.split())`.
pub(super) fn words_joined(text: &str) -> String {
    text.split(car_machine::pytext::is_space)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn cmd_compat(
    machine: &Machine,
    global: &Global,
    args: &Namespace,
    io: &mut Io,
) -> Done {
    let app = app_of(machine, global)?;
    if let Some(file) = args.get("import_file").text() {
        let result = app
            .host()
            .compat_import(&app.state_dir(), &Str::from(file), &Value::from("file"))
            .map_err(|raised| CliError(raised.message))?;
        let imported = pyval::truthy(&view_field(&result, "imported"));
        if imported {
            let _ = app.host().signal(Event::Wake, &app.state_dir());
        }
        if probes::report(&app, io, Report::Import(&result), None) {
            return Ok(if imported { EXIT_OK } else { EXIT_ERROR });
        }
        if imported {
            io.say(&format!(
                "imported registry data #{} (cache {})",
                text_of(Some(&view_field(&result, "sequence"))),
                text_of(Some(&view_field(&result, "cache")))
            ));
            return Ok(EXIT_OK);
        }
        io.say(&format!(
            "refused: {}; the existing cache was left as it was",
            text_of(Some(&view_field(&result, "reason")))
        ));
        return Ok(EXIT_ERROR);
    }
    let view = if args.get("live").on() {
        app.require_settings()?;
        let explicit = app.codex_exe_override.clone().or_else(|| {
            machine
                .env(car_config::names::ENV_CODEX_EXE)
                .filter(|each| !each.is_empty())
        });
        app.host()
            .compat_live_view(
                &app.state_dir(),
                &app.codex_home,
                &explicit.map_or(Value::Null, Value::from),
            )
            .map_err(|raised| CliError(raised.message))?
    } else {
        compat_view(&app)
    };
    if args.get("json").on() {
        let text = to_string(&view, &Options::wire().indent(2))
            .map_err(|_| CliError("Out of range float values are not JSON compliant".to_owned()))?;
        for line in text.split('\n') {
            io.say(line);
        }
        return Ok(EXIT_OK);
    }
    if probes::report(&app, io, Report::Compatibility(&view), None) {
        return Ok(EXIT_OK);
    }
    let overall = index(&view, "overall")?;
    io.say(&format!(
        "compatibility    : {} ({})",
        text_of(Some(&overall)),
        if pyval::truthy(&view_field(&view, "live")) {
            "checked now".to_owned()
        } else {
            view_status(&app, &view)
        }
    ));
    if !car_config::names::lacks("engine") {
        let engine = index(&view, "engine")?;
        let version = index(&engine, "version")?;
        io.say(&format!(
            "engine version   : {}",
            if pyval::truthy(&version) {
                text_of(Some(&version))
            } else {
                "not found".to_owned()
            }
        ));
    }
    io.say(&format!("reported         : {}", reported_words(&view)));
    let data = view_field(&view, "data");
    if pyval::truthy(&data) {
        let sequence = view_field(&data, "cache_sequence");
        io.say(&format!(
            "registry data    : {} (bundled {} #{}, cache {}{})",
            text_of(Some(&index(&data, "source")?)),
            text_of(Some(&index(&data, "bundled")?)),
            text_of(Some(&index(&data, "bundled_sequence")?)),
            text_of(Some(&index(&data, "cache")?)),
            if matches!(sequence, Value::Null) {
                String::new()
            } else {
                format!(" #{}", text_of(Some(&sequence)))
            }
        ));
    }
    for line in capability_lines(&view, false)? {
        io.say(&line);
    }
    Ok(EXIT_OK)
}
