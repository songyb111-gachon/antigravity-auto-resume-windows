//! What a model is offered over MCP: the advanced tools (`tools`) and their answers (`mcp`).

use super::*;

// ------------------------------------------------------------------ a model

const OFF_ONLY: &str = concat!(
    "Turning a capability on is not something any tool does: the user does it in the \
",
    car_config::product_text!(name),
    " Dashboard, after reading what it does."
);

/// `TOOLS`: the three tools, as `tools/list` shows them after core's.
pub fn tools() -> Value {
    tools_for(true)
}

pub(crate) fn tools_for(resubmission: bool) -> Value {
    let resend = if resubmission {
        ", and sends again when unsure"
    } else {
        ""
    };
    let no_arguments = || {
        object(vec![
            ("type", text("object")),
            ("properties", Value::Object(Map::new())),
            ("additionalProperties", Value::Bool(false)),
        ])
    };
    let hints = |read_only: bool| {
        object(vec![
            ("readOnlyHint", Value::Bool(read_only)),
            ("destructiveHint", Value::Bool(false)),
            ("idempotentHint", Value::Bool(true)),
            ("openWorldHint", Value::Bool(false)),
        ])
    };
    Value::Array(vec![
        object(vec![
            ("name", text(McpTool::ListAdvancedCapabilities.as_str())),
            ("title", text("List advanced capabilities")),
            (
                "description",
                text(&format!(
                    "The advanced edition's capabilities, each with its id, whether it is on, watched or off, since \
when and why, the standards it departs from, the choices set for it and whether it is kept on{resend}. Read-only. {OFF_ONLY}"
                )),
            ),
            ("inputSchema", no_arguments()),
            ("annotations", hints(true)),
        ]),
        object(vec![
            ("name", text(McpTool::DisarmAdvancedCapability.as_str())),
            ("title", text("Turn one advanced capability off")),
            (
                "description",
                text(&format!(
                    "Turn off one advanced capability, by the exact id list_advanced_capabilities gives. Only ever \
reduces automation, so it needs no confirmation. {OFF_ONLY}"
                )),
            ),
            (
                "inputSchema",
                object(vec![
                    ("type", text("object")),
                    ("additionalProperties", Value::Bool(false)),
                    ("required", Value::Array(vec![text("capability")])),
                    (
                        "properties",
                        object(vec![(
                            "capability",
                            object(vec![
                                ("type", text("string")),
                                ("description", text("The capability's exact id.")),
                            ]),
                        )]),
                    ),
                ]),
            ),
            ("annotations", hints(false)),
        ]),
        object(vec![
            ("name", text(McpTool::DisarmAllAdvanced.as_str())),
            ("title", text("Turn all advanced features off")),
            (
                "description",
                text(&format!(
                    "Turn off every advanced capability at once. Only ever reduces automation, so it needs no \
confirmation. {OFF_ONLY}"
                )),
            ),
            ("inputSchema", no_arguments()),
            ("annotations", hints(false)),
        ]),
    ])
}

/// `mcp(runtime, facts)`.
pub fn mcp(runtime: &dyn Live, facts: &Value) -> Result<Option<Value>> {
    let request = field(facts, "request");
    if is(&request, "tools") {
        return Ok(Some(object(vec![("tools", tools())])));
    }
    let (tool, arguments) = (field(facts, "tool"), field(facts, "arguments"));
    let Some(tool) = (match &tool {
        Value::Str(text) => text.as_str().and_then(McpTool::parse),
        _ => None,
    }) else {
        return Ok(None);
    };
    let Value::Object(arguments) = &arguments else {
        return Ok(None);
    };
    if !is(&request, "call") {
        return Ok(None);
    }
    let declared: &[&str] = match tool {
        McpTool::DisarmAdvancedCapability => &["capability"],
        _ => &[],
    };
    if arguments
        .keys()
        .any(|key| !key.as_str().is_some_and(|key| declared.contains(&key)))
    {
        return Ok(Some(object(vec![(
            "refused",
            text("unrecognized tool arguments"),
        )])));
    }
    let arming = runtime.arming();
    let actor = text(Actor::Mcp.as_str());
    Ok(Some(match tool {
        McpTool::ListAdvancedCapabilities => {
            let listing = arming.listing();
            let mut shown = Vec::new();
            for item in field(&listing, "capabilities")
                .into_array()
                .unwrap_or_default()
            {
                let Value::Object(item) = &item else {
                    return Err(Error::type_error(
                        "list indices must be integers or slices, not str",
                    ));
                };
                let mut entry = Map::new();
                for key in [
                    "id",
                    "state",
                    "since",
                    "by",
                    "reason",
                    "departs_from",
                    "keep_on",
                    "send_again",
                    "notice",
                ] {
                    let Some(value) = item.get(key) else {
                        return Err(Error::python("KeyError", key));
                    };
                    entry.insert(Str::new(key), value.clone());
                }
                let mut options = Map::new();
                if let Some(Value::Array(found)) = item.get("options") {
                    for option in found {
                        let key = crate::state::py::py_str(&field(option, "key"));
                        options.insert(Str::new(&key), field(option, "value"));
                    }
                }
                entry.insert(Str::new("options"), Value::Object(options));
                shown.push(Value::Object(entry));
            }
            let on = field(&listing, "on");
            let summary = format!(
                "{} advanced capabilit{}, {} on.",
                shown.len(),
                if shown.len() == 1 { "y" } else { "ies" },
                crate::state::py::py_str(&on)
            );
            object(vec![
                ("summary", text(&summary)),
                (
                    "data",
                    object(vec![("capabilities", Value::Array(shown)), ("on", on)]),
                ),
            ])
        }
        McpTool::DisarmAdvancedCapability => {
            let capability = arg(arguments, "capability");
            let result = arming.disarm(&capability, &actor);
            if !pyval::truthy(&field(&result, "done")) {
                let refused = if is(
                    &field(&result, "refusal"),
                    Refusal::UnknownCapability.as_str(),
                ) {
                    "no advanced capability has that id"
                } else {
                    "the advanced state could not be changed"
                };
                return Ok(Some(object(vec![("refused", text(refused))])));
            }
            let changed = field(&result, "changed");
            let summary = format!(
                "{} is {}.",
                crate::state::py::py_str(&capability),
                if pyval::truthy(&changed) {
                    "now off"
                } else {
                    "off"
                }
            );
            object(vec![
                ("summary", text(&summary)),
                (
                    "data",
                    object(vec![
                        ("capability", capability),
                        ("state", text(ArmingState::Off.as_str())),
                        ("changed", changed),
                    ]),
                ),
            ])
        }
        McpTool::DisarmAllAdvanced => {
            let result = arming.all_off(&actor);
            if !pyval::truthy(&field(&result, "done")) {
                return Ok(Some(object(vec![(
                    "refused",
                    text("the advanced state could not be changed"),
                )])));
            }
            let count = field(&result, "count");
            object(vec![
                (
                    "summary",
                    text(&format!(
                        "All advanced features are off ({} turned off).",
                        crate::state::py::py_str(&count)
                    )),
                ),
                ("data", object(vec![("count", count)])),
            ])
        }
    }))
}
