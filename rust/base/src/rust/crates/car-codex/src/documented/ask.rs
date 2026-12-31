//! A single scope and one budget across all the lists, including the separate items of every turn.
use super::{Connection, Kind, Scope, reduce, tables};
use crate::{Error, Result, appserver::READ_METHODS, system::object};
use car_machine::{
    domain::ids,
    json::{Map, Value},
    pyval,
};
use std::collections::HashSet;

// Charge the direction checks too. A multi-item turn can need two calls or more.
// Charge empty pages too. A cursor is opaque and short-lived, local to its list.
const PAGES: usize = 512;
const LIMIT: usize = 16;
// Exercise the production page walk with a scripted peer in the harness.
#[cfg(feature = "soak-probe")]
impl super::LiveProbe {
    pub fn scripted_tables(
        self,
        kind: &'static Kind,
        scope: &Scope,
        call: impl FnMut(&str, Value) -> Result<Value>,
    ) -> Result<Connection> {
        if !super::on() {
            return Err(Error::unavailable());
        }
        read(kind, scope, call)
    }
}

type Call<'a> = dyn FnMut(&str, Value) -> Result<Value> + 'a;

pub(super) fn thread(scope: &Scope) -> Result<&str> {
    // A Scope cannot distinguish a split chain from unrelated ids. Ask
    // independent candidates separately until the caller can prove that distinction.
    let [id] = scope.threads.as_slice() else {
        return Err(Error::unavailable());
    };
    if !ids::is_uuid(&Value::from(id.as_str())) {
        return Err(Error::unavailable());
    }
    Ok(id)
}

pub(super) fn read(
    kind: &'static Kind,
    scope: &Scope,
    mut call: impl FnMut(&str, Value) -> Result<Value>,
) -> Result<Connection> {
    let id = thread(scope)?;
    let mut db = tables::new(kind)?;
    let tx = db.transaction()?;
    let mut pages = Pages {
        call: &mut call,
        remaining: PAGES,
        thread: id,
    };
    match kind.name {
        "queue" => {
            let mut seen = HashSet::new();
            pages.list(READ_METHODS[2], None, LIMIT, false, |row| {
                let key = reduce::uuid(row, "id")?;
                if !seen.insert(key.to_owned()) {
                    return Err(Error::unavailable());
                }
                tables::queued(&tx, id, key, row)?;
                Ok(false)
            })?;
        }
        "history" => {
            let after = scope.after.as_ref();
            if after.is_some() && scope.newest.is_some() {
                return Err(Error::unavailable());
            }
            let mut turns = Vec::new();
            let mut seen = HashSet::new();
            let count = scope.newest.map(|n| n as usize);
            let mut keep = None;
            let mut truncated = false;
            if count != Some(0) {
                truncated = pages.list(
                    READ_METHODS[0],
                    None,
                    count.unwrap_or(LIMIT).min(LIMIT),
                    false,
                    |row| {
                        let turn = reduce::turn(row)?;
                        // Starts have only second resolution. Equal starts cannot
                        // establish which failure came last.
                        if turns
                            .last()
                            .is_some_and(|t: &reduce::Turn| t.start <= turn.start)
                            || !seen.insert(turn.id.clone())
                        {
                            return Err(Error::unavailable());
                        }
                        let anchor = after.is_some_and(|a| a.turn_id == turn.id);
                        turns.push(turn);
                        if anchor || count == Some(turns.len()) {
                            keep = Some(turns.len());
                        }
                        Ok(keep.is_some())
                    },
                )?;
            }
            if after.is_some() && keep.is_none() {
                return Err(Error::unavailable());
            }
            let mut items = HashSet::new();
            let mut checked_items = false;
            // Every returned row participates in the ordering proof. Only
            // turns in the requested suffix need items or an ordinal.
            let selected = &turns[..keep.unwrap_or(turns.len())];
            for (index, turn) in selected.iter().rev().enumerate() {
                let number = tables::ordinal(after, index as i64 + 1, 1)?;
                let mut first = None;
                let mut last = None;
                let initial = items.len();
                pages.list(READ_METHODS[1], Some(&turn.id), 8, false, |row| {
                    let item = item_row(row, id, &turn.id)?;
                    let key = reduce::item_id(item)?;
                    last = Some((key.to_owned(), reduce::text(item, "type")?.to_owned()));
                    if !items.insert(key.to_owned()) {
                        return Err(Error::unavailable());
                    }
                    if tables::item(&tx, id, &turn.id, key, item)? && first.is_none() {
                        first = Some(key.to_owned());
                    }
                    Ok(false)
                })?;
                // Keep the original contract check. In addition, every possible
                // initiating user item, attributed progress relative to a user,
                // and failed or anchored turn needs its own proof. With no
                // user item progress cannot move across a foreign message.
                let matters = first.is_some()
                    || turn.status != "completed"
                    || after.is_some_and(|a| a.turn_id == turn.id);
                if (!checked_items || matters) && items.len() - initial > 1 {
                    let mut same = false;
                    let more = pages.list(READ_METHODS[1], Some(&turn.id), 1, true, |row| {
                        let item = item_row(row, id, &turn.id)?;
                        let key = reduce::item_id(item)?;
                        let kind = reduce::text(item, "type")?;
                        same = last.as_ref().is_some_and(|(k, t)| k == key && t == kind);
                        Ok(true)
                    })?;
                    if !same || !more {
                        return Err(Error::unavailable());
                    }
                    checked_items = true;
                }
                tables::turn(&tx, id, turn, number, first)?;
            }
            if count != Some(0) {
                let mut oldest = None;
                let more = pages.list(READ_METHODS[0], None, 1, true, |row| {
                    oldest = Some(reduce::turn(row)?);
                    Ok(true)
                })?;
                let consistent = match (turns.last(), oldest) {
                    (None, None) => !more,
                    (Some(tail), Some(old)) if truncated => {
                        more && old.start < tail.start && !seen.contains(&old.id)
                    }
                    (Some(tail), Some(old)) => more == (turns.len() > 1) && old == *tail,
                    _ => false,
                };
                if !consistent {
                    return Err(Error::unavailable());
                }
            }
            // An offset cursor can repeat a row (checked above), a stable cursor
            // can skip a new head entirely. Fence the item reads too. With turns
            // appended at the head, either insertion changes this witness.
            if let Some(head) = turns.first() {
                let mut same = false;
                let more = pages.list(READ_METHODS[0], None, 1, false, |row| {
                    same = reduce::turn(row)? == *head;
                    Ok(true)
                })?;
                if !same || more != (truncated || turns.len() > 1) {
                    return Err(Error::unavailable());
                }
            }
        }
        _ => return Err(Error::unavailable()),
    }
    tx.commit()?;
    db.execute_batch("PRAGMA query_only=ON")?;
    Ok(db)
}

fn item_row<'a>(row: &'a Map, id: &str, turn: &str) -> Result<&'a Map> {
    match row.get("item") {
        Some(inner) if !row.contains_key("type") && row.contains_key("turnId") => {
            checked(inner, id, Some(turn))
        }
        Some(_) => Err(Error::unavailable()),
        None => Ok(row),
    }
}

fn checked<'a>(value: &'a Value, thread: &str, turn: Option<&str>) -> Result<&'a Map> {
    let row = reduce::map(value)?;
    if let Some(nested) = row.get("thread")
        && reduce::text(reduce::map(nested)?, "id")? != thread
    {
        return Err(Error::unavailable());
    }
    if row.contains_key(crate::appserver::OVERSIZE)
        || row.get("threadId").is_some_and(|v| !pyval::is(v, thread))
        || row
            .get("turnId")
            .is_some_and(|v| turn.is_none_or(|id| !pyval::is(v, id)))
    {
        return Err(Error::unavailable());
    }
    Ok(row)
}

struct Pages<'a> {
    call: &'a mut Call<'a>,
    remaining: usize,
    thread: &'a str,
}

impl Pages<'_> {
    // A visitor can stop at the end of this page. Return whether
    // a cursor remains, so the caller can check the opposite endpoint.
    fn list(
        &mut self,
        method: &str,
        turn: Option<&str>,
        limit: usize,
        opposite: bool,
        mut visit: impl FnMut(&Map) -> Result<bool>,
    ) -> Result<bool> {
        let mut seen = HashSet::new();
        let mut cursor = None;
        while self.remaining > 0 {
            self.remaining -= 1;
            let mut params = vec![
                ("threadId", Value::from(self.thread)),
                ("limit", Value::from(limit as i64)),
            ];
            if let Some(next) = cursor.take() {
                params.push(("cursor", next));
            }
            if let Some(id) = turn {
                params.push(("turnId", Value::from(id)));
                params.push((
                    "sortDirection",
                    Value::lit(if opposite { "desc" } else { "asc" }),
                ));
            } else if method == READ_METHODS[0] {
                params.push((
                    "sortDirection",
                    Value::lit(if opposite { "asc" } else { "desc" }),
                ));
                params.push(("itemsView", Value::lit("notLoaded")));
            }
            let result = (self.call)(method, object(params))?;
            let page = checked(&result, self.thread, turn)?;
            let Value::Array(rows) = reduce::get(page, "data")? else {
                return Err(Error::unavailable());
            };
            if rows.len() > limit {
                return Err(Error::unavailable());
            }
            let next = reduce::get(page, "nextCursor")?;
            if let Some(more) = page.get("hasMore")
                && more != &Value::Bool(!matches!(next, Value::Null))
            {
                return Err(Error::unavailable());
            }
            match next {
                Value::Null => {}
                Value::Str(text)
                    if (1..=2048).contains(&text.len())
                        && text.as_str().is_some()
                        && seen.insert(text.clone()) =>
                {
                    cursor = Some(Value::Str(text.clone()));
                }
                _ => return Err(Error::unavailable()),
            }
            if opposite && rows.is_empty() && cursor.is_some() {
                return Err(Error::unavailable());
            }
            let mut stop = false;
            for row in rows {
                stop |= visit(checked(row, self.thread, turn)?)?;
            }
            if stop || cursor.is_none() {
                return Ok(cursor.is_some());
            }
        }
        // The walk is longer than one look may be. The caller waits longer for it.
        Err(Error::Adapter("page_budget"))
    }
}
