//! `_tool(name, arguments)`: the MCP server's answer to each of its own tools.

use super::*;

/// Said after the count when the list is as long as it may be (v0.6.29).
const OLDER_LEFT_OUT: &str =
    " That is as many as one list holds: finished recoveries older than these are not in it.";

/// A whole number a client wrote as `30.0`, which JSON Schema's `integer` takes too (v0.6.29); anything else as given.
fn whole(value: Value) -> Value {
    match value {
        Value::Float(x) if x.fract() == 0.0 && x.abs() < 1e15 => Value::from(x as i64),
        other => other,
    }
}

impl<'a> Server<'a> {
    pub(super) fn tool(&self, name: &str, arguments: &Map) -> Out<Value> {
        let control = self.control;
        let id = || arg(arguments, "interruption_id");
        let thread = || arg(arguments, "thread_id");
        match name {
            car_config::names::TOOL_OPEN_SETTINGS => {
                let data = self.snapshot()?;
                let status = field(&data, "status").cloned().unwrap_or(Value::Null);
                let summary = format!(
                    "Auto recovery is {}; the watcher is {}; {} pending.",
                    if field(&status, "enabled").is_some_and(car_machine::pyval::truthy) {
                        "on"
                    } else {
                        "paused"
                    },
                    running_word(
                        field(&status, "watcher_running"),
                        "running",
                        "not running",
                        "in an unknown state"
                    ),
                    count(field(&status, "pending"))?
                );
                Ok(reply(
                    summary,
                    &data,
                    Some(object([(
                        "openai/outputTemplate",
                        Value::from(SETTINGS_UI),
                    )])),
                ))
            }
            car_config::names::TOOL_GET_STATUS => {
                let status = self.status()?;
                let summary = format!(
                    "Auto recovery {}, watcher {}, {} pending, version {}.",
                    if field(&status, "enabled").is_some_and(car_machine::pyval::truthy) {
                        "enabled"
                    } else {
                        "paused"
                    },
                    running_word(
                        field(&status, "watcher_running"),
                        "running",
                        "not running",
                        "unknown"
                    ),
                    count(field(&status, "pending"))?,
                    match field(&status, "version") {
                        Some(value) => pytext::py_str(value),
                        None => return Err(Raised::Other),
                    }
                );
                Ok(reply(summary, &status, None))
            }
            car_config::names::TOOL_LIST_PENDING => {
                let include = arguments
                    .get("include_finished")
                    .is_some_and(car_machine::pyval::truthy);
                let (rows, left) = if include {
                    control.history_and_waiting()?
                } else {
                    (control.list_pending(false, None)?, false)
                };
                let mut summary = format!(
                    "{} recover{} listed.",
                    rows.len(),
                    if rows.len() == 1 { "y" } else { "ies" }
                );
                if left {
                    summary.push_str(OLDER_LEFT_OUT);
                }
                Ok(reply(
                    summary,
                    &object([("pending", Value::Array(rows))]),
                    None,
                ))
            }
            car_config::names::TOOL_UPDATE_SETTINGS => {
                if arguments.is_empty() {
                    return refuse("name at least one setting to change");
                }
                let mut named: Vec<&Str> = arguments.keys().collect();
                named.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
                let dashboard: Vec<String> = named
                    .iter()
                    .filter(|key| {
                        key.as_str()
                            .is_some_and(|each| DASHBOARD_ONLY.contains(&each))
                    })
                    .map(|key| key.as_str().unwrap_or_default().to_owned())
                    .collect();
                if !dashboard.is_empty() {
                    return refuse(format!("{}{}", words::restricted(), dashboard.join(", ")));
                }
                let schema = settings_schema();
                let Some(Value::Object(offered)) = field(&schema, "properties") else {
                    return Err(Raised::Other);
                };
                let refused: Vec<Str> = named
                    .iter()
                    .filter(|key| !offered.contains_key(**key))
                    .map(|key| (*key).clone())
                    .collect();
                if !refused.is_empty() {
                    let mut said = words::restricted().into_bytes();
                    for (index, key) in refused.iter().enumerate() {
                        if index > 0 {
                            said.extend_from_slice(b", ");
                        }
                        said.extend_from_slice(key.as_bytes());
                    }
                    return refuse(Str::from_surrogatepass(said).unwrap_or_default());
                }
                let values = control.update_settings(&Value::Object(arguments.clone()))?;
                let mut said = b"Updated ".to_vec();
                for (index, key) in named.iter().enumerate() {
                    if index > 0 {
                        said.extend_from_slice(b", ");
                    }
                    said.extend_from_slice(key.as_bytes());
                }
                said.push(b'.');
                Ok(reply(
                    Str::from_surrogatepass(said).unwrap_or_default(),
                    &object([("settings", Value::Object(values))]),
                    None,
                ))
            }
            car_config::names::TOOL_PREVIEW_RECOVERY_MESSAGE => {
                let changes = arg(arguments, "changes");
                if !matches!(changes, Value::Null) {
                    let Value::Object(changes) = &changes else {
                        return refuse("changes must be an object");
                    };
                    let allowed = [
                        "interface_language",
                        "continuation_language",
                        "continuation_style",
                        "custom_message_mode",
                    ];
                    if changes
                        .keys()
                        .any(|key| !key.as_str().is_some_and(|each| allowed.contains(&each)))
                    {
                        return refuse(words::preview_only());
                    }
                }
                let preview = control.preview_continuation(
                    &arg(arguments, "category"),
                    &changes,
                    &Value::Null,
                    &Value::Null,
                )?;
                let said = match field(&preview, "text") {
                    Some(Value::Str(text)) => text.clone(),
                    _ => return Err(Raised::Other),
                };
                Ok(reply(said, &object([("preview", preview)]), None))
            }
            car_config::names::TOOL_RESTORE_DEFAULT_SETTINGS => {
                let mut saved = control.restore_settings(true)?;
                // Keep Dashboard text on disk and out of the reset reply.
                let mut kept = false;
                for (name, value) in &mut saved {
                    if name
                        .as_str()
                        .is_some_and(car_policy::settings::is_custom_text)
                        && *value != Value::Null
                    {
                        kept = true;
                        *value = Value::Null;
                    }
                }
                let summary = if kept {
                    "Settings restored to their defaults. Custom and conversation messages were kept."
                } else {
                    "Settings restored to their defaults."
                };
                Ok(reply(
                    summary,
                    &object([("settings", Value::Object(saved))]),
                    None,
                ))
            }
            car_config::names::TOOL_PAUSE_AUTO_RECOVERY => {
                let done = control.set_enabled(false)?;
                Ok(reply(
                    "Automatic recovery is paused. Nothing will be sent until it is resumed.",
                    &done,
                    None,
                ))
            }
            car_config::names::TOOL_TURN_OFF_POWER_ACTION => {
                let done = control.disarm_power_action("mcp")?;
                let changed = field(&done, "changed").is_some_and(car_machine::pyval::truthy);
                Ok(reply(
                    if changed {
                        "The power action is off: this PC stays on when the recoveries finish."
                    } else {
                        "The power action was already off."
                    },
                    &done,
                    None,
                ))
            }
            car_config::names::TOOL_RESUME_AUTO_RECOVERY => {
                let done = control.set_enabled(true)?;
                Ok(reply(
                    "Automatic recovery is on again. Every check still applies.",
                    &done,
                    None,
                ))
            }
            car_config::names::TOOL_CANCEL_RECOVERY => {
                let done = control.cancel_interruption(&id(), "mcp")?;
                let said = format!("{}.", capitalised(&text(field(&done, "message"))?));
                Ok(reply(said, &done, None))
            }
            car_config::names::TOOL_RESET_RECOVERY_BUDGET => {
                let done = control.reset_recovery_budget(&id(), "mcp")?;
                let mut said =
                    "Attempts restored; it is waiting again. Nothing was sent.".to_owned();
                if let Some(note) = field(&done, "note")
                    && car_machine::pyval::truthy(note)
                {
                    said.push_str(" Note: ");
                    said.push_str(&text(Some(note))?);
                    said.push('.');
                }
                Ok(reply(said, &done, None))
            }
            car_config::names::TOOL_POSTPONE_RECOVERY => {
                let done = control.postpone(
                    &id(),
                    &thread(),
                    &Value::Null,
                    &arg(arguments, "preset"),
                    &whole(arg(arguments, "minutes")),
                    "mcp",
                )?;
                Ok(reply(
                    "Postponed: nothing is sent for it before not_before. Nothing was sent; every check still applies.",
                    &done,
                    None,
                ))
            }
            car_config::names::TOOL_RELEASE_HOLD => {
                let done = control.release_hold(&id(), &thread(), "mcp")?;
                Ok(reply(
                    "It may continue now. Nothing was sent; the watcher still runs every check.",
                    &done,
                    None,
                ))
            }
            car_config::names::TOOL_DISABLE_CONVERSATION_RECOVERY => {
                let done = control.cancel_thread(&thread(), "mcp")?;
                Ok(reply(
                    "Automatic recovery is off for that conversation.",
                    &done,
                    None,
                ))
            }
            car_config::names::TOOL_ENABLE_CONVERSATION_RECOVERY => {
                let done = control.set_thread_enabled(&thread(), true, "mcp")?;
                Ok(reply(
                    "Automatic recovery is on again for that conversation. Nothing was sent; every check still applies.",
                    &done,
                    None,
                ))
            }
            car_config::names::TOOL_GET_RECOVERY_STATISTICS => {
                let days = statistics_days(arguments)?;
                let done = control.statistics(days.as_ref())?;
                let rate = field(&done, "success_rate");
                let rate = match rate {
                    None | Some(Value::Null) => "not enough data yet".to_owned(),
                    Some(Value::Float(x)) => {
                        let rounded = (x * 100.0).round_ties_even();
                        if !rounded.is_finite() {
                            return Err(Raised::Other);
                        }
                        format!("{}%", rounded as i128)
                    }
                    Some(Value::Int(int)) => match int.as_i64() {
                        Some(each) => format!("{}%", i128::from(each) * 100),
                        None => return Err(Raised::Other),
                    },
                    Some(_) => return Err(Raised::Other),
                };
                let said = format!(
                    "{} interruptions, {} continuations sent, {} recovered; success rate {}.",
                    count(field(&done, "interruptions_detected"))?,
                    count(field(&done, "continuations_submitted"))?,
                    count(field(&done, "outcomes").and_then(|each| field(each, "recovered")))?,
                    rate
                );
                Ok(reply(said, &done, None))
            }
            car_config::names::TOOL_GET_RECOVERY_TIMELINE => {
                let done = control.timeline(&id())?;
                let events = match field(&done, "events") {
                    Some(Value::Array(events)) => events.len(),
                    _ => return Err(Raised::Other),
                };
                Ok(reply(format!("{events} events."), &done, None))
            }
            car_config::names::TOOL_CLEAR_RECOVERY_HISTORY => {
                let done = control.clear_history("mcp")?;
                let said = format!(
                    "{} finished recoveries hidden; {} kept visible because they may still change. Nothing was deleted.",
                    count(field(&done, "hidden"))?,
                    count(field(&done, "kept"))?
                );
                Ok(reply(said, &done, None))
            }
            car_config::names::TOOL_START_WATCHER => {
                let done = control.start_watcher()?;
                let state = match field(&done, "state") {
                    Some(Value::Str(state)) => state.as_str().map(str::to_owned),
                    _ => None,
                };
                let mut said = start_wording(state.as_deref()).to_owned();
                let mut done = done;
                if field(&done, "started").is_some_and(car_machine::pyval::truthy) {
                    let ends = control.launch_ends_with_job();
                    if let Value::Object(map) = &mut done {
                        map.insert(
                            Str::from(if words::plugin() {
                                "ends_with_codex"
                            } else {
                                "ends_with_job"
                            }),
                            ends.map_or(Value::Null, Value::Bool),
                        );
                    }
                    if ends != Some(false) && state.as_deref() != Some("exited") {
                        said.push(' ');
                        let warning = if ends == Some(true) {
                            words::ends()
                        } else {
                            words::may_end()
                        };
                        said.push_str(&warning);
                    }
                }
                Ok(reply(said, &done, None))
            }
            car_config::names::TOOL_RETRY_NOW => {
                let done = control.request_retry_now(&id(), "mcp")?;
                let said = format!(
                    "{}. The watcher still revalidates it, still needs the conversation open, and still refuses anything uncertain.",
                    capitalised(&text(field(&done, "note"))?)
                );
                Ok(reply(said, &done, None))
            }
            _ => Err(Raised::Other),
        }
    }
}
