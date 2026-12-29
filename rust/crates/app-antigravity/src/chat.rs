//! Only the page that asked receives these words. None of the view types implements Debug.
use crate::{
    delivery::can_trust_compact_row,
    errors::{Pool, pool_for_model},
    json_input,
    listing::Row,
    turns::{End, summary_is_running},
};
use serde_json::Value;

pub const TAIL: u64 = 2 * 1024 * 1024;
pub const MOST: u64 = 8 * 1024 * 1024;
const ITEM: usize = 16 * 1024;
const VIEW: usize = 256 * 1024;

pub struct Message {
    pub from: &'static str,
    pub words: String,
}
pub struct Turn {
    pub messages: Vec<Message>,
    pub tools: usize,
    pub status: End,
}
impl Turn {
    fn empty() -> Self {
        Self {
            messages: Vec::new(),
            tools: 0,
            status: End::Completed,
        }
    }
}
pub struct View {
    pub turns: Vec<Turn>,
    pub pool: Option<Pool>,
    pub begun: bool,
}

pub fn visible(row: &Row) -> bool {
    !row.is_subagent()
        && !row.has_unknown_state()
        && row.killed == Some(false)
        && row.summary.kept_out_of_sight == Some(false)
        && !row.summary.summary_unreadable
}

fn user_words(mut text: &str) -> String {
    if let Some((_, rest)) = text.split_once("<USER_REQUEST>\n")
        && let Some((asked, _)) = rest.split_once("</USER_REQUEST>")
    {
        return asked.to_owned();
    }
    let mut out = String::new();
    let mut metadata = true;
    let mut settings = true;
    // Search only up to the next '<'. Looking for both opening tags through
    // the rest of the message on every match is quadratic on repeated notes.
    while let Some((plain, tag)) = text.split_once('<') {
        out.push_str(plain);
        let note = if metadata && tag.starts_with("ADDITIONAL_METADATA>") {
            Some(("</ADDITIONAL_METADATA>", &mut metadata))
        } else if settings && tag.starts_with("USER_SETTINGS_CHANGE>") {
            Some(("</USER_SETTINGS_CHANGE>", &mut settings))
        } else {
            None
        };
        if let Some((closing, enabled)) = note {
            if let Some((_, tail)) = tag.split_once(closing) {
                text = tail;
                continue;
            }
            *enabled = false;
        }
        out.push('<');
        text = tag;
    }
    out.push_str(text);
    out
}

fn space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn said(row: &Value) -> Option<Message> {
    if !can_trust_compact_row(row) {
        return None;
    }
    let text = row["content"].as_str()?;
    let asked;
    let (from, mut words) = match row["type"].as_str()? {
        "PLANNER_RESPONSE" => ("antigravity", text),
        "USER_INPUT" if row["source"] == "USER_EXPLICIT" => {
            asked = user_words(text);
            ("you", asked.as_str())
        }
        _ => return None,
    };
    if let Some((before, code)) = words
        .trim_end_matches(space)
        .strip_suffix(']')
        .and_then(|s| s.rsplit_once("[antigravity-auto-resume:"))
        && !code.is_empty()
        && code
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        words = before.trim_end_matches(space);
    }
    words = words.trim_matches(['\r', '\n']);
    words = words.get(..words.floor_char_boundary(ITEM))?;
    (!words.trim_matches(space).is_empty()).then(|| Message {
        from,
        words: words.to_owned(),
    })
}

/// The extra byte before a partial tail distinguishes a whole first line from a fragment.
pub fn view(row: &Row, raw: &[u8], partial: bool) -> Option<View> {
    if !visible(row) || raw.len() as u64 > MOST + 1 {
        return None;
    }
    let body = if partial {
        raw.splitn(2, |b| *b == b'\n').nth(1).unwrap_or_default()
    } else {
        raw
    };
    let mut turns = Vec::new();
    let mut turn = Turn::empty();
    let mut budget = VIEW;
    let mut model = None;
    // Walk backwards so even a single long turn cannot retain more than the view budget.
    for line in body.rsplit(|b| matches!(b, b'\r' | b'\n')) {
        let Some(v) = json_input::parse(line).filter(Value::is_object) else {
            continue;
        };
        if model.is_none()
            && let Some(name) = v["model"].as_str().map(str::trim).filter(|s| !s.is_empty())
        {
            model = Some(pool_for_model(Some(name)));
        }
        if turns.len() >= 20 {
            continue;
        }
        if budget > 0
            && let Some(message) = said(&v)
        {
            if let Some(left) = budget.checked_sub(message.words.len()) {
                budget = left;
                turn.messages.push(message);
            } else {
                budget = 0;
            }
        }
        if v["type"] == "PLANNER_RESPONSE"
            && let Some(calls) = v["tool_calls"].as_array()
        {
            turn.tools = turn.tools.checked_add(calls.len())?;
        }
        if v["type"] == "USER_INPUT" {
            turns.push(turn);
            turn = Turn::empty();
        }
    }
    let begun = !turns.is_empty();
    if !begun && (!turn.messages.is_empty() || turn.tools > 0) {
        turns.push(turn);
    }
    if let Some(last) = turns.first_mut() {
        last.status = if summary_is_running(row) {
            End::Running
        } else {
            match row.summary.termination_reason {
                Some(1) => End::Failed,
                Some(2) => End::Interrupted,
                _ => End::Completed,
            }
        };
    }
    turns.reverse();
    for t in &mut turns {
        t.messages.reverse();
    }
    Some(View {
        turns,
        pool: model.filter(|p| *p != Pool::Unknown),
        begun,
    })
}
