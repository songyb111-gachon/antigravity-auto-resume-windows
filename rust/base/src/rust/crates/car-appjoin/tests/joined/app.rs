//! The boundary's traits, answered from the made-up world.

use crate::world::{Call, P, Pool, Talk, Turn, World, at};
use car_machine::app::error::{Answer, FaultKind, Found, Read, ReadFault, Reason};
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::traits::*;

fn wrong(why: &'static str) -> ReadFault {
    ReadFault::new(FaultKind::Undetermined, why)
}

fn place(talk: &Talk, turn: &Turn) -> Position {
    Position {
        history: HistoryId::of(talk.conversation.id()),
        index: Sequence::new(turn.index).unwrap(),
    }
}

impl World {
    fn say<T>(&self, name: &'static str, value: T) -> Answer<T> {
        Answer::of(self.told(name).then_some(value), "not_told")
    }

    /// A list with a hole in it holds nothing here and says so.
    fn found<T>(&self, call: Call, mut items: Vec<T>) -> Found<T> {
        if self.partial.borrow().contains(&call) {
            items.clear();
            Found::partial(items, "hole")
        } else {
            Found::whole(items)
        }
    }

    fn talk<T>(&self, wanted: &Conversation, ask: impl FnOnce(&Talk) -> T) -> Read<T> {
        let talks = self.talks.borrow();
        let mut found = talks.iter().filter(|talk| talk.conversation == *wanted);
        found.next().map(ask).ok_or(wrong("no_conversation"))
    }

    fn instance(&self) -> Instance {
        let stamp = self.process.get();
        let stamp = stamp.map(|(pid, began)| ProcessStamp::new(pid, at(began)).unwrap());
        Instance {
            scope: self.scope.clone(),
            build: self.say("build", BuildId::lit("1.0")),
            process: self.say("process", stamp),
            companion: Answer::of(None, "none_here"),
        }
    }

    fn one(&self, request: &CheckRequest) -> Read<Check> {
        self.talk(&request.conversation, |talk| {
            let last = talk.turns.last().unwrap();
            let later = if last.event == request.stop.event {
                Later::Nothing
            } else if last.marker.is_some() {
                Later::Ours
            } else {
                Later::Other
            };
            Check {
                conversation: request.conversation.clone(),
                stop: request.stop.clone(),
                instance: self.say("instance", self.instance()),
                history: self.say("history", HistoryId::of(talk.conversation.id())),
                account: Answer::of(
                    (!self.told("anonymous"))
                        .then(|| self.spec.identities.account(&["A"]).unwrap()),
                    "not_said",
                ),
                pool: self.say("pool", PoolId::lit(talk.pool)),
                current: self.say("current", last.event.clone()),
                owner: self.say("owner", talk.owner),
                running: self.say("running", last.outcome == TurnOutcome::Running),
                later: self.say("later", later),
                app_continues: self.say("app_continues", false),
                task: TaskFacts {
                    print: Answer::of(None, "not_said"),
                    context_tokens: self.say("tokens", 1200),
                },
                view: if self.told("view") {
                    View::Newest
                } else {
                    View::Settled
                },
                observed_at: at(self.clock.get()),
            }
        })
    }

    fn failure(&self, talk: &Talk, turn: &Turn) -> Failure {
        let ended = at(turn.ended.unwrap());
        let occurrence = Occurrence::new(
            talk.conversation.clone(),
            turn.event.clone(),
            self.say("initiated_by", turn.turn.clone()),
            place(talk, turn),
            if self.told("step_identity") {
                ended
            } else {
                at(turn.began)
            },
            self.say("stopped_at", ended),
        );
        Failure {
            occurrence: occurrence.unwrap(),
            category: CategoryId::lit(if !self.told("known_code") {
                "unknown"
            } else if !self.told("signed_in") && turn.reset.is_none() {
                "terminal_auth"
            } else if self.told("passing") || turn.reset.is_some() {
                "usage_limit"
            } else {
                "server_5xx"
            }),
            code: (!self.told("known_code"))
                .then(|| car_machine::app::ids::NativeCode::lit("NewFault")),
            retry_after: (!self.told("fractional")).then(|| std::time::Duration::new(180, 1)),
            reset: match turn.reset {
                Some(reset) => self.say("reset", Reset::At(at(reset))),
                None => Answer::of(None, "not_written"),
            },
            window: self.say("window", WindowId::lit("5h")),
            blocked_pool: self.say("blocked_pool", PoolId::lit(talk.pool)),
            conversation_pool: self.say("pool", PoolId::lit(talk.pool)),
            progress: self.say("progress", turn.did),
            uncertain: false,
            started_at: Answer::Known(at(turn.began)),
            usage_then: Answer::of(None, "not_said"),
        }
    }

    fn ending(&self, talk: &Talk, turn: &Turn) -> TurnEnd {
        TurnEnd {
            outcome: turn.outcome,
            position: self.say("position", place(talk, turn)),
            progress: self.say("progress", turn.did),
            joined: self.say("joined", Joined::Nobody),
            ended_at: Answer::of(turn.ended.map(at), "runs"),
            only_compacted: self.say("only_compacted", false),
        }
    }
}

impl Reader for World {
    fn discover(&self) -> Read<Found<Instance>> {
        self.gate(Call::Discover)?;
        Ok(self.found(Call::Discover, vec![World::instance(self)]))
    }

    fn probe(&self, instance: &Instance, _: &RouteId) -> Read<Probe> {
        self.gate(Call::Probe)?;
        Ok(Probe {
            build: instance.build.clone(),
            evidence: vec![(
                EvidenceId::lit("F-1"),
                self.say("evidence", self.evidence.get()),
            )],
            observed_at: at(self.clock.get()),
        })
    }

    fn list(&self, _: &Scope) -> Read<Found<Listing>> {
        self.gate(Call::List)?;
        let talks = self.talks.borrow();
        let listing = |talk: &Talk| Listing {
            conversation: talk.conversation.clone(),
            project: self
                .told("project")
                .then(|| ProjectKey::read(&"a".repeat(64)).unwrap()),
            label: None,
            kind: self.say("kind", KindId::lit(talk.kind)),
            eligible: Answer::Known(true),
        };
        Ok(self.found(Call::List, talks.iter().map(listing).collect()))
    }

    fn scan(&self, _: &Scope, since: Time) -> Read<Found<Seen>> {
        self.gate(Call::Scan)?;
        let talks = self.talks.borrow();
        let mut seen = Vec::new();
        for talk in talks.iter() {
            let last = talk.turns.last().unwrap();
            if last.ended.is_some_and(|ended| ended < since.seconds()) {
                continue;
            }
            let look = match last.outcome {
                TurnOutcome::Failed => Look::Failure(Box::new(self.failure(talk, last))),
                TurnOutcome::Running => Look::Running(Box::new(Running {
                    turn: last.turn.clone(),
                    started_at: Answer::Known(at(last.began)),
                    moved_at: self.say("moved_at", at(last.began)),
                })),
                _ => continue,
            };
            seen.push(Seen {
                conversation: talk.conversation.clone(),
                kind: self.say("kind", KindId::lit(talk.kind)),
                look,
            });
        }
        if !self.told("first_scan_item") {
            seen.retain(|one| one.conversation.id().as_str() != crate::world::uuid(1, 1));
            return Ok(Found::partial(seen, "hole"));
        }
        Ok(self.found(Call::Scan, seen))
    }

    fn check(&self, requests: &[CheckRequest]) -> Vec<Read<Check>> {
        let gate = self.gate(Call::Check);
        let one = |request| gate.and_then(|()| self.one(request));
        requests.iter().map(one).collect()
    }

    fn history(&self, request: &HistoryRequest) -> Read<History> {
        self.gate(Call::History)?;
        self.talk(&request.conversation, |talk| {
            let after = |turn: &&Turn| turn.index > request.after.index.get();
            let turns: Vec<&Turn> = talk.turns.iter().filter(after).collect();
            let mut messages = Vec::new();
            for turn in &turns {
                messages.push(Message {
                    turn: self.say("message_turn", turn.turn.clone()),
                    position: self.say("message_place", place(talk, turn)),
                    origin: self.say(
                        "origin",
                        if self.copied_by_plugin.get() {
                            Origin::OtherPlugin
                        } else {
                            Origin::User
                        },
                    ),
                    markers: turn.marker.iter().cloned().collect(),
                    client_id: None,
                    starts_turn: self.say("starts_turn", true),
                });
                if turn.did {
                    messages.push(Message {
                        turn: Answer::Known(turn.turn.clone()),
                        position: Answer::Known(place(talk, turn)),
                        origin: self.say("origin", Origin::Assistant),
                        markers: Vec::new(),
                        client_id: None,
                        starts_turn: Answer::Known(false),
                    });
                }
            }
            let ours = |turn: &Turn| match (&request.proof, &turn.marker) {
                (Some(Proof::Marker(asked)), Some(has)) if asked == has => {
                    FirstMessage::MatchesProof
                }
                _ => FirstMessage::Other,
            };
            let later = turns.iter().map(|turn| LaterTurn {
                turn: self.say("later_turn", turn.turn.clone()),
                position: self.say("later_place", place(talk, turn)),
                outcome: self.say("later_outcome", turn.outcome),
                first: self.say("later_first", ours(turn)),
            });
            let later = self.found(Call::History, later.collect());
            let asked = request.outcome_of.as_ref();
            let named = asked.and_then(|name| talk.turns.iter().find(|turn| turn.turn == *name));
            let end = named.map(|turn| self.ending(talk, turn));
            History {
                conversation: request.conversation.clone(),
                messages: self.found(Call::History, messages),
                later: self.say("later_turns", later),
                outcome: match end {
                    Some(end) => self.say("outcome", end),
                    None => Answer::of(None, "no_turn"),
                },
            }
        })
    }

    fn proof_counts(&self, conversation: &Conversation, proof: &Proof) -> Read<ProofCounts> {
        self.gate(Call::Counts)?;
        let Proof::Marker(marker) = proof else {
            return Err(wrong("no_marker"));
        };
        self.talk(conversation, |talk| {
            let ours = |has: &Option<Marker>| has.as_ref() == Some(marker);
            let count = talk.turns.iter().filter(|turn| ours(&turn.marker)).count();
            let waits = talk.waits.iter().filter(|item| ours(&item.marker)).count();
            ProofCounts {
                raw_history: self.say("raw_history", count as u64),
                raw_pending: self.say("raw_pending", waits as u64),
                copies: self.say(
                    "copies",
                    match count {
                        0 => Copies::None,
                        1 => Copies::One,
                        _ => Copies::Multiple,
                    },
                ),
                foreign_pending: Answer::Known((talk.waits.len() - waits) as u64),
            }
        })
    }
}

impl Sender for World {
    fn conditional(&self, _: &Prepared) -> bool {
        self.told("conditional")
    }

    fn prepare(&self, request: &PrepareRequest<'_>) -> Read<Prepared> {
        self.reserved.set(Some(request.reserved_at.seconds()));
        self.gate(Call::Prepare)?;
        let to = request.check.conversation.id();
        let act = Act::Write(Write {
            to: Place::Pipe("queue".to_owned()),
            body: Text {
                pieces: vec![Piece::Fixed(format!("{to} ")), Piece::Words],
                encoding: Encoding::Plain,
            },
        });
        let made = Prepared::new(request, act, None, None);
        let made = made.map_err(|_| wrong("not_prepared"))?;
        self.prepared.set(self.prepared.get() + 1);
        Ok(made)
    }

    fn drop_prepared(&self, _: Prepared) {
        self.prepared.set(self.prepared.get() - 1);
    }

    fn receipt(&self, _: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt> {
        if self.gate(Call::Receipt).is_err() {
            return Answer::of(None, "receipt_not_read");
        }
        let text = String::from_utf8_lossy(reply.bytes);
        let id = |text: &str| self.spec.identities.receipt(text);
        match text.split_once(' ').unwrap_or((&text, "")) {
            ("taken", name) => Answer::Known(Receipt::Accepted(
                id(name).filter(|_| self.told("receipt_id")),
            )),
            ("began", _) => Answer::Known(Receipt::Began(
                TurnId::read(P, &crate::world::uuid(2, 9)).unwrap(),
            )),
            ("refused", _) => Answer::Known(Receipt::Refused {
                reason: Reason::new("refused"),
                lasting: false,
            }),
            _ => Answer::of(None, "reply_not_known"),
        }
    }
}

impl Meter for World {
    fn single_account(&self, _: &Scope) -> bool {
        self.told("single_account")
    }

    fn usage(&self, _: &Scope, quota: &QuotaKey) -> Read<Usage> {
        self.gate(Call::Usage)?;
        let pools = self.pools.borrow();
        let pool: Pool = *pools
            .get(quota.pool.as_str())
            .ok_or(wrong("no_such_pool"))?;
        let now = self.clock.get();
        let left = if now >= pool.reset { 1.0 } else { pool.left };
        let spec = self.spec.quotas.iter().find(|one| one.pool == quota.pool);
        let windows = spec.unwrap().windows.iter().map(|window| Window {
            id: self.say("window_id", window.id.clone()),
            remaining: self.say("remaining", Remaining::share(left).unwrap()),
            used_percent: Answer::of(None, "not_said"),
            length: self.say("length", std::time::Duration::from_secs(18_000)),
            reset: self.say("window_reset", Reset::At(at(pool.reset))),
        });
        let live = Live {
            windows: windows.collect(),
            blocked: self.say("blocked", None),
            read_at: at(self.sample.get().unwrap_or(now)),
        };
        let talks = self.talks.borrow();
        let mine = talks.iter().filter(|talk| talk.pool == quota.pool.as_str());
        let stops = mine.filter_map(|talk| {
            let failed = |turn: &&Turn| {
                turn.outcome == TurnOutcome::Failed
                    && (self.told("passing") || turn.reset.is_some())
            };
            let last = talk.turns.iter().rev().find(failed)?;
            Some(LastStop {
                stopped_at: Answer::Known(at(last.ended?)),
                reset: Answer::of(
                    last.reset.map(|reset| {
                        if self.told("exact") {
                            Reset::At(at(reset))
                        } else {
                            Reset::NotBefore(at(reset))
                        }
                    }),
                    "not_written",
                ),
            })
        });
        Ok(Usage {
            quota: QuotaKey {
                owner: if !self.told("other_account") {
                    Answer::Known(self.spec.identities.account(&["B"]).unwrap())
                } else if self.told("meter_owner") {
                    quota.owner.clone()
                } else {
                    Answer::of(None, "owner_unknown")
                },
                pool: quota.pool.clone(),
            },
            live: if !self.told("refresh") {
                Answer::of(None, "refresh_pending")
            } else if pool.told {
                self.say("live", live)
            } else {
                Answer::of(None, "not_told")
            },
            last_stop: self.found(Call::Usage, stops.collect()),
            paid: self.say("paid", PaidUse::Excluded),
        })
    }
}

impl Pending for World {
    fn drop_withdrawal(&self, _: Withdrawal) {}

    fn pending(&self, conversation: &Conversation) -> Read<Found<PendingItem>> {
        self.gate(Call::Pending)?;
        let items = self.talk(conversation, |talk| {
            let item = |item: &crate::world::Item| PendingItem {
                conversation: conversation.clone(),
                id: self.spec.identities.receipt(&item.id).unwrap(),
                words_hash: Answer::of(None, "not_said"),
                marker: self.say("item_marker", item.marker.clone()),
                client_id: None,
                taken: self.say("taken", false),
            };
            talk.waits.iter().map(item).collect()
        })?;
        Ok(self.found(Call::Pending, items))
    }

    fn withdraw(&self, item: &PendingItem) -> Read<Withdrawal> {
        self.gate(Call::Withdraw)?;
        if !self.told("ask_delete") {
            let undo = Undo::Claim {
                claim: Claim {
                    make: item.id.to_string(),
                    body: Vec::new(),
                },
                then_remove: format!("{}.json", item.id),
            };
            return Withdrawal::new(item, undo).map_err(|_| wrong("not_prepared"));
        }
        let text = format!("delete {} {}", item.conversation.id(), item.id);
        let ask = Write {
            to: Place::Pipe("queue".to_owned()),
            body: Text {
                pieces: vec![Piece::Fixed(text)],
                encoding: Encoding::Plain,
            },
        };
        Withdrawal::new(item, Undo::Ask(ask)).map_err(|_| wrong("not_prepared"))
    }
}

impl ActivityReader for World {
    fn activity(&self, _: &ActivityRequest) -> Read<Activity> {
        self.gate(Call::Activity)?;
        Ok(Activity {
            running: self.say("activity_running", 0),
            pending: self.say("activity_pending", 0),
        })
    }
}
