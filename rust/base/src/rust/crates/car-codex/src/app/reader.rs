use super::*;
use crate::{rollout, source::Views};

impl Codex<'_> {
    fn instance(&self, pair: &Pair) -> Instance {
        Instance {
            scope: self.scope.clone(),
            build: pair.build.clone(),
            process: pair.process,
            companion: pair.companion,
        }
    }

    fn check_one(&self, views: &mut Views<'_>, q: &CheckRequest) -> Read<Check> {
        self.require(q.conversation.scope())?;
        if q.stop.event.product() != PRODUCT {
            return Err(wrong());
        }
        let observed_at = (self.clock)();
        if observed_at < q.not_older_than {
            return Err(ReadFault {
                kind: FaultKind::Changed,
                reason: Reason::STALE,
            });
        }
        let id = q.conversation.id().as_str();
        let pair = self.endpoint()?.look(Some(id)).ok();
        let task = self.source.task_facts(id, self.tasks.0, self.tasks.1).ok();
        let task = TaskFacts {
            print: Answer::of(
                task.as_ref()
                    .and_then(|m| word(m, "print"))
                    .and_then(TaskPrint::read),
                "no_fingerprint",
            ),
            context_tokens: Answer::of(
                task.as_ref()
                    .and_then(|m| int(m, "tokens"))
                    .and_then(|v| u64::try_from(v).ok()),
                "no_token_count",
            ),
        };
        let latest = views.look(id, |_, _, row, file| {
            let row = row.ok_or_else(malformed)?;
            // A projected stop alone cannot rule out a later prompt or
            // rollback. Read before the final file and database checks.
            let evidence = if word(&row, "turn_id") == Some(q.stop.event.as_str())
                && word(&row, "status") == Some("failed")
                && time(&row, "completed_at").is_some()
            {
                match rollout::superseded_in(file, q.stop.event.as_str(), None) {
                    rollout::NOTHING_LATER => Answer::Known(Later::Nothing),
                    rollout::LATER_MESSAGE => Answer::Known(Later::Other),
                    reason => Answer::of(None, reason),
                }
            } else {
                Answer::of(None, "not_failed")
            };
            Ok((row, evidence))
        })?;
        let (latest, evidence) = latest.unzip();
        let current = latest
            .as_ref()
            .and_then(|row| word(row, "turn_id"))
            .and_then(|t| EventId::read(PRODUCT, t));
        let running = latest
            .as_ref()
            .and_then(|row| word(row, "status"))
            .and_then(|s| match s {
                "inProgress" => Some(true),
                "completed" | "interrupted" | "failed" => Some(false),
                _ => None,
            });
        let later = match &latest {
            Some(row) if current.as_ref() == Some(&q.stop.event) => {
                if int(row, "ordinal") != Some(q.stop.index.get()) {
                    return Err(ReadFault::new(FaultKind::Changed, "ordinal_changed"));
                }
                evidence.unwrap_or_else(unknown)
            }
            Some(_) if current.is_some() => Answer::Known(Later::Other),
            Some(_) => unknown(),
            None => unknown(),
        };
        let owner = if latest.is_none() {
            Answer::Known(Ownership::Gone)
        } else {
            pair.as_ref().map_or_else(unknown, |p| p.owner)
        };
        if (self.clock)() < observed_at {
            return Err(ReadFault {
                kind: FaultKind::Changed,
                reason: Reason::FROM_LATER,
            });
        }
        Ok(Check {
            conversation: q.conversation.clone(),
            stop: q.stop.clone(),
            instance: Answer::of(pair.as_ref().map(|p| self.instance(p)), "no_pair"),
            history: Answer::Known(HistoryId::of(q.conversation.id())),
            account: Answer::of(None, "never_kept"),
            pool: Answer::Known(POOL),
            current: Answer::of(current, "no_such_conversation"),
            owner,
            running: Answer::of(running, "no_status"),
            later,
            app_continues: Answer::Known(false),
            task,
            view: View::Newest,
            observed_at,
        })
    }
}

impl Reader for Codex<'_> {
    fn proof_counts(&self, c: &Conversation, proof: &Proof) -> Read<ProofCounts> {
        self.counts(c, proof)
    }

    fn discover(&self) -> Read<Found<Instance>> {
        let pair = self.endpoint()?.look(None)?;
        let instances = if pair.route.is_some() {
            vec![self.instance(&pair)]
        } else {
            Vec::new()
        };
        // Discovery here covers the configured home only. In particular,
        // a directory does not prove that either process is running.
        Ok(Found::partial(instances, "one_configured_home"))
    }
    fn probe(&self, instance: &Instance, route: &RouteId) -> Read<Probe> {
        self.require(&instance.scope)?;
        let spec = SPEC
            .routes
            .iter()
            .find(|r| r.id == *route)
            .ok_or_else(wrong)?;
        let observed_at = (self.clock)();
        let pair = self.endpoint()?.look(None)?;
        let answer = instance
            .build
            .as_ref()
            .zip(pair.build.as_ref())
            .and_then(|(old, new)| {
                if old != new || matches!(instance.process, Answer::Known(None)) {
                    return Answer::Known(false);
                }
                instance
                    .process
                    .zip(pair.process)
                    .and_then(|(expected, now)| {
                        if expected != now || now.is_none() {
                            return Answer::Known(false);
                        }
                        instance
                            .companion
                            .zip(pair.companion)
                            .and_then(|(before, after)| {
                                if before != after || after.is_none() {
                                    return Answer::Known(false);
                                }
                                Answer::of(
                                    pair.route.map(|r| r.word() == route.as_str()),
                                    "route_unverified",
                                )
                            })
                    })
            });
        Ok(Probe {
            build: pair.build,
            evidence: spec
                .evidence
                .iter()
                .map(|id| (id.clone(), answer))
                .collect(),
            observed_at,
        })
    }
    fn list(&self, scope: &Scope) -> Read<Found<Listing>> {
        self.require(scope)?;
        self.listings()
    }
    fn scan(&self, scope: &Scope, since: Time) -> Read<Found<Seen>> {
        self.require(scope)?;
        self.stops(since)
    }
    fn check(&self, requests: &[CheckRequest]) -> Vec<Read<Check>> {
        let mut views = Views::new(self.source);
        requests
            .iter()
            .map(|q| self.check_one(&mut views, q))
            .collect()
    }
    fn history(&self, q: &HistoryRequest) -> Read<History> {
        self.after(q)
    }
}

impl ActivityReader for Codex<'_> {
    fn activity(&self, q: &ActivityRequest) -> Read<Activity> {
        self.require(&q.scope)?;
        let mut ids = Vec::new();
        for c in &q.own {
            self.require(c.scope())?;
            ids.push(c.id().as_str().to_owned());
        }
        let now = (self.clock)();
        if now < q.since_boot {
            return Err(wrong());
        }
        // join/codex.rs uses one hour for conversations outside the batch.
        let row = self
            .source
            .activity(
                &ids,
                &Value::Float(now.seconds()),
                &Value::Float(3600.0),
                &Value::Float(q.since_boot.seconds()),
            )
            .map_err(|_| missing())?;
        let count = |key| {
            if yes(&row, "history") != Some(true) {
                return Answer::of(None, "history_behind");
            }
            Answer::of(
                int(&row, key).and_then(|n| u32::try_from(n).ok()),
                "count_unread",
            )
        };
        Ok(Activity {
            running: count("running"),
            pending: count("queued"),
        })
    }
}
