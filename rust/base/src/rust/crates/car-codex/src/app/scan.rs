use super::*;
use crate::{
    payload, rollout,
    source::evidence::{Candidate, LIMIT},
    sql::{Cell, Row},
    values,
};
use car_policy::classify::failures;
use std::collections::{BTreeSet, HashMap};

fn partial<T>(list: &mut Found<T>) {
    list.coverage = Coverage::Partial(Reason::new("incomplete_codex_scan"));
}

impl Codex<'_> {
    fn kind(&self, id: &str, row: &Row) -> Answer<KindId> {
        Answer::of(
            self.source
                .file_kind(id, row)
                .ok()
                .flatten()
                .map(KindId::lit),
            "kind_unread",
        )
    }

    pub(super) fn listings(&self) -> Read<Found<Listing>> {
        let (rows, cut) = self.source.listing_rows()?;
        let names = self
            .source
            .identities(rows.iter().filter_map(|r| r.get("id").text()));
        let mut list = Found::whole(Vec::new());
        if cut {
            partial(&mut list)
        }
        for row in rows.iter().take(LIMIT) {
            let Some(id) = row.get("id").text() else {
                partial(&mut list);
                continue;
            };
            let Some(conversation) = self.conversation(id) else {
                partial(&mut list);
                continue;
            };
            let eligible = Answer::of(self.source.listing_eligible(id, row).ok(), "thread_unread");
            let key = self.source.project_key(id).ok().flatten();
            list.items.push(Listing {
                conversation,
                kind: self.kind(id, row),
                eligible,
                project: key.as_deref().and_then(ProjectKey::read),
                label: names
                    .get(id)
                    .and_then(|m| word(m, "name"))
                    .and_then(SafeLabel::read),
            });
        }
        Ok(list)
    }

    pub(super) fn stops(&self, since: Time) -> Read<Found<Seen>> {
        if !values::epoch(&Value::Float(since.seconds())).unwrap_or(false) {
            return Err(wrong());
        }
        let mut list = Found::whole(Vec::new());
        let (state, cut) = self.source.listing_rows()?;
        let mut kinds = HashMap::new();
        if cut {
            partial(&mut list)
        }
        for row in &state {
            if let Some(id) = row.get("id").text() {
                kinds.insert(id, row);
            }
        }
        let all = failures::CATEGORIES.iter().map(|s| s.to_string()).collect();
        let (candidates, cut) = self.source.scan_rows(since.seconds())?;
        if cut {
            partial(&mut list)
        }
        for Candidate { row, owner } in candidates.into_iter().take(LIMIT) {
            if row.get("later").truthy() && row.get("status").text() != Some("failed") {
                continue;
            }
            let id = owner
                .as_ref()
                .ok()
                .and_then(|o| o.0.as_deref())
                .or_else(|| row.get("thread_id").text());
            let Some((id, conversation)) = id.and_then(|s| Some((s, self.conversation(s)?))) else {
                partial(&mut list);
                continue;
            };
            let kind = kinds.get(id).map_or_else(unknown, |row| self.kind(id, row));
            let look = owner
                .as_ref()
                .map_err(|_| missing())
                .and_then(|(_, why, index)| {
                    let placed = rollout::placed(&row.dict(), &Value::from(id), *index);
                    if let Some(why) = why {
                        if why.kind.as_deref() == Some("file") {
                            return Err(missing());
                        }
                        let normalized = values::normalize(&Value::Object(placed.clone()))
                            .ok()
                            .flatten();
                        return Ok(Look::PassedOver(Box::new(PassedOver {
                            reason: Reason::new(why.reason),
                            event: Answer::of(
                                word(&placed, "turn_id").and_then(|t| EventId::read(PRODUCT, t)),
                                "invalid_id",
                            ),
                            at: Answer::of(time(&placed, "completed_at"), "no_completion"),
                            category: Answer::of(
                                normalized
                                    .as_ref()
                                    .and_then(|m| word(m, "category"))
                                    .and_then(CategoryId::read),
                                "no_category",
                            ),
                        })));
                    }
                    if row.get("status").text() == Some("inProgress") {
                        return running(&placed, &row);
                    }
                    self.failure(&conversation, &placed, &all)
                        .map(|f| Look::Failure(Box::new(f)))
                })
                .unwrap_or_else(Look::Unread);
            list.items.push(Seen {
                conversation,
                kind,
                look,
            });
        }
        Ok(list)
    }

    fn failure(
        &self,
        c: &Conversation,
        placed: &Map,
        categories: &BTreeSet<String>,
    ) -> Read<Failure> {
        let row = payload::judge(placed, categories, true, true)
            .map_err(|_| malformed())?
            .ok_or_else(malformed)?;
        let id = c.id().as_str();
        let turn = word(&row, "turn_id")
            .and_then(|t| TurnId::read(PRODUCT, t))
            .ok_or_else(malformed)?;
        let index = int(&row, "ordinal")
            .and_then(Sequence::new)
            .ok_or_else(malformed)?;
        let at = time(&row, "completed_at").ok_or_else(malformed)?;
        let occurrence = Occurrence::new(
            c.clone(),
            EventId::of(&turn),
            Answer::Known(turn.clone()),
            Position {
                history: HistoryId::of(c.id()),
                index,
            },
            at,
            Answer::Known(at),
        )
        .ok_or_else(malformed)?;
        let category = word(&row, "category")
            .and_then(CategoryId::read)
            .ok_or_else(malformed)?;
        let code = match row.get("shape") {
            Some(Value::Object(shape)) => word(shape, "code").and_then(NativeCode::read),
            _ => None,
        };
        let hint = match category.as_str() {
            failures::USAGE_LIMIT => self.source.reset_hint(id, turn.as_str()).ok(),
            failures::UNKNOWN => self.source.failure_snapshot(id, turn.as_str()).ok(),
            _ => None,
        };
        let reset = hint
            .as_ref()
            .and_then(|h| time(h, "reset_at"))
            .map(Reset::At);
        let window = hint
            .as_ref()
            .and_then(|h| word(h, "limit_type"))
            .filter(|w| *w != "unknown")
            .and_then(WindowId::read);
        let uncertain = hint
            .as_ref()
            .and_then(|h| yes(h, "uncertain"))
            .unwrap_or(matches!(
                category.as_str(),
                failures::UNKNOWN | failures::USAGE_LIMIT
            ));
        let progress = self.source.turn_progress(id, turn.as_str()).ok().flatten();
        Ok(Failure {
            occurrence,
            category,
            code,
            retry_after: int(&row, "retry_after")
                .and_then(|s| u64::try_from(s).ok())
                .map(Duration::from_secs),
            reset: Answer::of(reset, "no_hint"),
            window: Answer::of(window, "no_hint"),
            uncertain,
            blocked_pool: Answer::Known(POOL),
            conversation_pool: Answer::Known(POOL),
            progress: Answer::of(progress, "turn_unread"),
            started_at: Answer::of(time(&row, "started_at"), "not_started"),
            // choose_reset retains the winning window and uncertainty, not
            // the sample time or the percentages. A hint is not a live read.
            usage_then: Answer::of(None, "reset_hint_only"),
        })
    }
}

fn running(row: &Map, raw: &Row) -> Read<Look> {
    let turn = word(row, "turn_id")
        .and_then(|t| TurnId::read(PRODUCT, t))
        .ok_or_else(malformed)?;
    let start = time(row, "started_at").ok_or_else(malformed)?;
    let moved = match raw.get("last_item_ms") {
        Cell::Int(ms) if values::epoch(&Value::from(ms.div_euclid(1000))).unwrap_or(false) => {
            Time::new(start.seconds().max(*ms as f64 / 1000.0))
        }
        Cell::Null if raw.get("timed").truthy() => Some(start),
        _ => None,
    };
    Ok(Look::Running(Box::new(Running {
        turn,
        started_at: Answer::Known(start),
        moved_at: Answer::of(moved, "no_item_clock"),
    })))
}
