//! Evidence after an exact stop. No marker on a tool result counts as
//! delivery. A row without a projected turn still counts as a copy.
use super::*;
use crate::{
    payload,
    source::Views,
    sql::{Cell, Row},
    values,
};

fn markers(row: &Row, queue: bool) -> Read<Vec<Marker>> {
    if row.get("damaged").truthy() {
        return Err(malformed());
    }
    let Some(raw) = row.get("candidate").text() else {
        return Ok(Vec::new());
    };
    let payload = values::json_text(raw).ok_or_else(malformed)?;
    let Value::Object(map) = &payload else {
        return Err(malformed());
    };
    let content = if queue {
        match map.get("UserInput") {
            Some(Value::Object(input)) => input.get("content"),
            _ => None,
        }
    } else {
        map.get("content")
    };
    let Some(Value::Array(chunks)) = content else {
        return Err(malformed());
    };
    let mut found = Vec::new();
    let prefix = PRODUCT.marker_prefix();
    let mut attempts = 0usize;
    for chunk in chunks {
        let Value::Object(item) = chunk else { continue };
        if word(item, "type") != Some("text") {
            continue;
        }
        let Some(text) = word(item, "text") else {
            continue;
        };
        for (at, _) in text.match_indices(prefix) {
            let Some(tail) = text.get(at..) else { continue };
            // A corrupt message can repeat the prefix without ever
            // closing it. Do not scan the entire suffix for each one.
            let Some(end) = tail
                .bytes()
                .take(prefix.len().saturating_add(65))
                .position(|b| b == b']')
            else {
                continue;
            };
            attempts = attempts.saturating_add(1);
            if attempts > 64 {
                return Err(malformed());
            }
            let Some(token) = tail.get(..=end) else {
                continue;
            };
            if let Some(marker) = Marker::read(PRODUCT, token)
                && raw.contains(token)
            {
                let valid = if queue {
                    payload::queue_has_marker(&payload, token)
                } else {
                    payload::checked_copies(&payload, token).map_err(|_| malformed())? > 0
                };
                if valid {
                    found.push(marker)
                }
            }
        }
    }
    Ok(found)
}

fn client(row: &Row) -> Option<ClientId> {
    row.get("client")
        .text()
        .and_then(|s| ClientId::read(PRODUCT, s))
}

fn position(c: &Conversation, index: Option<i64>) -> Answer<Position> {
    Answer::of(
        index.and_then(Sequence::new).map(|index| Position {
            history: HistoryId::of(c.id()),
            index,
        }),
        "not_projected",
    )
}

fn status(row: &Map) -> Option<TurnOutcome> {
    Some(match word(row, "status") {
        Some("completed") => TurnOutcome::Completed,
        Some("failed") => TurnOutcome::Failed,
        Some("interrupted") => TurnOutcome::Interrupted,
        Some("inProgress") => TurnOutcome::Running,
        _ => return None,
    })
}

fn later(q: &HistoryRequest, (rows, partial): (Vec<Map>, bool), proof: bool) -> Found<LaterTurn> {
    let items = rows
        .iter()
        .map(|row| {
            let first = match (word(row, "kind"), word(row, "reason")) {
                (Some("foreign"), Some("turn_without_user_item")) => Some(FirstMessage::Absent),
                (Some("ours"), _) if proof => Some(FirstMessage::MatchesProof),
                (Some("foreign"), Some("later_turn_exists")) if proof => Some(FirstMessage::Other),
                _ => None,
            };
            LaterTurn {
                turn: Answer::of(
                    word(row, "turn_id").and_then(|v| TurnId::read(PRODUCT, v)),
                    "no_turn",
                ),
                position: position(
                    &q.conversation,
                    int(row, "ordinal").filter(|i| *i > q.after.index.get()),
                ),
                outcome: Answer::of(status(row), "outcome_unread"),
                first: Answer::of(first, "first_unverified"),
            }
        })
        .collect();
    if partial {
        Found::partial(items, "turn_limit")
    } else {
        Found::whole(items)
    }
}

fn token(proof: &Proof) -> Read<&str> {
    match proof {
        Proof::Marker(m) if m.product() == PRODUCT => Ok(m.as_str()),
        Proof::Client(c) if c.product() == PRODUCT && Form::Uuid.accepts(c.as_str()) => {
            Ok(c.as_str())
        }
        _ => Err(wrong()),
    }
}

fn outcome(c: &Conversation, row: Option<Map>, has_proof: bool) -> Answer<TurnEnd> {
    let Some(row) = row else { return unknown() };
    let Some(end) = status(&row) else {
        return Answer::of(None, "outcome_unread");
    };
    let joined = match (
        has_proof,
        int(&row, "foreign_user_messages"),
        yes(&row, "progress_before_foreign"),
    ) {
        (true, Some(0), _) => Some(Joined::Nobody),
        (true, Some(_), Some(true)) => Some(Joined::AfterWork),
        (true, Some(_), Some(false)) => Some(Joined::BeforeWork),
        _ => None,
    };
    Answer::Known(TurnEnd {
        outcome: end,
        position: position(c, int(&row, "ordinal")),
        joined: Answer::of(joined, "no_delivery_proof"),
        progress: Answer::of(yes(&row, "progress"), "progress_unread"),
        ended_at: Answer::of(time(&row, "completed_at"), "no_end"),
        only_compacted: Answer::of(yes(&row, "compaction_only"), "compaction_unread"),
    })
}

impl Codex<'_> {
    pub(super) fn counts(&self, c: &Conversation, proof: &Proof) -> Read<ProofCounts> {
        self.require(c.scope())?;
        let key = token(proof)?;
        let id = c.id().as_str();
        let raw = self.source.marker_presence(id, key).ok();
        let count = |field| {
            Answer::of(
                raw.as_ref()
                    .and_then(|m| int(m, field))
                    .and_then(|n| u64::try_from(n).ok()),
                "raw_count_unread",
            )
        };
        let copies = self
            .source
            .marker_rows(id, key)
            .ok()
            .map(|rows| match rows.len() {
                0 => Copies::None,
                1 => Copies::One,
                _ => Copies::Multiple,
            });
        Ok(ProofCounts {
            raw_history: count("history"),
            raw_pending: count("queue"),
            copies: Answer::of(copies, "copies_unread"),
            foreign_pending: Answer::of(
                self.source
                    .foreign_queued(id, key)
                    .ok()
                    .and_then(|n| u64::try_from(n).ok()),
                "queue_unread",
            ),
        })
    }

    pub(super) fn after(&self, q: &HistoryRequest) -> Read<History> {
        let c = &q.conversation;
        self.require(c.scope())?;
        if q.after.event.product() != PRODUCT
            || q.outcome_of
                .as_ref()
                .is_some_and(|turn| turn.product() != PRODUCT)
        {
            return Err(wrong());
        }
        let fallback = self.proof.as_ref().and_then(|(target, turn, proof)| {
            (target == c && Some(turn) == q.outcome_of.as_ref()).then_some(proof)
        });
        let proof = q.proof.as_ref().or(fallback).map(token).transpose()?;
        let mut views = Views::new(self.source);
        views
            .look(c.id().as_str(), |db, order, _, _| {
                let items = self
                    .source
                    .items(
                        db,
                        order,
                        q.after.event.as_str(),
                        q.after.index.get(),
                        q.outcome_of.as_ref().map(TurnId::as_str),
                        proof,
                    )
                    .map_err(|_| missing())?;
                let mut list = Found::whole(Vec::new());
                let mut incomplete = items.partial;
                let mut rows = items.rows;
                // Stable slots name the old rows. Only the chronology decides
                // which part to visit first after a late split discovery.
                rows.sort_by_key(|r| {
                    order
                        .iter()
                        .position(|id| Some(id.as_str()) == r.get("thread_id").text())
                });
                for row in &rows {
                    let slot = items
                        .slots
                        .iter()
                        .position(|id| Some(id.as_str()) == row.get("thread_id").text());
                    let placed = match (slot, row.get("rollout_ordinal")) {
                        (Some(n), Cell::Int(i))
                            if (0..crate::rollout::SPAN).contains(&i128::from(*i)) =>
                        {
                            i64::try_from(n)
                                .ok()
                                .and_then(|n| n.checked_mul(crate::rollout::SPAN as i64))
                                .and_then(|n| n.checked_add(*i))
                        }
                        _ => None,
                    };
                    let placed = placed.filter(|n| *n > q.after.index.get());
                    let turn = row
                        .get("turn_id")
                        .text()
                        .and_then(|t| TurnId::read(PRODUCT, t));
                    incomplete |= placed.is_none() || turn.is_none();
                    let origin = match row.get("item_type").text() {
                        Some("userMessage") => Answer::Known(Origin::User),
                        Some("agentMessage") => Answer::Known(Origin::Assistant),
                        Some(kind) if values::PROGRESS_ITEM_TYPES.contains(&kind) => {
                            Answer::Known(Origin::Tool)
                        }
                        _ => Answer::of(None, "unknown_item"),
                    };
                    let user = matches!(origin, Answer::Known(Origin::User));
                    let marks = if user {
                        markers(row, false).unwrap_or_else(|_| {
                            incomplete = true;
                            Vec::new()
                        })
                    } else {
                        Vec::new()
                    };
                    let starts = if !user {
                        Some(false)
                    } else if row.get("unset").truthy() || placed.is_none() {
                        None
                    } else {
                        Some(row.get("starts").truthy())
                    };
                    list.items.push(Message {
                        origin,
                        markers: marks,
                        position: position(c, placed),
                        turn: Answer::of(turn, "no_turn"),
                        client_id: if user { client(row) } else { None },
                        starts_turn: Answer::of(starts, "first_unset"),
                    });
                }
                if incomplete {
                    list.coverage = Coverage::Partial(Reason::new("incomplete_history"))
                }
                Ok(History {
                    conversation: c.clone(),
                    messages: list,
                    later: Answer::Known(later(q, items.later, proof.is_some())),
                    outcome: outcome(c, items.outcome, proof.is_some() && !incomplete),
                })
            })?
            .ok_or_else(missing)
    }
}

impl Pending for Codex<'_> {
    fn pending(&self, c: &Conversation) -> Read<Found<PendingItem>> {
        self.require(c.scope())?;
        let (rows, mut partial) = self.source.waiting(c.id().as_str())?;
        let mut list = Found::whole(Vec::new());
        for row in &rows {
            let Some(id) = row
                .get("id")
                .text()
                .and_then(|s| SPEC.identities.receipt(s))
            else {
                partial = true;
                continue;
            };
            let marker = match markers(row, true) {
                Ok(mut found) if found.len() <= 1 => Answer::Known(found.pop()),
                _ => Answer::Unknown(Reason::AMBIGUOUS),
            };
            let digest = row
                .get("candidate")
                .text()
                .and_then(values::json_text)
                .map(|v| payload::queue_words_hash(&v));
            let hash = match &digest {
                Some(Value::Str(s)) => s.as_str().and_then(WordsHash::read),
                _ => None,
            };
            list.items.push(PendingItem {
                words_hash: Answer::of(hash, "no_unique_text"),
                conversation: c.clone(),
                id,
                marker,
                client_id: client(row),
                taken: Answer::Known(false),
            });
        }
        if partial {
            list.coverage = Coverage::Partial(Reason::new("incomplete_queue"))
        }
        Ok(list)
    }

    fn drop_withdrawal(&self, withdrawal: Withdrawal) {
        Codex::drop_withdrawal(self, withdrawal);
    }

    fn withdraw(&self, item: &PendingItem) -> Read<Withdrawal> {
        let c = &item.conversation;
        self.require(c.scope())?;
        let Answer::Known(Some(marker)) = &item.marker else {
            return Err(wrong());
        };
        if !item.taken.holds(|v| !*v) {
            return Err(wrong());
        }
        let found = self.pending(c)?;
        let same = found
            // A copied marker cannot identify which item to take back.
            // A damaged row may itself be the copy.
            .only(|row| row.id == item.id || !row.marker.holds(|m| m.as_ref() != Some(marker)))
            .needed()?
            .ok_or_else(missing)?;
        if same.id != item.id
            || same.client_id != item.client_id
            || !same
                .words_hash
                .as_ref()
                .zip(item.words_hash.as_ref())
                .holds(|(a, b)| a == b)
            || !same.marker.holds(|m| m.as_ref() == Some(marker))
        {
            return Err(wrong());
        }
        self.withdrawal(item)
    }
}
