//! A conversation's chain of turns: `taken`, `chain`, `turn_chain`, its owner, its rollout path and `latest`.

use super::*;

impl LocalSource {
    /// `taken(thread_id, kinds, widened)`: whether `thread_id` is taken up with `kinds` watched (P18) and `widened`
    /// (P19), else this tick's.
    pub fn taken(
        &self,
        thread_id: &str,
        kinds: &BTreeSet<String>,
        widened: Option<&BTreeSet<String>>,
    ) -> Result<bool> {
        Ok(self
            .eligibility(thread_id, false, Some(kinds), None, widened)?
            .0
            .is_some())
    }

    /// Whether `thread_id` is archived, deleted or not one this recovers: `latest` says None of it whatever its history
    /// holds. A file that cannot be read at the moment is no such answer (an error).
    pub fn gone(&self, thread_id: &str) -> Result<bool> {
        let (path, _) = self.eligibility(thread_id, true, None, None, None)?;
        Ok(path.is_none())
    }

    /// `_chain(thread_id, strict, turn_id)`: (its file, every id its turns are recorded under - its own first, each
    /// split id oldest first, the current last -, why not); the file None for a conversation this does not recover.
    /// Split ids (`rollout.rs`, issue #30) count only when every guard holds: its current file is named exactly
    /// A_B.jsonl, its session_meta says A, no split id has a `threads` row and no other conversation's file names the
    /// current one. Any doubt is A alone, today's read. The queue and the app's hold stay under A always.
    pub fn chain(
        &self,
        thread_id: &str,
        strict: bool,
        turn_id: Option<&str>,
    ) -> Result<(Option<String>, Vec<String>, Option<Why>)> {
        let (path, why) = self.eligibility(thread_id, strict, None, turn_id, None)?;
        self.chain_from(thread_id, path, why)
    }

    pub(super) fn chain_from(
        &self,
        thread_id: &str,
        path: Option<String>,
        why: Option<Why>,
    ) -> Result<(Option<String>, Vec<String>, Option<Why>)> {
        let current = path
            .as_deref()
            .and_then(|file| rollout::continued_id(thread_id, &name_of(file)));
        let Some(current) = current else {
            return Ok((path, vec![thread_id.to_owned()], why));
        };
        // What was seen before is kept (`chains.rs`); an earlier file's id joins only if it says it is A's.
        let held = self.chain_get(thread_id)?;
        let files = rollout::earlier(self.os(), &self.home, thread_id, &current);
        let found = files.iter().filter(|(other, file)| {
            !held.contains(other) && rollout::meta_id(file).as_deref() == Some(thread_id)
        });
        // What is remembered keeps its order. An id found late - its file was away when a later one was first seen - goes
        // before the first one whose file is named after its own, and the current one is the last (v0.6.29).
        let mut stamps = self
            .chains
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .parts(self.os(), &self.home, thread_id)?
            .stamps;
        // The current file may already be gone when the next part starts.
        for (id, file) in files
            .iter()
            .map(|(id, file)| (id, file))
            .chain(path.iter().map(|file| (&current, file)))
        {
            let name = name_of(file);
            if let Some(stamp) = name
                .strip_prefix("rollout-")
                .and_then(|text| text.split_once(thread_id))
                .and_then(|(prefix, _)| prefix.strip_suffix('-'))
                .filter(|stamp| crate::chains::valid_stamp(stamp))
            {
                stamps.insert(id.clone(), stamp.to_owned());
            }
        }
        let named = |id: &String| files.iter().position(|(other, _)| other == id);
        let mut chain: Vec<String> = Vec::new();
        for each in held.iter().filter(|each| **each != current) {
            if !chain.contains(each) {
                chain.push(each.clone());
            }
        }
        for (other, _) in found {
            if !chain.contains(other) {
                let at =
                    chain
                        .iter()
                        .position(|each| match (stamps.get(each), stamps.get(other)) {
                            (Some(a), Some(b)) => (a, each) > (b, other),
                            _ => named(each) > named(other),
                        });
                chain.insert(at.unwrap_or(chain.len()), other.clone());
            }
        }
        chain.push(current.clone());
        let rows = self.with_db("state", About::DatabaseOnly, |connection| {
            let matches = vec!["instr(rollout_path,?)>0"; chain.len()].join(" OR ");
            let statement = format!(
                "SELECT id,rollout_path FROM threads WHERE {} OR (id<>? AND ({matches}))",
                of(&chain, "id")
            );
            let mut parameters = texts(&chain);
            parameters.push(Param::Text(thread_id));
            parameters.extend(texts(&chain));
            Ok(sql::query(connection, &statement, &parameters)?)
        })?;
        let pairs: Vec<(Option<String>, Option<String>)> = rows
            .iter()
            .map(|row| {
                (
                    row.at(0).text().map(str::to_owned),
                    row.at(1).text().map(str::to_owned),
                )
            })
            .collect();
        let taken = rollout::taken(&chain, &pairs);
        if held
            .iter()
            .chain(std::iter::once(&current))
            .any(|each| taken.contains(each))
        {
            return Ok((path, vec![thread_id.to_owned()], why));
        }
        let wanted: Vec<String> = chain
            .iter()
            .filter(|other| !taken.contains(*other))
            .cloned()
            .collect();
        let mut all = vec![thread_id.to_owned()];
        let chain = if stamps.is_empty() {
            self.chain_arrange(thread_id, &wanted)?
        } else {
            self.chains
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .arrange_files(self.os(), &self.home, thread_id, &wanted, stamps)?
        };
        all.extend(chain.into_iter().filter(|each| *each != current));
        all.push(current);
        Ok((path, all, why))
    }

    /// `_ids(thread_id)`: every id a conversation's turns are recorded under (`chain`): every read of its turns asks
    /// this.
    pub(super) fn ids(&self, thread_id: &str) -> Result<Vec<String>> {
        let order = self.turn_chain(thread_id)?;
        let mut slots = self.slot_order(&order)?;
        // SQL uses these ids as an IN set. First occurrence gives the immutable
        // ordinal slot to every row reader. Where the orders differ, carry the
        // chronological list too, starting at the repeated owner: after() needs
        // it, and the last id is always the projection's current part.
        if slots != order {
            slots.extend(order);
        }
        Ok(slots)
    }

    pub(super) fn slot_order(&self, order: &[String]) -> Result<Vec<String>> {
        if order.len() <= 1 {
            return Ok(order.to_vec());
        }
        let mut slots = vec![order[0].clone()];
        let remembered = self
            .chains
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .parts(self.os(), &self.home, &order[0])?
            .slots;
        for id in remembered.iter().chain(order) {
            if order.contains(id) && !slots.contains(id) {
                slots.push(id.clone());
            }
        }
        Ok(slots)
    }

    pub(super) fn slot(&self, order: &[String], index: usize) -> Result<usize> {
        if index == 0 {
            return Ok(0);
        }
        self.slot_order(order)?
            .iter()
            .position(|id| *id == order[index])
            .ok_or(Error::Python("ValueError"))
    }

    /// `turn_chain(thread_id)`: `_ids`, for the advanced edition's turn reader, which reads a split conversation as
    /// core does.
    pub fn turn_chain(&self, thread_id: &str) -> Result<Vec<String>> {
        if is_uuid(thread_id) {
            Ok(self.chain(thread_id, false, None)?.1)
        } else {
            Ok(vec![thread_id.to_owned()])
        }
    }

    /// Chronological parts paired with their stable ordinal slots. A slot need
    /// not be the index of a part discovered after its successor.
    pub fn turn_places(&self, thread_id: &str) -> Result<Vec<(String, usize)>> {
        let order = self.turn_chain(thread_id)?;
        let slots = self.slot_order(&order)?;
        order
            .into_iter()
            .map(|id| {
                let slot = slots
                    .iter()
                    .position(|s| *s == id)
                    .ok_or(Error::Python("ValueError"))?;
                Ok((id, slot))
            })
            .collect()
    }

    /// Split the query ids into slot order and time order (usually identical).
    pub(super) fn orders(chain: &[String]) -> (&[String], &[String]) {
        match chain[1..].iter().position(|id| *id == chain[0]) {
            Some(i) => chain.split_at(i + 1),
            None => (chain, chain),
        }
    }

    /// `_after(chain, ordinal, prefix)`: (condition, parameters) for the turns after the one at `ordinal`
    /// (`rollout::SPAN`): later in its own id, and every turn of each later id.
    pub(super) fn after<'a>(
        chain: &'a [String],
        ordinal: &Value,
        prefix: &str,
    ) -> Result<(String, Vec<Param<'a>>)> {
        let ordinal = whole(ordinal).ok_or(Error::Python("OverflowError"))?;
        let (index, own) = (ordinal.div_euclid(SPAN), ordinal.rem_euclid(SPAN));
        let (slots, order) = Self::orders(chain);
        let last = slots.len() as i128 - 1;
        let pick = index.min(last);
        let own_id = &slots[at(slots.len(), pick).ok_or(Error::Python("IndexError"))?];
        let start = if slots == order {
            from_start(order.len(), pick + 1)
        } else {
            order
                .iter()
                .position(|id| id == own_id)
                .ok_or(Error::Python("ValueError"))?
                + 1
        };
        let later = &order[start..];
        let extra = if later.is_empty() {
            String::new()
        } else {
            format!(" OR {}", of(later, &format!("{prefix}thread_id")))
        };
        let condition = format!("({prefix}thread_id=? AND {prefix}rollout_ordinal>?{extra})");
        let mut parameters = vec![Param::Text(own_id), Param::Int(own as i64)];
        parameters.extend(texts(later));
        Ok((condition, parameters))
    }

    /// `_latest_row(connection, chain, columns)`: (its index in `chain`, its row) for a conversation's latest turn: the
    /// latest of the newest id with one.
    pub(super) fn latest_row(
        connection: &Connection,
        chain: &[String],
        columns: &str,
    ) -> Result<(usize, Option<Row>)> {
        for index in (0..chain.len()).rev() {
            let row = sql::first(
                connection,
                &format!(
                    "SELECT {columns} FROM thread_turns WHERE thread_id=? ORDER BY rollout_ordinal DESC LIMIT 1"
                ),
                &[Param::Text(&chain[index])],
            )?;
            if row.is_some() {
                return Ok((index, row));
            }
        }
        Ok((0, None))
    }

    /// `_owner(turns_id, turn_id)`: (conversation, None, index) for the conversation this recovers whose turns are
    /// recorded under `turns_id`, at that index of its `chain` - itself, or the one conversation whose file names it -
    /// or (its id or None, why not, 0). With `turn_id`, that turn must be the conversation's latest: a turn of an id
    /// split away from is not (A17), and an id no file names any more is nobody's.
    pub fn owner(
        &self,
        turns_id: Option<&str>,
        turn_id: Option<&str>,
    ) -> Result<(Option<String>, Option<Why>, usize)> {
        self.inspect_owner(turns_id, turn_id, None)
    }

    pub(super) fn inspect_owner(
        &self,
        turns_id: Option<&str>,
        turn_id: Option<&str>,
        change: Option<&mut HistoryChange>,
    ) -> Result<Owned> {
        let unknown = (None, Some(Why::new(skips_unknown(), None)), 0);
        let Some(turns_id) = turns_id.filter(|each| is_uuid(each)) else {
            return Ok(unknown);
        };
        let rows = self.with_db("state", About::Thread(turns_id), |connection| {
            Ok(sql::query(
                connection,
                "SELECT id FROM threads WHERE id=? OR instr(rollout_path,?)>0",
                &[Param::Text(turns_id), Param::Text(turns_id)],
            )?)
        })?;
        self.owner_from(turns_id, turn_id, &rows, change)
    }

    pub(super) fn owner_from(
        &self,
        turns_id: &str,
        turn_id: Option<&str>,
        rows: &[Row],
        change: Option<&mut HistoryChange>,
    ) -> Result<Owned> {
        let unknown = (None, Some(Why::new(skips_unknown(), None)), 0);
        // `{row[0] for row in ...}`: a set - equal values once.
        let mut found: Vec<Cell> = Vec::new();
        for row in rows {
            if !found.contains(row.at(0)) {
                found.push(row.at(0).clone());
            }
        }
        let named = if found.is_empty() {
            rollout::named_after(self.os(), &self.home, turns_id)
        } else {
            Vec::new()
        };
        let owner: Option<Cell> = if found.iter().any(|each| each.text() == Some(turns_id)) {
            Some(Cell::Text(turns_id.to_owned()))
        } else if found.len() == 1 {
            Some(found[0].clone())
        } else if named.len() == 1 {
            Some(Cell::Text(named[0].clone()))
        } else {
            None
        };
        let Some(owner) = owner
            .as_ref()
            .and_then(Cell::text)
            .filter(|each| is_uuid(each))
        else {
            return Ok(unknown);
        };
        let verdict = match self.thread_row(owner)? {
            Some(row) => self.inspect_row(owner, turn_id, &row, change)?,
            None => (None, Some(Why::new(skips_unknown(), None))),
        };
        self.place_owner(owner, turns_id, turn_id, verdict)
    }

    pub(super) fn place_owner(
        &self,
        owner: &str,
        turns_id: &str,
        turn_id: Option<&str>,
        (path, why): Verdict,
    ) -> Result<Owned> {
        let (path, chain, why) = self.chain_from(owner, path, why)?;
        if path.is_none() {
            return Ok((Some(owner.to_owned()), why, 0));
        }
        let Some(place) = chain.iter().position(|each| each == turns_id) else {
            return Ok((
                Some(owner.to_owned()),
                Some(Why::new(skips_continued(), None)),
                0,
            ));
        };
        let place = self.slot(&chain, place)?;
        if let Some(turn) = turn_id
            && chain.len() > 1
        {
            let row = self.with_db("history", About::Chain(&chain), |connection| {
                Ok(Self::latest_row(connection, &chain, "turn_id")?.1)
            })?;
            if row
                .as_ref()
                .is_none_or(|each| each.get("turn_id").text() != Some(turn))
            {
                return Ok((
                    Some(owner.to_owned()),
                    Some(Why::new(skips_newer(), None)),
                    place,
                ));
            }
        }
        Ok((Some(owner.to_owned()), None, place))
    }

    /// `owner_of(turns_id)`: the conversation whose turns are recorded under `turns_id` (`owner`), or None - for the
    /// advanced edition's list of conversations that finished a turn lately.
    pub fn owner_of(&self, turns_id: &str) -> Result<Option<String>> {
        let (owner, why, _) = self.owner(Some(turns_id), None)?;
        Ok(if why.is_none() { owner } else { None })
    }

    /// `_rollout_path(thread_id)`: where a conversation's file is, confined to the Codex sessions folder
    /// (`rollout::confined`). Only for the size comparison behind projection freshness: the file is not opened, and
    /// whether the thread is still eligible does not matter - a settle must tell, for an archived thread too, whether
    /// Codex's history has caught up.
    pub fn rollout_path(&self, thread_id: &str) -> Result<Option<String>> {
        if !is_uuid(thread_id) {
            return Ok(None);
        }
        self.path_in(thread_id, &mut batch::ReadBatch::once(self))
    }

    pub(super) fn path_in(
        &self,
        thread_id: &str,
        batch: &mut batch::ReadBatch<'_>,
    ) -> Result<Option<String>> {
        let row = batch.read("state", About::Thread(thread_id), |connection| {
            Ok(sql::first(
                connection,
                "SELECT rollout_path FROM threads WHERE id=?",
                &[Param::Text(thread_id)],
            )?)
        })?;
        match row {
            None => Ok(None),
            Some(row) => {
                rollout::confined(self.os(), &self.home, thread_id, &row.value("rollout_path"))
            }
        }
    }

    /// `latest(thread_id)`: a conversation's latest turn, read as `normalize` reads one.
    pub fn latest(&self, thread_id: &str) -> Result<Option<Map>> {
        if !is_uuid(thread_id) {
            return Ok(None);
        }
        let (path, chain, _) = self.chain(thread_id, true, None)?;
        if path.is_none() {
            return Ok(None);
        }
        let (index, row, documented) =
            self.with_origin("history", About::Chain(&chain), |connection, documented| {
                let (index, row) = Self::latest_row(
                    connection,
                    &chain,
                    "thread_id,turn_id,status,started_at,completed_at,rollout_ordinal,error_json",
                )?;
                Ok((index, row, documented))
            })?;
        match row {
            Some(row) => {
                let mut placed = rollout::placed(
                    &row.dict(),
                    &Value::from(thread_id),
                    self.slot(&chain, index)?,
                );
                let provisional = documented && !self.recorded(thread_id, &row);
                if provisional {
                    // Normalize the status and times independently of the list position.
                    placed.insert("rollout_ordinal".into(), Value::from(0));
                }
                let mut latest = normalize(&Value::Object(placed))?;
                if provisional && let Some(turn) = &mut latest {
                    turn.insert("ordinal".into(), Value::Null);
                }
                Ok(latest)
            }
            None => Ok(None),
        }
    }
}
