//! v0.6.27 beta.2 (NO-UPKEEP-PLAN NU5): the labels of Codex's that this version does not know, counted.
//!
//! A conversation Codex marks in a way no list here names is passed over (`source.rs` `passed_over`: reason `other_kind`,
//! kind `thread_source <word>` or `originator <word>`), and that is all anyone sees of it - a skip word in a log. This
//! module tells such a word from one a list knows, and counts the unknown ones once for the self-check: kinds and counts
//! only, never a conversation id, a title, a text or a path (the ids it reads are counted in memory and dropped).
//!
//! Pure: nothing here reads or writes. The words come from `domain/skips.py`'s `kind` (a plain word of at most 32
//! characters, `subagent`, `none` or `other`), so nothing printed here is ever more than that.

use std::collections::BTreeSet;

use car_machine::json::{Map, Str, Value};
use car_machine::pyval;
use car_machine::vocab_gen::domain_skips::OTHER_KIND;

use crate::eligibility::{ORIGINATORS_CLI, ORIGINATORS_IDE};
use crate::values::{
    ADOPTED_ORIGINATORS, DESKTOP_ORIGINATORS, EXEC_FORK_ORIGINATORS, INTERNAL_THREAD_SOURCES,
    NOT_DESKTOP_ORIGINATORS,
};

/// The two kinds of label counted.
pub const THREAD_SOURCE: &str = "thread_source";
pub const ORIGINATOR: &str = "originator";

/// The words `skips::kind` makes of no label at all: a null (`none`) and anything holding `subagent`.
const NOT_LABELS: [&str; 2] = ["none", "subagent"];

/// The `thread_source` words a person's own conversations carry, beside [`INTERNAL_THREAD_SOURCES`] (`values.rs`
/// `OWN_THREAD_SOURCES`, `None` being the word `none`).
const OWN_THREAD_SOURCES: [&str; 2] = ["user", "chatgpt_handoff"];

/// A word a list of this version knows.
fn known_thread_source(word: &str) -> bool {
    NOT_LABELS.contains(&word)
        || word == "exec"
        || OWN_THREAD_SOURCES.contains(&word)
        || INTERNAL_THREAD_SOURCES.contains(&word)
}

pub(crate) fn known_originator(word: &str) -> bool {
    NOT_LABELS.contains(&word)
        || DESKTOP_ORIGINATORS.contains(&word)
        || ADOPTED_ORIGINATORS.contains(&word)
        || EXEC_FORK_ORIGINATORS.contains(&word)
        || NOT_DESKTOP_ORIGINATORS.contains(&word)
        || ORIGINATORS_CLI.contains(&word)
        || ORIGINATORS_IDE.contains(&word)
}

/// A printable word as `domain/skips.py`'s `kind` makes one: one to 32 letters, digits, `_`, `.` and `-`.
fn plain(word: &str) -> bool {
    (1..=32).contains(&word.chars().count())
        && word
            .chars()
            .all(|each| each.is_ascii_alphanumeric() || matches!(each, '_' | '.' | '-'))
}

/// One unknown label: which kind, and its word (`other` for a value that was not a plain word).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Label {
    pub kind: &'static str,
    pub word: String,
}

/// `unknown_label(skip_kind)`: the label a passed-over conversation's skip kind (`thread_source <word>` or `originator
/// <word>`) names where no list knows the word, or None - for a known word, any other skip kind (`source`, `archived`,
/// `history_mode`, `file ...`, a category) and anything that is not a word `skips::kind` makes.
pub fn unknown_label(skip_kind: &str) -> Option<Label> {
    let (kind, word) = skip_kind.split_once(' ')?;
    if !plain(word) {
        return None;
    }
    let (kind, known): (&'static str, fn(&str) -> bool) = match kind {
        THREAD_SOURCE => (THREAD_SOURCE, known_thread_source),
        ORIGINATOR => (ORIGINATOR, known_originator),
        _ => return None,
    };
    (!known(word)).then(|| Label {
        kind,
        word: word.to_owned(),
    })
}

/// The newest unknown label in the last day's passed-over rows, and how many conversations carry it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counted {
    pub label: Label,
    pub count: i64,
}

/// What a count may say at most (the note's readers refuse a count of a million or more).
const COUNT_MAX: i64 = 999_999;

/// `newest(rows)`: of `passed_over`'s rows (`{thread_id, turn_id, reason, kind, completed_at}`) those the reason says
/// were passed over for their kind and whose kind names a label no list knows; the label of the newest of them (the
/// later `completed_at`, then the greater label), and how many conversations carry it (a conversation once however many
/// of its turns failed). None where no row names an unknown label. A row of another shape is no row.
pub fn newest(rows: &[Value]) -> Option<Counted> {
    let mut seen: Vec<(f64, Label, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let Value::Object(row) = row else {
            continue;
        };
        if !row
            .get("reason")
            .is_some_and(|reason| pyval::is(reason, OTHER_KIND))
        {
            continue;
        }
        let Some(Value::Str(skip)) = row.get("kind") else {
            continue;
        };
        let Some(label) = skip.as_str().and_then(unknown_label) else {
            continue;
        };
        let at = match row.get("completed_at") {
            Some(Value::Int(int)) => int.as_i64().map_or(0.0, |whole| whole as f64),
            Some(Value::Float(float)) => *float,
            _ => 0.0,
        };
        let who = match row.get("thread_id") {
            Some(Value::Str(id)) => id.as_str().map(str::to_owned),
            _ => None,
        }
        // A row with no conversation id is its own conversation.
        .unwrap_or_else(|| format!("row {index}"));
        seen.push((at, label, who));
    }
    let top = seen
        .iter()
        .max_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.1.cmp(&b.1))
        })?
        .1
        .clone();
    let conversations: BTreeSet<&str> = seen
        .iter()
        .filter(|(_, label, _)| *label == top)
        .map(|(_, _, who)| who.as_str())
        .collect();
    Some(Counted {
        label: top,
        count: i64::try_from(conversations.len())
            .unwrap_or(COUNT_MAX)
            .min(COUNT_MAX),
    })
}

/// The note's cell for a count: `{kind, word, count}`.
pub fn cell(counted: &Counted) -> Value {
    let mut map = Map::new();
    map.insert(Str::from("kind"), Value::from(counted.label.kind));
    map.insert(Str::from("word"), Value::from(counted.label.word.as_str()));
    map.insert(Str::from("count"), Value::from(counted.count));
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_machine::json::from_str;

    fn row(thread: &str, kind: &str, at: f64) -> Value {
        from_str(&format!(
            "{{\"thread_id\": \"{thread}\", \"turn_id\": \"t-{thread}-{at}\", \"reason\": \"other_kind\", \"kind\": \"{kind}\", \"completed_at\": {at}}}"
        ))
        .unwrap()
    }

    #[test]
    fn every_word_a_list_names_is_known_and_a_new_one_is_not() {
        for word in ["user", "chatgpt_handoff", "none", "subagent"]
            .into_iter()
            .chain(INTERNAL_THREAD_SOURCES)
        {
            assert_eq!(
                unknown_label(&format!("thread_source {word}")),
                None,
                "{word}"
            );
        }
        for word in DESKTOP_ORIGINATORS
            .iter()
            .chain(&ADOPTED_ORIGINATORS)
            .chain(&EXEC_FORK_ORIGINATORS)
            .chain(&NOT_DESKTOP_ORIGINATORS)
            .chain(&ORIGINATORS_CLI)
            .chain(&ORIGINATORS_IDE)
            .chain(&["none", "subagent"])
        {
            assert_eq!(unknown_label(&format!("originator {word}")), None, "{word}");
        }
        assert_eq!(
            unknown_label("thread_source brand_new"),
            Some(Label {
                kind: THREAD_SOURCE,
                word: "brand_new".into()
            })
        );
        assert_eq!(
            unknown_label("originator Codex Next"),
            None,
            "a word with a space is never a word skips::kind made"
        );
        assert_eq!(
            unknown_label("originator codex_next"),
            Some(Label {
                kind: ORIGINATOR,
                word: "codex_next".into()
            })
        );
        // The known lists are not each other's: a thread_source word is no originator and the other way round.
        assert!(unknown_label("originator user").is_some());
        assert!(unknown_label("thread_source codex_exec").is_some());
        // The word `other` is what `skips::kind` makes of a value that is no plain word: counted, as the word other.
        assert_eq!(
            unknown_label("thread_source other").map(|found| found.word),
            Some("other".into())
        );
    }

    #[test]
    fn only_a_thread_source_or_an_originator_names_a_label() {
        for skip in [
            "source cli",
            "archived",
            "history_mode full",
            "file",
            "file brand_new",
            "thread_source",
            "thread_source ",
            "",
            "thread_source  brand_new",
            "thread_source brand new",
            "thread_sourcebrand_new",
            "Thread_source brand_new",
            "thread_source aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "thread_source brand\u{e9}",
        ] {
            assert_eq!(unknown_label(skip), None, "{skip:?}");
        }
        // 32 characters is the most skips::kind prints.
        let longest = "a".repeat(32);
        assert!(unknown_label(&format!("thread_source {longest}")).is_some());
    }

    #[test]
    fn the_newest_unknown_label_counts_each_conversation_once() {
        assert_eq!(newest(&[]), None);
        let rows = vec![
            row("a", "thread_source old_one", 100.0),
            row("b", "thread_source new_one", 200.0),
            row("c", "thread_source new_one", 150.0),
            row("c", "thread_source new_one", 160.0),
            row("d", "thread_source user", 900.0),
            row("e", "thread_source subagent", 900.0),
        ];
        let counted = newest(&rows).expect("a label");
        assert_eq!(counted.label.word, "new_one");
        assert_eq!(
            counted.count, 2,
            "b and c; c's two turns are one conversation"
        );
        // A tie in time goes to the greater label.
        let tie = vec![
            row("a", "thread_source aaa", 100.0),
            row("b", "thread_source zzz", 100.0),
        ];
        assert_eq!(
            newest(&tie).map(|found| found.label.word),
            Some("zzz".into())
        );
        // A known word beside the unknown one is not counted, however new.
        let only_known = vec![
            row("a", "thread_source user", 100.0),
            row("b", "originator codex_exec", 100.0),
        ];
        assert_eq!(newest(&only_known), None);
    }

    #[test]
    fn a_row_is_counted_only_as_the_reason_and_shape_say() {
        let mut other_reason = row("a", "thread_source brand_new", 100.0);
        if let Value::Object(map) = &mut other_reason {
            map.insert(Str::from("reason"), Value::from("not_recovered_kind"));
        }
        assert_eq!(newest(&[other_reason]), None);
        for damaged in [
            "null",
            "3",
            "\"thread_source brand_new\"",
            "{}",
            "{\"reason\": \"other_kind\"}",
            "{\"reason\": \"other_kind\", \"kind\": 3}",
            "{\"reason\": 3, \"kind\": \"thread_source brand_new\"}",
        ] {
            assert_eq!(newest(&[from_str(damaged).unwrap()]), None, "{damaged}");
        }
        // No id and no time: still counted, as its own conversation at time 0.
        let bare =
            from_str("{\"reason\": \"other_kind\", \"kind\": \"originator codex_next\"}").unwrap();
        let counted = newest(&[bare.clone(), bare]).expect("a label");
        assert_eq!(counted.count, 2);
    }

    #[test]
    fn the_note_cell_carries_a_kind_a_word_and_a_count_and_nothing_else() {
        let counted = Counted {
            label: Label {
                kind: ORIGINATOR,
                word: "codex_next".into(),
            },
            count: 3,
        };
        let Value::Object(map) = &cell(&counted) else {
            panic!()
        };
        let names: Vec<&str> = map.keys().filter_map(|key| key.as_str()).collect();
        assert_eq!(names, ["kind", "word", "count"]);
        assert_eq!(map.get("count"), Some(&Value::from(3i64)));
    }
}
