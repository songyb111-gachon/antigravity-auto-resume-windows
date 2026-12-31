//! The same turn, whether the caller looks for a specific proof or asks
//! about its work alone. Without a proof the foreign count is not evidence.
use super::*;

pub(crate) fn observed(
    connection: &Connection,
    chain: &[String],
    thread_id: &str,
    turn_id: &str,
    marker: Option<&str>,
    documented: bool,
) -> Result<Map> {
    let mut parameters = texts(chain);
    parameters.push(Param::Text(turn_id));
    let turn = sql::first(
        connection,
        &format!(
            "SELECT thread_id, status, completed_at, rollout_ordinal FROM thread_turns WHERE {} AND turn_id=?",
            of(chain, "thread_id")
        ),
        &parameters,
    )?;
    let Some(turn) = turn else {
        return Ok(obj(vec![("found", Value::Bool(false))]));
    };
    let turns = turn
        .get("thread_id")
        .text()
        .ok_or(Error::Python("ValueError"))?
        .to_owned();
    let index = chain
        .iter()
        .position(|each| *each == turns)
        .ok_or(Error::Python("ValueError"))?;
    let turn = rollout::placed(&turn.dict(), &Value::from(thread_id), index);
    let rows = sql::query(
        connection,
        "SELECT item_type, count(*) FROM thread_items WHERE thread_id=? AND turn_id=? GROUP BY item_type",
        &[Param::Text(&turns), Param::Text(turn_id)],
    )?;
    // `{row[0]: row[1] ... if isinstance(row[0], str)}`: the last count of a kind wins.
    let mut counts: Vec<(String, i64)> = Vec::new();
    for row in &rows {
        if let Cell::Text(kind) = row.at(0) {
            let count = match row.at(1) {
                Cell::Int(each) => *each,
                _ => 0,
            };
            match counts.iter_mut().find(|(each, _)| each == kind) {
                Some(held) => held.1 = count,
                None => counts.push((kind.clone(), count)),
            }
        }
    }
    // Only observation orders items. Older histories still support detection and labels.
    // The private table of the second way receives one INSERT per item in ascending page
    // order, without deletes. Its rowid orders items even across pages.
    let position = if documented {
        "rowid"
    } else if sql::columns(connection, "thread_items")?
        .iter()
        .any(|name| name == "rollout_ordinal")
    {
        "rollout_ordinal"
    } else {
        return Err(Error::Sqlite);
    };
    let progress_marks = vec!["?"; PROGRESS_ITEM_TYPES.len()].join(",");
    let mut parameters = vec![
        Param::Text(&turns),
        Param::Text(turn_id),
        Param::Text(car_machine::vocab_gen::domain_ids::MARKER_PREFIX),
        Param::Text(&turns),
        Param::Text(turn_id),
    ];
    parameters.extend(PROGRESS_ITEM_TYPES.iter().map(|each| Param::Text(each)));
    parameters.extend([
        Param::Text(&turns),
        Param::Text(turn_id),
        marker.map_or(Param::Null, Param::Text),
        Param::Text(&turns),
        Param::Text(turn_id),
        marker.map_or(Param::Null, Param::Text),
    ]);
    let counted = sql::first(
        connection,
        &format!(
            "SELECT count(*), EXISTS(SELECT 1 FROM thread_items WHERE thread_id=? AND turn_id=? AND item_type='userMessage' \
             AND instr(item_json,?)>0), EXISTS(SELECT 1 FROM thread_items p WHERE thread_id=? AND turn_id=? AND item_type \
             IN ({progress_marks}) AND NOT EXISTS(SELECT 1 FROM thread_items WHERE thread_id=? AND turn_id=? AND item_type='userMessage' \
             AND instr(item_json,?)=0 AND coalesce({position}<=p.{position},1))) FROM thread_items WHERE \
             thread_id=? AND turn_id=? AND item_type='userMessage' AND instr(item_json,?)=0"
        ),
        &parameters,
    )?;
    let counted = counted.ok_or(Error::Python("TypeError"))?;
    let (foreign, branded, worked) = (
        counted.at(0).clone(),
        counted.at(1).clone(),
        counted.at(2).clone(),
    );
    let ordinal = turn.get("rollout_ordinal").cloned().unwrap_or(Value::Null);
    let (after, values) = if documented && let Value::Float(n) = &ordinal {
        (
            "thread_id=? AND rollout_ordinal>?".into(),
            vec![Param::Text(&turns), Param::Real(*n)],
        )
    } else if pyval::is_int(&ordinal) {
        LocalSource::after(chain, &ordinal, "")?
    } else {
        ("0".to_owned(), Vec::new())
    };
    let mut twice = values.clone();
    twice.extend(values.iter().copied());
    let later = sql::first(
        connection,
        &format!(
            "SELECT EXISTS(SELECT 1 FROM thread_turns WHERE {after} AND status IN ('completed','failed','interrupted')), \
             EXISTS(SELECT 1 FROM thread_turns WHERE {after})"
        ),
        &twice,
    )?
    .ok_or(Error::Python("TypeError"))?;
    let (later_terminal, later_started) = (later.at(0).truthy(), later.at(1).truthy());
    let has = |kind: &str| {
        counts
            .iter()
            .any(|(each, count)| each == kind && *count > 0)
    };
    let others: BTreeSet<&str> = counts.iter().map(|(each, _)| each.as_str()).collect();
    let foreign_count = match &foreign {
        Cell::Int(each) => *each,
        _ => 0,
    };
    let completed = turn.get("completed_at").cloned().unwrap_or(Value::Null);
    Ok(obj(vec![
        ("found", Value::Bool(true)),
        ("ordinal", ordinal.clone()),
        (
            "status",
            row_status(turn.get("status").unwrap_or(&car_machine::json::NULL))?
                .map_or(Value::Null, Value::from),
        ),
        (
            "completed_at",
            if epoch(&completed)? {
                completed
            } else {
                Value::Null
            },
        ),
        (
            "progress",
            Value::Bool(PROGRESS_ITEM_TYPES.iter().any(|kind| has(kind))),
        ),
        ("foreign_user_messages", Value::from(foreign_count)),
        (
            "branded_user_messages",
            Value::from(i64::from(branded.truthy())),
        ),
        (
            "progress_before_foreign",
            Value::Bool(foreign_count != 0 && worked.truthy()),
        ),
        ("later_terminal", Value::Bool(later_terminal)),
        ("later_started", Value::Bool(later_started)),
        (
            "compaction_only",
            Value::Bool(
                counts.iter().any(|(each, _)| each == "contextCompaction")
                    && others
                        .iter()
                        .all(|each| matches!(*each, "contextCompaction" | "reasoning")),
            ),
        ),
    ]))
}
