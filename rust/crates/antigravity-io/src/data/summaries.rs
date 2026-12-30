//! `conversation_summaries.db`: one row for each conversation, as Antigravity last committed it.
use super::Home;
use super::db::{Db, blob, bounded, columns, fault, value};
use crate::files::Fault;
use app_antigravity::listing::{self, is_fully_idle};
use app_antigravity::parent::{self, Parent};
use app_antigravity::steps::{SummaryFacts, summary_facts};
use app_contract::ids::{ConversationId, ProductId};
use rusqlite::{Connection, params_from_iter};
use serde_json::{Map, Value};

/// The most conversations one look brings. More are said to be there.
pub const MAX_CONVERSATIONS: usize = 20_000;
const NEEDED: [&str; 8] = [
    "conversation_id",
    "parent_conversation_id",
    "nesting_depth",
    "status",
    "step_count",
    "last_user_input_step_index",
    "not_fully_idle",
    "killed",
];
/// Shown or passed on where the app has them (`_OPTIONAL_SUMMARY_COLUMNS`).
const OPTIONAL: [&str; 7] = [
    "title",
    "workspace_uris",
    "project_id",
    "last_modified_time",
    "last_user_input_time",
    "app_data_dir",
    "source",
];

/// One row, and the part's reading of it.
#[derive(Debug)]
pub struct Summary {
    pub id: ConversationId,
    columns: Value,
    /// `None` where the part calls the row damaged.
    pub row: Option<Box<listing::Row>>,
}
impl Summary {
    /// Whether the conversation is fully idle now, by this row alone (`history.conversation_is_idle`).
    pub fn is_idle(&self) -> bool {
        self.row
            .as_ref()
            .is_some_and(|row| is_fully_idle(&[(&self.columns, &row.summary)]))
    }
    /// Whether two looks found the very same row.
    pub fn same(&self, other: &Self) -> bool {
        let facts = |one: &Self| one.row.as_ref().map(|row| format!("{:?}", row.summary));
        self.columns == other.columns && facts(self) == facts(other)
    }
}

pub struct Summaries {
    db: Db,
}
impl Summaries {
    pub fn open(home: &Home) -> Result<Self, Fault> {
        Ok(Self {
            db: home.database(&home.summaries())?,
        })
    }
    /// Every conversation, subagents included, from one moment. The flag says whether these are all. A row whose ID is none
    /// is no conversation anybody could be sent to, and is left out as in the reference.
    pub fn all(&self) -> Result<(Vec<Summary>, bool), Fault> {
        let mut all = self
            .db
            .at_once(|connection| read(connection, None, MAX_CONVERSATIONS + 1))?;
        let whole = all.len() <= MAX_CONVERSATIONS;
        all.truncate(MAX_CONVERSATIONS);
        Ok((all.into_iter().flatten().collect(), whole))
    }
    /// The parent of a conversation that stopped, and whether it can be told now, from one moment of the list.
    pub fn parent_of(&self, id: &ConversationId, now: f64) -> Result<Parent, Fault> {
        let (all, whole) = self.all()?;
        // A damaged row may be of another child, and nobody can say whose it is.
        let whole = whole && all.iter().all(|one| one.row.is_some());
        let rows: Vec<&listing::Row> = all.iter().filter_map(|one| one.row.as_deref()).collect();
        Ok(parent::of(id.as_str(), &rows, whole, now))
    }
    /// The one row of this conversation. `Malformed` where there are two: there is no telling which is its.
    pub fn one(&self, id: &ConversationId) -> Result<Option<Summary>, Fault> {
        let mut found = self
            .db
            .at_once(|connection| read(connection, Some(id.as_str()), 2))?;
        match found.len() {
            0 => Ok(None),
            1 => Ok(found.pop().flatten()),
            _ => Err(Fault::Malformed),
        }
    }
}

fn read(
    connection: &Connection,
    id: Option<&str>,
    limit: usize,
) -> Result<Vec<Option<Summary>>, Fault> {
    let there = columns(connection, "conversation_summaries")?;
    let has = |name: &&str| there.iter().any(|one| one == name);
    if !NEEDED.iter().all(has) {
        return Err(Fault::OtherShape);
    }
    let names: Vec<&str> = NEEDED.into_iter().chain(OPTIONAL).filter(has).collect();
    let mut chosen: Vec<String> = names.iter().map(|name| bounded(name)).collect();
    if has(&"raw_summary") {
        chosen.push(blob("raw_summary"));
        chosen.push("typeof(raw_summary)".to_owned());
    }
    let only = if id.is_some() {
        "WHERE conversation_id = ?1 COLLATE BINARY"
    } else {
        ""
    };
    let query = format!(
        "SELECT {} FROM conversation_summaries {only} LIMIT {limit}",
        chosen.join(", ")
    );
    let summarized = has(&"raw_summary");
    let rows = || {
        let mut query = connection.prepare(&query)?;
        let mut rows = query.query(params_from_iter(id))?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let mut columns = Map::new();
            for (at, name) in names.iter().enumerate() {
                columns.insert((*name).to_owned(), value(row, at)?);
            }
            let facts = || -> Result<SummaryFacts, rusqlite::Error> {
                Ok(if summarized {
                    // The type is of the column itself, so a blob that was too large to be read is unreadable, not absent.
                    let kind: String = row.get(names.len() + 1)?;
                    let raw: Option<Vec<u8>> = row.get(names.len())?;
                    summary_facts(&kind, raw.as_deref())
                } else {
                    summary_facts("null", None)
                })
            };
            out.push(made(Value::Object(columns), facts()?));
        }
        Ok(out)
    };
    rows().map_err(|error: rusqlite::Error| fault(&error))
}
fn made(columns: Value, facts: SummaryFacts) -> Option<Summary> {
    let id = ConversationId::read(ProductId::Antigravity, columns["conversation_id"].as_str()?)?;
    let row = match listing::Row::read(columns.clone(), facts, true) {
        listing::Read::Row(row) => Some(row),
        listing::Read::Damaged => None,
        listing::Read::LeftOut => return None,
    };
    Some(Summary { id, columns, row })
}
