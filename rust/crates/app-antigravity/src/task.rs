//! Project keys, task fingerprints, turn progress, activity checks and message claim bindings
//! (`projects.py`, `guards.py`, `history.py`, `source.py`). Pure: no file, clock or process.
use crate::casefold::casefold;
use crate::delivery::{Transcript, TurnType};
use crate::digest::sha256_hex;
use crate::errors::{Category, Pool};
use crate::folder;
use crate::listing::{Row, ended_by_boot, epoch, projection_agrees};
use crate::passed::{Judged, Skip};
use crate::relay::document::{read_object, timestamp};
use crate::relay::name::python_float;
use crate::steps::StepTimes;
use crate::text;
use serde_json::Value;

/// Maximum bytes read from `.git` (a worktree pointer) or `.git/HEAD` (`history.MAX_HEAD_BYTES`).
pub const MAX_HEAD_BYTES: usize = 4096;
/// Workspace has no `.git` entry (`history.HEAD_NONE`).
pub const HEAD_NONE: &str = "none";
/// Workspace or its `.git/HEAD` could not be read (`history.HEAD_UNREADABLE`).
pub const HEAD_UNREADABLE: &str = "unreadable";
/// Default recency window for power-action history agreement (`source.activity` `recent=3600.0`).
pub const ACTIVITY_RECENT_SECONDS: f64 = 3600.0;
/// Allowed future skew for transcript file mtimes (`source._FILE_MTIME_SKEW_SECONDS`).
pub const FILE_MTIME_SKEW_SECONDS: f64 = 300.0;

/// Normalize a workspace folder for project-key hashing (`projects.normal_folder`).
pub fn normal_folder(cwd: &str) -> Option<String> {
    if cwd.contains(['\r', '\n', '\0']) {
        return None;
    }
    let plain = text::strip(cwd);
    let plain = plain.strip_prefix(r"\\?\").unwrap_or(plain);
    let plain = plain.replace('/', "\\");
    let plain = plain.trim_end_matches('\\');
    let folded = casefold(plain);
    (!folded.is_empty()).then_some(folded)
}

/// SHA-256 project key from `project_id` or workspace folder (`projects.key_for`).
pub fn project_key(project_id: Option<&str>, cwd: Option<&str>) -> Option<String> {
    if let Some(id) = project_id {
        let stripped = text::strip(id);
        if !stripped.is_empty() && !id.contains('\0') {
            return Some(sha256_hex(format!("project_id:{stripped}").as_bytes()));
        }
    }
    let folder = normal_folder(cwd?)?;
    Some(sha256_hex(format!("cwd:{folder}").as_bytes()))
}

/// First workspace path named by a summary row (`source._first_workspace_path`).
pub fn workspace_path(row: Option<&Row>) -> Option<String> {
    folder::first(row?.column("workspace_uris"))
}

/// SHA-256 project key for a summary row (`source.project_key`). A subagent's conversation has none of its own.
pub fn row_project_key(row: Option<&Row>) -> Option<String> {
    let row = row.filter(|row| !row.is_subagent())?;
    let project_id = row.column("project_id").as_str();
    let cwd = workspace_path(Some(row));
    project_key(project_id, cwd.as_deref())
}

/// Whether `plain` (already using backslashes, not starting with `\\`) is an absolute Windows path (`os.path.isabs`).
fn is_abs_local(plain: &str) -> bool {
    let mut chars = plain.chars();
    matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some(_), Some(':'), Some('\\'))
    )
}

/// Local absolute workspace folder without `\\?\` or UNC shares (`history._local_workspace_folder`).
pub fn local_workspace_folder(text: &str) -> Option<String> {
    let plain = text::strip(text);
    if plain.is_empty() || text.contains(['\r', '\n', '\0']) {
        return None;
    }
    let plain = match plain.strip_prefix(r"\\?\") {
        Some(rest) => {
            if rest
                .get(..4)
                .is_some_and(|head| head.eq_ignore_ascii_case(r"UNC\"))
            {
                return None;
            }
            rest
        }
        None => plain,
    };
    let plain = plain.replace('/', "\\");
    if plain.starts_with(r"\\") || !is_abs_local(&plain) {
        return None;
    }
    Some(folder::tidy(&plain))
}

/// First line of a `.git` file, preserving an empty first line (`bytes.decode("utf-8").splitlines()[0]`).
fn first_line(text: &str) -> &str {
    text.split(|c| {
        matches!(
            c,
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}'
                ..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
    })
    .next()
    .unwrap_or("")
}

/// Resolve a worktree `.git` file's `gitdir:` target against `folder` (`history._git_folder`).
/// `folder` must already come from [`local_workspace_folder`].
pub fn gitdir_from_file(folder: &str, bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_HEAD_BYTES {
        return None;
    }
    let decoded = std::str::from_utf8(bytes).ok()?;
    let line = if text::strip(decoded).is_empty() {
        ""
    } else {
        text::strip(first_line(decoded))
    };
    let target = text::strip(line.strip_prefix("gitdir:")?);
    if target.is_empty() || target.replace('/', "\\").starts_with(r"\\") {
        return None;
    }
    let target_bs = target.replace('/', "\\");
    if is_abs_local(&target_bs) {
        return local_workspace_folder(target);
    }
    let joined = if target_bs.starts_with('\\') {
        let drive = folder.get(..2)?;
        format!("{drive}{target_bs}")
    } else if target_bs.as_bytes().get(1) == Some(&b':') {
        let folder_drive = folder.get(..2)?;
        let target_drive = target_bs.get(..2)?;
        if folder_drive.eq_ignore_ascii_case(target_drive) {
            format!(
                "{}\\{}",
                folder.trim_end_matches('\\'),
                target_bs.get(2..).unwrap_or("")
            )
        } else {
            return None;
        }
    } else {
        format!("{}\\{target_bs}", folder.trim_end_matches('\\'))
    };
    local_workspace_folder(&joined)
}

/// Digest of `.git/HEAD` bytes (`history.workspace_head_digest` final step).
pub fn head_digest(bytes: Option<&[u8]>) -> String {
    match bytes {
        Some(raw) if raw.len() <= MAX_HEAD_BYTES => sha256_hex(raw),
        _ => HEAD_UNREADABLE.to_owned(),
    }
}

/// Task-changed fingerprint over `(model, None, head)` (`guards.fingerprint`).
pub fn task_fingerprint(model: Option<&str>, head: &str) -> String {
    let field = |name: &str, value: Option<&str>| match value {
        Some(s) if !s.contains('\0') => format!("{name}={s}"),
        Some(_) => format!("{name}=?"),
        None => format!("{name}=-"),
    };
    let joined = [
        field("model", model),
        field("approval", None),
        field("head", Some(head)),
    ]
    .join("\n");
    sha256_hex(joined.as_bytes())
}

/// Task fingerprint for one conversation (`source.task_facts` with `fingerprint=True`).
pub fn task_print(row: Option<&Row>, parsed: Option<&Transcript>, head: &str) -> Option<String> {
    let _row = row?;
    let parsed = parsed.filter(|p| p.complete)?;
    let model = parsed.conversation_model.as_deref();
    if model.is_none() && head == HEAD_UNREADABLE {
        return None;
    }
    Some(task_fingerprint(model, head))
}

/// Whether a failed error step's turn made planner progress before failing (`source.turn_progress`).
pub fn failed_turn_progress(
    parsed: &Transcript,
    error_index: u64,
    user_index: Option<u64>,
) -> Option<bool> {
    if !parsed.complete {
        return None;
    }
    let mut users: Vec<u64> = parsed
        .users
        .iter()
        .filter_map(|user| user.step_index)
        .filter(|index| *index < error_index)
        .collect();
    users.sort_unstable();
    let newest = users.pop()?;
    if Some(newest) != user_index || users.last() == Some(&newest) {
        return None;
    }
    Some(parsed.turns.iter().any(|turn| {
        turn.kind == TurnType::PlannerResponse
            && turn
                .step_index
                .is_some_and(|idx| idx > newest && idx < error_index)
    }))
}

/// Whether a queued step (status 11) is still live since `booted` (`history.count_queued_steps`).
pub fn is_step_queued(times: &StepTimes, summary_modified: Option<f64>, booted: f64) -> bool {
    let when = times.started_at.or(times.created_at).or(summary_modified);
    !when.is_some_and(|at| ended_by_boot(at, booted))
}

/// Whether `booted` or `now` is a plausible epoch for activity checks (`domain.errors.epoch`).
pub fn is_activity_epoch(value: f64) -> bool {
    epoch(value)
}

/// Whether a summary modification timestamp falls within the recency window (`source._history_agrees`).
pub fn is_recent_summary(modified: Option<f64>, now: f64, recent: f64) -> bool {
    modified.is_some_and(|at| at >= now - recent)
}

/// Whether a transcript file's mtime falls within `[now - recent, now + FILE_MTIME_SKEW_SECONDS]`.
pub fn is_recent_file(mtime: f64, now: f64, recent: f64) -> bool {
    mtime.is_finite() && now - recent <= mtime && mtime <= now + FILE_MTIME_SKEW_SECONDS
}

/// Extract a valid `created_at` timestamp from a relay request JSON document (`source._pending_relay_requests`).
pub fn request_created_at(raw: &[u8]) -> Option<f64> {
    let obj = read_object(raw)?;
    timestamp(obj.get("created_at")?)
}

/// Whether a relay request entry was created since `booted` (`source._pending_relay_requests`).
/// Returns `None` when neither `created_at` nor `mtime` is readable.
pub fn is_pending_relay_entry(
    created_at: Option<f64>,
    mtime: Option<f64>,
    booted: f64,
) -> Option<bool> {
    let created = created_at.or(mtime).filter(|t| t.is_finite())?;
    Some(!ended_by_boot(created, booted))
}

/// One row of `history.read_conversation_steps` as hashed by `source.message_claim_binding`.
#[derive(Clone, Debug, PartialEq)]
pub struct StepSummary {
    pub idx: i64,
    pub step_type: i64,
    pub status: Value,
    pub has_subtrajectory: bool,
    pub error_details_bytes: u64,
}

/// What the reader found for the newest error step when evaluating `message_claim_binding`.
#[derive(Clone, Copy, Debug)]
pub enum LastError<'a> {
    /// No type-17 error step in the conversation database.
    None,
    /// Error step could not be read or judged.
    Unreadable,
    /// Newest type-17 error step judged by `passed::judge`.
    Judged(&'a Judged),
}

/// Content-free fingerprint of an idle conversation (`source.message_claim_binding`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageBinding {
    pub blocked_pool: Pool,
    pub relay_binding: String,
}

/// Whether the newest error step is known not to be an unlifted usage limit (`source._last_error_told`).
pub fn last_error_told(last: LastError<'_>) -> bool {
    match last {
        LastError::None => true,
        LastError::Unreadable => false,
        LastError::Judged(judged) => {
            judged.later
                || (matches!(&judged.verdict, Err(why) if why.skip == Skip::NotRecovered)
                    && !matches!(
                        judged.category,
                        None | Some(Category::Unknown | Category::UsageLimit)
                    ))
        }
    }
}

/// Parameters for [`message_claim_binding`].
pub struct BindingInput<'a> {
    pub thread: &'a str,
    pub row: Option<&'a Row>,
    pub idle: bool,
    pub parsed: Option<&'a Transcript>,
    pub steps: &'a [StepSummary],
    pub last_error: LastError<'a>,
    pub marker: &'a str,
    pub words: &'a str,
    pub home_key: &'a str,
    pub now: f64,
    pub lifted: Option<f64>,
}

/// Content-free binding for an ordinary message into a fully idle conversation (`source.message_claim_binding`).
pub fn message_claim_binding(input: &BindingInput<'_>) -> Option<MessageBinding> {
    let row = input.row.filter(|r| !r.is_subagent())?;
    let parsed = input.parsed?;
    if !projection_agrees(Some(row), Some(parsed))
        || parsed.markers.iter().any(|m| m == input.marker)
        || !input.idle
    {
        return None;
    }
    if parsed.users.is_empty() {
        return None;
    }
    let db_users: Vec<i64> = input
        .steps
        .iter()
        .filter(|s| s.step_type == 14)
        .map(|s| s.idx)
        .collect();
    let tx_users: Option<Vec<i64>> = parsed
        .users
        .iter()
        .map(|u| u.step_index.and_then(|i| i64::try_from(i).ok()))
        .collect();
    if Some(db_users) != tx_users {
        return None;
    }
    let stop = match input.last_error {
        LastError::Judged(judged) => judged.verdict.as_ref().ok(),
        _ => None,
    };
    if stop.is_none() && !last_error_told(input.last_error) {
        return None;
    }
    // The stop's own model and pool, where it names one that is known.
    let (model, pool) = stop
        .map(|record| &record.classified)
        .filter(|found| found.conversation_pool != Pool::Unknown)
        .map_or(
            (
                parsed.conversation_model.as_deref(),
                parsed.conversation_pool,
            ),
            |found| {
                (
                    found
                        .conversation_model
                        .as_deref()
                        .or(parsed.conversation_model.as_deref()),
                    found.conversation_pool,
                )
            },
        );
    if pool == Pool::Unknown {
        return None;
    }
    if let Some(record) = stop
        && record.classified.category == Some(Category::UsageLimit)
    {
        let reset = record.classified.reset_at?;
        let early = input.lifted.is_some_and(|l| record.completed_at < l);
        if (reset > input.now && !early) || record.classified.blocked_pool != pool {
            return None;
        }
    }
    let serialized = binding_json(
        input.thread,
        input.home_key,
        model,
        pool.as_str(),
        input.steps,
        parsed.last_step_index,
        input.marker,
        input.words,
    )?;
    Some(MessageBinding {
        blocked_pool: pool,
        relay_binding: sha256_hex(serialized.as_bytes()),
    })
}

/// Serialize `facts` identically to Python's `json.dumps(facts, sort_keys=True, allow_nan=False)`.
#[allow(clippy::too_many_arguments)]
fn binding_json(
    thread: &str,
    home_key: &str,
    model: Option<&str>,
    pool: &str,
    steps: &[StepSummary],
    last_step_index: Option<u64>,
    marker: &str,
    words: &str,
) -> Option<String> {
    let mut out = String::new();
    out.push('[');
    push_py_str(&mut out, thread);
    out.push_str(", ");
    push_py_str(&mut out, home_key);
    out.push_str(", ");
    match model {
        Some(m) => push_py_str(&mut out, m),
        None => out.push_str("null"),
    }
    out.push_str(", ");
    push_py_str(&mut out, pool);
    out.push_str(", [");
    for (i, step) in steps.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str("{\"error_details_bytes\": ");
        out.push_str(&step.error_details_bytes.to_string());
        out.push_str(", \"has_subtrajectory\": ");
        out.push_str(if step.has_subtrajectory {
            "true"
        } else {
            "false"
        });
        out.push_str(", \"idx\": ");
        out.push_str(&step.idx.to_string());
        out.push_str(", \"status\": ");
        push_py_value(&mut out, &step.status)?;
        out.push_str(", \"step_type\": ");
        out.push_str(&step.step_type.to_string());
        out.push('}');
    }
    out.push_str("], ");
    match last_step_index {
        Some(idx) => out.push_str(&idx.to_string()),
        None => out.push_str("null"),
    }
    out.push_str(", ");
    push_py_str(&mut out, marker);
    out.push_str(", ");
    push_py_str(&mut out, words);
    out.push(']');
    Some(out)
}

fn push_py_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str(r#"\""#),
            '\\' => out.push_str(r"\\"),
            '\u{08}' => out.push_str(r"\b"),
            '\u{0c}' => out.push_str(r"\f"),
            '\n' => out.push_str(r"\n"),
            '\r' => out.push_str(r"\r"),
            '\t' => out.push_str(r"\t"),
            c if (' '..='\u{7e}').contains(&c) => out.push(c),
            c if u32::from(c) <= 0xffff => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => {
                let mut pair = [0u16; 2];
                for unit in c.encode_utf16(&mut pair) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

fn push_py_value(out: &mut String, value: &Value) -> Option<()> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push_str(&i.to_string());
            } else if let Some(u) = n.as_u64() {
                out.push_str(&u.to_string());
            } else {
                let f = n.as_f64()?;
                out.push_str(&python_float(f)?);
            }
        }
        Value::String(s) => push_py_str(out, s),
        Value::Array(_) | Value::Object(_) => return None,
    }
    Some(())
}
