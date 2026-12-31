mod fixtures;
use app_antigravity::{
    anchor::*,
    errors::Pool,
    quota::{self, Bucket, Pools, QuotaReason, Window},
    switching::Listed,
};
use serde_json::{Value, json};
const NOW: f64 = 1_000_000.0;
fn kind(v: &Value) -> Kind {
    if v == "slot" { Kind::Slot } else { Kind::Reset }
}
fn reason(v: &Value) -> Skip {
    match v.as_str().unwrap() {
        "running" => Skip::Running,
        "weekly" => Skip::Weekly,
        "paused" => Skip::Paused,
        "unreadable" => Skip::Unreadable,
        "home" => Skip::Home,
        "once" => Skip::Once,
        "folder" => Skip::Folder,
        "state" => Skip::State,
        "ceiling" => Skip::Ceiling,
        "near_limit" => Skip::NearLimit,
        _ => panic!("{v}"),
    }
}
fn word(s: Stamp) -> &'static str {
    match s {
        Stamp::Started => "started_at",
        Stamp::Fixed => "fixed_at",
        Stamp::SeenReset => "seen_reset",
        Stamp::SlotDone => "slot_done",
        Stamp::ResetDone => "reset_done",
        Stamp::RetryUntil => "retry_until",
        Stamp::Stopped => "stopped_at",
        Stamp::NextLook => "next_look",
        Stamp::Day => "day",
        Stamp::Count => "count",
    }
}
fn compare(w: Writes, c: &Value) {
    let stamps: Vec<_> = w.stamps.iter().map(|(s, a)| (word(*s), a)).collect();
    assert_eq!(json!(stamps), c["writes"], "{c}");
    let counts: Vec<_> = w
        .counts
        .iter()
        .map(|count| match count {
            Count::Skip(s) => s.as_str(),
            Count::Started => "started",
            Count::Fixed => "fixed",
            Count::Unfixed => "unfixed",
            Count::Failed => "failed",
            Count::TimedOut => "timed_out",
        })
        .collect();
    assert_eq!(json!(counts), c["counts"], "{c}");
}
fn compare_memory(memory: Memory, v: &Value) {
    let first=memory.first.map(|f|json!({"at":f.at as i64,"kind":if f.occasion.kind==Kind::Slot{"slot"}else{"reset"},"occasion":f.occasion.at})).unwrap_or(Value::Null);
    let held=memory.held.map(|h|json!({"kind":if h.occasion.kind==Kind::Slot{"slot"}else{"reset"},"occasion":h.occasion.at,"reason":h.reason.as_str().trim_start_matches("skip_"),"next_at":h.next_at as i64,"until":h.until as i64})).unwrap_or(Value::Null);
    // Python writes actual floats for these fields. Compare times as numbers.
    for key in ["at", "occasion"] {
        assert_eq!(first[key].as_f64(), v["first"][key].as_f64(), "{v}");
    }
    assert_eq!(first["kind"], v["first"]["kind"], "{v}");
    for key in ["occasion", "next_at", "until"] {
        assert_eq!(held[key].as_f64(), v["held"][key].as_f64(), "{v}");
    }
    for key in ["kind", "reason"] {
        assert_eq!(held[key], v["held"][key], "{v}");
    }
}
fn pools(kind: &str) -> Pools {
    let mut p = quota::unread(QuotaReason::LiveReading);
    let mut five = Bucket {
        id: "example-five".into(),
        window: Some(Window::FiveHours),
        disabled: false,
        fraction: true,
        remaining: Some(1.0),
        reset_at: None,
    };
    let mut week = Bucket {
        id: "example-week".into(),
        window: Some(Window::Weekly),
        disabled: false,
        fraction: true,
        remaining: Some(1.0),
        reset_at: None,
    };
    match kind {
        "running" => {
            five.remaining = Some(0.5);
            five.reset_at = Some(NOW + 1000.0)
        }
        "weekly" => {
            week.remaining = Some(0.0);
            week.reset_at = Some(NOW + 4000.0)
        }
        "weekly_unknown" => week.remaining = Some(0.0),
        "unreadable" => five.remaining = None,
        "amount" => {
            five.fraction = false;
            five.remaining = Some(2.0)
        }
        "fixed" => five.reset_at = Some(NOW + 18000.0),
        "too_far" => five.reset_at = Some(NOW + 18601.0),
        "fractional_late" => five.reset_at = Some(NOW + 18595.5),
        _ => {}
    }
    p.gemini.available = Some(!matches!(kind, "weekly" | "weekly_unknown"));
    p.gemini.buckets = vec![five, week];
    p
}
fn stored(v: &Value) -> Stored {
    Stored {
        started_at: v["started_at"].as_i64(),
        day: v["day"].as_i64(),
        count: v["count"].as_i64(),
        ..Stored::default()
    }
}
fn gate(v: &Value) -> GateFact {
    match v.as_bool() {
        Some(true) => GateFact::Yes,
        Some(false) => GateFact::No,
        None => GateFact::Unknown,
    }
}

#[test]
fn python_pool_anchor_decisions() {
    let all = fixtures::read(include_str!("golden/anchor.json"));
    let mut count = 0;
    let mut strict = 0;
    for c in all["holds"].as_array().unwrap() {
        count += 1;
        let mut m = Memory::default();
        let occ = Occasion {
            kind: kind(&c["kind"]),
            at: c["occasion"].as_i64().unwrap(),
        };
        let w = hold_or_finish(
            &mut m,
            occ,
            reason(&c["reason"]),
            NOW,
            c["next"].as_f64(),
            c["until"].as_f64(),
        );
        compare(w, c);
        compare_memory(m, &c["memory"]);
    }
    for c in all["attempts"].as_array().unwrap() {
        count += 1;
        let occ = Occasion {
            kind: kind(&c["kind"]),
            at: c["occasion"].as_i64().unwrap(),
        };
        let mut m = Memory {
            first: c["first"].as_f64().map(|at| First { at, occasion: occ }),
            ..Memory::default()
        };
        let p = pools(c["read"].as_str().unwrap());
        let read = if c["read"] == "pending" {
            Read::Pending
        } else {
            Read::Sample {
                at: NOW - c["age"].as_f64().unwrap(),
                pools: &p,
            }
        };
        let f = AttemptFacts {
            pool: Pool::Gemini,
            model: "gemini-example",
            now: NOW,
            occasion: occ,
            stored: stored(&c["stamps"]),
            stored_known: true,
            enabled: c["enabled"].as_bool(),
            observe_only: c["observe"].as_bool(),
            recent_switch: c["switch"]
                .as_f64()
                .map_or(ObservedTime::None, ObservedTime::At),
            paused_reset: c["pause"]
                .as_f64()
                .map_or(ObservedTime::None, ObservedTime::At),
            running: c["running"].as_bool(),
            version_safe: c["version"].as_bool(),
            read,
            listed: Some(if c["listed"] == true {
                Listed::Present
            } else {
                Listed::Absent
            }),
            folder_safe: gate(&c["folder"]),
            guard: gate(&c["guard"]),
        };
        let got = try_occasion(&mut m, &f);
        if c["strict"] == true {
            strict += 1;
            assert!(
                matches!(
                    got.action,
                    Action::Held | Action::Finished | Action::WaitReading
                ),
                "{c}"
            );
            continue;
        }
        assert_eq!(
            got.action == Action::Reserve,
            c["started"].as_bool().unwrap(),
            "{c}"
        );
        compare(got.writes, c);
        compare_memory(m, &c["memory"]);
    }
    for c in all["settlements"].as_array().unwrap() {
        count += 1;
        let i = &c["info"];
        let child = ChildEnd {
            started_at: i["started_at"].as_f64().unwrap(),
            finished_at: i["finished_at"].as_f64(),
            returncode: i["returncode"].as_i64().map(|n| n as i32),
            timed_out: i["timed_out"].as_bool(),
        };
        let p = pools(c["read"].as_str().unwrap());
        let read = c["age"].as_f64().map_or(Read::Pending, |age| Read::Sample {
            at: NOW - age,
            pools: &p,
        });
        let got = settle(Pool::Gemini, child, read, NOW);
        assert_eq!(got.is_some(), c["settled"].as_bool().unwrap(), "{c}");
        if let Some(w) = got {
            compare(w, c);
        }
    }
    for c in all["steps"].as_array().unwrap() {
        count += 1;
        let occ = Occasion {
            kind: Kind::Reset,
            at: NOW as i64 - 100,
        };
        let memory = Memory {
            first: c["first"].as_f64().map(|at| First { at, occasion: occ }),
            held: c["held"].as_str().map(|_| Held {
                occasion: occ,
                reason: Skip::Paused,
                next_at: c["next"].as_f64().unwrap(),
                until: c["until"].as_f64().unwrap(),
            }),
            learned: c["learned"].as_f64(),
        };
        let stored = Stored {
            occasion: Stamps {
                seen_reset: c["seen"].as_i64(),
                reset_done: c["done"].as_i64(),
                ..Stamps::default()
            },
            ..Stored::default()
        };
        let slot = c["slot"].as_i64();
        let options = if slot.is_some() {
            json!({"anchor_at_1":2})
        } else {
            json!({})
        };
        let zone = |_: i64, day: i32, _: i64| if day == 0 { slot } else { None };
        let got = step_pool(memory, stored, &options, NOW, false, &zone);
        let word = match got {
            Step::Try { occasion, first } => json!([
                "try",
                if occasion.kind == Kind::Slot {
                    "slot"
                } else {
                    "reset"
                },
                occasion.at,
                first.is_some()
            ]),
            Step::Finish(h) => json!(["finish", "reset", h.occasion.at, "paused"]),
            Step::Learn => json!(["learn"]),
            _ => Value::Null,
        };
        assert_eq!(word, c["expected"], "{c}");
    }
    println!("anchor: {count} cases, {strict} stricter projections");
}

#[test]
fn evening_a_pool_switch_already_started_the_window() {
    let mut m = Memory::default();
    let p = pools("idle");
    let occ = Occasion {
        kind: Kind::Slot,
        at: NOW as i64,
    };
    let f = AttemptFacts {
        pool: Pool::Gemini,
        model: "gemini-example",
        now: NOW,
        occasion: occ,
        stored: Stored::default(),
        stored_known: true,
        enabled: Some(true),
        observe_only: Some(false),
        recent_switch: ObservedTime::At(NOW - 1.0),
        paused_reset: ObservedTime::None,
        running: Some(false),
        version_safe: Some(true),
        read: Read::Sample { at: NOW, pools: &p },
        listed: Some(Listed::Present),
        folder_safe: GateFact::Yes,
        guard: GateFact::Yes,
    };
    let got = try_occasion(&mut m, &f);
    assert_eq!(got.action, Action::Finished);
    assert!(
        got.writes
            .stamps
            .contains(&(Stamp::Started, Some(NOW as i64 - 1)))
    );
    assert_eq!(
        running_on_pool(
            Pool::Gemini,
            Some(&[TurnOnPool {
                running: Some(true),
                pool: Pool::ClaudeGpt
            }])
        ),
        Some(false)
    );
    assert_eq!(
        running_on_pool(
            Pool::Gemini,
            Some(&[TurnOnPool {
                running: Some(true),
                pool: Pool::Unknown
            }])
        ),
        None
    );
}

fn attempt<'a>(now: f64, occasion: Occasion, p: &'a Pools) -> AttemptFacts<'a> {
    AttemptFacts {
        pool: Pool::Gemini,
        model: "gemini-example",
        now,
        occasion,
        stored: Stored::default(),
        stored_known: true,
        enabled: Some(true),
        observe_only: Some(false),
        recent_switch: ObservedTime::None,
        paused_reset: ObservedTime::None,
        running: Some(false),
        version_safe: Some(true),
        read: Read::Sample { at: now, pools: p },
        listed: Some(Listed::Present),
        folder_safe: GateFact::Yes,
        guard: GateFact::Yes,
    }
}

#[test]
fn a_window_named_twice_is_idle_only_when_both_say_so() {
    let occ = Occasion {
        kind: Kind::Reset,
        at: NOW as i64 - 100,
    };
    let look = |p: &Pools| {
        let mut m = Memory {
            first: Some(First {
                at: NOW - STEADY_GAP,
                occasion: occ,
            }),
            ..Memory::default()
        };
        try_occasion(&mut m, &attempt(NOW, occ, p)).action
    };
    let plain = pools("idle");
    assert_eq!(look(&plain), Action::Reserve);
    let twice = |window: usize, change: fn(&mut Bucket)| {
        let mut p = plain.clone();
        let mut other = p.gemini.buckets[window].clone();
        change(&mut other);
        p.gemini.buckets.insert(0, other);
        look(&p)
    };
    assert_eq!(twice(0, |_| {}), Action::Reserve);
    assert_eq!(twice(1, |b| b.remaining = Some(0.4)), Action::Reserve);
    type Change = fn(&mut Bucket);
    let refused: [(usize, Change); 7] = [
        (0, |b| b.remaining = Some(0.0)),
        (0, |b| b.remaining = Some(0.9)),
        (0, |b| b.reset_at = Some(NOW + 900.0)),
        (0, |b| b.disabled = true),
        (0, |b| b.fraction = false),
        (1, |b| b.remaining = Some(0.0)),
        (1, |b| b.disabled = true),
    ];
    for (n, (window, change)) in refused.into_iter().enumerate() {
        assert_ne!(twice(window, change), Action::Reserve, "{n}");
    }
    for available in [None, Some(false)] {
        let mut p = plain.clone();
        p.gemini.available = available;
        assert_ne!(look(&p), Action::Reserve, "{available:?}");
    }
}

#[test]
fn a_first_look_from_before_the_pc_slept_does_not_start_a_window_days_later() {
    let p = pools("idle");
    for (kind, days) in [(Kind::Slot, 3.0), (Kind::Reset, 3.0), (Kind::Slot, 0.0)] {
        let occ = Occasion {
            kind,
            at: NOW as i64,
        };
        let mut m = Memory::default();
        assert_eq!(
            try_occasion(&mut m, &attempt(NOW, occ, &p)).action,
            Action::WaitSecond
        );
        let later = NOW + days * DAY + STEADY_GAP;
        let got = try_occasion(&mut m, &attempt(later, occ, &p));
        let expected = match (kind, days > 0.0) {
            (_, false) => Action::Reserve,
            // The time of day is over.
            (Kind::Slot, true) => Action::Finished,
            // Still wanted after a reset, from two looks of its own.
            (Kind::Reset, true) => Action::WaitSecond,
        };
        assert_eq!(got.action, expected, "{kind:?} {days}");
        if expected == Action::Finished {
            assert!(got.writes.stamps.contains(&(Stamp::SlotDone, Some(occ.at))));
        }
        if expected == Action::WaitSecond {
            assert_eq!(
                try_occasion(&mut m, &attempt(later + STEADY_GAP, occ, &p)).action,
                Action::Reserve
            );
        }
    }
}

#[test]
fn evening_two_positive_readings_and_durable_reservation_precede_launch() {
    let p = pools("idle");
    let occ = Occasion {
        kind: Kind::Reset,
        at: NOW as i64 - 100,
    };
    let mut m = Memory::default();
    let mut f = AttemptFacts {
        pool: Pool::Gemini,
        model: "gemini-example",
        now: NOW,
        occasion: occ,
        stored: Stored::default(),
        stored_known: true,
        enabled: Some(true),
        observe_only: Some(false),
        recent_switch: ObservedTime::None,
        paused_reset: ObservedTime::None,
        running: Some(false),
        version_safe: Some(true),
        read: Read::Sample { at: NOW, pools: &p },
        listed: None,
        folder_safe: GateFact::NotAsked,
        guard: GateFact::NotAsked,
    };
    assert_eq!(try_occasion(&mut m, &f).action, Action::WaitSecond);
    f.now += 300.0;
    f.read = Read::Sample {
        at: f.now,
        pools: &p,
    };
    assert_eq!(try_occasion(&mut m, &f).action, Action::ListModel);
    f.listed = Some(Listed::Present);
    assert_eq!(try_occasion(&mut m, &f).action, Action::PrepareFolder);
    f.folder_safe = GateFact::Yes;
    assert_eq!(try_occasion(&mut m, &f).action, Action::EnterGuard);
    f.guard = GateFact::Yes;
    let got = try_occasion(&mut m, &f);
    assert_eq!(got.action, Action::Reserve);
    assert!(
        got.writes
            .stamps
            .contains(&(Stamp::Started, Some(f.now as i64)))
    );
    assert!(got.writes.stamps.contains(&(Stamp::Count, Some(1))));
    f.stored.started_at = Some(f.now as i64);
    assert_eq!(try_occasion(&mut m, &f).action, Action::Finished);
    assert_eq!(
        learn_reset(&mut m, NOW, true, Some(NOW as i64 + 500)).stamps,
        vec![(Stamp::SeenReset, Some(NOW as i64 + 500))]
    );
}
