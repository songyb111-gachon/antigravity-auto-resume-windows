//! The two answers enter one claim, including when one route only changes the other one's words or schedule.
use app_antigravity::{
    compactdone, keepgoing, longtext,
    messages::{
        self,
        advanced::{self, Choice, Feature, Offer},
    },
    parallel,
    parent::Telling,
    plan::{Plan, Status},
    settings::QueuedDelivery,
    steer, subagent,
    turns::End,
};

const A: &str = "00000000-0000-4000-8000-000000000001";
const B: &str = "00000000-0000-4000-8000-000000000002";

fn offer(feature: Feature, ready: bool) -> Offer<'static> {
    Offer {
        feature,
        conversation: A,
        ready: Some(ready),
    }
}
fn gates() -> advanced::Facts {
    advanced::Facts {
        clear: Some(true),
        same_event: Some(true),
        merged_words_valid: Some(true),
    }
}

#[test]
fn keepgoing_and_child_notice_share_the_claim() {
    let plan = Plan::Steps(vec![Status::Pending]);
    let kept = keepgoing::State {
        conversation: A,
        count: 3,
        used: 0,
        claimed_through: None,
        stopped: None,
    };
    let turn = keepgoing::Facts {
        conversation: A,
        enabled: Some(true),
        conversation_enabled: Some(true),
        end: End::Completed,
        ordinal: Some(10),
        ended_at: Some(100.0),
        now: 160.0,
        progress: Some(true),
        plan: &plan,
        measured: keepgoing::Measurement::Passed,
        clear: Some(true),
    };
    let mut children = subagent::State {
        parent: A.to_owned(),
        ..subagent::State::default()
    };
    let child = [subagent::Child {
        id: B,
        parent: Some(A),
        ordinal: Some(5),
        end: End::Failed,
        category: None,
    }];
    let facts = subagent::Facts {
        parent: A,
        telling: Telling::Now,
        enabled: Some(true),
        conversation_enabled: Some(true),
        clear: Some(true),
        parent_end: End::Completed,
        parent_ordinal: Some(10),
        parent_ended_at: Some(100.0),
        now: 160.0,
        carrier: None,
        measured: subagent::Measurement::Passed,
        children: Some(&child),
    };
    let (decision, reserved) = keepgoing::decide(kept, &turn);
    assert!(matches!(
        subagent::decide(&mut children, &facts),
        subagent::Decision::Offer(_)
    ));
    assert_eq!(
        advanced::choose(
            offer(
                Feature::KeepGoing,
                decision == keepgoing::Decision::Continue(10)
            ),
            offer(Feature::Subagent, true),
            gates()
        ),
        Choice::Merged {
            primary: Feature::KeepGoing
        }
    );
    let with = subagent::Facts {
        carrier: Some(keepgoing::WORDS),
        ..facts
    };
    let subagent::Decision::Offer(joined) = subagent::decide(&mut children, &with) else {
        panic!("no lines with it");
    };
    assert!(joined.words.starts_with(keepgoing::WORDS));
    assert!(joined.words.contains(B));
    assert!(subagent::committed(
        &mut children,
        &joined,
        A,
        10,
        Some(&joined.words)
    ));
    assert_eq!(
        keepgoing::decide(reserved, &turn).0,
        keepgoing::Decision::Wait
    );
    let own = subagent::Facts {
        carrier: None,
        ..with
    };
    assert_eq!(
        subagent::decide(&mut children, &own),
        subagent::Decision::NoFailures
    );
}

/// Whatever goes on by itself takes the lines along: right after a stop or long after a good end, and with no
/// measured route of the lines' own.
#[test]
fn every_automatic_continuation_takes_the_child_lines() {
    let child = [subagent::Child {
        id: B,
        parent: Some(A),
        ordinal: Some(5),
        end: End::Failed,
        category: None,
    }];
    for primary in [
        Feature::KeepGoing,
        Feature::CompactDone,
        Feature::Recovery,
        Feature::WrapUp,
        Feature::PoolSwitch,
        Feature::Capacity,
    ] {
        assert_eq!(
            advanced::rule(primary, Feature::Subagent),
            advanced::Rule::Merge(primary)
        );
        for parent_end in [End::Completed, End::Failed] {
            let mut state = subagent::State {
                parent: A.to_owned(),
                ..subagent::State::default()
            };
            let facts = subagent::Facts {
                parent: A,
                telling: Telling::Now,
                enabled: Some(true),
                conversation_enabled: Some(true),
                clear: Some(true),
                parent_end,
                parent_ordinal: Some(10),
                parent_ended_at: Some(100.0),
                now: 7_300.0,
                carrier: Some("Example words."),
                measured: subagent::Measurement::Failed,
                children: Some(&child),
            };
            let subagent::Decision::Offer(joined) = subagent::decide(&mut state, &facts) else {
                panic!("{primary:?} {parent_end:?}");
            };
            assert!(joined.words.starts_with("Example words.\n\n"));
            assert!(subagent::committed(
                &mut state,
                &joined,
                A,
                10,
                Some(&joined.words)
            ));
            assert_eq!(state.followed_through, None);
            assert_eq!(
                subagent::decide(&mut state, &facts),
                subagent::Decision::NoFailures
            );
        }
    }
}

#[test]
fn long_queue_text_and_parallel_reserve_the_same_send() {
    let program: Vec<_> = "C:\\Example\\agentapi.exe".encode_utf16().collect();
    let launch = longtext::Launch {
        program: &program,
        prefix: &[],
        conversation: A,
        model: None,
    };
    let words = "x".repeat(29_956);
    let text = longtext::check(&longtext::Facts {
        words: Some(&words),
        longer: Some(true),
        valid_content: Some(true),
        marker: Some("[antigravity-auto-resume:0000000000000000]"),
        launch: Some(&launch),
        request_bytes: Some(31_000),
    });
    assert!(matches!(text, longtext::Decision::Accept { .. }));
    assert_eq!(
        advanced::choose(
            offer(Feature::LongText, true),
            offer(Feature::Queue, true),
            gates()
        ),
        Choice::Modified {
            send: Feature::Queue,
            by: Feature::LongText
        }
    );
    assert_eq!(
        advanced::choose(
            offer(Feature::Parallel, true),
            offer(Feature::Queue, true),
            gates()
        ),
        Choice::Modified {
            send: Feature::Queue,
            by: Feature::Parallel
        }
    );
    let row = |id, conversation| parallel::Waiting {
        id,
        conversation,
        clear: Some(true),
        pace: Some(true),
        conversation_left: Some(5),
    };
    let sends = [row("queued", A), row("second-queued", A), row("reset", B)];
    let partition = parallel::partition(
        Some(true),
        Some(2),
        Some(&[]),
        &sends,
        parallel::Budget {
            daily_left: Some(2),
            pace_left: Some(2),
            parallel_left: Some(2),
        },
    );
    assert_eq!(
        partition.records,
        [
            ("queued", parallel::Gate::Start { pooled: true }),
            ("second-queued", parallel::Gate::Conversation),
            ("reset", parallel::Gate::Start { pooled: true })
        ]
    );
}

#[test]
fn compact_recovery_holds_the_chat_until_its_claim_ends() {
    let state = compactdone::State {
        conversation: A,
        failure: 10,
        cause: compactdone::Cause::ContextWindow,
        taken_at: Some(100.0),
        claimed_compaction: None,
        ended: None,
    };
    let c = compactdone::Compaction {
        user_step: Some(11),
        previous_failure: Some(10),
        checkpoint: Some(12),
        checkpoint_type: Some(23),
        latest_step: Some(12),
        latest_user: Some(11),
        only_compacted: Some(true),
        person_compacted: Some(true),
        end: End::Completed,
        idle: Some(true),
        termination_reason: Some(9),
        started_at: Some(101.0),
    };
    let facts = compactdone::Facts {
        conversation: A,
        enabled: Some(true),
        conversation_enabled: Some(true),
        person_wrote: Some(false),
        now: 200.0,
        look: compactdone::Look::Found(c),
        clear: Some(true),
    };
    let (decision, next) = compactdone::decide(state, &facts);
    assert_eq!(decision, compactdone::Decision::Continue(12));
    assert_eq!(
        advanced::choose(
            offer(Feature::CompactDone, true),
            offer(Feature::Chat, true),
            gates()
        ),
        Choice::One(Feature::CompactDone)
    );
    assert_eq!(
        messages::send_priority(messages::Source::Chat, Some(true), Some(false)),
        messages::Order::Later
    );
    assert_eq!(
        compactdone::decide(next, &facts).0,
        compactdone::Decision::AlreadyClaimed
    );
    assert_eq!(
        messages::send_priority(messages::Source::Chat, Some(false), Some(false)),
        messages::Order::First
    );
}

#[test]
fn a_steer_claim_holds_the_wrapup_and_cannot_be_repeated() {
    let mut request = steer::Request {
        conversation: A,
        turn: 7,
        written_at: 100.0,
        state: steer::State::Requested,
    };
    let facts = steer::Facts {
        conversation: A,
        now: 110.0,
        enabled: Some(true),
        queue_enabled: Some(true),
        conversation_enabled: Some(true),
        app_holds: Some(true),
        end: End::Running,
        turn: Some(7),
        started_at: Some(99.0),
        phase: steer::Phase::Tool,
        setting: QueuedDelivery::NextInvocation,
        wait_acknowledged: None,
        valid_words: Some(true),
        clear: Some(true),
    };
    let (decision, claim) = steer::decide(&request, &facts);
    assert_eq!(
        decision,
        steer::Decision::Submit(steer::Timing::AfterCurrentTool)
    );
    assert_eq!(
        advanced::choose(
            offer(Feature::Steer, true),
            offer(Feature::WrapUp, true),
            gates()
        ),
        Choice::One(Feature::Steer)
    );
    request.state = claim;
    assert_eq!(
        advanced::choose(
            offer(Feature::Steer, false),
            offer(Feature::WrapUp, true),
            advanced::Facts {
                clear: Some(false),
                ..gates()
            }
        ),
        Choice::Held
    );
    request.state = steer::settled(claim, steer::Evidence::Unknown);
    assert_eq!(steer::decide(&request, &facts).0, steer::Decision::Finished);
}
