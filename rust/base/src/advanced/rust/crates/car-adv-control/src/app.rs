//! Control for an application that supplies its own capabilities. Only management
//! commands are shared. A native card may ask for a home even when its switch is off.
use crate::control::meter::METER;
use crate::control::{context::Live, conversations, kit::field, resets::Result};
use crate::surfaces;
use crate::vocabulary::{ArmingState, BridgeCommand as Command};
use car_machine::app::{
    error::{Answer, Coverage},
    evidence::{QuotaKey, Scope},
    spec::{Edition, Spec},
    traits::{Meter, Reader},
};
use car_machine::json::Value;
use car_policy::plug::Surface;

mod usage;

type Conversations<'a> = (&'a Spec, &'a dyn Reader, Scope);

pub fn answer<'a>(
    runtime: &dyn Live,
    name: Surface,
    facts: &Value,
    conversations: impl FnOnce() -> Option<Conversations<'a>>,
    quota: impl FnOnce() -> Option<(&'a Spec, &'a dyn Meter, Scope, QuotaKey)>,
) -> Result<Option<Value>> {
    let registry = runtime.registry();
    match name {
        Surface::Bridge => {
            let command = field(facts, "command");
            let argument = field(facts, "argument");
            let (Value::Str(word), Value::Object(args)) = (&command, &argument) else {
                return Ok(None);
            };
            let Some(command_id) = word.as_str().and_then(Command::parse) else {
                return Ok(None);
            };
            match command_id {
                Command::AdvancedConversations if args.is_empty() => {
                    let Some((spec, reader, scope)) = conversations() else {
                        return Ok(None);
                    };
                    return conversations::view_with(runtime, |off| {
                        if scope.product() != spec.product.id {
                            return Ok(None);
                        }
                        let Ok(found) = reader.list(&scope) else {
                            return Ok(None);
                        };
                        if found.coverage != Coverage::Whole {
                            return Ok(None);
                        }
                        let mut rows = Vec::new();
                        for item in found.items {
                            if item.conversation.scope() != &scope {
                                return Ok(None);
                            }
                            let id = item.conversation.id().as_str();
                            if off.contains(id) {
                                continue;
                            }
                            let Answer::Known(eligible) = item.eligible else {
                                return Ok(None);
                            };
                            if !eligible {
                                continue;
                            }
                            let Answer::Known(watched) =
                                spec.may_watch(&item.kind, Edition::Advanced)
                            else {
                                return Ok(None);
                            };
                            if watched {
                                let Some(label) = item.label else {
                                    return Ok(None);
                                };
                                rows.push((id.to_owned(), label.as_str().to_owned()));
                            }
                        }
                        rows.truncate(conversations::LIMIT as usize);
                        Ok(Some(rows))
                    })
                    .map(Some);
                }
                _ if registry.is_empty() => return Ok(None),
                Command::AdvancedList => {
                    let mut answer = surfaces::app_bridge(runtime, &command, &argument)?;
                    if let Some(value) = &mut answer {
                        no_resubmission(value);
                    }
                    return Ok(answer);
                }
                Command::AdvancedDisarmAll => (),
                Command::AdvancedWords => {
                    // The page requests words before it asks for the list. Its catalog can
                    // also contain the names of features absent on this installation.
                    let mut answer = surfaces::app_bridge(runtime, &command, &argument)?;
                    if let Some(Value::Object(result)) = &mut answer
                        && let Some(Value::Object(words)) = result.get_mut("words")
                    {
                        words.retain(|key, _| {
                            key.as_str().is_some_and(|key| {
                                key.strip_prefix("name.")
                                    .is_none_or(|id| registry.get(id).is_some())
                            })
                        });
                    }
                    return Ok(answer);
                }
                Command::AdvancedSendNow if registry.get("send_now").is_some() => (),
                Command::AdvancedStatement
                | Command::AdvancedArm
                | Command::AdvancedDisarm
                | Command::AdvancedWatchLog
                | Command::AdvancedOption => {
                    let Some(Value::Str(id)) = args.get("capability") else {
                        return Ok(None);
                    };
                    if id.as_str().and_then(|id| registry.get(id)).is_none() {
                        return Ok(None);
                    }
                }
                _ => return Ok(None),
            }
            surfaces::app_bridge(runtime, &command, &argument)
        }
        _ if registry.is_empty() => Ok(None),
        Surface::Mcp => {
            if field(facts, "request") == crate::control::kit::text("tools") {
                return Ok(Some(crate::control::kit::object(vec![(
                    "tools",
                    surfaces::tools_for(false),
                )])));
            }
            let mut answer = surfaces::mcp(runtime, facts)?;
            if let Some(Value::Object(result)) = &mut answer
                && let Some(data) = result.get_mut("data")
            {
                no_resubmission(data);
            }
            Ok(answer)
        }
        Surface::Status | Surface::Tray | Surface::Diagnostics => {
            let mut shown = surfaces::badge(runtime);
            if matches!(name, Surface::Status | Surface::Tray)
                && registry.get(METER).is_some()
                && runtime.states(true, &[]).get(METER) == Some(ArmingState::Armed)
                && let Some((spec, meter, scope, key)) = quota()
            {
                let answer = usage::view(spec, meter, &scope, &key, runtime.now());
                shown.insert("meter".into(), usage::display(answer));
            }
            Ok(Some(Value::Object(shown)))
        }
    }
}

/// The native table alone offers the historical resubmission exception.
fn no_resubmission(list: &mut Value) {
    if let Value::Object(result) = list
        && let Some(Value::Array(rows)) = result.get_mut("capabilities")
    {
        for row in rows {
            if let Value::Object(row) = row {
                row.shift_remove("send_again_offered");
                row.shift_remove("send_again");
            }
        }
    }
}
