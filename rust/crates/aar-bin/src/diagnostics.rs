//! The command exports the published desktop schema. The core's capability
//! switches hide these fields together with its multi-home and engine UI.
use aar_product::Antigravity;
use car_bin::{
    argparse::Namespace,
    cli::{Io, Machine, stamp},
};
use car_control::{Control, Failure, diagnostics::Redactor};
use car_machine::{
    json::{self, Map, Options, Value},
    pyfile, pyval,
};
use car_policy::settings;
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(super) fn run(machine: &Machine, product: &Antigravity, args: &Namespace, io: &mut Io) -> i32 {
    match export(machine, product, args) {
        Ok(path) => {
            io.say(&format!("diagnostics written to {}", path.display()));
            io.say("ids are aliases and paths are removed; read the file before sharing it");
            0
        }
        Err(message) => {
            io.warn(&format!("error: {message}"));
            1
        }
    }
}

fn export(machine: &Machine, product: &Antigravity, args: &Namespace) -> Result<PathBuf, String> {
    let control = machine.control(machine.paths(args.get("home").text())?);
    let target = args
        .get("out")
        .text()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_dir().unwrap_or_default().join(format!(
                car_config::product_text!(export_name),
                stamp(&*machine.host, "%Y%m%d-%H%M%S")
            ))
        });
    if target.exists() {
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        return Err(format!("refusing to overwrite {name}"));
    }
    let mut document = control
        .collect_bundle(&Redactor::new(&control))
        .map_err(|failure| match failure {
            Failure::Control(error) => {
                String::from_utf8_lossy(error.message.as_bytes()).into_owned()
            }
            Failure::Other(class) => class,
        })?;
    if let Value::Object(bundle) = &mut document {
        complete(bundle, &control, product);
    }
    // No unredacted intermediate file. Use the host's exclusive create
    // even if a different writer won the race while we collected.
    let text = json::to_string(&document, &Options::new().indent(1).ensure_ascii(false))
        .map_err(|_| "ValueError")?;
    let failure = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => "that file already exists; choose a new name",
        _ => "OSError",
    };
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(failure)?;
    }
    control
        .host
        .create_file(&target)
        .map_err(failure)?
        .write_all(text.replace('\n', "\r\n").as_bytes())
        .map_err(failure)?;
    Ok(target)
}

fn complete(bundle: &mut Map, control: &Control, product: &Antigravity) {
    let windows = car_platform::measurehands::windows_build();
    if let Some(Value::Object(system)) = bundle.get_mut("system") {
        system.insert(
            "windows".into(),
            windows.as_deref().map_or(Value::Null, Value::from),
        );
    }
    if let Some(Value::Object(settings)) = bundle.get_mut("settings") {
        legacy(settings, control);
    }
    if let Some(Value::Object(status)) = bundle.get_mut("status")
        && let Some(Value::Object(watcher)) = status.get_mut("watcher")
    {
        // The public status omits the gate word. Only take it from the
        // same heartbeat, and never copy arbitrary stored text.
        let mut gate = "unknown".into();
        if let Ok(seen) = control.observe() {
            let beat = seen.watcher;
            let value = beat.engine_state.to_value();
            if watcher.get("last_tick_at") == Some(&beat.last_tick_at.to_value())
                && watcher.get("started_at") == Some(&beat.started_at.to_value())
                && watcher.get("pid") == Some(&beat.pid.to_value())
                && matches!(
                    pyval::text(&value),
                    Some(
                        "verified"
                            | "checked"
                            | "structurally_compatible"
                            | "incompatible"
                            | "failed_here"
                    )
                )
            {
                gate = value;
            }
        }
        watcher.insert("engine_state".into(), gate);
    }
    // The CLI supplies no local() callback in 0.1.4. Only view(), never
    // live(), omits the folder and the relay's process identity.
    let desktop = control.host.compat_view(&control.state_dir(), &Map::new());
    if let Some(Value::Object(check)) = bundle.get_mut("detection_check")
        && !check.contains_key("error")
    {
        history(check, product, control.host.now());
        check.insert("desktop".into(), desktop.clone());
    }
    bundle.insert("compatibility".into(), desktop);
    let report = control
        .own_report_for_bundle()
        .and_then(|value| published_report(value, windows.as_deref()))
        .unwrap_or_else(|class| Value::Object(Map::from_iter([("error".into(), class.into())])));
    bundle.insert("compatibility_report".into(), report);
}

// The core has checked the complete evidence document. Change only the
// product's fixed prose and Windows build, then measure the actual bytes
// again. A refusal passes through without becoming an empty report.
fn published_report(mut envelope: Value, windows: Option<&str>) -> Result<Value, String> {
    use car_control::ownreport::document;
    use car_machine::hash::{hex, sha256};

    let Value::Object(fields) = &mut envelope else {
        return Err("TypeError".into());
    };
    let Some(report) = fields.get_mut("report") else {
        return Ok(envelope);
    };
    let Value::Object(body) = report else {
        return Err("TypeError".into());
    };
    body.insert(
        "windows".into(),
        windows
            .filter(|v| document::windows_shape(v))
            .map_or(Value::Null, Value::from),
    );
    body.insert("rule".into(), concat!(
        "a record counts for this version only when the product's compatibility log lines before and after it - ",
        "or the Antigravity Desktop version installed now - name this version and no other"
    ).into());
    body.insert("note".into(), concat!(
        "Written on this PC from its own records and sent nowhere: counts, states and times, with no conversation ",
        "text, identifiers, paths or names. progress_items are null: the Dashboard does not read Antigravity's ",
        "conversation files."
    ).into());
    let raw = document::encode(report).map_err(|_| "DocumentError")?;
    if raw.len() > document::MAX_BYTES {
        return Ok(Value::Object(Map::from_iter([(
            "refusal".into(),
            document::TOO_LARGE.into(),
        )])));
    }
    fields.insert("bytes".into(), (raw.len() as u64).into());
    fields.insert("sha256".into(), hex(&sha256(raw.as_bytes())).into());
    Ok(envelope)
}

// Inactive switches are deliberately unavailable to the engine. Read
// only for display, with the settings reader's bounds and coercers.
fn historical(path: &Path) -> Option<Map> {
    if !pyfile::ordinary(path, false) {
        return None;
    }
    let mut text = String::new();
    pyfile::open(path)
        .ok()?
        .take(settings::MAX_SETTINGS_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > settings::MAX_SETTINGS_BYTES {
        return None;
    }
    car_machine::compat::loads(&text).ok()?.into_object().ok()
}

fn legacy(settings: &mut Map, control: &Control) {
    if let Some(start) = settings.shift_remove("start_with_app") {
        settings.insert("start_with_codex".into(), start);
    }
    let raw = historical(&control.settings_path()).unwrap_or_default();
    let os = control.host.os();
    for field in settings::FIELDS {
        let flag = match field.name {
            "recover_network_transient" | "recover_stream_interrupted" => true,
            "codex_exe"
            | "custom_message_network_transient"
            | "custom_message_stream_interrupted" => false,
            _ => continue,
        };
        let value = raw.get(field.name).map_or_else(
            || field.default.value(),
            |v| settings::coerce_field(&*os, field, v),
        );
        let shown = if flag {
            value
        } else if pyval::truthy(&value) {
            "<set>".into()
        } else {
            Value::Null
        };
        settings.insert(field.name.into(), shown);
    }
}

fn history(check: &mut Map, product: &Antigravity, now: f64) {
    let (at, read) = product.observed_history();
    let home = Value::Object(Map::from_iter([
        ("home".into(), Value::Null),
        ("state_written".into(), Value::Null),
        (
            "history_written".into(),
            at.map_or(Value::Null, Value::Float),
        ),
        ("current".into(), at.is_some().into()),
        ("readable".into(), read.into()),
        ("cloud_tasks".into(), Value::Null),
    ]));
    check.insert("homes".into(), Value::Array(vec![home]));
    check.insert("cloud_tasks".into(), Value::Null);
    // Replace just the engine's split-id section, leaving aliases and
    // any settings warning from this check intact.
    let word = |key: &str, fields: &[(&str, String)]| {
        car_words::l10n::text(key, "en", fields).unwrap_or_else(|| key.to_owned())
    };
    let Some(Value::Array(lines)) = check.get_mut("lines") else {
        return;
    };
    let title = Value::from(word("check.split_title", &[]));
    let Some(start) = lines.iter().position(|line| line == &title) else {
        return;
    };
    let Some(tail) = lines.get(start..) else {
        return;
    };
    let Some(length) = tail.iter().position(|line| line == &Value::from("")) else {
        return;
    };
    let name = word("check.desktop_home", &[]);
    let line = if read {
        let age = car_watcher::checkup::ago(at.map(|t| now - t), "en");
        word(
            "check.desktop_history_written",
            &[("home", name), ("history", age)],
        )
    } else {
        word("check.home_unreadable", &[("home", name)])
    };
    lines.splice(
        start..start.saturating_add(length),
        [
            word("check.desktop_history", &[]).into(),
            format!("  {line}").into(),
        ],
    );
}
