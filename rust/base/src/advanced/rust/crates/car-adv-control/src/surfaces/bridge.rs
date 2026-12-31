use super::*;

/// `bridge(runtime, command, argument)`.
pub fn bridge(runtime: &dyn Live, command: &Value, argument: &Value) -> Result<Option<Value>> {
    bridge_with(runtime, command, argument, world, locale)
}

pub(crate) fn app_bridge(
    runtime: &dyn Live,
    command: &Value,
    argument: &Value,
) -> Result<Option<Value>> {
    bridge_with(runtime, command, argument, World::bare, |asked| {
        locale_with(asked, World::bare)
    })
}

/// Validate the same arguments before asking for any card services. A separate
/// installation never inherits the process-wide credentials or launcher.
fn bridge_with(
    runtime: &dyn Live,
    command: &Value,
    argument: &Value,
    cards: fn() -> World,
    locale: fn(&Value) -> &'static str,
) -> Result<Option<Value>> {
    let Some(command) = (match command {
        Value::Str(text) => text.as_str().and_then(BridgeCommand::parse),
        _ => None,
    }) else {
        return Ok(None);
    };
    let Value::Object(argument) = argument else {
        return Ok(None);
    };
    let allowed = arguments(command);
    if argument
        .keys()
        .any(|key| !key.as_str().is_some_and(|key| allowed.contains(&key)))
    {
        return Ok(Some(refusal(Refusal::InvalidRequest)));
    }
    Ok(Some(dispatch(runtime, command, argument, cards, locale)?))
}
