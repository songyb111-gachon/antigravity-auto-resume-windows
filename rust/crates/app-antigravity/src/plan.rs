//! What `keep_going` reads from a conversation's steps: the newest plan the model wrote down, and whether the newest turn
//! brought something forth (`codex/turns.plan_statuses` and `engine/keepgoing.py` of v0.6.26's advanced edition).
//!
//! Measured 2026-12-31 on Desktop 2.43.1. The steps are handed in newest first, so that a caller reads no more than is
//! needed.
use crate::json_input;
use crate::wire::{Message, decode};
use serde_json::Value;

/// The tool the model keeps its plan with.
const PLAN_TOOL: &str = "update_steps";
const SUBAGENT_TOOL: &str = "invoke_subagent";
/// Tools whose completed call counts as progress (measured 2026-12-31 on Desktop 2.43.1).
const PROGRESS_TOOLS: [&str; 3] = ["run_command", "write_file", "edit_file"];
/// `CORTEX_STEP_STATUS_DONE`.
const DONE: u64 = 3;

/// A step with its content.
#[derive(Debug, Clone, Copy)]
pub struct Recorded<P> {
    pub index: u64,
    pub step_type: u64,
    pub status: Option<u64>,
    /// `None` where there is none, or it is too large to be read.
    pub payload: Option<P>,
}

/// How far one step of a plan is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pending,
    InProgress,
    Done,
}
impl Status {
    fn read(word: &str) -> Option<Self> {
        match word {
            "pending" => Some(Self::Pending),
            "in_progress" => Some(Self::InProgress),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

/// The newest plan of a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// No step wrote one down, and every step could be read.
    Absent,
    /// The status of each of its steps, in order. Never empty.
    Steps(Vec<Status>),
    /// There is one, or there may be, and nobody can say how far it is.
    Unreadable,
}
impl Plan {
    /// Whether every step is done. A conversation without a plan has none that is; `None` where it is not known.
    pub fn is_done(&self) -> Option<bool> {
        match self {
            Self::Absent => Some(false),
            Self::Steps(all) => Some(!all.is_empty() && all.iter().all(|one| *one == Status::Done)),
            Self::Unreadable => None,
        }
    }
    /// Whether the statuses are those of `before`; `None` where one of the two has none to compare.
    pub fn is_unchanged(&self, before: &Self) -> Option<bool> {
        match (self, before) {
            (Self::Steps(now), Self::Steps(before)) => Some(now == before),
            _ => None,
        }
    }
}

/// The tool call a step belongs to.
enum Call<'a> {
    None,
    Tool {
        name: &'a str,
        input: Option<&'a [u8]>,
    },
}
/// `None` where it cannot be told whether the step is a call, or of what.
fn call<'a>(step: &Message<'a>) -> Option<Call<'a>> {
    let Some(about) = step.bytes(5).ok()? else {
        return Some(Call::None);
    };
    let about = step.child(about).ok()?;
    let Some(raw) = about.bytes(4).ok()? else {
        return Some(Call::None);
    };
    let call = about.child(raw).ok()?;
    Some(Call::Tool {
        name: call.text(2).ok()??,
        input: call.bytes(3).ok()?,
    })
}

/// The newest plan among steps given newest first. An older plan never stands in for a newer step that cannot be read:
/// that one may have been the plan.
pub fn newest<P: AsRef<[u8]>>(steps: impl IntoIterator<Item = Recorded<P>>) -> Plan {
    let mut above = None;
    for step in steps {
        if !follows(&mut above, step.index) {
            return Plan::Unreadable;
        }
        let read = step
            .payload
            .as_ref()
            .and_then(|raw| decode(raw.as_ref(), 0));
        match read.as_ref().and_then(call) {
            None => return Plan::Unreadable,
            Some(Call::Tool { name, input }) if name == PLAN_TOOL => {
                // A call that was cut off may not have taken effect.
                return input
                    .filter(|_| step.status == Some(DONE))
                    .and_then(statuses)
                    .map_or(Plan::Unreadable, Plan::Steps);
            }
            Some(_) => {}
        }
    }
    Plan::Absent
}
/// Whether a step stands below the one before it. Without an order nothing is the newest.
fn follows(above: &mut Option<u64>, index: u64) -> bool {
    above.replace(index).is_none_or(|before| index < before)
}

/// The statuses in a call's input. The names of its other keys were not recorded, so the list is known by its items alone,
/// and any status outside it means that this is another shape than the measured one.
fn statuses(input: &[u8]) -> Option<Vec<Status>> {
    let input = json_input::parse_unique(input, json_input::LEVELS).filter(Value::is_object)?;
    let mut lists = Vec::new();
    let mut words = 0;
    walk(&input, &mut lists, &mut words);
    // v0.6.26 cannot read a plan without steps either.
    let [list] = lists.as_slice() else {
        return None;
    };
    if list.len() != words {
        return None;
    }
    list.iter()
        .map(|item| Status::read(item["status"].as_str()?))
        .collect()
}
/// Collect every list whose items all are objects with a text `status`, and count every `status` there is. A list without
/// items says nothing of any plan.
fn walk<'a>(value: &'a Value, lists: &mut Vec<&'a [Value]>, words: &mut usize) {
    match value {
        Value::Array(all) => {
            if !all.is_empty() && all.iter().all(|item| item["status"].is_string()) {
                lists.push(all);
            }
            all.iter().for_each(|item| walk(item, lists, words));
        }
        Value::Object(map) => {
            *words += usize::from(map.contains_key("status"));
            map.values().for_each(|item| walk(item, lists, words));
        }
        _ => {}
    }
}

/// Whether the newest turn, from its message on, brought something forth, among steps given newest first
/// (`PROGRESS_ITEM_TYPES`: an answer, a command, a changed file, an MCP call). `None` where that is not known, and for
/// steps without a message.
///
/// A done answer with words and a done `run_command`, `write_file` or `edit_file` call are progress. No MCP call was
/// observed, so any other tool call or step type never says yes, and a turn of such steps alone is not known. It takes
/// nothing from known progress beside it: one of the known kinds is enough.
pub fn has_progress<P: AsRef<[u8]>>(steps: impl IntoIterator<Item = Recorded<P>>) -> Option<bool> {
    let mut above = None;
    let (mut progressed, mut unsure) = (false, false);
    for step in steps {
        if !follows(&mut above, step.index) {
            return None;
        }
        let read = || decode(step.payload.as_ref()?.as_ref(), 0);
        match step.step_type {
            // USER_INPUT
            14 => return (progressed || !unsure).then_some(progressed),
            // PLANNER_RESPONSE
            15 => match read()
                .filter(|_| step.status == Some(DONE))
                .as_ref()
                .and_then(has_words)
            {
                Some(words) => progressed |= words,
                None => unsure = true,
            },
            // GENERIC. A completed command or file change is progress; a plan or subagent start is not.
            132 => match read().as_ref().and_then(call) {
                Some(Call::Tool { name, .. }) if PROGRESS_TOOLS.contains(&name) => {
                    if step.status == Some(DONE) {
                        progressed = true;
                    } else {
                        unsure = true;
                    }
                }
                Some(Call::Tool {
                    name: PLAN_TOOL | SUBAGENT_TOOL,
                    ..
                }) => {}
                _ => unsure = true,
            },
            // ERROR_MESSAGE, CHECKPOINT and SYSTEM_MESSAGE are not the model's work.
            17 | 23 | 101 => {}
            _ => unsure = true,
        }
    }
    None
}
/// Whether an answer says anything. One that only calls a tool does not.
fn has_words(step: &Message<'_>) -> Option<bool> {
    let Some(answer) = step.bytes(20).ok()? else {
        return Some(false);
    };
    let said = step.child(answer).ok()?.bytes(1).ok()?;
    Some(said.is_some_and(|words| !words.is_empty()))
}
