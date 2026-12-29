//! Ordinary evenings from the files to the answer, and the readers of one fact against each other. By an independent
//! reviewer of this crate; the ordinary cases beside each stricter answer were added with it.
mod evening_world;
use app_antigravity::{
    delivery::{check_marker_in_transcript, delivery_rows, user_input_after},
    listing::{is_running, projection_agrees},
    passed::Skip,
    quota::{Pools, QuotaReason, parse_usage, unread},
    readiness::{
        Basis, Client, CreditGuard, Live, Quota, Readiness, Reason, StopKind, compat::Verdict,
        desktop_loaded, readiness,
    },
    relay::{
        Outcome,
        crash::{Aftermath, Traces, aftermath},
        document::{BEAT_FORMAT, BeatFile, may_beat, relay_status},
        watcher::withdraw,
        worker::Created,
    },
};
use evening_world::*;
use serde_json::json;

const HOUR: f64 = 3600.0;
const GEMINI: &str = "gemini-4-hydrogen-low";
const CLAUDE: &str = "claude-sample";

fn reading(gemini: f64, other: f64) -> Pools {
    let pool = |id: &str, left: f64| {
        json!([{"id": format!("{id}-5h"), "window": "5h", "remaining_fraction": 1, "reset_time": iso(EVENING + 5.0 * HOUR)},
               {"id": format!("{id}-weekly"), "window": "weekly", "remaining_fraction": left,
                "reset_time": iso(EVENING + 40.0 * HOUR)}])
    };
    let raw = json!({"status": "SUCCESS", "command": {"data": {"groups": [
        {"name": "Gemini", "buckets": pool("gemini", gemini)}, {"name": "Claude and GPT", "buckets": pool("3p", other)}]}}});
    parse_usage(raw.to_string().as_bytes())
}
/// The whole answer for the newest stop of `all[0]`, with Antigravity open and its relay beating.
fn offered(all: &[&World], now: f64, live: Option<(f64, &Pools)>, detected: f64) -> Readiness {
    let judged = all[0].judged(now).expect("an error step");
    let Ok(record) = &judged.verdict else {
        panic!("passed over: {:?}", judged.verdict);
    };
    let beat = json!({"format": BEAT_FORMAT, "pid": 7, "started_at": now - 60.0, "last_beat_at": now - 1.0}).to_string();
    let relay = relay_status(BeatFile::Read(beat.as_bytes()), now);
    let run = relay.identity();
    let (pools, newest) = usage(all, live.map(|l| l.1), now);
    let limit = record.classified.reset_at.is_some();
    readiness(
        Client::Desktop {
            home_found: true,
            relay: &relay,
            verdict: Verdict::Compatible,
        },
        desktop_loaded(&relay, run, Some(all[0].idle()), run, Some(false)),
        &Quota {
            stop: if limit {
                StopKind::UsageLimit
            } else {
                StopKind::Temporary
            },
            blocked_pool: record.classified.blocked_pool,
            conversation_pool: record.classified.conversation_pool,
            pools: Some(&pools),
            credits: CreditGuard::AfterResetOnly,
            live: Some(live.map_or(
                Live {
                    age: None,
                    pools: None,
                },
                |(age, p)| Live {
                    age: Some(age),
                    pools: Some(p),
                },
            )),
            newest_stop: newest,
            detected_at: Some(detected),
            failed_at: Some(record.completed_at),
            now,
            requires_live: false,
        },
    )
}
const OPEN: Readiness = Readiness::Offered(Basis::AfterReset);
const SPENT: Readiness = Readiness::Held(Reason::UsageUnavailable);

// ---- ordinary evenings

#[test]
fn evening_a_limit_with_the_app_open() {
    // Five hours and a week are one shape: the error does not name its window.
    for wait in [3.0 * HOUR, 40.0 * HOUR] {
        let (at, reset) = (EVENING, EVENING + wait);
        let w = World::new(&[
            (at - 900.0, None),
            (at, Some(Error::Limit(GEMINI, reset, true))),
        ]);
        let missing = unread(QuotaReason::AgyMissing);
        assert_eq!(offered(&[&w], reset - 1.0, None, at + 5.0), SPENT);
        // No `agy`, no reading yet, an unreadable one, and one that says there is quota.
        assert_eq!(offered(&[&w], reset + 30.0, None, at + 5.0), OPEN);
        assert_eq!(
            offered(&[&w], reset + 30.0, Some((5.0, &missing)), at + 5.0),
            OPEN
        );
        let bad = unread(QuotaReason::AgyOutputUnreadable);
        assert_eq!(
            offered(&[&w], reset + 30.0, Some((5.0, &bad)), at + 5.0),
            OPEN
        );
        assert_eq!(
            offered(
                &[&w],
                reset + 30.0,
                Some((5.0, &reading(0.9, 0.0))),
                at + 5.0
            ),
            Readiness::Offered(Basis::LiveReading)
        );
        assert!(w.still(reset + 30.0));
        // Asleep across the reset and long after it.
        assert_eq!(offered(&[&w], reset + 9.0 * HOUR, None, at + 5.0), OPEN);
    }
}

#[test]
fn evening_two_pools_one_empty() {
    let reset = EVENING + 40.0 * HOUR;
    let gemini = World::new(&[(EVENING, Some(Error::Limit(GEMINI, reset, true)))]);
    let claude = World::new(&[(
        EVENING + 60.0,
        Some(Error::Limit(CLAUDE, EVENING + 2.0 * HOUR, true)),
    )]);
    let now = EVENING + 3.0 * HOUR;
    assert_eq!(offered(&[&gemini, &claude], now, None, EVENING), SPENT);
    assert_eq!(offered(&[&claude, &gemini], now, None, EVENING), OPEN);
}

#[test]
fn evening_a_stop_on_the_first_message() {
    let reset = EVENING + HOUR;
    let w = World::new(&[(EVENING, Some(Error::Limit(GEMINI, reset, true)))]);
    assert_eq!(offered(&[&w], reset + 5.0, None, EVENING), OPEN);
    assert!(w.still(reset + 5.0));
    // Our continuation arrives behind it, once.
    let mut after = w.clone();
    after.turn(reset + 10.0, &format!("Go on. {MARK}"), None);
    let lines = after.transcript().expect("a transcript");
    assert_eq!(check_marker_in_transcript(&lines, MARK, 1), Some(true));
    let rows = delivery_rows(ID, MARK, &lines, &after.native(), 1).expect("rows");
    assert_eq!((rows.len(), rows[0].before_user_work), (1, Some(false)));
    assert!(!after.still(reset + 20.0));
}

#[test]
fn evening_the_person_or_the_app_went_on() {
    let reset = EVENING + HOUR;
    let limit = Some(Error::Limit(GEMINI, reset, true));
    let mut w = World::new(&[(EVENING, limit), (reset + 60.0, None)]);
    assert_eq!(
        w.judged(reset + 90.0).unwrap().verdict.unwrap_err().skip,
        Skip::NewerTurn
    );
    // The same from the database alone, while transcript and summary still lag (test map, item 4).
    (w.transcript_lag, w.summary_lag) = (2, 2);
    w.summary[2] = Some(1);
    assert_eq!(
        w.judged(reset + 90.0).unwrap().verdict.unwrap_err().skip,
        Skip::NewerTurn
    );
    assert!(!w.still(reset + 90.0));
    // A temporary error, then a good turn.
    let w = World::new(&[
        (EVENING, Some(Error::Server(GEMINI))),
        (EVENING + 60.0, None),
    ]);
    assert_eq!(
        w.judged(EVENING + 90.0).unwrap().verdict.unwrap_err().skip,
        Skip::NewerTurn
    );
}

#[test]
fn evening_a_temporary_error_needs_a_reading_from_after_it() {
    let w = World::new(&[(EVENING, Some(Error::Server(GEMINI)))]);
    let (now, good) = (EVENING + 40.0, reading(0.5, 0.0));
    let unknown = Readiness::Held(Reason::UsageUnknown);
    assert_eq!(offered(&[&w], now, None, EVENING + 3.0), unknown);
    assert_eq!(
        offered(&[&w], now, Some((60.0, &good)), EVENING + 3.0),
        unknown
    );
    assert_eq!(
        offered(&[&w], now, Some((10.0, &good)), EVENING + 3.0),
        Readiness::Offered(Basis::LiveReading)
    );
    assert_eq!(
        offered(&[&w], now, Some((10.0, &reading(0.0, 1.0))), EVENING + 3.0),
        SPENT
    );
}

// ---- where the readers once disagreed

/// Every reset any of the stops gave has passed, so whichever stop was the newest, its own reset has passed too.
#[test]
fn stops_that_cannot_be_ordered_open_once_every_reset_has_passed() {
    // An old conversation holds a stop whose delay was not read ("626.8ms", a missing key): it has no time of its own.
    let old = World::new(&[(
        EVENING - 200.0 * HOUR,
        Some(Error::Limit(GEMINI, EVENING - 190.0 * HOUR, false)),
    )]);
    let w = World::new(&[(
        EVENING,
        Some(Error::Limit(GEMINI, EVENING + 3.0 * HOUR, true)),
    )]);
    assert_eq!(offered(&[&w, &old], EVENING + HOUR, None, EVENING), SPENT);
    let now = EVENING + 4.0 * HOUR;
    let full = reading(0.9, 0.9);
    let live = offered(&[&w, &old], now, Some((5.0, &full)), EVENING);
    let alone = offered(&[&w, &old], now, None, EVENING);
    assert_eq!(
        (live, alone),
        (Readiness::Offered(Basis::LiveReading), OPEN)
    );
    // A pool that a live reading calls spent stays shut, whatever has passed.
    let spent = reading(0.0, 0.9);
    assert!(matches!(
        offered(&[&w, &old], now, Some((5.0, &spent)), EVENING),
        Readiness::Held(_)
    ));
}

/// Unreadable is unreadable: after the reset no live reading is needed (2026-12-13).
#[test]
fn a_fraction_nobody_knows_is_like_any_other_unreadable_reading() {
    let reset = EVENING + 3.0 * HOUR;
    let w = World::new(&[(EVENING, Some(Error::Limit(GEMINI, reset, true)))]);
    let odd = reading(-0.0001, 1.0);
    assert_eq!(
        offered(&[&w], reset + 60.0, Some((5.0, &odd)), EVENING),
        OPEN
    );
    // Not before the reset, and not after a temporary error, which needs a reading that says something.
    assert_eq!(
        offered(&[&w], reset - 60.0, Some((5.0, &odd)), EVENING),
        SPENT
    );
    let w = World::new(&[(EVENING, Some(Error::Server(GEMINI)))]);
    let held = Readiness::Held(Reason::UsageUnknown);
    assert_eq!(
        offered(&[&w], EVENING + 40.0, Some((10.0, &odd)), EVENING + 3.0),
        held
    );
}

/// Check 8 saw `step_count` stand still at 3 for minutes, until the conversation was opened in the app.
#[test]
fn detection_and_the_relay_agree_about_a_summary_that_lags_in_its_step_count() {
    let reset = EVENING + 3.0 * HOUR;
    let mut turns = vec![(EVENING - 900.0, None); 6];
    turns.push((EVENING, Some(Error::Limit(GEMINI, reset, true))));
    let mut w = World::new(&turns);
    w.over = json!({"step_count": 3});
    let taken_up = w.judged(reset + 30.0).unwrap().verdict.is_ok();
    assert!(!projection_agrees(Some(&w.row()), w.transcript().as_ref()));
    assert_eq!(
        taken_up,
        w.still(reset + 30.0),
        "taken up, offered, and then refused by the relay each time"
    );
    // Left for a second look and not for good, and taken up as soon as the summary has as many steps as there are
    // turns, which is long before it has them all.
    assert_eq!(
        w.judged(reset + 30.0).unwrap().verdict.unwrap_err().skip,
        Skip::ProjectionStale
    );
    let turns = w.transcript().unwrap().turns.len();
    for (count, up) in [(turns - 1, false), (turns, true), (turns + 40, true)] {
        w.over = json!({"step_count": count});
        assert_eq!(
            w.judged(reset + 30.0).unwrap().verdict.is_ok(),
            up,
            "{count}"
        );
        assert_eq!(w.still(reset + 30.0), up, "{count}");
    }
}

/// A row whose flags are NULL: the list reads them as no, the idle look as unknown.
#[test]
fn detection_and_the_idle_look_agree_about_columns_without_a_value() {
    let mut w = World::new(&[(EVENING, Some(Error::Limit(GEMINI, EVENING + HOUR, true)))]);
    for name in ["not_fully_idle", "killed", "nesting_depth"] {
        w.over = json!({name: null});
        assert_eq!(
            w.judged(EVENING + 9.0).unwrap().verdict.is_ok(),
            w.idle(),
            "{name}"
        );
    }
    // A plain no is a no in each, and a plain yes keeps its own reason.
    w.over = json!({"not_fully_idle": 0, "killed": 0, "nesting_depth": 0});
    assert!(w.judged(EVENING + 9.0).unwrap().verdict.is_ok() && w.idle());
    let why = |w: &World| w.judged(EVENING + 9.0).unwrap().verdict.unwrap_err().skip;
    for (over, skip) in [
        (json!({"not_fully_idle": 1}), Skip::NotFullyIdle),
        (json!({"killed": 1}), Skip::InterruptedAppResumes),
        (json!({"not_fully_idle": null}), Skip::ProjectionStale),
        (json!({"killed": null}), Skip::ProjectionStale),
    ] {
        w.over = over;
        assert_eq!(why(&w), skip);
        assert!(!w.idle());
    }
    // Whether the PC may be shut down: work that nobody can rule out counts as work.
    let long_after = EVENING + 9000.0;
    for (over, running) in [(json!({}), false), (json!({"not_fully_idle": null}), true)] {
        w.over = over;
        assert_eq!(is_running(&w.row(), long_after, EVENING - 1e6), running);
    }
}

/// The newest step of the database could not be read: a person's turn may stand behind the stop.
#[test]
fn a_newest_step_that_was_not_read_is_not_nothing_later() {
    let w = World::new(&[(EVENING, Some(Error::Limit(GEMINI, EVENING + HOUR, true)))]);
    assert!(w.judged_with(EVENING + 9.0, None).unwrap().verdict.is_err());
    let read = |latest| {
        w.judged_with(EVENING + 9.0, latest)
            .unwrap()
            .verdict
            .map_err(|why| why.skip)
    };
    // Step 1 is the error itself, and step 0 the message before it: a newest step below the error is of another read.
    assert!(read(Some(1)).is_ok());
    assert_eq!(read(None).unwrap_err(), Skip::ProjectionStale);
    assert_eq!(read(Some(0)).unwrap_err(), Skip::ProjectionStale);
    assert_eq!(read(Some(2)).unwrap_err(), Skip::NewerTurn);
}

/// Both relays make the request's marker before any child. Whoever makes it first ends the ID.
#[test]
fn a_marker_made_by_the_watcher_proves_the_end_also_where_the_file_was_gone() {
    // The relay renamed the request and died before its marker; or a virus scanner took the file away.
    assert_eq!(
        withdraw(false, Created::Made, 1000.0, 1050.0),
        Outcome::Withdrawn
    );
}
#[test]
fn a_withdrawal_stays_unclear_where_it_must() {
    for removed in [false, true] {
        for marker in [Created::Exists, Created::Failed, Created::Unknown] {
            assert_eq!(
                withdraw(removed, marker, 1000.0, 1050.0),
                Outcome::Unanswered
            );
        }
        assert_eq!(
            withdraw(removed, Created::Made, 1000.0, 1000.0 + 3601.0),
            Outcome::Unanswered
        );
    }
}

/// The clock was an hour ahead while the last relay ran, and was put right. Antigravity was started again since.
#[test]
fn a_heartbeat_from_the_future_does_not_silence_every_later_relay() {
    let now = EVENING;
    let old = json!({"format": BEAT_FORMAT, "pid": 7, "started_at": now + 3500.0, "last_beat_at": now + 3600.0}).to_string();
    let stale = relay_status(BeatFile::Read(old.as_bytes()), now)
        .identity()
        .is_none();
    assert!(
        stale && may_beat(Some(old.as_bytes()), now - 1.0, Some(true), now),
        "no relay is on, and none may say it is"
    );
}

/// Reservation markers are removed after an hour. That one is not there proves nothing later.
#[test]
fn an_attempt_that_was_cleaned_up_is_not_an_attempt_that_never_was() {
    let refused = Outcome::from_receipt("refused:conversation_unavailable");
    let found = aftermath(&Traces {
        pending: Some(false),
        taken: Some(false),
        marked: Some(false),
        attempted: Some(false),
        answer: refused,
        only_request: false,
    });
    assert_eq!(found, Aftermath::Unclear);
    // The ordinary refusal: the only request of its reservation, whatever is left of the attempt's marker.
    for attempted in [Some(false), Some(true), None] {
        let found = aftermath(&Traces {
            pending: Some(false),
            taken: Some(false),
            marked: Some(true),
            attempted,
            answer: refused,
            only_request: true,
        });
        assert_eq!(found, Aftermath::NotStarted(refused.unwrap()));
    }
}

// ---- a generator: the readers of one fact against each other

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}
#[test]
fn the_readers_agree_over_made_up_conversations() {
    let mut dice = Dice(77);
    let (mut taken, mut kept, mut apart) = (0, 0, Vec::new());
    for case in 0..6000 {
        let mut turns = Vec::new();
        for n in 0..1 + dice.roll(4) {
            let at = EVENING + 100.0 * n as f64;
            turns.push((
                at,
                match dice.roll(3) {
                    0 => None,
                    1 => Some(Error::Limit(GEMINI, EVENING + 3.0 * HOUR, true)),
                    _ => Some(Error::Server(CLAUDE)),
                },
            ));
        }
        let mut w = World::new(&turns);
        let last = EVENING + 100.0 * turns.len() as f64;
        match dice.roll(6) {
            0 => w.push(14, last, "Again.", None),
            1 => w.push(101, last, "Notice.", None),
            2 => w.turn(last, &format!("Go on. {MARK}"), None),
            _ => {}
        }
        if dice.roll(3) == 0 {
            w.transcript_lag = dice.roll(3) as usize;
            w.summary_lag = dice.roll(3) as usize;
        }
        let now = last + 50.0;
        let Some(judged) = w.judged(now) else {
            continue;
        };
        let stop = judged.step_index;
        let went_on = w.steps.iter().any(|s| s.kind == 14 && s.index > stop);
        let ok = judged.verdict.is_ok();
        // A: what the database shows after the stop is never lost, whatever lags.
        assert!(!(ok && went_on), "case {case}: {w:?}");
        assert!(!went_on || judged.later);
        // Delivery's look at the messages after the stop never says "none" where the transcript shows one.
        let lines = w.transcript().expect("a transcript");
        let after = user_input_after(&lines, stop as i64).expect("whole");
        assert!(after.is_empty() || !ok);
        // B: a stop that detection takes up is idle and still there for the relay's look at the same files.
        if ok && !(w.idle() && w.still(now)) {
            if apart.len() < 6 {
                println!(
                    "{case}: lag {} {} idle {} agrees {} lines {} row {}",
                    w.transcript_lag,
                    w.summary_lag,
                    w.idle(),
                    projection_agrees(Some(&w.row()), Some(&lines)),
                    lines.turns.len(),
                    w.columns()
                );
            }
            apart.push(case);
        }
        if ok { taken += 1 } else { kept += 1 }
    }
    println!(
        "taken up {taken}, passed over {kept}, taken up but refused by the relay {}",
        apart.len()
    );
    assert!(taken > 1000 && kept > 1000);
    assert!(apart.is_empty(), "{:?}", &apart[..apart.len().min(5)]);
}
