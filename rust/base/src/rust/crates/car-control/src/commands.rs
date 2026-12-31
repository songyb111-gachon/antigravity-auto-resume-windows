//! `controlcli.dispatch`'s commands, each answered as the reference answers it.
//!
//! The match is exhaustive. The bridge deals with names supplied by a plug.
//! Machine actions go through [Host](crate::host::Host).

use car_machine::json::{Map, Str, Value};

use crate::bridge::{Command, GENERIC_ERROR, Given, Reply, flag, given, statistics_days};
use crate::error::{ControlError, Failure, Res};
use crate::layer::Control;

fn field<'a>(payload: &'a Map, name: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    payload.get(name).unwrap_or(&NULL)
}

pub fn run(control: &Control, command: Command, payload: &Map) -> Res<Reply> {
    let reply = match command {
        Command::Status if payload.get("editing") == Some(&Value::Bool(true)) => {
            Reply::named("status", control.window_status()?)
        }
        Command::Status => Reply::named("status", control.get_status()?),
        Command::Settings if payload.get("editing") == Some(&Value::Bool(true)) => {
            Reply::named("settings", Value::Object(control.editor_settings()?))
        }
        Command::Settings => Reply::named("settings", Value::Object(control.get_settings()?)),
        Command::Describe => Reply::named("schema", Value::Array(control.describe_settings())),
        Command::Defaults => Reply::named("settings", Value::Object(control.restore_defaults()?)),
        Command::Strings => Reply::Whole(strings(control)?),
        Command::Pending => {
            let labels = control.labels();
            Reply::named(
                "pending",
                Value::Array(control.list_pending(false, labels.as_deref())?),
            )
        }
        Command::PendingAll => {
            Reply::named("pending", Value::Array(control.list_pending(true, None)?))
        }
        Command::History => {
            let labels = control.labels();
            Reply::named("history", Value::Array(control.history(labels.as_deref())?))
        }
        Command::FailureSeen if payload.contains_key("through") => {
            let through = crate::seen::number(field(payload, "through"))
                .filter(|at| at.is_finite() && *at >= 0.)
                .ok_or_else(|| ControlError::plain(GENERIC_ERROR))?;
            Reply::named("result", control.acknowledge_through(through)?)
        }
        Command::FailureSeen => Reply::named("result", control.acknowledge_failure(None, false)?),
        Command::PluginCopy => Reply::named("result", control.plugin_copy()),
        Command::StateAccess => Reply::named("result", control.state_access()),
        Command::HostApp => Reply::named("result", control.host_app()?),
        Command::Dashboard => dashboard(control, payload)?,
        Command::Update
            if payload.contains_key("codex_homes")
                && payload.contains_key("expected_codex_homes") =>
        {
            let mut changes = payload.clone();
            let expected = changes.shift_remove("expected_codex_homes");
            let saved = control.edit_settings(|stored| {
                if !matches!(stored, Value::Object(map) if map.get("codex_homes") == expected.as_ref()) {
                    return Err(Failure::Control(ControlError::new("the list of Codex homes changed; try again", "state_busy")));
                }
                Ok(Value::Object(changes))
            })?;
            Reply::named("settings", Value::Object(saved))
        }
        Command::Update => Reply::named(
            "settings",
            Value::Object(control.update_settings(&Value::Object(payload.clone()))?),
        ),
        Command::Timeline => Reply::named(
            "result",
            control.timeline(field(payload, "interruption_id"))?,
        ),
        Command::Statistics => {
            let days = statistics_days(payload)?;
            Reply::named("result", control.statistics(days.as_ref())?)
        }
        Command::CheckSetting => Reply::named(
            "result",
            control.check_setting(field(payload, "name"), field(payload, "value"))?,
        ),
        Command::ConversationMessage => {
            // The text is named even to take it away - null - so a request that forgot it is refused.
            if matches!(given(payload, "text"), Given::Absent) {
                return Err(Failure::Control(ControlError::plain(
                    "a custom message has to be text",
                )));
            }
            Reply::named(
                "result",
                control.set_conversation_message(
                    field(payload, "thread_id"),
                    field(payload, "text"),
                )?,
            )
        }
        Command::PreviewContinuation => Reply::named(
            "result",
            control.preview_continuation(
                field(payload, "category"),
                field(payload, "changes"),
                field(payload, "thread_id"),
                field(payload, "once_words"),
            )?,
        ),
        Command::HomeSuggestion => Reply::named("result", control.home_suggestion()?),
        Command::HomeDismiss => Reply::named(
            "result",
            control.dismiss_home_suggestion(field(payload, "path"))?,
        ),
        Command::Logs => {
            let default = Value::from(500);
            let limit = payload.get("limit").unwrap_or(&default);
            Reply::named(
                "result",
                control.search_logs(field(payload, "query"), limit)?,
            )
        }
        Command::OnceWords => {
            // Without `text`, the words are read; with it, set - or, for null, taken away.
            if !matches!(given(payload, "text"), Given::Absent) {
                Reply::named(
                    "result",
                    control.set_once_words(
                        field(payload, "interruption_id"),
                        field(payload, "thread_id"),
                        field(payload, "text"),
                    )?,
                )
            } else {
                Reply::named(
                    "result",
                    control.once_words(field(payload, "interruption_id"))?,
                )
            }
        }
        Command::StartWatcher => Reply::named("result", control.start_watcher()?),
        // It asks; it never kills, and it reports what the single-instance mutex said.
        Command::StopWatcher => Reply::named("result", control.stop_watcher()?),
        Command::ClearHistory => Reply::named("result", control.clear_history("gui")?),
        Command::CancelAll => Reply::named("result", control.cancel_all_pending("gui")?),
        Command::Rescan => Reply::named("result", control.rescan("gui", true)?),
        Command::Demo => Reply::named("result", control.show_demo()?),
        Command::PowerAction => Reply::named("result", control.power_options()?),
        Command::DetectionCheck => Reply::named("result", control.detection_check()?),
        Command::OwnReport => Reply::named("result", control.own_report()?),
        Command::PowerArm => Reply::named(
            "result",
            control.arm_power_action(&Value::Object(payload.clone()), "dashboard", false)?,
        ),
        Command::PowerDisarm => {
            if !payload.is_empty() {
                return Err(Failure::Control(ControlError::plain(
                    "power-disarm takes no argument",
                )));
            }
            Reply::named("result", control.disarm_power_action("dashboard")?)
        }
        Command::Enabled => Reply::named("result", control.set_enabled(flag(payload)?)?),
        Command::Startup => {
            let on = flag(payload)?;
            Reply::named(
                "startup_enabled",
                Value::Bool(control.set_startup_enabled(on)?),
            )
        }
        Command::Cancel => Reply::named(
            "result",
            control.cancel_interruption(field(payload, "interruption_id"), "gui")?,
        ),
        Command::ResetBudget => Reply::named(
            "result",
            control.reset_recovery_budget(field(payload, "interruption_id"), "gui")?,
        ),
        Command::RetryNow => Reply::named(
            "result",
            control.request_retry_now(field(payload, "interruption_id"), "gui")?,
        ),
        Command::ThreadEnabled => {
            let thread = field(payload, "thread_id");
            let on = flag(payload)?;
            Reply::named("result", control.set_thread_enabled(thread, on, "gui")?)
        }
        Command::CancelThread => Reply::named(
            "result",
            control.cancel_thread(field(payload, "thread_id"), "gui")?,
        ),
        Command::InterruptionRecovery => {
            let on = flag(payload)?;
            Reply::named(
                "result",
                control.set_interruption_recovery(
                    field(payload, "interruption_id"),
                    field(payload, "thread_id"),
                    on,
                    "gui",
                )?,
            )
        }
        Command::Postpone => Reply::named(
            "result",
            control.postpone(
                field(payload, "interruption_id"),
                field(payload, "thread_id"),
                field(payload, "until"),
                field(payload, "preset"),
                field(payload, "minutes"),
                "gui",
            )?,
        ),
        Command::Unpostpone => Reply::named(
            "result",
            control.unpostpone(
                field(payload, "interruption_id"),
                field(payload, "thread_id"),
                "gui",
            )?,
        ),
        Command::ReleaseHold => Reply::named(
            "result",
            control.release_hold(
                field(payload, "interruption_id"),
                field(payload, "thread_id"),
                "gui",
            )?,
        ),
        Command::ThreadTier => {
            // The tier is named even to take it away - null - so a request that forgot it is refused.
            if matches!(given(payload, "tier"), Given::Absent) {
                return Err(Failure::Control(ControlError::new(
                    "invalid tier",
                    "invalid_tier",
                )));
            }
            Reply::named(
                "result",
                control.set_thread_tier(
                    field(payload, "thread_id"),
                    field(payload, "tier"),
                    field(payload, "interruption_id"),
                    "gui",
                )?,
            )
        }
        Command::ProjectRule => {
            let Given::Is(Value::Bool(always)) = given(payload, "always") else {
                return Err(Failure::Control(ControlError::new(
                    "always must be true or false",
                    "invalid_enabled",
                )));
            };
            let labels = control.labels();
            Reply::named(
                "result",
                control.set_project_rule(
                    field(payload, "interruption_id"),
                    field(payload, "thread_id"),
                    *always,
                    labels.as_deref(),
                    "gui",
                )?,
            )
        }
        Command::Compatibility => Reply::named("compatibility", control.compatibility(payload)?),
        Command::CompatImport => Reply::named("result", control.compat_import(payload)?),
        Command::CompatRefresh => Reply::named("result", control.compat_refresh()?),
        Command::Diagnostics => {
            Reply::named("result", control.diagnostics(field(payload, "path"))?)
        }
    };
    Ok(reply)
}

/// `dashboard`: what the Overview needs, in one round trip. Each part fails on its own.
fn dashboard(control: &Control, payload: &Map) -> Res<Reply> {
    let mut reply = Map::new();
    let mut status = if payload.get("editing") == Some(&Value::Bool(true)) {
        control.window_status()?
    } else {
        control.get_status()?
    };
    // The Dashboard's Diagnostics page is the one reader of the watcher's memory now (`memory_now`).
    control.add_memory_now(&mut status);
    reply.insert(Str::from("status"), status);
    let labels = control.labels();
    let parts: [(&str, Res<Value>); 3] = [
        (
            "pending",
            control
                .list_pending(false, labels.as_deref())
                .map(Value::Array),
        ),
        (
            "history",
            control.history(labels.as_deref()).map(Value::Array),
        ),
        ("week", control.statistics(Some(&Value::from(7)))),
    ];
    for (key, read) in parts {
        match read {
            Ok(value) => {
                reply.insert(Str::from(key), value);
            }
            Err(Failure::Control(error)) => {
                reply.insert(Str::from(format!("{key}_error")), Value::Str(error.message));
            }
            Err(Failure::Other(_)) => {
                reply.insert(
                    Str::from(format!("{key}_error")),
                    Value::from(GENERIC_ERROR),
                );
            }
        }
    }
    if matches!(reply.get("history"), Some(Value::Array(rows)) if rows.len() == crate::records::HISTORY_ROWS as usize)
        && let Ok(recent) = control.recent_outcomes(labels.as_deref())
        && !recent.is_empty()
    {
        reply.insert("recent".into(), Value::Array(recent));
    }
    Ok(Reply::Whole(reply))
}

/// `strings`: the interface vocabulary for the resolved language, handed over whole.
fn strings(control: &Control) -> Res<Map> {
    let host = &*control.host;
    let environ = |name: &str| host.environ(name);
    let windows = || host.windows_languages();
    let values = control.get_settings()?;
    let chosen = match values.get("interface_language") {
        Some(Value::Str(text)) => text.as_str().map(str::to_owned),
        _ => None,
    };
    car_words::l10n::set_preference(chosen.as_deref(), &environ, &windows);
    let language = car_words::interface::language(&environ, &windows);
    let catalog = car_words::interface::catalog(&environ, &windows);
    let mut strings = Map::new();
    for (key, text) in catalog {
        strings.insert(Str::from(key), Value::from(text));
    }
    let mut endonyms = Map::new();
    for (locale, name) in car_words::l10n::offered_endonyms() {
        endonyms.insert(Str::from(locale), Value::from(name));
    }
    Ok([
        ("language", Value::from(language)),
        ("strings", Value::Object(strings)),
        ("preference", Value::from(car_words::l10n::preference())),
        (
            "system_language",
            Value::from(car_words::l10n::from_system(&environ, &windows)),
        ),
        ("endonyms", Value::Object(endonyms)),
    ]
    .into_iter()
    .map(|(key, value)| (Str::from(key), value))
    .collect())
}
