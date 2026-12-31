//! Missing evidence is carried as such through the additional routes.
use app_antigravity::{
    compactdone, keepgoing, longtext, parallel, parent::Telling, plan::Plan,
    settings::QueuedDelivery, steer, subagent, turns::End,
};

const A: &str = "00000000-0000-4000-8000-000000000001";
const B: &str = "00000000-0000-4000-8000-000000000002";

#[test]
fn keepgoing_unreadable_facts() {
    let state = keepgoing::State {
        conversation: A,
        count: 5,
        used: 0,
        claimed_through: None,
        deadline: keepgoing::Deadline::None,
        stopped: None,
    };
    let f = || keepgoing::Facts {
        conversation: A,
        enabled: Some(true),
        conversation_enabled: Some(true),
        person_wrote: Some(false),
        end: End::Completed,
        ordinal: Some(10),
        ended_at: Some(100.0),
        now: 160.0,
        progress: Some(true),
        plan: &Plan::Absent,
        measured: keepgoing::Measurement::Passed,
        clear: Some(true),
    };
    for facts in [
        keepgoing::Facts {
            ordinal: None,
            ..f()
        },
        keepgoing::Facts {
            ended_at: None,
            ..f()
        },
        keepgoing::Facts {
            now: f64::NAN,
            ..f()
        },
        keepgoing::Facts {
            progress: None,
            ..f()
        },
        keepgoing::Facts {
            measured: keepgoing::Measurement::Unknown,
            ..f()
        },
        keepgoing::Facts { clear: None, ..f() },
    ] {
        assert_eq!(
            keepgoing::decide(state.clone(), &facts),
            (keepgoing::Decision::Unknown, state.clone())
        );
    }
    assert_eq!(
        keepgoing::decide(
            keepgoing::State {
                deadline: keepgoing::Deadline::Unknown,
                ..state
            },
            &f()
        )
        .0,
        keepgoing::Decision::Unknown
    );
}

#[test]
fn subagent_unreadable_facts() {
    let child = [subagent::Child {
        id: B,
        parent: Some(A),
        ordinal: Some(5),
        end: End::Failed,
        category: None,
    }];
    let f = || subagent::Facts {
        parent: A,
        telling: Telling::Now,
        enabled: Some(true),
        conversation_enabled: Some(true),
        person_wrote: Some(false),
        clear: Some(true),
        parent_end: End::Completed,
        parent_ordinal: Some(10),
        parent_ended_at: Some(100.0),
        now: 160.0,
        recovery_words: None,
        measured: subagent::Measurement::Passed,
        children: Some(&child),
    };
    let mut state = subagent::State {
        parent: A.to_owned(),
        ..subagent::State::default()
    };
    for facts in [
        subagent::Facts {
            enabled: None,
            ..f()
        },
        subagent::Facts {
            conversation_enabled: None,
            ..f()
        },
        subagent::Facts {
            person_wrote: None,
            ..f()
        },
        subagent::Facts { clear: None, ..f() },
        subagent::Facts {
            parent_end: End::Unknown,
            ..f()
        },
        subagent::Facts {
            parent_ordinal: None,
            ..f()
        },
        subagent::Facts {
            parent_ended_at: None,
            ..f()
        },
        subagent::Facts {
            now: f64::NAN,
            ..f()
        },
        subagent::Facts {
            measured: subagent::Measurement::Unknown,
            ..f()
        },
        subagent::Facts {
            children: None,
            ..f()
        },
    ] {
        assert_eq!(
            subagent::decide(&mut state, &facts),
            subagent::Decision::Unknown
        );
        assert!(state.told.is_empty());
    }
    let unknown = [subagent::Child {
        parent: None,
        ..child[0]
    }];
    assert_eq!(
        subagent::decide(
            &mut state,
            &subagent::Facts {
                children: Some(&unknown),
                ..f()
            }
        ),
        subagent::Decision::Unknown
    );
}

#[test]
fn parallel_unreadable_budget_and_candidate() {
    let a = parallel::Waiting {
        id: "a",
        conversation: A,
        clear: Some(true),
        pace: Some(true),
        conversation_left: Some(5),
    };
    let b = parallel::Waiting {
        id: "b",
        conversation: B,
        ..a
    };
    let budget = parallel::Budget {
        daily_left: Some(10),
        pace_left: Some(10),
        parallel_left: Some(10),
    };
    for unknown in [
        parallel::Budget {
            daily_left: None,
            ..budget
        },
        parallel::Budget {
            pace_left: None,
            ..budget
        },
        parallel::Budget {
            parallel_left: None,
            ..budget
        },
    ] {
        assert_eq!(
            parallel::partition(Some(true), Some(2), Some(&[]), &[a, b], unknown).records,
            [
                ("a", parallel::Gate::Unknown),
                ("b", parallel::Gate::Unknown)
            ]
        );
    }
    for unknown in [
        parallel::Waiting { clear: None, ..a },
        parallel::Waiting { pace: None, ..a },
        parallel::Waiting {
            conversation_left: None,
            ..a
        },
    ] {
        assert_eq!(
            parallel::partition(Some(true), Some(2), Some(&[]), &[unknown, b], budget).records,
            [
                ("a", parallel::Gate::Unknown),
                ("b", parallel::Gate::Start { pooled: true })
            ]
        );
    }
}

#[test]
fn longtext_unreadable_facts() {
    let program: Vec<_> = "C:\\Example\\agentapi.exe".encode_utf16().collect();
    let launch = longtext::Launch {
        program: &program,
        prefix: &[],
        conversation: A,
        model: None,
    };
    let f = || longtext::Facts {
        words: Some("Example"),
        longer: Some(true),
        valid_content: Some(true),
        marker: Some("[antigravity-auto-resume:0000000000000000]"),
        launch: Some(&launch),
        request_bytes: Some(1000),
    };
    for facts in [
        longtext::Facts { words: None, ..f() },
        longtext::Facts {
            longer: None,
            ..f()
        },
        longtext::Facts {
            valid_content: None,
            ..f()
        },
        longtext::Facts {
            marker: None,
            ..f()
        },
        longtext::Facts {
            launch: None,
            ..f()
        },
        longtext::Facts {
            request_bytes: None,
            ..f()
        },
    ] {
        assert_eq!(longtext::check(&facts), longtext::Decision::Unknown);
    }
    assert_eq!(
        longtext::waiting(Some("Example"), Some(true), None),
        longtext::Waiting::Unknown
    );
}

#[test]
fn steer_unreadable_facts() {
    let request = steer::Request {
        conversation: A,
        turn: 7,
        written_at: 100.0,
        state: steer::State::Requested,
    };
    let f = || steer::Facts {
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
        newer_input: Some(false),
        valid_words: Some(true),
        clear: Some(true),
    };
    for facts in [
        steer::Facts {
            enabled: None,
            ..f()
        },
        steer::Facts {
            queue_enabled: None,
            ..f()
        },
        steer::Facts {
            conversation_enabled: None,
            ..f()
        },
        steer::Facts {
            app_holds: None,
            ..f()
        },
        steer::Facts {
            end: End::Unknown,
            ..f()
        },
        steer::Facts { turn: None, ..f() },
        steer::Facts {
            started_at: None,
            ..f()
        },
        steer::Facts {
            phase: steer::Phase::Unknown,
            ..f()
        },
        steer::Facts {
            setting: QueuedDelivery::Unknown,
            ..f()
        },
        steer::Facts {
            newer_input: None,
            ..f()
        },
        steer::Facts {
            valid_words: None,
            ..f()
        },
        steer::Facts { clear: None, ..f() },
    ] {
        assert_eq!(
            steer::decide(&request, &facts),
            (steer::Decision::Unknown, steer::State::Requested)
        );
    }
    assert_eq!(
        steer::decide(
            &request,
            &steer::Facts {
                phase: steer::Phase::Answer,
                wait_acknowledged: None,
                ..f()
            }
        )
        .0,
        steer::Decision::ExplainWait
    );
    assert_eq!(steer::request_limit(None, Some(0), Some(false)), None);
    assert_eq!(steer::request_limit(Some(0), None, Some(false)), None);
    assert_eq!(steer::request_limit(Some(0), Some(0), None), None);
}

#[test]
fn compaction_unreadable_facts() {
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
    let f = || compactdone::Facts {
        conversation: A,
        enabled: Some(true),
        conversation_enabled: Some(true),
        person_wrote: Some(false),
        now: 200.0,
        look: compactdone::Look::Found(c),
        clear: Some(true),
    };
    for facts in [
        compactdone::Facts {
            enabled: None,
            ..f()
        },
        compactdone::Facts {
            conversation_enabled: None,
            ..f()
        },
        compactdone::Facts {
            person_wrote: None,
            ..f()
        },
        compactdone::Facts {
            now: f64::NAN,
            ..f()
        },
        compactdone::Facts {
            look: compactdone::Look::Unknown,
            ..f()
        },
        compactdone::Facts { clear: None, ..f() },
    ] {
        assert_eq!(
            compactdone::decide(state, &facts),
            (compactdone::Decision::Unknown, state)
        );
    }
    for unknown in [
        compactdone::Compaction {
            user_step: None,
            ..c
        },
        compactdone::Compaction {
            previous_failure: None,
            ..c
        },
        compactdone::Compaction {
            checkpoint: None,
            ..c
        },
        compactdone::Compaction {
            checkpoint_type: None,
            ..c
        },
        compactdone::Compaction {
            latest_step: None,
            ..c
        },
        compactdone::Compaction {
            latest_user: None,
            ..c
        },
        compactdone::Compaction {
            only_compacted: None,
            ..c
        },
        compactdone::Compaction {
            person_compacted: None,
            ..c
        },
        compactdone::Compaction {
            end: End::Unknown,
            ..c
        },
        compactdone::Compaction { idle: None, ..c },
        compactdone::Compaction {
            termination_reason: None,
            ..c
        },
        compactdone::Compaction {
            started_at: None,
            end: End::Running,
            ..c
        },
    ] {
        assert_eq!(
            compactdone::decide(
                state,
                &compactdone::Facts {
                    look: compactdone::Look::Found(unknown),
                    ..f()
                }
            ),
            (compactdone::Decision::Unknown, state)
        );
    }
    assert_eq!(
        compactdone::decide(
            compactdone::State {
                taken_at: None,
                ..state
            },
            &f()
        )
        .0,
        compactdone::Decision::Unknown
    );
}
