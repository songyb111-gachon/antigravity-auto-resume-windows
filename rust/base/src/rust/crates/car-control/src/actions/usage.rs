//! Status text is returned unchanged to the MCP client.
/// `_NOT_CHECKED_NOTES`: why Retry now asked for no usage reading, in the reply's note.
fn not_checked_note(why: &str) -> &'static str {
    match why {
        "paused" => "recovery is paused",
        "conversation_off" => "recovery is off for this conversation",
        "observe_only" => "Observe only is on",
        "quiet_hours" => "it is quiet hours",
        "settings_unreadable" => "the settings file could not be read",
        _ => "Windows reports no internet",
    }
}

pub(super) fn note(blocked: Option<&str>, check: Option<&str>) -> Option<String> {
    let app = car_config::names::APP;
    Some(if let Some(why) = blocked {
        format!(
            "usage was not checked: {}; it waits for the reset {app} gave; every safety check still applies",
            not_checked_note(why)
        )
    } else if check == Some("asked") {
        format!(
            "checking usage now: if {app} says the limit has lifted, the recovery goes on through every safety check; otherwise it waits for the reset {app} gave"
        )
    } else if check == Some("not_running") {
        format!(
            "the watcher is not running, so usage was not checked; it waits for the reset {app} gave; every safety check still applies"
        )
    } else {
        return None;
    })
}
