//! English for the model. A product may supply mcp.* in its English catalog.
//! Never apply substitutions to a caller's text, JSON keys or a tool result.
use car_config::names;
use car_words::l10n;

pub(super) fn plugin() -> bool {
    names::IS_CODEX
}

fn phrase(key: &str, template: &str) -> String {
    let fields = [
        ("product", names::NAME.to_owned()),
        ("app", names::APP.to_owned()),
        ("short", names::SHORT_NAME.to_owned()),
        ("pending", names::TOOL_LIST_PENDING.to_owned()),
        ("open", names::TOOL_OPEN_SETTINGS.to_owned()),
        ("retry", names::TOOL_RETRY_NOW.to_owned()),
    ];
    l10n::text(&format!("mcp.{key}"), "en", &fields)
        .unwrap_or_else(|| l10n::fill(template, &fields))
}

pub(super) fn instructions() -> String {
    phrase(
        "instructions",
        "Manage {product}, which recovers the exact {app} task an interruption stopped. Use {open} when the user wants to see or change how it behaves. Identify a pending recovery only by the exact interruption id from {pending}; never by title, project or recency. There is no way to retry an unclassified failure or to force a send, and asking for one is not an oversight to work around.",
    )
}

pub(super) fn ends() -> String {
    if !plugin() {
        return phrase(
            "ends",
            "Windows will stop the watcher when its job ends. Open {product} from the Start menu to start it separately, or turn on Run at Windows sign-in.",
        );
    }
    phrase(
        "ends",
        "It was started from inside {app}, which ends what its plugins start, so it stops when {app} closes, if not sooner. Once {app} has closed, open {product} from the Start menu and start it there, or turn on Run at Windows sign-in in the Dashboard so it starts with Windows.",
    )
}

pub(super) fn may_end() -> String {
    if !plugin() {
        return phrase(
            "may_end",
            "Windows did not report whether the watcher will stop when its job ends. If it stops, open {product} from the Start menu to start it separately.",
        );
    }
    phrase(
        "may_end",
        "It was started from inside {app}, and Windows would not say whether {app} ends what its plugins start, so it may stop when {app} closes. If it does, open {product} from the Start menu and start it there, or turn on Run at Windows sign-in in the Dashboard so it starts with Windows.",
    )
}

pub(super) fn restricted() -> String {
    phrase("restricted", "not changeable from {app}: ")
}

pub(super) fn preview_only() -> String {
    phrase(
        "preview_only",
        "only language and style can be previewed from {app}",
    )
}

pub(super) fn panel() -> String {
    phrase(
        "panel",
        "Show the {product} settings panel, with the current status and every option. Read-only: opening it changes nothing.",
    )
}

pub(super) fn preview() -> String {
    phrase(
        "preview",
        "Show the exact text {product} would send to continue a task after an interruption of the given kind, under the current settings or the language and style given. Read-only: it saves nothing and sends nothing.",
    )
}

pub(super) fn start() -> String {
    if !plugin() {
        return phrase(
            "start",
            "Start the watcher if it is stopped. This does not decide whether to continue any task. To run it independently of this server, start it from {product} in the Start menu or at Windows sign-in.",
        );
    }
    phrase(
        "start",
        "Start the watcher if it is not running. Nothing is recovered while it is stopped, so this is the fix when the status says it is not running. It starts the same process the installer starts and decides nothing about any interruption. Started from here it runs inside {app}. Where {app} ends what its plugins start, as {app} 26.915 was measured to, it stops when {app} closes, if not sooner; the reply reads that from the job each time and says so. A watcher that outlives {app} is one started from {product} in the Start menu once {app} has closed, or at Windows sign-in.",
    )
}

pub(super) fn context_guard() -> String {
    phrase(
        "context_guard",
        "{app}'s token count for a conversation, where {app} keeps one: off (the default, nothing is read), show (on Pending), or above_100k to above_1m (also hold a recovery whose conversation has used more, for a person).",
    )
}

pub(super) fn interruption() -> String {
    phrase(
        "interruption",
        "The exact interruption id, as listed by {pending}. Never a title, a project name, or 'the most recent one'.",
    )
}

pub(super) fn thread() -> String {
    phrase(
        "thread",
        "The conversation's exact thread id, from the same row of {pending}",
    )
}

pub(super) fn theme() -> String {
    phrase(
        "theme",
        "Light or dark for the settings window, the popup, the notification card and, while panel_theme is same, the panel. system: Windows there, {app} in the panel.",
    )
}

pub(super) fn panel_theme() -> String {
    phrase(
        "panel_theme",
        "Light or dark for the settings panel in {app} alone: same uses theme's choice, system follows {app} whatever theme is. Changes nothing but colours.",
    )
}

pub(super) fn thread_only() -> String {
    phrase(
        "thread_only",
        "The conversation's exact thread id from {pending}",
    )
}

pub(super) fn open() -> String {
    phrase("open", "Open {short} settings")
}

pub(super) fn opening() -> String {
    phrase("opening", "Opening {short} settings")
}

pub(super) fn settings() -> String {
    phrase("settings", "{short} settings")
}

pub(super) fn status() -> String {
    phrase("status", "{short} status")
}

pub(super) fn change() -> String {
    phrase("change", "Change {short} settings")
}

pub(super) fn power() -> String {
    phrase(
        "power",
        "Turn off the power action after usage-limit recoveries, if it is on, so this PC is not put to sleep, hibernated or shut down when they finish. It only reduces automation, so it needs no confirmation. It cannot be turned on from {app}; only the Dashboard does that.",
    )
}

pub(super) fn resume() -> String {
    if !plugin() {
        return phrase(
            "resume",
            "Undo a global pause. This turns automation back on. Ask the user first.",
        );
    }
    phrase(
        "resume",
        "Undo a global pause. Recovery then continues under every usual check. This turns automation back on, so {app} asks the user before running it.",
    )
}

pub(super) fn cancel() -> String {
    if !plugin() {
        return phrase(
            "cancel",
            "Stop recovering one exact interruption and its continuations. Use its interruption id from {pending}, never a title, project or recency. This does not stop a running task.",
        );
    }
    phrase(
        "cancel",
        "Stop recovering one exact interruption and anything that continues it. Identify it by the interruption id from {pending} - never by title, project or recency. A continuation already in {app}'s queue is withdrawn; one already running is not stopped. Cancelling only ever reduces automation.",
    )
}

pub(super) fn postpone() -> String {
    phrase(
        "postpone",
        "Make one exact waiting recovery wait longer: nothing is sent for it before the time asked for - preset 30_minutes, 1_hour, 3_hours or tomorrow_morning (09:00 local time), or a number of minutes up to a week; give exactly one. Identify it by its interruption id and its thread id, both from the same row of {pending} - never by title, project or recency. It only ever makes a recovery later, sends nothing and skips no check; {retry} does not bring it forward.",
    )
}

pub(super) fn release() -> String {
    if !plugin() {
        return phrase(
            "release",
            "Let one held recovery continue. Use its interruption id and thread id from the same row of {pending}. Ask the user first. Nothing is sent by this and all checks still apply.",
        );
    }
    phrase(
        "release",
        "Let one exact recovery that waits for a person continue - one whose conversation asks first or only notifies (its hold in {pending}). Identify it by its interruption id and its thread id from the same row. Nothing is sent by this; the watcher still runs every check, and a postponement or quiet hours still apply. This lets automation run again for that recovery, so {app} asks the user first.",
    )
}

pub(super) fn enable() -> String {
    if !plugin() {
        return phrase(
            "enable",
            "Let automatic recovery run again for one exact conversation. Ask the user first. Nothing is sent by this and all checks still apply.",
        );
    }
    phrase(
        "enable",
        "Let automatic recovery run again for one exact conversation. Nothing is sent by this; every check still applies. This turns automation back on, so {app} asks the user first.",
    )
}

pub(super) fn resource() -> String {
    phrase("resource", "The settings panel shown by {open}.")
}
