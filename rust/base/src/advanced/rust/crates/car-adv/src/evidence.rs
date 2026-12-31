//! Seat S7.4: `evidence.py` - one content-free record per measurement, in the live-acceptance envelope, in
//! `docs/evidence/live/`.
//!
//! A record holds booleans, counts, the engine's own closed words, verdicts, and ids only as the aliases the
//! diagnostics export writes; anything else is refused before a byte is written. The files are written as the
//! reference's `Path.write_text` writes them: `json.dumps(record, ensure_ascii=False, indent=2, allow_nan=False)` and a
//! newline, in text mode (each `\n` written `\r\n`), UTF-8. A lone surrogate is refused before the file is touched, and
//! each record is written beside its file and moved over it (the audit's F18: the reference emptied the file first).
//!
//! The one change of place: the reference's default directory is four parents above its own source file. A Rust
//! binary has no source file at run time and must not carry its build path (check_rebuild), so [`default_directory`]
//! is the first `docs/evidence/live` above the running program, and where there is none a path that is not there, so
//! [`write`] refuses as the reference refuses an installed copy.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use car_machine::json::{Map, Options, Str, Value, to_string};
use car_machine::pytext::py_str;
use car_machine::vocab_gen::domain_public::TURN_STATUSES;
use car_policy::classify::failures::CATEGORIES;
use car_policy::classify::text::is_word;

use crate::codex::protocol;
use crate::vocabulary::{
    AutoResult, CheckGrade, ClosedWord, Measurement, NoteCode, ObservedWord, PlanWord,
    SpendOutcome, Verdict,
};

mod content;
pub use content::*;

/// The tag `scripts/live_evidence.py` skips these files by.
pub const MEASUREMENT_FORMAT: &str = car_config::names::MEASURE_FORMAT;
/// codex/authfile's four words (`USABLE`, `NOT_FILE`, `NO_FILE`, `UNREADABLE`): S7.2b's module is not on this base.
pub const AUTHFILE_WORDS: [&str; 4] = ["usable", "not_file", "no_file", "unreadable"];

/// What a record or a completion was refused with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// `EvidenceError(reason)`: a static reason only, never the value refused.
    Evidence(&'static str),
    /// Any other exception the reference lets out, by class (`ValueError` from `allow_nan=False`, `OSError`, ...).
    Raised(&'static str),
}

impl Fault {
    pub fn class(&self) -> &'static str {
        match self {
            Fault::Evidence(_) => "EvidenceError",
            Fault::Raised(class) => class,
        }
    }
}

/// `DEFAULT_DIRECTORY` (see the module's note).
pub fn default_directory() -> PathBuf {
    let tail = Path::new("docs").join("evidence").join("live");
    if let Ok(exe) = std::env::current_exe() {
        for folder in exe.ancestors().skip(1) {
            let candidate = folder.join(&tail);
            if candidate.is_dir() {
                return candidate;
            }
        }
        if let Some(folder) = exe.parent() {
            return folder.join(&tail);
        }
    }
    tail
}

/// `CLOSED_WORDS`.
pub fn closed_words() -> BTreeSet<&'static str> {
    fn all<W: ClosedWord>(words: &mut BTreeSet<&'static str>) {
        words.extend(W::all().iter().map(|each| each.word()));
    }
    let mut words: BTreeSet<&'static str> = BTreeSet::new();
    words.extend(TURN_STATUSES.iter().copied());
    words.extend(CATEGORIES.iter().copied());
    all::<Verdict>(&mut words);
    all::<SpendOutcome>(&mut words);
    all::<ObservedWord>(&mut words);
    all::<PlanWord>(&mut words);
    all::<AutoResult>(&mut words);
    all::<CheckGrade>(&mut words);
    words.extend(AUTHFILE_WORDS);
    words
}

/// `_closed(value)`: a closed word or a method some measurement declared.
pub fn closed(value: &str) -> bool {
    closed_words().contains(value) || protocol::measured_methods().contains(value)
}

/// `ALIAS_RE.match`: `^(?:thread|record|chain)-[0-9a-f]{8}$` - `$` also before one final newline.
pub fn is_alias(value: &str) -> bool {
    let body = value.strip_suffix('\n').unwrap_or(value);
    let Some((prefix, hex)) = body.split_once('-') else {
        return false;
    };
    matches!(prefix, "thread" | "record" | "chain")
        && hex.len() == 8
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `_content_free(value)`.
pub fn content_free(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(_) | Value::Int(_) => true,
        Value::Str(text) => match text.as_str() {
            Some(text) => is_alias(text) || closed(text),
            None => false,
        },
        _ => false,
    }
}

/// `re.fullmatch(r"[a-z][a-z0-9_]{0,47}", key)`.
fn plain_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 48
        && bytes[0].is_ascii_lowercase()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

fn text(value: &str) -> Value {
    Value::Str(Str::new(value))
}

/// The envelope's text fields as handed in (`str()` of each is written).
pub struct Envelope<'a> {
    pub product_version: &'a Value,
    pub codex_version: &'a Value,
    pub windows_build: &'a Value,
    pub recorded_at: &'a Value,
}

/// `build(measurement, verdict, observed, ..., note=note)`. `observed` is any value (a non-object is refused); the
/// note any value or none.
pub fn build(
    measurement: Measurement,
    verdict: Verdict,
    observed: &Value,
    envelope: &Envelope<'_>,
    note: Option<&Value>,
) -> Result<Map, Fault> {
    let Value::Object(observed) = observed else {
        return Err(Fault::Evidence(
            "an observation is an object of what was seen",
        ));
    };
    for (key, value) in observed {
        if !key.as_str().is_some_and(plain_key) {
            return Err(Fault::Evidence("an observed field's name is a plain word"));
        }
        if !content_free(value) {
            return Err(Fault::Evidence(
                "an observed value is not a boolean, a count, an alias or a closed word; the record holds nothing else",
            ));
        }
    }
    let mut record = Map::new();
    record.insert(Str::new("format"), text(MEASUREMENT_FORMAT));
    record.insert(Str::new("step"), text(measurement.as_str()));
    record.insert(Str::new("verdict"), text(verdict.as_str()));
    for (field, value) in [
        ("recorded_at", envelope.recorded_at),
        ("product_version", envelope.product_version),
        ("codex_version", envelope.codex_version),
        ("windows_build", envelope.windows_build),
    ] {
        // `str(codex_version)`: a list or a dict as Python writes it (car-machine's py_str gives those nothing).
        record.insert(Str::new(field), text(&car_surface::py::str_of(value)));
    }
    record.insert(Str::new("observed"), Value::Object(observed.clone()));
    let note_text = match note {
        Some(Value::Str(found)) => found.as_str().map(str::to_owned),
        _ => None,
    };
    let noted = note_text
        .as_deref()
        .is_some_and(|found| !car_machine::pytext::strip(found).is_empty());
    if verdict != Verdict::Pass && !noted {
        return Err(Fault::Evidence(
            "a verdict that is not a pass needs a note saying what happened",
        ));
    }
    if let Some(found) = note {
        if !matches!(found, Value::Str(_)) {
            return Err(Fault::Evidence("a note is text"));
        }
        record.insert(Str::new("note"), found.clone());
    }
    let mut fields = vec![
        "recorded_at",
        "product_version",
        "codex_version",
        "windows_build",
    ];
    if note_text.as_deref().is_some_and(|found| !found.is_empty()) {
        fields.push("note");
    }
    for field in fields {
        let value = record.get(&Str::new(field)).map(py_str).unwrap_or_default();
        if !no_content(&value) {
            return Err(Fault::Evidence(
                "a field holds something that identifies a person, a path or a conversation; a record never does",
            ));
        }
    }
    Ok(record)
}

/// `path_for(measurement, directory=directory)`.
pub fn path_for(measurement: Measurement, directory: Option<&Path>) -> PathBuf {
    let directory = directory.map_or_else(default_directory, Path::to_path_buf);
    directory.join(format!("measurement-{}.json", measurement.as_str()))
}

/// `json.dumps(record, ensure_ascii=False, indent=2, allow_nan=False) + "\n"`.
fn dumps(record: &Map) -> Result<Option<String>, Fault> {
    let value = Value::Object(record.clone());
    match to_string(&value, &Options::new().ensure_ascii(false).indent(2)) {
        Ok(written) => Ok(Some(written + "\n")),
        // A lone surrogate: `json.dumps` makes the text, and only its encoding fails, after the file is opened.
        Err(_) if to_string(&value, &Options::new().ensure_ascii(true).indent(2)).is_ok() => {
            Ok(None)
        }
        Err(_) => Err(Fault::Raised("ValueError")),
    }
}

/// A counter that makes each temporary file's name its own within this process.
static TEMPORARY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `Path.write_text(text, encoding="utf-8")`'s bytes as text mode writes them on Windows (each `\n` written `\r\n`),
/// whole or not at all. The audit's F18 (seat fixb): the reference opened (emptied) the record first, so a text
/// holding a lone surrogate (None) lost the evidence before its UnicodeEncodeError; here such a text is refused before
/// anything is touched, and the rest is written beside the record and then moved over it (`write_json_atomic`'s way:
/// car-platform's MoveFileExW), so the old record stays byte for byte until the new one is whole.
fn write_text(target: &Path, text: Option<&str>) -> Result<(), Fault> {
    let os = |error: std::io::Error| Fault::Raised(os_class(&error));
    let Some(text) = text else {
        return Err(Fault::Raised("UnicodeEncodeError"));
    };
    let translated = text.replace('\n', "\r\n");
    let parent = target.parent().unwrap_or(Path::new("."));
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (mut file, temporary) = loop {
        let candidate = parent.join(format!(
            ".{name}.{}.{}.tmp",
            std::process::id(),
            TEMPORARY.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        match car_machine::pyfile::options()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (file, candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(os(error)),
        }
    };
    let written = (|| {
        std::io::Write::write_all(&mut file, translated.as_bytes())?;
        file.sync_all()?;
        drop(file);
        car_platform::files::replace(&temporary, target)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written.map_err(os)
}

/// The OSError subclass Python raises for an I/O failure, as the diffs compare it.
pub fn os_class(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::NotFound => "FileNotFoundError",
        std::io::ErrorKind::PermissionDenied => "PermissionError",
        std::io::ErrorKind::AlreadyExists => "FileExistsError",
        _ => match error.raw_os_error() {
            Some(267) => "NotADirectoryError",
            _ => "OSError",
        },
    }
}

/// O3 (the maintainer's answer of 2026-11-28, an intended difference from v0.6.26): one thing a probe's record must show
/// before a person's PASS can complete it. The person confirms what the probe cannot see; a PASS never overrides what
/// it saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// The field is there and is this boolean.
    Is(bool),
    /// The field is not this boolean (absent or null is no contradiction: the probe could not tell).
    Isnt(bool),
    /// The field is a whole number at least this.
    AtLeast(i64),
    /// The field is a whole number at most this.
    AtMost(i64),
    /// The field is one of these words.
    Word(&'static [&'static str]),
    /// The field is null, absent or one of these words (a hand's word the probe keeps only when it is closed).
    WordOrNull(&'static [&'static str]),
    /// The field is true, or the named one is (either of two routes the probe takes).
    OrTrue(&'static str),
    /// The field is a whole number equal to the named one (a count of every conversation it sent to).
    SameAs(&'static str),
    /// Where the named field is true, this one is this boolean.
    IsWhere(&'static str, bool),
    /// Where the named field is true, this one is not this boolean (absent or null is no contradiction).
    IsntWhere(&'static str, bool),
}

/// The measurements whose probe sees nothing a person's PASS could contradict: the step is the person's alone, and no
/// observation of the record is the step failing (docs/rust/GROUNDWORK.md "Seat O3" says why for each). Every other
/// measurement has a row in [`prerequisites`].
pub const PERSON_ONLY: [Measurement; 7] = [
    Measurement::M6,
    Measurement::Mp2,
    Measurement::Mp3,
    Measurement::Mipc,
    Measurement::Maws,
    Measurement::Mcloud,
    Measurement::M6b,
];

/// O3: what the probe itself must have seen before a person's PASS can complete its blocked record - each observed field
/// and what it must hold. A probe that settles its own verdict (MW, M3, ...) wants everything its own PASS wants, so a
/// blocked record of it ("run it again") is never passed by hand; a probe that asks the person wants what its asking
/// branch wants. A measurement in [`PERSON_ONLY`] wants nothing.
pub fn prerequisites(measurement: Measurement) -> &'static [(&'static str, Want)] {
    use Measurement as M;
    use Want::*;
    match measurement {
        M::M1 => &[("loaded_listed", Is(true)), ("queue_listed", Is(true))],
        M::M2 => &[("goal_read", Is(true)), ("goal_set", Is(true))],
        // m2b-try (v0.6.27 beta, seat GF5) shares M2b's row: a PASS of the try is the try's queued turn taken with the
        // same goal active after it, as M2b's is (O3); its record is never M2b's.
        M::M2b | M::M2bTry => &[
            ("goal_found", Is(true)),
            ("goal_set_active", Is(true)),
            ("queue_add_accepted", Is(true)),
            ("queued_turn_taken", Is(true)),
            ("goal_active_after", Is(true)),
        ],
        // mqr (v0.6.27 beta.3, seat nu11p; measure_route.rs) settles its own verdict: its PASS is the schema listing the
        // route and the three conversation steps each held (one run does one, carrying the others'), so a blocked record
        // of it is passed by hand only where all four are there. R4 (the refused add) decides no verdict.
        M::Mqr => &[
            ("schema_ok", Is(true)),
            ("r1_ok", Is(true)),
            ("r2_ok", Is(true)),
            ("r3_ok", Is(true)),
        ],
        M::M3 => &[("queue_add_accepted", Is(true)), ("correlatable", Is(true))],
        M::M5 => &[("queue_listed", Is(true))],
        M::M7 => &[("queue_add_accepted", Is(true))],
        M::Mh => &[("second_home_reached", Is(true))],
        M::Ma => &[("account_read", Is(true))],
        M::Mq | M::Mt => &[("loaded_listed", Is(true))],
        M::Mw => &[
            ("wmi_started", Is(true)),
            ("kill_on_close", Is(true)),
            ("survived_codex_close", Is(true)),
            ("job_kills_on_close", Is(false)),
        ],
        // measure_usage.rs. MP1 asks the person only where a server lists the panel's tool, and fails a kept template
        // whose entrypoint was dropped.
        M::Mp1 => &[
            ("server_listed", Is(true)),
            ("entrypoint_kept", IsWhere("template_kept", true)),
        ],
        // MU asks the person only where the usage read carried the reset credits, a window ran and its reset held
        // (`MU_TOLERANCE`, 600 seconds; the record keeps the drift's whole seconds).
        M::Mu => &[
            ("windows_read", Is(true)),
            ("count_read", Is(true)),
            ("details_with_full_read", Is(true)),
            ("details_left_out", Is(true)),
            ("running_windows", AtLeast(1)),
            ("max_drift_seconds", AtMost(600)),
        ],
        // MN settles its own pass: no credit, both consumes refused, the count unmoved.
        M::Mn => &[
            ("count_read", Is(true)),
            ("has_credits", Is(false)),
            ("first_outcome", Word(&["no_credit", "nothing_to_reset"])),
            ("second_outcome", Word(&["no_credit", "nothing_to_reset"])),
            ("count_unchanged", Is(true)),
        ],
        // MR asks the person only after one consume reset the limit, spent one credit and was not spent again.
        M::Mr => &[
            ("may_spend", Is(true)),
            ("limit_reached", Is(true)),
            ("has_credits", Is(true)),
            ("first_outcome", Word(&["reset"])),
            ("count_down_by_one", Is(true)),
            ("second_outcome", Word(&["already_redeemed"])),
            ("count_unchanged_on_retry", Is(true)),
        ],
        // measure_held.rs. M4 settles its own pass: a trusted plugin Stop hook ran after the failed turn it made, and
        // the history said failed when the hook ran.
        M::M4 => &[
            ("holders_read", Is(true)),
            ("held_before", Is(false)),
            ("plugin_stop_hooks_trusted", AtLeast(1)),
            ("turn_status", Word(&["failed"])),
            ("hook_noted", Is(true)),
            ("history_status_when_hook_ran", Word(&["failed"])),
        ],
        // MQO and MQG ask the person once their item was queued while nothing held the conversation and the app took
        // it (MQG's goal found and set active first).
        M::Mqo => &[
            ("holders_read", Is(true)),
            ("held_before", Is(false)),
            ("add_accepted", Is(true)),
            ("queued_while_not_held", Is(true)),
            ("taken", Is(true)),
        ],
        M::Mqg => &[
            ("holders_read", Is(true)),
            ("held_before", Is(false)),
            ("goal_found", Is(true)),
            ("goal_set_active", Is(true)),
            ("add_accepted", Is(true)),
            ("queued_while_not_held", Is(true)),
            ("taken", Is(true)),
        ],
        // MQP: every add accepted, in its own queue and in no other, and taken, for every conversation named.
        M::Mqp => &[
            ("conversations", AtLeast(2)),
            ("held_before", AtMost(0)),
            ("accepted", SameAs("conversations")),
            ("queued_in_own", SameAs("conversations")),
            ("queued_elsewhere", AtMost(0)),
            ("taken", SameAs("conversations")),
        ],
        // MC1: the add accepted, taken, and a turn started after it.
        M::Mc1 => &[
            ("add_accepted", Is(true)),
            ("taken", Is(true)),
            ("turn_started", Is(true)),
        ],
        // MOPEN asks the person once the link was handed over and a process took the conversation's lock in time.
        M::Mopen => &[
            ("holders_read", Is(true)),
            ("held_before", Is(false)),
            ("link_opened", Is(true)),
            ("holders", AtLeast(1)),
        ],
        // MSTEER and MSTEER2 ask the person where the one steer was accepted or its answer did not come, on a turn the
        // history said was running (MSTEER2's pipe not refusing it).
        M::Msteer => &[
            ("history_read", Is(true)),
            ("turn_in_progress", Is(true)),
            ("steer_calls", AtLeast(1)),
            ("steer_accepted", OrTrue("answer_uncertain")),
        ],
        M::Msteer2 => &[
            ("history_read", Is(true)),
            ("turn_in_progress", Is(true)),
            ("steer_calls", AtLeast(1)),
            ("steer_accepted", OrTrue("answer_uncertain")),
            ("app_refused", Is(false)),
        ],
        // measure_history.rs. ME, MS, MK and MXA ask the person about what the history read found: it was read, and
        // the turn, the spawn edge or the plan the person names was in it.
        M::Me => &[("history_read", Is(true)), ("turn_found", Is(true))],
        M::Ms => &[("edges_read", Is(true)), ("edge_present", Is(true))],
        M::Mk => &[("plan_read", Is(true)), ("plan_found", Is(true))],
        M::Mxa => &[("history_read", Is(true))],
        // MO: held by a session, or by what core's pairing could not tell - never by nothing or by the app.
        M::Mo => &[("holder", Word(&["session", "unknown"]))],
        // MX: the compaction accepted.
        M::Mx => &[("compact_accepted", Is(true))],
        // MC2: the history was read and saw a new turn start, where the person says the two prompts were sent.
        M::Mc2 => &[
            ("history_read", Is(true)),
            ("started_first", Word(&["db", "rollout", "same"])),
        ],
        // M3B, MTOK and MGAVE settle their own pass.
        M::M3b => &[("turn_started", Is(true)), ("turn_in_history", Is(true))],
        M::Mtok => &[
            ("rollout_read", Is(true)),
            ("token_events", AtLeast(2)),
            ("keys_present", Is(true)),
            ("totals_monotone", Is(true)),
        ],
        M::Mgave => &[
            ("history_read", Is(true)),
            ("overloaded_after_capacity_retries", AtLeast(1)),
            ("gave_up_after_capacity_retries", AtMost(0)),
        ],
        // measure_scratch.rs. MB, MF, MHK and MWAKE settle their own pass (MF by either of its two routes).
        M::Mb => &[
            ("write_accepted", Is(true)),
            ("read_back", Is(true)),
            ("removal_restores", Is(true)),
            ("version_conflict_refused", Is(true)),
        ],
        M::Mf => &[
            ("default_differs", Is(true)),
            ("resume_override_session_only", OrTrue("restore_read_back")),
        ],
        M::Mhk => &[
            ("features_read", Is(true)),
            ("schema_read", Is(true)),
            ("plugin_hooks_listed", Is(true)),
            ("stop_event", Is(true)),
        ],
        M::Mwake => &[
            ("timer_set", Is(true)),
            ("slept", Is(true)),
            ("woke_on_time", Is(true)),
        ],
        // MB2 asks the person only after its scratch part held and the live turn ran under our provider.
        M::Mb2 => &[
            ("override_in_force", Is(true)),
            ("nothing_written", Is(true)),
            ("signed_in_chatgpt", Is(true)),
            ("turn_completed", Is(true)),
            ("thread_kept_openai", Is(true)),
            ("listed_after", Is(true)),
        ],
        // M4B: this edition's Stop hook declared.
        M::M4b => &[("declared", Is(true))],
        // MANCHOR asks the person once the idle window was started by the request with its reset five hours on.
        M::Manchor => &[
            ("idle_before", Is(true)),
            ("request_exit_zero", Is(true)),
            ("window_started", Is(true)),
            ("reset_near_five_hours", Is(true)),
        ],
        // MIMG: the message queued in one of its two shapes, taken, a turn started, and no picture the queue dropped.
        M::Mimg => &[
            ("local_image_accepted", OrTrue("data_address_accepted")),
            ("taken", Is(true)),
            ("turn_started", Is(true)),
            ("queued_keeps_all", Isnt(false)),
        ],
        // measure_accounts.rs. MAL and MALR ask the person about a switch made outside the app: signed in before, the
        // sign-out and the sign-in after it seen on fresh reads (MALR then the product's own restart made, on an idle
        // Codex).
        M::Mal => &[
            ("account_read", Is(true)),
            ("signed_in_before", Is(true)),
            ("signed_out_seen", Is(true)),
            ("signed_in_again_seen", Is(true)),
        ],
        M::Malr => &[
            ("account_read", Is(true)),
            ("signed_in_before", Is(true)),
            ("signed_out_seen", Is(true)),
            ("signed_in_again_seen", Is(true)),
            ("busy_turn_running", Is(false)),
            ("busy_queued", Is(false)),
            ("busy_unknown", Is(false)),
            (
                "restart_outcome",
                Word(&["restarted", "restarted_signed_out"]),
            ),
        ],
        // MPROFILE and MAUTO settle their own pass.
        M::Mprofile => &[
            ("store_word", WordOrNull(&["usable"])),
            ("profile_given", Is(true)),
            ("app_unchanged", Is(true)),
            ("real_file_unchanged", Isnt(false)),
            ("real_still_signed_in", Isnt(false)),
            ("account_read", Is(true)),
            ("own_account", Is(true)),
            ("usage_read", Is(true)),
        ],
        M::Mauto => &[
            ("engine_accepted", Is(true)),
            ("experimental_taken", Is(true)),
            ("schema_whole", Is(true)),
            ("features_answered", Is(true)),
        ],
        // MSWAP asks the person once both switches were made, each signed in as its account where that could be told,
        // and someone looked at the other account before the switch back.
        M::Mswap => &[
            ("store_word", WordOrNull(&["usable"])),
            ("profiles_given", Is(true)),
            ("swapped", Is(true)),
            ("signed_in_as_target", Isnt(false)),
            ("signed_in_as_first", Isnt(false)),
            ("first_usage_read", IsntWhere("swapped_back", false)),
            ("swapped_back", IsWhere("signed_in_as_target", true)),
            ("looked", Is(true)),
        ],
        _ => &[],
    }
}

/// Whether one observed value holds what `want` asks of it, among the record's `observed`.
fn holds(want: Want, found: Option<&Value>, observed: Option<&Map>) -> bool {
    let other = |name: &str| observed.and_then(|seen| seen.get(&Str::new(name)));
    let whole = |value: Option<&Value>| match value {
        Some(Value::Int(number)) => number.as_i64(),
        _ => None,
    };
    let word = |value: Option<&Value>, words: &[&str]| matches!(value, Some(Value::Str(found)) if words.iter().any(|each| found.as_bytes() == each.as_bytes()));
    match want {
        Want::Is(wanted) => matches!(found, Some(Value::Bool(seen)) if *seen == wanted),
        Want::Isnt(refused) => !matches!(found, Some(Value::Bool(seen)) if *seen == refused),
        Want::AtLeast(least) => whole(found).is_some_and(|count| count >= least),
        Want::AtMost(most) => whole(found).is_some_and(|count| count <= most),
        Want::Word(words) => word(found, words),
        Want::WordOrNull(words) => matches!(found, None | Some(Value::Null)) || word(found, words),
        Want::OrTrue(name) => {
            matches!(found, Some(Value::Bool(true)))
                || matches!(other(name), Some(Value::Bool(true)))
        }
        Want::SameAs(name) => whole(found).is_some_and(|count| whole(other(name)) == Some(count)),
        Want::IsWhere(name, wanted) => {
            !matches!(other(name), Some(Value::Bool(true)))
                || matches!(found, Some(Value::Bool(seen)) if *seen == wanted)
        }
        Want::IsntWhere(name, refused) => {
            !matches!(other(name), Some(Value::Bool(true)))
                || !matches!(found, Some(Value::Bool(seen)) if *seen == refused)
        }
    }
}

/// Whether `record`'s own observations contradict a pass of `measurement`: a prerequisite missing, or not what it must
/// be.
pub fn contradicts_pass(measurement: Measurement, record: &Map) -> bool {
    let observed = match record.get(&Str::new("observed")) {
        Some(Value::Object(observed)) => Some(observed),
        _ => None,
    };
    prerequisites(measurement).iter().any(|(name, want)| {
        !holds(
            *want,
            observed.and_then(|seen| seen.get(&Str::new(name))),
            observed,
        )
    })
}

/// The refusal of a PASS the record's own observations contradict (O3).
pub const PASS_CONTRADICTED: &str =
    "the record's own observations contradict a pass; record a fail or measure again";

/// `complete(measurement, verdict, note, codex_version=..., recorded_at=..., directory=...)`: the file written.
/// `note` is the person's word, refused unless a `NoteCode`; `str()` of `codex_version` is compared.
pub fn complete(
    measurement: Measurement,
    verdict: Verdict,
    note: &str,
    codex_version: &Value,
    recorded_at: &str,
    directory: Option<&Path>,
) -> Result<PathBuf, Fault> {
    if !matches!(verdict, Verdict::Pass | Verdict::Fail) {
        return Err(Fault::Evidence("a completion is a pass or a fail"));
    }
    let Some(note) = crate::vocabulary::parse::<NoteCode>(note) else {
        return Err(Fault::Evidence(
            "a completion's note is one of the closed note codes",
        ));
    };
    let target = path_for(measurement, directory);
    if !target.is_file() {
        return Err(Fault::Evidence(
            "there is no blocked record of this measurement to complete",
        ));
    }
    let unreadable = Fault::Evidence("the record could not be read to complete it");
    let bytes = std::fs::read(&target).map_err(|_| unreadable.clone())?;
    let decoded = String::from_utf8(bytes).map_err(|_| unreadable.clone())?;
    // Text mode reads `\r\n` and a lone `\r` as `\n`.
    let decoded = decoded.replace("\r\n", "\n").replace('\r', "\n");
    // `json.loads`: NaN, the infinities and a lone surrogate escape are read, as Python reads them.
    let record = car_machine::compat::loads(&decoded).map_err(|_| unreadable)?;
    let Ok(mut record) = record.into_object() else {
        return Err(Fault::Evidence("the file is not a measurement record"));
    };
    let is = |record: &Map, name: &str, wanted: &str| matches!(record.get(&Str::new(name)), Some(Value::Str(found)) if found.as_bytes() == wanted.as_bytes());
    if !is(&record, "format", MEASUREMENT_FORMAT) {
        return Err(Fault::Evidence("the file is not a measurement record"));
    }
    if !is(&record, "step", measurement.as_str()) {
        return Err(Fault::Evidence("the record is of another measurement"));
    }
    if !is(&record, "verdict", "blocked") {
        return Err(Fault::Evidence(
            "only a blocked record can be completed by hand",
        ));
    }
    let recorded = record
        .get(&Str::new("codex_version"))
        .cloned()
        .unwrap_or(Value::Null);
    if car_surface::py::str_of(&recorded) != car_surface::py::str_of(codex_version) {
        return Err(Fault::Evidence(
            "the blocked record was measured on another Codex; re-measure first",
        ));
    }
    if verdict == Verdict::Pass && contradicts_pass(measurement, &record) {
        return Err(Fault::Evidence(PASS_CONTRADICTED));
    }
    let mut completion = Map::new();
    completion.insert(Str::new("verdict"), text(verdict.as_str()));
    completion.insert(Str::new("note"), text(note.as_str()));
    completion.insert(Str::new("recorded_at"), text(recorded_at));
    for value in [verdict.as_str(), note.as_str(), recorded_at] {
        if !no_content(value) {
            return Err(Fault::Evidence(
                "a completion field holds something that identifies a person, a path or a conversation; a record never does",
            ));
        }
    }
    record.insert(Str::new("completion"), Value::Object(completion));
    let written = dumps(&record)?;
    write_text(&target, written.as_deref())?;
    Ok(target)
}

/// `outcome(record)`: (verdict, Codex version) the record settles, or None.
pub fn outcome(record: &Value) -> Option<(Verdict, String)> {
    let Value::Object(record) = record else {
        return None;
    };
    let get = |name: &str| record.get(&Str::new(name));
    if !matches!(get("format"), Some(Value::Str(found)) if found.as_bytes() == MEASUREMENT_FORMAT.as_bytes())
    {
        return None;
    }
    let mut verdict = get("verdict").cloned().unwrap_or(Value::Null);
    if matches!(&verdict, Value::Str(found) if found.as_bytes() == b"blocked")
        && let Some(Value::Object(completion)) = get("completion")
    {
        verdict = completion
            .get(&Str::new("verdict"))
            .cloned()
            .unwrap_or(Value::Null);
    }
    let completed =
        matches!(get("verdict"), Some(Value::Str(found)) if found.as_bytes() == b"blocked");
    let verdict = match &verdict {
        // O3: a person's pass (one written before the rule, too) never settles against what the probe saw.
        Value::Str(found)
            if found.as_bytes() == b"pass"
                && completed
                && measured_step(record).is_some_and(|step| contradicts_pass(step, record)) =>
        {
            return None;
        }
        Value::Str(found) if found.as_bytes() == b"pass" => Verdict::Pass,
        Value::Str(found) if found.as_bytes() == b"fail" => Verdict::Fail,
        _ => return None,
    };
    match get("codex_version") {
        Some(Value::Str(version)) => version.as_str().map(|found| (verdict, found.to_owned())),
        _ => None,
    }
}

/// `write(record, directory=directory)`: the directory must be there already.
pub fn write(record: &Map, directory: Option<&Path>) -> Result<PathBuf, Fault> {
    let directory = directory.map_or_else(default_directory, Path::to_path_buf);
    if !directory.is_dir() {
        return Err(Fault::Evidence(
            "docs/evidence/live/ is not here; run the measurement from the source tree, not an installed copy",
        ));
    }
    let step = record
        .get(&Str::new("step"))
        .map(py_str)
        .unwrap_or_default();
    let target = directory.join(format!("measurement-{step}.json"));
    let written = dumps(record)?;
    write_text(&target, written.as_deref())?;
    Ok(target)
}

/// The measurement a record's `step` names, if it is one.
fn measured_step(record: &Map) -> Option<Measurement> {
    match record.get(&Str::new("step")) {
        Some(Value::Str(step)) => step
            .as_str()
            .and_then(crate::vocabulary::parse::<Measurement>),
        _ => None,
    }
}

#[cfg(test)]
#[path = "evidence_o3.rs"]
mod o3_rows;

#[cfg(test)]
mod o3_tests {
    //! O3: a person's PASS is refused where the record's own observations contradict it.
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("car-adv-o3-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn blocked(folder: &Path, measurement: Measurement, seen: &[(&str, bool)]) -> PathBuf {
        let mut observed = Map::new();
        for (name, value) in seen {
            observed.insert(Str::new(name), Value::Bool(*value));
        }
        let (version, codex, windows, at) = (
            text("0.6.27"),
            text("0.155.0"),
            text("10.0.26100"),
            text("2026-12-01T00:00:00Z"),
        );
        let envelope = Envelope {
            product_version: &version,
            codex_version: &codex,
            windows_build: &windows,
            recorded_at: &at,
        };
        let record = build(
            measurement,
            Verdict::Blocked,
            &Value::Object(observed),
            &envelope,
            Some(&text("watch it")),
        )
        .unwrap();
        write(&record, Some(folder)).unwrap()
    }

    const M2B_ALL: [(&str, bool); 6] = [
        ("goal_found", true),
        ("goal_was_active", false),
        ("goal_set_active", true),
        ("queue_add_accepted", true),
        ("queued_turn_taken", true),
        ("goal_active_after", true),
    ];

    #[test]
    fn a_pass_against_what_the_probe_saw_is_refused() {
        let note = crate::vocabulary::NoteCode::all()[0].as_str();
        assert!(!note.is_empty());
        for (index, (name, _)) in M2B_ALL.iter().enumerate() {
            if *name == "goal_was_active" {
                continue;
            }
            let here = folder(&format!("m2b-{index}"));
            let mut seen = M2B_ALL.to_vec();
            seen[index].1 = false;
            let path = blocked(&here, Measurement::M2b, &seen);
            let before = std::fs::read(&path).unwrap();
            let refused = complete(
                Measurement::M2b,
                Verdict::Pass,
                note,
                &text("0.155.0"),
                "2026-12-01T00:01:00Z",
                Some(&here),
            );
            assert_eq!(refused, Err(Fault::Evidence(PASS_CONTRADICTED)), "{name}");
            assert_eq!(
                std::fs::read(&path).unwrap(),
                before,
                "{name}: nothing written"
            );
            // A FAIL is the person's to record whatever the probe saw.
            assert!(
                complete(
                    Measurement::M2b,
                    Verdict::Fail,
                    note,
                    &text("0.155.0"),
                    "2026-12-01T00:01:00Z",
                    Some(&here)
                )
                .is_ok()
            );
            let _ = std::fs::remove_dir_all(&here);
        }
    }

    #[test]
    fn a_pass_the_probe_saw_through_is_kept() {
        let here = folder("m2b-ok");
        blocked(&here, Measurement::M2b, &M2B_ALL);
        let note = crate::vocabulary::NoteCode::all()[0].as_str();
        let done = complete(
            Measurement::M2b,
            Verdict::Pass,
            note,
            &text("0.155.0"),
            "2026-12-01T00:01:00Z",
            Some(&here),
        );
        assert!(done.is_ok());
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn mw_and_the_one_call_probes_have_their_prerequisites() {
        let here = folder("mw");
        let note = crate::vocabulary::NoteCode::all()[0].as_str();
        blocked(
            &here,
            Measurement::Mw,
            &[
                ("wmi_started", true),
                ("in_job", true),
                ("job_kills_on_close", true),
                ("kill_on_close", true),
                ("survived_codex_close", true),
            ],
        );
        let refused = complete(
            Measurement::Mw,
            Verdict::Pass,
            note,
            &text("0.155.0"),
            "2026-12-01T00:01:00Z",
            Some(&here),
        );
        assert_eq!(refused, Err(Fault::Evidence(PASS_CONTRADICTED)));
        blocked(&here, Measurement::M7, &[("queue_add_accepted", false)]);
        assert_eq!(
            complete(
                Measurement::M7,
                Verdict::Pass,
                note,
                &text("0.155.0"),
                "2026-12-01T00:01:00Z",
                Some(&here)
            ),
            Err(Fault::Evidence(PASS_CONTRADICTED))
        );
        // A measurement with no prerequisite yet: the person's word stands.
        blocked(&here, Measurement::M6, &[("unsubscribed", false)]);
        assert!(
            complete(
                Measurement::M6,
                Verdict::Pass,
                note,
                &text("0.155.0"),
                "2026-12-01T00:01:00Z",
                Some(&here)
            )
            .is_ok()
        );
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn a_contradicted_pass_written_before_settles_nothing() {
        let mut record = Map::new();
        record.insert(Str::new("format"), text(MEASUREMENT_FORMAT));
        record.insert(Str::new("step"), text("m2b"));
        record.insert(Str::new("verdict"), text("blocked"));
        record.insert(Str::new("codex_version"), text("0.155.0"));
        let mut observed = Map::new();
        for (name, value) in M2B_ALL {
            observed.insert(
                Str::new(name),
                Value::Bool(value && name != "queued_turn_taken"),
            );
        }
        record.insert(Str::new("observed"), Value::Object(observed.clone()));
        let mut completion = Map::new();
        completion.insert(Str::new("verdict"), text("pass"));
        record.insert(Str::new("completion"), Value::Object(completion.clone()));
        assert_eq!(outcome(&Value::Object(record.clone())), None);
        completion.insert(Str::new("verdict"), text("fail"));
        record.insert(Str::new("completion"), Value::Object(completion));
        assert_eq!(
            outcome(&Value::Object(record.clone())),
            Some((Verdict::Fail, "0.155.0".to_owned()))
        );
        // A probe's own pass (not blocked) is not a person's.
        record.insert(Str::new("verdict"), text("pass"));
        record.shift_remove(&Str::new("completion"));
        assert_eq!(
            outcome(&Value::Object(record)),
            Some((Verdict::Pass, "0.155.0".to_owned()))
        );
    }
}
