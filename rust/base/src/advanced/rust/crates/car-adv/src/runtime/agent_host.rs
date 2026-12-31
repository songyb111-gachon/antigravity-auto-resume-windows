//! VS Code's Agent Host has its own Codex engine and its own permission profiles.
use car_codex::source::LocalSource;
use car_engine::tosession::{sdk_stamp, session_owner};
use car_machine::json::Value;
use car_policy::plug::Alternative;

use super::{Runtime, field, key_of};
use crate::capabilities::Said;
use crate::codex::home::codex_os;
use crate::codex::home::requires_vscode;

fn text(value: &Value) -> Option<&str> {
    if let Value::Str(s) = value {
        s.as_str()
    } else {
        None
    }
}

pub(super) fn choice(record: &Value) -> String {
    format!("host:{}", crate::engine::goaltry::key_of(&key_of(record)))
}

fn thread_choice(thread: &Value) -> String {
    format!(
        "host:thread:{}",
        crate::engine::goaltry::key_of(text(thread).unwrap_or_default())
    )
}

impl Runtime {
    fn host_origin(&self, record: &Value) -> bool {
        let Some(thread) = text(field(record, "thread_id")) else {
            return false;
        };
        let Ok(home) = crate::control::resets::codex_home(self) else {
            return false;
        };
        LocalSource::new(codex_os(), &home, None)
            .ok()
            .and_then(|source| source.rollout_path(thread).ok().flatten())
            .and_then(|path| car_codex::rollout::session_meta(&path).ok().flatten())
            .is_some_and(|meta| {
                meta.get("originator").and_then(text) == Some(car_codex::values::AGENT_HOST)
            })
    }

    pub(super) fn route_allowed(&self, record: &Value, answer: &Said) -> bool {
        self.parts.route_allowed(self, record, answer)
    }

    pub(crate) fn native_route_allowed(&self, record: &Value, answer: &Said) -> bool {
        if matches!(answer, Said::Route(_)) {
            let restricted = crate::control::resets::codex_home(self)
                .ok()
                .and_then(|home| requires_vscode(&home, field(record, "thread_id")));
            return restricted != Some(true);
        }
        let thread = field(record, "thread_id");
        if answer.is(Alternative::QueueForOpen) {
            return !self.agents_wait(thread, None, self.host_origin(record));
        }
        if !answer.is(Alternative::ToSession) {
            return true;
        }
        // A v0.6.29 preview could stamp a rejected route. A new P16
        // selection is still unsent, so that option cannot describe it.
        if self.state.discard_old_attempt(&choice(record)).is_err() {
            return false;
        }
        // The actual holder wins over the originator. A terminal or
        // extension can now hold a chat started in Agents, and vice versa.
        let sdk = text(field(record, "agent_host_version"));
        sdk.is_none_or(|sdk| !self.agents_wait(thread, Some(sdk), false))
    }

    pub(crate) fn agents_wait(&self, thread: &Value, sdk: Option<&str>, origin: bool) -> bool {
        self.state
            .host_waiting(sdk.map(sdk_stamp), &thread_choice(thread), origin)
            .unwrap_or(true)
    }

    pub(super) fn host_end(&self, record: &Value, missed: bool) -> bool {
        let bound = session_owner(field(record, "gate_eval")).map(|(_, sdk)| sdk);
        self.state
            .host_end(
                &choice(record),
                &thread_choice(field(record, "thread_id")),
                bound,
                field(record, "submitted_at"),
                missed,
            )
            .unwrap_or(true)
    }
}
