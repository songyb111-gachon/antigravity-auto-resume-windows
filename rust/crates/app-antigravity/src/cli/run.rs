//! One run of `agy`: what it is started with, how its first line is read, and what each end proves
//! (`CliBackend.send`, `cli_process.StreamRun`).
//!
//! `Planned` -> `Started` (the process is there) -> `Matched` (it came up as the run that was asked for) -> `Writing`
//! (every fact seen again under the core's guard). Until a `Writing` exists nothing was written, and every end is
//! proved not to have sent. From then on an end that is not a complete write is unknown.
use super::{
    MAX_LINE,
    gate::{Claim, PERMISSION_MODE, Target},
};
use crate::{delivery::find_markers, folder, json_input};

/// What the engine learns of one run's start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAnswer {
    /// A guard said no, or what was looked at moved: given back as if never tried (`cli_backend.REFUSED`).
    Refused,
    /// `agy` did not start, or came up as another run. Counted, so that it waits longer and ends
    /// (`cli_backend.NO_RUN`).
    NoRun,
    /// The whole message was written and the pipe closed. The marker still has to prove delivery.
    Accepted,
    /// Some of it may have been read.
    Unknown,
}
impl RunAnswer {
    /// The `outcome` word of the reference's answer.
    pub fn outcome(self) -> &'static str {
        match self {
            Self::Refused | Self::NoRun => "not_started",
            Self::Accepted => "accepted",
            Self::Unknown => "unknown",
        }
    }
    /// The `error_code` word of the reference's answer.
    pub fn error_code(self) -> Option<&'static str> {
        match self {
            Self::Refused => Some("queue_consent_refused"),
            Self::NoRun => Some("cli_run_refused"),
            Self::Accepted | Self::Unknown => None,
        }
    }
}

/// A run about to be started. It cannot be copied.
#[derive(Debug, PartialEq)]
pub struct Planned {
    conversation: String,
    text: String,
    target: Target,
    send_model: String,
    hours: u8,
}
/// What is asked of a run before anything is started.
#[derive(Debug, Clone, Copy)]
pub struct Plan<'a> {
    pub conversation: &'a str,
    pub text: &'a str,
    pub claim: Option<&'a Claim>,
    /// This store's key (`relay::name::home_key` of `HomeKind::Cli`).
    pub home_key: &'a str,
    pub credits_safe: bool,
    /// The target, where `Claim::is_at` holds and `gate::quota_allows` said yes.
    pub target: Option<&'a Target>,
    /// How long the run may go on, in hours.
    pub hours: i64,
}
impl Planned {
    /// The first checks of `CliBackend.send`.
    pub fn new(plan: Plan<'_>) -> Result<Self, RunAnswer> {
        let hours = u8::try_from(plan.hours)
            .ok()
            .filter(|hours| (1..=12).contains(hours));
        let bound = plan.claim.is_some_and(|claim| {
            claim.conversation == plan.conversation
                && claim.home_key == plan.home_key
                && find_markers(plan.text)
                    .is_some_and(|all| all.as_slice() == [claim.marker.as_str()])
        });
        match (hours, plan.target) {
            (Some(hours), Some(target)) if plan.credits_safe && bound => Ok(Self {
                conversation: plan.conversation.to_owned(),
                text: plan.text.to_owned(),
                target: target.clone(),
                send_model: target.model().to_owned(),
                hours,
            }),
            _ => Err(RunAnswer::Refused),
        }
    }
    /// The stop stays bound to its original model through both later looks.
    /// The guards must revalidate the choice and use the sending pool for quota.
    pub fn with_model(mut self, model: &str) -> Result<Self, RunAnswer> {
        // It is left, not sent: an Orchestrator counts as its name says.
        let blocked = crate::errors::pool_for_model(Some(self.target.model()));
        if self.send_model != self.target.model()
            || crate::models::other(blocked) != Some(crate::models::prefix(model))
        {
            return Err(RunAnswer::Refused);
        }
        self.send_model = model.to_owned();
        Ok(self)
    }
    /// What follows the program on the command line, each its own argument, never through a shell. `settings` is the
    /// file that holds `gate::settings_document`.
    pub fn arguments<'a>(&'a self, settings: &'a str) -> [std::borrow::Cow<'a, str>; 12] {
        [
            "--conversation".into(),
            self.conversation.as_str().into(),
            "--input-format".into(),
            "stream-json".into(),
            "--output-format".into(),
            "stream-json".into(),
            "--settings".into(),
            settings.into(),
            "--model".into(),
            self.send_model.as_str().into(),
            "--print-timeout".into(),
            format!("{}h", self.hours).into(),
        ]
    }
    /// The folder to start in.
    pub fn folder(&self) -> &str {
        self.target.folder()
    }
    /// `permitted` is the start guard's word, `in_time` whether `START_SECONDS` had not passed under it, and
    /// `started` whether the process is there.
    pub fn start(
        self,
        permitted: Option<bool>,
        in_time: bool,
        started: bool,
    ) -> Result<Started, RunAnswer> {
        if permitted != Some(true) || !in_time {
            Err(RunAnswer::Refused)
        } else if started {
            Ok(Started { plan: self })
        } else {
            Err(RunAnswer::NoRun)
        }
    }
}

/// What `agy` says of itself in its first line (`StreamRun._read`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Init {
    pub conversation: Option<String>,
    pub cwd: Option<String>,
    pub model: Option<String>,
    pub permission_mode: Option<String>,
}
/// Read the first line. `None` for one that is too long, no JSON or no `init`.
pub fn read_init(line: &[u8]) -> Option<Init> {
    if line.len() > MAX_LINE {
        return None;
    }
    let event = json_input::parse(line)?;
    let details = &event["init"];
    let text = |value: &serde_json::Value| value.as_str().map(str::to_owned);
    (event["event"].as_str() == Some("init") && details.is_object()).then(|| Init {
        conversation: text(&event["conversation_id"]),
        cwd: text(&details["cwd"]),
        model: text(&details["model"]),
        permission_mode: text(&details["permission_mode"]),
    })
}
/// How a run differs from the one that was asked for. The reference has one answer for all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mismatch {
    /// No first line came in time, or it says nothing.
    NoInit,
    Conversation,
    Model,
    PermissionMode,
    Folder,
}

/// A process that was started and has been given nothing.
#[derive(Debug, PartialEq)]
pub struct Started {
    plan: Planned,
}
impl Started {
    /// Compare the first line with what was asked for. Any difference means that the run is ended unused:
    /// `RunAnswer::NoRun`.
    pub fn matches(self, init: Option<&Init>) -> Result<Matched, Mismatch> {
        let plan = self.plan;
        let init = init.ok_or(Mismatch::NoInit)?;
        if init.conversation.as_deref() != Some(&plan.conversation) {
            Err(Mismatch::Conversation)
        } else if init.model.as_deref() != Some(plan.send_model.as_str()) {
            Err(Mismatch::Model)
        } else if init.permission_mode.as_deref() != Some(PERMISSION_MODE) {
            Err(Mismatch::PermissionMode)
        } else if !init
            .cwd
            .as_deref()
            .is_some_and(|said| folder::is_same(said, plan.target.folder()))
        {
            Err(Mismatch::Folder)
        } else {
            Ok(Matched { plan })
        }
    }
}
/// The run that was asked for, still given nothing.
#[derive(Debug, PartialEq)]
pub struct Matched {
    plan: Planned,
}
/// The last look, taken again before the run is written down and once more under the core's launch guard.
#[derive(Debug, Clone, Copy)]
pub struct LastLook<'a> {
    /// The launch guard's word.
    pub permitted: Option<bool>,
    /// The target read now, where `Claim::is_at` still holds.
    pub target: Option<&'a Target>,
    /// `gate::quota_allows` now.
    pub quota: bool,
    /// Whether `START_SECONDS` had not passed.
    pub in_time: bool,
}
impl Matched {
    /// The look before the core's guard is taken: whether the run is worth writing down.
    pub fn still(self, target: Option<&Target>, quota: bool) -> Result<Self, RunAnswer> {
        if quota && target == Some(&self.plan.target) {
            Ok(self)
        } else {
            Err(RunAnswer::Refused)
        }
    }
    /// The look under the guard. After it, writing begins at once.
    pub fn last_look(self, look: LastLook<'_>) -> Result<Writing, RunAnswer> {
        if look.permitted != Some(true) {
            Err(RunAnswer::Refused)
        } else if !look.in_time {
            Err(RunAnswer::NoRun)
        } else if !look.quota || look.target != Some(&self.plan.target) {
            Err(RunAnswer::Refused)
        } else {
            Ok(Writing { plan: self.plan })
        }
    }
}
/// Leave to write one message, once.
#[derive(Debug, PartialEq)]
pub struct Writing {
    plan: Planned,
}
impl Writing {
    /// The one line to write (`StreamRun.submit`).
    pub fn line(&self) -> Vec<u8> {
        let text = serde_json::Value::from(self.plan.text.as_str());
        format!("{{\"event\": \"user\", \"message\": {{\"content\": {text}}}}}\n").into_bytes()
    }
    /// `complete` is whether every byte was written, flushed, and the pipe closed in time. Anything less can still
    /// have been read, so it is never called not started.
    pub fn done(self, complete: bool) -> RunAnswer {
        if complete {
            RunAnswer::Accepted
        } else {
            RunAnswer::Unknown
        }
    }
}

/// How a run ended (`vocabulary.RunEnd`, the words a run of `agy` can have).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEnd {
    Completed,
    Failed,
    /// Its hours ended it.
    Capped,
    /// A person's Stop, or the watcher leaving.
    Interrupted,
    /// Nothing was left to follow it.
    Lost,
    /// It was written down, and ended before anything was sent.
    RefusedSettings,
}
impl RunEnd {
    /// The reference's word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Capped => "capped",
            Self::Interrupted => "interrupted",
            Self::Lost => "lost",
            Self::RefusedSettings => "refused_settings",
        }
    }
}
/// What waiting for the process came to (`CliBackend._follow`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    Exited(i64),
    TimedOut,
    Failed,
}
impl Waited {
    /// The end it means.
    pub fn end(self) -> RunEnd {
        match self {
            Self::Exited(0) => RunEnd::Completed,
            Self::Exited(_) => RunEnd::Failed,
            Self::TimedOut => RunEnd::Capped,
            Self::Failed => RunEnd::Lost,
        }
    }
}
/// The end to write for a run that is still open in the state file, `None` while it goes on (`CliBackend.tend`).
///
/// `ours` is whether this very watcher follows it: a run of an earlier watcher has nobody. `ended` is what the
/// follower found. A person's Stop comes before the hours, and the hours before the run's own end.
pub fn tend(
    ours: bool,
    ended: Option<RunEnd>,
    stop_requested: bool,
    now: f64,
    ends_by: f64,
) -> Option<RunEnd> {
    if !ours {
        Some(RunEnd::Lost)
    } else if stop_requested {
        Some(RunEnd::Interrupted)
    } else if now >= ends_by {
        Some(RunEnd::Capped)
    } else {
        ended
    }
}
