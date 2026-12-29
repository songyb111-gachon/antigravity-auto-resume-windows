//! The finished part behind the six questions of a reader, in memory, and the kit over it.
use super::*;
use app_antigravity::delivery::{Transcript, user_input_after};
use app_antigravity::relay::document::RelayStatus;
use app_antigravity::steps::{LatestError, Step, StepTimes, latest_error, occurrence_times};
use app_contract::kit::{World, run};

struct Stopped {
    conversation: Conversation,
    steps: Vec<Step>,
    transcript: Transcript,
}

/// The part behind the six questions of a reader, over conversations in memory.
pub struct Desktop {
    case: Value,
    payload: Vec<u8>,
    now: Time,
    all: Vec<Stopped>,
    relay: RelayStatus,
}

const USER_AT: f64 = 1_767_225_000.5;

impl Desktop {
    pub fn new() -> Self {
        let case = golden().into_iter().find(|case| {
            let want = &case["expected"];
            want["category"] == "usage_limit"
                && want["blocked_pool"] == "gemini"
                && want["stopped_at"].is_number()
        });
        let case = case.expect("a stop at a limit");
        let step = case["step"].as_u64().expect("step");
        let user = |step: u64, text: &str| {
            Some(
                json!({"step_index": step, "type": "USER_INPUT", "source": "USER_EXPLICIT",
            "content": text, "model": "gemini-3-pro"}),
            )
        };
        let taken = |n: u64| {
            [(step - 1, 14), (step + n, 17)].map(|(index, step_type)| Step { index, step_type })
        };
        let mut all = Vec::new();
        for number in 1..=5u32 {
            let mut steps = taken(0).to_vec();
            let mut rows = vec![user(step - 1, "do it")];
            match number {
                // A row after the stop that cannot be read.
                3 => rows.push(None),
                // One index twice: which came first cannot be said.
                4 => steps.push(Step {
                    index: step,
                    step_type: 14,
                }),
                // The person went on.
                5 => {
                    rows.push(user(step + 1, "and now this"));
                    steps.push(Step {
                        index: step + 1,
                        step_type: 14,
                    });
                }
                _ => {}
            }
            all.push(Stopped {
                conversation: conversation(number),
                steps,
                transcript: parse_rows(&rows, true).expect("rows"),
            });
        }
        let beat = json!({"format": app_antigravity::relay::document::BEAT_FORMAT, "pid": 7, "started_at": 1_767_225_000.0,
            "last_beat_at": 1_767_225_700.0, "version": "1"});
        let raw = beat.to_string();
        let file = app_antigravity::relay::document::BeatFile::Read(raw.as_bytes());
        Self {
            payload: payload(&case),
            case,
            now: Time::new(1_767_225_701.0).expect("time"),
            all,
            relay: app_antigravity::relay::document::relay_status(file, 1_767_225_701.0),
        }
    }

    pub fn relay(&self) -> Option<app_antigravity::relay::document::Identity> {
        self.relay.identity()
    }

    /// A question about the stop every one of them had.
    pub fn request(&self, at: usize) -> CheckRequest {
        let one = &self.all[at].conversation;
        CheckRequest {
            conversation: one.clone(),
            stop: Anchor {
                event: event(one, self.case["step"].as_u64().unwrap()),
                index: Sequence::new(self.case["step"].as_i64().unwrap()).unwrap(),
            },
            not_older_than: self.now,
        }
    }

    fn find(&self, wanted: &Conversation) -> Read<&Stopped> {
        let found = self.all.iter().find(|one| one.conversation == *wanted);
        found.ok_or(ReadFault::new(FaultKind::Unavailable, "no_conversation"))
    }

    fn look(&self, one: &Stopped) -> Look {
        let unread = |why| Look::Unread(ReadFault::new(FaultKind::Undetermined, why));
        let passed = |why| {
            Look::PassedOver(Box::new(PassedOver {
                reason: Reason::new(why),
                event: Answer::of(None, "not_said"),
                at: Answer::of(None, "not_said"),
                category: Answer::of(None, "not_said"),
            }))
        };
        let (error, user) = match latest_error(&one.steps) {
            // The person went on: the newest event is no failure any more.
            LatestError::Found(found) if found.latest_turn_index != Some(found.error_index) => {
                return passed("a_later_turn");
            }
            LatestError::Found(found) => (found.error_index, found.user_index),
            LatestError::NoError => return passed("no_error"),
            LatestError::Unknown => return unread("steps_have_no_order"),
        };
        let said = classify(&self.case, &self.payload);
        let end = StepTimes {
            completed_at: said.stopped_at,
            ..StepTimes::default()
        };
        let times = occurrence_times(Some(USER_AT), &end, self.now.seconds());
        let Some(identity) = time(times.identity_at) else {
            return unread("no_time");
        };
        let made = Occurrence::new(
            one.conversation.clone(),
            event(&one.conversation, error),
            Answer::of(
                user.and_then(|u| TurnId::read(P, event(&one.conversation, u).as_str())),
                "no_user_step",
            ),
            Position {
                history: HistoryId::of(one.conversation.id()),
                index: Sequence::new(error as i64).expect("step"),
            },
            identity,
            Answer::of(time(times.stopped_at), "not_said"),
        );
        match made.and_then(|made| failure(made, &said)) {
            Some(failure) => Look::Failure(Box::new(failure)),
            None => passed(said.reason.as_str()),
        }
    }

    fn one(&self, request: &CheckRequest) -> Read<Check> {
        let one = self.find(&request.conversation)?;
        let LatestError::Found(found) = latest_error(&one.steps) else {
            return Err(ReadFault::new(
                FaultKind::Undetermined,
                "steps_have_no_order",
            ));
        };
        let later = match user_input_after(&one.transcript, request.stop.index.get()) {
            None => Answer::of(None, "transcript_incomplete"),
            Some(rows) if rows.is_empty() => Answer::Known(Later::Nothing),
            Some(rows) => Answer::Known(
                if rows.values().flatten().any(|row| !row.markers.is_empty()) {
                    Later::Ours
                } else {
                    Later::Other
                },
            ),
        };
        let newest = found
            .latest_turn_index
            .map(|step| event(&one.conversation, step));
        Ok(Check {
            conversation: one.conversation.clone(),
            stop: request.stop.clone(),
            instance: Answer::of(None, "not_in_the_part"),
            history: Answer::Known(HistoryId::of(one.conversation.id())),
            account: Answer::of(None, "not_said"),
            pool: pool_of(one.transcript.conversation_pool),
            current: Answer::of(newest, "no_turn"),
            owner: match self.relay {
                RelayStatus::On(_) => Answer::Known(Ownership::Exact),
                RelayStatus::Off => Answer::Known(Ownership::Closed),
                RelayStatus::Stale => Answer::of(None, "relay_stale"),
            },
            running: Answer::of(
                app_antigravity::steps::is_idle_status(&json!("IDLE")).map(|idle| !idle),
                "no_status",
            ),
            later,
            app_continues: Answer::Known(false),
            task: TaskFacts {
                print: Answer::of(None, "not_said"),
                context_tokens: Answer::of(one.transcript.token_total, "not_said"),
            },
            view: View::Newest,
            observed_at: self.now,
        })
    }
}

impl Meter for Desktop {
    fn usage(&self, scope: &Scope, quota: &QuotaKey) -> Read<Usage> {
        if scope != self.all[0].conversation.scope() {
            return Err(ReadFault::new(FaultKind::Unavailable, "no_app"));
        }
        let body = json!({"command": {"data": {"groups": [{"buckets": [{"id": "gemini-5h", "window": "5h",
            "remaining_fraction": 0.5, "reset_time": "2027-01-01T00:00:00Z"}]}]}}});
        let pools = quota::parse_usage(body.to_string().as_bytes());
        let reading = match quota.pool.as_str() {
            "gemini" => &pools.gemini,
            _ => &pools.claude_gpt,
        };
        Ok(Usage {
            quota: quota.clone(),
            live: live(reading, self.now.seconds()),
            last_stop: Found::whole(Vec::new()),
            paid: Answer::of(None, "setting_not_readable"),
        })
    }
}

impl Reader for Desktop {
    fn discover(&self) -> Read<Found<Instance>> {
        Ok(Found::partial(Vec::new(), "not_in_the_part"))
    }
    fn probe(&self, instance: &Instance, _route: &RouteId) -> Read<Probe> {
        let here = instance.scope == *self.all[0].conversation.scope();
        Ok(Probe {
            build: Answer::of(None, "not_said"),
            evidence: vec![(
                RELAY,
                Answer::Known(here && self.relay.identity().is_some()),
            )],
            observed_at: self.now,
        })
    }
    fn list(&self, _scope: &Scope) -> Read<Found<Listing>> {
        Ok(Found::partial(Vec::new(), "not_in_the_part"))
    }
    fn scan(&self, scope: &Scope, _since: Time) -> Read<Found<Seen>> {
        let here = self
            .all
            .iter()
            .filter(|one| one.conversation.scope() == scope);
        let seen = here.map(|one| Seen {
            conversation: one.conversation.clone(),
            // Helper conversations are in files of their own, which this memory has none of.
            kind: Answer::Known(PERSONS),
            look: self.look(one),
        });
        Ok(Found::whole(seen.collect()))
    }
    fn check(&self, requests: &[CheckRequest]) -> Vec<Read<Check>> {
        requests.iter().map(|request| self.one(request)).collect()
    }
    fn history(&self, request: &HistoryRequest) -> Read<History> {
        let one = self.find(&request.conversation)?;
        if latest_error(&one.steps) == LatestError::Unknown {
            return Err(ReadFault::new(
                FaultKind::Undetermined,
                "steps_have_no_order",
            ));
        }
        let rows = user_input_after(&one.transcript, request.after.index.get());
        let message = |(step, row): (&u64, &Option<&delivery::UserInput>)| {
            let index = i64::try_from(*step).ok().and_then(Sequence::new);
            Message {
                turn: Answer::of(
                    TurnId::read(P, event(&one.conversation, *step).as_str()),
                    "no_id",
                ),
                position: Answer::of(
                    index.map(|index| Position {
                        history: HistoryId::of(one.conversation.id()),
                        index,
                    }),
                    "step_too_large",
                ),
                origin: Answer::Known(Origin::User),
                markers: row
                    .iter()
                    .flat_map(|row| &row.markers)
                    .filter_map(|m| Marker::read(P, m))
                    .collect(),
                client_id: None,
                starts_turn: Answer::Known(true),
            }
        };
        Ok(History {
            later: app_contract::error::Answer::of(None, "incomplete_turns"),
            conversation: one.conversation.clone(),
            messages: match rows {
                None => Found::partial(Vec::new(), "transcript_incomplete"),
                Some(rows) => Found::whole(rows.iter().map(message).collect()),
            },
            outcome: Answer::of(None, "not_asked"),
        })
    }
}

/// The kit over the finished part. What is absent here (sending, measuring) is declared so.
#[test]
fn the_part_passes_the_kit_through_a_reader_in_memory() {
    let desktop = Desktop::new();
    let answers = sender::answers(desktop.relay().expect("relay"), desktop.now.seconds());
    let quota = |pool| QuotaKey {
        owner: Answer::of(None, "not_said"),
        pool: PoolId::lit(pool),
    };
    let world = World {
        spec: &timed_spec(),
        edition: Edition::Standard,
        application: Application {
            reader: Some(&desktop),
            sender: Some(&desktop),
            meter: Some(&desktop),
            ..Application::default()
        },
        scope: desktop.all[0].conversation.scope().clone(),
        nowhere: Scope {
            surface: DESKTOP,
            root: SPEC.identities.root(&"0".repeat(64)).unwrap(),
        },
        since: Time::new(0.0).unwrap(),
        stopped: vec![desktop.request(0), desktop.request(1)],
        now: desktop.now,
        gaps: vec![desktop.request(2)],
        unclear: vec![desktop.request(3)],
        over: vec![desktop.request(4)],
        unreadable: vec![desktop.all[3].conversation.clone()],
        quotas: vec![quota("gemini")],
        // The reading has no window of that pool.
        unread_quotas: vec![quota("claude_gpt")],
        replies: sender::replies(&answers),
    };
    let faults: Vec<String> = run(&world).iter().map(ToString::to_string).collect();
    assert_eq!(faults, Vec::<String>::new());
    assert_eq!(errors::pool_for_model(Some("gemini-3-pro")), Pool::Gemini);
}
