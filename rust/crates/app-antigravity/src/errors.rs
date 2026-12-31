//! Structured error classification for type-17 steps (`errors.py`). No raw error messages are returned.
use crate::error_kind::{kind, tag};
use crate::{
    error_detail, time,
    wire::{Message, decode},
};
use serde_json::Value;

/// Independent model quotas (`domain.pools.pool_for_model`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pool {
    Gemini,
    ClaudeGpt,
    Unknown,
}
impl Pool {
    /// Stored Python pool name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::ClaudeGpt => "claude_gpt",
            Self::Unknown => "unknown",
        }
    }
}
/// Map model name markers to their measured pool, retaining unknown names (`pool_for_model`). An Orchestrator alias
/// counts as its name says: a stop of no known pool would never be continued.
pub fn pool_for_model(model: Option<&str>) -> Pool {
    let Some(model) = model.filter(|s| model_length_valid(s)) else {
        return Pool::Unknown;
    };
    let model = model.trim().to_lowercase();
    if model.contains("gemini") {
        Pool::Gemini
    } else if ["claude", "chatgpt", "gpt", "o1", "o3", "o4"]
        .iter()
        .any(|s| model.contains(s))
    {
        Pool::ClaudeGpt
    } else {
        Pool::Unknown
    }
}

pub(crate) fn model_length_valid(model: &str) -> bool {
    model.chars().take(257).count() <= 256
}

/// Native failure category (`errors._kind`), where unknown is never recoverable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    UsageLimit,
    Server5xx,
    Timeout,
    RateLimitTransient,
    TerminalPolicy,
    TerminalPermission,
    TerminalAuth,
    TerminalInvalid,
    TerminalFailure,
    TerminalUser,
    Unknown,
}
impl Category {
    /// Reference category name.
    pub fn as_str(self) -> &'static str {
        use Category::*;
        match self {
            UsageLimit => "usage_limit",
            Server5xx => "server_5xx",
            Timeout => "timeout",
            RateLimitTransient => "rate_limit_transient",
            TerminalPolicy => "terminal_policy",
            TerminalPermission => "terminal_permission",
            TerminalAuth => "terminal_auth",
            TerminalInvalid => "terminal_invalid",
            TerminalFailure => "terminal_failure",
            TerminalUser => "terminal_user",
            Unknown => "unknown",
        }
    }
    /// Transient categories carry RetryInfo (`failures.TRANSIENT`).
    pub fn transient(self) -> bool {
        matches!(
            self,
            Self::Server5xx | Self::Timeout | Self::RateLimitTransient
        )
    }
    /// Only quota and transient categories can be recovered (`failures.is_recoverable`).
    pub fn recoverable(self) -> bool {
        self == Self::UsageLimit || self.transient()
    }
}

/// Every measured refusal and classification reason (`errors.py`, `history.STOP_REFUSALS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Unmeasured,
    DamagedPayload,
    InterruptedAppResumes,
    StepTypeMismatch,
    StepNotFinished,
    EffectRetryFeedback,
    EffectRetrySilent,
    EffectRetryTransient,
    EffectInline,
    EffectUnknown,
    ErrorIdStepMismatch,
    ErrorStatusMismatch,
    MissingResetTime,
    InvalidResetTime,
    CreditsOrSpend,
    VerificationRequired,
    Unauthenticated,
    NotFound,
    TerminalError,
    QuotaExhausted,
    CapacityExhausted,
    RateLimitExceeded,
    UnknownErrorReason,
    MissingErrorCode,
    Canceled,
    PermissionDenied,
    InvalidArgument,
    ResourceExhausted,
    ServerError,
    DeadlineExceeded,
    QuotaReasonMissing,
    UnknownErrorCode,
    RetryDelayBeyondADay,
    NotFullyIdle,
    BackgroundTasks,
    TerminationNotError,
    SummaryRefused,
}
impl Reason {
    /// Exact reference reason string (`classify_error`).
    pub fn as_str(self) -> &'static str {
        use Reason::*;
        match self {
            Unmeasured => "unmeasured:A-M2",
            DamagedPayload => "damaged_payload",
            InterruptedAppResumes => "interrupted_app_resumes",
            StepTypeMismatch => "step_type_mismatch",
            StepNotFinished => "step_not_finished",
            EffectRetryFeedback => "effect_retry_feedback",
            EffectRetrySilent => "effect_retry_silent",
            EffectRetryTransient => "effect_retry_transient",
            EffectInline => "effect_inline",
            EffectUnknown => "effect_unknown",
            ErrorIdStepMismatch => "error_id_step_mismatch",
            ErrorStatusMismatch => "error_status_mismatch",
            MissingResetTime => "missing_reset_time",
            InvalidResetTime => "invalid_reset_time",
            CreditsOrSpend => "credits_or_spend",
            VerificationRequired => "verification_required",
            Unauthenticated => "unauthenticated",
            NotFound => "not_found",
            TerminalError => "terminal_error",
            QuotaExhausted => "quota_exhausted",
            CapacityExhausted => "capacity_exhausted",
            RateLimitExceeded => "rate_limit_exceeded",
            UnknownErrorReason => "unknown_error_reason",
            MissingErrorCode => "missing_error_code",
            Canceled => "canceled",
            PermissionDenied => "permission_denied",
            InvalidArgument => "invalid_argument",
            ResourceExhausted => "resource_exhausted",
            ServerError => "server_error",
            DeadlineExceeded => "deadline_exceeded",
            QuotaReasonMissing => "quota_reason_missing",
            UnknownErrorCode => "unknown_error_code",
            RetryDelayBeyondADay => "retry_delay_beyond_a_day",
            NotFullyIdle => "not_fully_idle",
            BackgroundTasks => "background_tasks",
            TerminationNotError => "termination_not_error",
            SummaryRefused => "summary_refused",
        }
    }
}

/// Input from a measured history error row (`classify_error`). JSON scalars preserve wrong-type evidence.
pub struct ErrorRow<'a> {
    pub payload: Option<&'a [u8]>,
    pub step_index: &'a Value,
    pub step_status: &'a Value,
    pub summary_cut_off: bool,
    pub summary_refusal: Option<&'a str>,
}

/// Scheduling observations (`classify_error`). Category absent means the evidence was refused.
#[derive(Debug, PartialEq)]
pub struct Classification {
    pub recoverable: bool,
    pub category: Option<Category>,
    pub reason: Reason,
    pub conversation_model: Option<String>,
    pub conversation_pool: Pool,
    pub blocked_pool: Pool,
    pub blocked_model: Option<Value>,
    pub reset_at: Option<f64>,
    pub stopped_at: Option<f64>,
    pub limit_type: Option<LimitType>,
    pub retry_after: Option<u64>,
    pub uncertain: Option<bool>,
    pub unknown_code: Option<String>,
    pub awaits: bool,
}

/// The measured quota error gives a reset but does not name its window (`errors._usage_limit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitType {
    Unknown,
}
impl LimitType {
    /// Reference word for an unmeasured window.
    pub fn as_str(self) -> &'static str {
        "unknown"
    }
}

fn child<'a>(parent: &Message<'a>, n: u32) -> Result<Message<'a>, Reason> {
    let raw = parent
        .bytes(n)
        .map_err(|_| Reason::DamagedPayload)?
        .ok_or(Reason::DamagedPayload)?;
    parent.child(raw).map_err(|_| Reason::DamagedPayload)
}

fn classify_payload(
    row: &ErrorRow<'_>,
    out: &mut Classification,
    include_model: bool,
) -> Result<(), Reason> {
    use Reason::*;
    let damaged = |_| DamagedPayload;
    let env = decode(row.payload.ok_or(DamagedPayload)?, 0).ok_or(DamagedPayload)?;
    if env.integer(1).map_err(damaged)?.is_some_and(|n| n != 17) {
        return Err(StepTypeMismatch);
    }
    let status = if row.step_status.is_null() {
        None
    } else {
        Some(row.step_status.as_i64().ok_or(DamagedPayload)?)
    };
    let wire_status = env.integer(4).map_err(damaged)?;
    if status == Some(12) || wire_status == Some(12) {
        return Err(InterruptedAppResumes);
    }
    if status.is_some_and(|s| !matches!(s, 3 | 7))
        || wire_status.is_some_and(|s| !matches!(s, 3 | 7))
    {
        return Err(StepNotFinished);
    }
    let msg = child(&env, 24)?;
    match msg.integer(6).map_err(damaged)? {
        None | Some(0 | 1) => (),
        Some(2) => return Err(EffectRetryFeedback),
        Some(3) => return Err(EffectRetrySilent),
        Some(4) => return Err(EffectRetryTransient),
        Some(5) => return Err(EffectInline),
        _ => return Err(EffectUnknown),
    }
    let err = child(&msg, 3)?;
    let id = err.text(6).map_err(damaged)?.unwrap_or_default();
    let step = row.step_index.as_u64().ok_or(ErrorIdStepMismatch)?;
    if !id
        .rsplit_once('-')
        .is_some_and(|(prefix, index)| !prefix.is_empty() && index == step.to_string())
    {
        return Err(ErrorIdStepMismatch);
    }
    let code = err.integer(7).map_err(damaged)?;
    let detail = error_detail::parse(&err).ok_or(DamagedPayload)?;
    let (category, reason) = kind(code, detail.reason.as_deref(), &detail.metadata);
    let model = detail.metadata.get("model");
    let oversized_model = model
        .and_then(Value::as_str)
        .is_some_and(|name| !model_length_valid(name));
    let pool = pool_for_model(model.and_then(Value::as_str));
    if category == Category::UsageLimit {
        let statuses = [err.text(2).map_err(damaged)?, err.text(9).map_err(damaged)?];
        if statuses.iter().all(Option::is_none)
            || !statuses.into_iter().flatten().all(|s| {
                s == "RESOURCE_EXHAUSTED" || s.starts_with("RESOURCE_EXHAUSTED (code 429):")
            })
        {
            return Err(ErrorStatusMismatch);
        }
        let reset = detail.metadata.get("quotaResetTimeStamp");
        if reset.is_none_or(|v| v.is_null() || v.as_str() == Some("")) {
            return Err(MissingResetTime);
        }
        let reset = reset
            .and_then(Value::as_str)
            .and_then(time::utc)
            .ok_or(InvalidResetTime)?;
        out.reset_at = Some(reset);
        out.limit_type = Some(LimitType::Unknown);
        out.stopped_at = detail
            .metadata
            .get("quotaResetDelay")
            .and_then(Value::as_str)
            .and_then(time::reset_delay)
            .map(|d| reset - d);
        out.blocked_pool = pool;
        out.uncertain = Some(false);
        if include_model {
            out.blocked_model = Some(named_model(model));
        }
    } else if category.transient() {
        let wait = detail.delay.filter(|d| *d != 0.0).map(f64::ceil);
        if wait.is_some_and(|w| w > 86400.0) {
            out.category = Some(Category::Unknown);
            out.reason = RetryDelayBeyondADay;
            return Ok(());
        }
        out.retry_after = wait.map(|w| w as u64);
        out.blocked_pool = if oversized_model {
            Pool::Unknown
        } else if pool == Pool::Unknown {
            out.conversation_pool
        } else {
            pool
        };
        out.uncertain = Some(false);
        if include_model {
            out.blocked_model = Some(named_model(model));
        }
    }
    if matches!(reason, UnknownErrorCode | UnknownErrorReason) {
        out.unknown_code = tag(code, detail.reason.as_deref());
    }
    out.category = Some(category);
    out.reason = reason;
    out.recoverable = category.recoverable();
    Ok(())
}

/// The model an error names, as it is kept.
fn named_model(model: Option<&Value>) -> Value {
    model
        .filter(|v| v.as_str().is_none_or(model_length_valid))
        .cloned()
        .unwrap_or(Value::Null)
}

impl Classification {
    /// A person's message names no model, so on a first turn, after another model was picked, or behind an
    /// Orchestrator, the model the stop itself names is the conversation's (`passed.evaluate_error_step`).
    pub fn of_the_stop(mut self) -> Self {
        let named = self.blocked_model.take();
        let named = named.as_ref().and_then(Value::as_str).map(str::trim);
        let pool = pool_for_model(named);
        if self.recoverable && pool != Pool::Unknown {
            self.conversation_model = named.map(str::to_owned);
            self.conversation_pool = pool;
        }
        self
    }
}

/// Classify an error after checking the app has finished its step (`errors.classify_error`).
pub fn classify_error(
    row: Option<&ErrorRow<'_>>,
    model: Option<&str>,
    include_model: bool,
) -> Classification {
    let mut out = Classification {
        recoverable: false,
        category: None,
        reason: Reason::Unmeasured,
        conversation_model: model.filter(|s| model_length_valid(s)).map(str::to_owned),
        conversation_pool: pool_for_model(model),
        blocked_pool: Pool::Unknown,
        blocked_model: None,
        reset_at: None,
        stopped_at: None,
        limit_type: None,
        retry_after: None,
        uncertain: None,
        unknown_code: None,
        awaits: true,
    };
    let Some(row) = row else {
        return out;
    };
    out.awaits = false;
    if row.summary_cut_off {
        out.reason = Reason::InterruptedAppResumes;
    } else if let Some(refusal) = row.summary_refusal {
        out.reason = match refusal {
            "not_fully_idle" => Reason::NotFullyIdle,
            "background_tasks" => Reason::BackgroundTasks,
            "termination_not_error" => Reason::TerminationNotError,
            _ => Reason::SummaryRefused,
        };
    } else if let Err(reason) = classify_payload(row, &mut out, include_model) {
        out.reason = reason;
    }
    out
}

/// Whether an error step's bytes are a message at all. Cut or foreign bytes say nothing, not even that it was no limit.
pub fn is_readable(payload: Option<&[u8]>) -> bool {
    payload.is_some_and(|raw| decode(raw, 0).is_some())
}

/// Content-free failure form (`error_shape`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Tagged,
    StatusOnly,
    MessageOnly,
    Absent,
}
/// Structural error facts only (`error_shape`), plus optional exact capacity admission reason.
#[derive(Debug, PartialEq, Eq)]
pub struct ErrorShape {
    pub code: Option<String>,
    pub status: Option<u64>,
    pub form: Form,
    pub has_message: bool,
    pub capacity_reason: Option<String>,
    pub grpc: Option<u64>,
    pub asked_wait: Option<u64>,
    pub antigravity: bool,
}

/// Parse the error shape independently of step eligibility (`errors.error_shape`).
pub fn error_shape(payload: Option<&[u8]>, admission: bool) -> ErrorShape {
    fn read(payload: &[u8], admission: bool) -> Option<ErrorShape> {
        let env = decode(payload, 0)?;
        let msg = child(&env, 24).ok()?;
        let err = child(&msg, 3).ok()?;
        let code = err.integer(7).ok()?;
        let info = error_detail::parse(&err)?;
        let has_message = err.text(1).ok()?.is_some_and(|s| !s.trim().is_empty());
        let status = code.filter(|n| (100..=599).contains(n));
        let grpc = code.filter(|n| admission && (1..=16).contains(n));
        let asked_wait = info
            .delay
            .filter(|d| admission && *d > 0.0)
            .map(|d| d.ceil() as u64);
        let code = tag(code, info.reason.as_deref());
        let form = if code.is_some() {
            Form::Tagged
        } else if status.is_some() {
            Form::StatusOnly
        } else if has_message {
            Form::MessageOnly
        } else {
            Form::Absent
        };
        let capacity_reason = info.reason.filter(|s| {
            admission
                && matches!(
                    s.as_str(),
                    "MODEL_CAPACITY_EXHAUSTED" | "PREFILL_QUEUE_OVERLOADED"
                )
        });
        Some(ErrorShape {
            code,
            status,
            form,
            has_message,
            grpc,
            asked_wait,
            capacity_reason,
            antigravity: admission,
        })
    }
    payload
        .and_then(|p| read(p, admission))
        .unwrap_or(ErrorShape {
            code: None,
            status: None,
            form: Form::Absent,
            has_message: false,
            grpc: None,
            asked_wait: None,
            capacity_reason: None,
            antigravity: admission,
        })
}
