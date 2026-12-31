//! Scratch rollouts, SQLite files and backend only.
#[path = "repeat/world.rs"]
mod world;

mod meter {
    use std::cell::RefCell;

    type Act = Option<(&'static str, Box<dyn FnOnce()>)>;
    thread_local!(static ACT: RefCell<Act> = const { RefCell::new(None) });

    /// Does `act` once, the next time the engine is at `point`.
    pub fn during(point: &'static str, act: impl FnOnce() + 'static) {
        ACT.set(Some((point, Box::new(act))));
    }
    pub fn passed(point: &str) {
        if let Some((_, act)) = ACT.with(|each| each.borrow_mut().take_if(|each| each.0 == point)) {
            act();
        }
    }
}

use car_control::localclock::UtcClock;
use car_machine::json::{Str, Value};
use car_machine::localclock::{LocalClock, Tm};
use car_machine::pyval::Py;
use car_policy::plug::Guarded;
use car_watcher::fail::Res;
use car_watcher::waking::{Counts, Listener, PowerPort, Sleeper, Waking};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use world::{BASE, World};

fn scratch(name: &str) -> World {
    World::new(&format!("car-v0629-hunt-flow-{name}"), &|_, _, _| {
        Arc::new(Guarded::null())
    })
}

fn limit(w: &mut World, reset: f64) -> String {
    let thread = w.new_conversation();
    let now = w.clock.now();
    w.codex(|home| home.fail_usage(&thread, now, reset));
    w.tick(1.0);
    assert_eq!(w.state(&thread).0, "waiting_reset");
    thread
}

#[test]
fn retry_in_extra_home_reaches_its_engine() {
    let mut extra = scratch("extra");
    extra.engine.home_key = "a".repeat(64);
    let thread = limit(&mut extra, BASE + 3600.0);
    let key = extra.record(&thread);
    assert!(
        extra
            .store
            .request_retry_now(&key, BASE + 1.0, "gui")
            .unwrap()
            .0
    );
    assert!(
        extra
            .store
            .ask_usage_check(&key, BASE + 1.0, "retry")
            .unwrap()
    );

    let mut first = scratch("first");
    first.engine.store = Box::new(car_watcher::join::store::EngineStore(
        extra.store.clone(),
        None,
    ));
    first.tick(1.0);
    extra.tick(1.0);
    assert_eq!(
        extra.sim.sends.load(Ordering::SeqCst),
        1,
        "{:?}",
        extra.state(&thread)
    );
}

fn quiet(w: &mut World, start: &str, end: &str) {
    for (name, value) in [("quiet_hours_start", start), ("quiet_hours_end", end)] {
        w.engine
            .policy_values
            .insert(Str::from(name), Value::from(value));
    }
}

#[test]
fn busy_writer_does_not_erase_retry_feedback() {
    let mut w = scratch("busy");
    let thread = limit(&mut w, BASE + 3600.0);
    let key = w.record(&thread);
    assert!(
        w.store
            .request_retry_now(&key, BASE + 1.0, "gui")
            .unwrap()
            .0
    );
    assert!(w.store.ask_usage_check(&key, BASE + 1.0, "retry").unwrap());
    let writer = rusqlite::Connection::open(&w.store.path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    w.tick(1.0);
    writer.execute_batch("ROLLBACK").unwrap();
    w.tick(15.0);
    assert!(w.store.usage_check_asked(&key).is_none());
    assert!(
        w.store
            .usage_checks_shown(BASE)
            .unwrap()
            .contains_key(key.as_str()),
        "Retry now was consumed but Pending has no result or refusal"
    );
}

/// The state is free again before the tick ends: the request is not said held, it is served at the next look.
#[test]
fn a_reading_that_could_not_be_written_is_made_at_the_next_look() {
    let mut w = scratch("unwritten");
    let thread = limit(&mut w, BASE + 3600.0);
    let key = w.record(&thread);
    assert!(w.store.ask_usage_check(&key, BASE + 1.0, "retry").unwrap());
    let writer = rusqlite::Connection::open(&w.store.path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut writer = Some(writer);
    w.engine.log_sink = Box::new(move |_, event, _| {
        if event == "eligibility_check_failed_no_submission" {
            drop(writer.take());
        }
    });
    w.tick(1.0);
    assert!(w.store.usage_check_asked(&key).is_some());
    assert!(w.store.usage_checks_shown(BASE).unwrap().is_empty());
    w.tick(15.0);
    assert!(w.store.usage_check_asked(&key).is_none());
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

/// What `usage_checks_shown` says of `key`: (read, why).
fn said(w: &World, key: &str) -> (Value, Value) {
    match w.store.usage_checks_shown(BASE).unwrap().get(key) {
        Some(Value::Object(entry)) => (
            entry.get("read").cloned().unwrap(),
            entry.get("why").cloned().unwrap(),
        ),
        other => panic!("{other:?}"),
    }
}

/// Busy for longer than a request is good for: nothing is read late, and the person is told so once.
#[test]
fn a_request_the_state_was_too_busy_for_is_said_busy() {
    let mut w = scratch("late");
    let thread = limit(&mut w, BASE + 3600.0);
    let key = w.record(&thread);
    assert!(w.store.ask_usage_check(&key, BASE + 1.0, "retry").unwrap());
    let writer = rusqlite::Connection::open(&w.store.path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    w.tick(1.0);
    drop(writer);
    w.tick(200.0);
    assert!(w.store.usage_check_asked(&key).is_none());
    let busy = (Value::from("not_checked"), Value::from("busy"));
    assert_eq!(said(&w, &key), busy);
    assert_eq!(w.state(&thread).0, "waiting_reset");
}

/// The watcher ended between the answer and the request's file going: the answer stands, and the file goes.
#[test]
fn a_request_already_answered_keeps_its_answer() {
    let mut w = scratch("answered");
    let thread = limit(&mut w, BASE + 3600.0);
    let key = w.record(&thread);
    assert!(w.store.ask_usage_check(&key, BASE + 1.0, "retry").unwrap());
    let file = w
        .store
        .state_dir
        .join(car_store::schedule::USAGE_CHECKS)
        .join(&key);
    let request = std::fs::read(&file).unwrap();
    w.tick(1.0);
    let available = (Value::from("available"), Value::Null);
    assert_eq!(said(&w, &key), available);
    std::fs::write(&file, &request).unwrap();
    w.tick(1.0);
    assert!(!file.exists());
    assert_eq!(said(&w, &key), available);
    // Asked again later, it is a request of its own.
    assert!(
        w.store
            .ask_usage_check(&key, w.clock.now(), "retry")
            .unwrap()
    );
    w.tick(1.0);
    let held = (Value::from("not_checked"), Value::from("held"));
    assert_eq!(said(&w, &key), held);
}

#[test]
fn quiet_night_does_not_spend_the_after_reset_day() {
    let mut w = scratch("night");
    // BASE is 17:06:40 on the fixture's UTC clock. Reset at 18:00.
    let reset = BASE + 3200.0;
    let thread = limit(&mut w, reset);
    quiet(&mut w, "18:00", "08:00");
    w.sim.usage_out.store(2, Ordering::SeqCst);
    w.tick(reset + 60.0 - w.clock.now());
    assert_eq!(
        w.engine.quiet_until(w.clock.now()).unwrap(),
        Some(reset + 14.0 * 3600.0)
    );
    w.tick(reset + 14.0 * 3600.0 - w.clock.now());
    assert_eq!(w.state(&thread).0, "waiting_for_usage");
    // The second morning follows two quiet nights and only ten non-quiet hours.
    for _ in 0..40 {
        w.tick(900.0);
    }
    w.tick(14.0 * 3600.0);
    assert_eq!(
        w.state(&thread).0,
        "waiting_for_usage",
        "{:?}",
        w.state(&thread)
    );
    // Ten more on the second day and four on the third make the day: then, and not before, it gives up.
    let third = reset + 3.0 * 86400.0 - 10.0 * 3600.0;
    w.tick(third + 4.0 * 3600.0 - 1.0 - w.clock.now());
    assert_eq!(w.state(&thread).0, "waiting_for_usage");
    w.tick(901.0);
    assert_eq!(given_up(&w, &thread), "usage_not_restored_after_reset");
}

/// Why the last record of `thread` was given up.
fn given_up(w: &World, thread: &str) -> String {
    let row = w.store.get(&w.record(thread)).unwrap().unwrap();
    assert_eq!(w.state(thread).0, "terminal_failure");
    match row.get("last_error") {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

/// The other half of the same deadline, a limit that names no reset: a quiet break between two readings is no time
/// spent waiting either.
#[test]
fn a_quiet_break_between_two_readings_is_not_time_without_usage() {
    let mut w = scratch("break");
    let thread = limit(&mut w, BASE + 60.0);
    let key = w.record(&thread);
    quiet(&mut w, "17:20", "17:25");
    let mut forget = car_machine::json::Map::new();
    forget.insert(Str::from("reset_at"), Value::Null);
    w.store
        .update(&key, &forget, &car_store::records::Update::default())
        .unwrap();
    w.sim.usage_out.store(2, Ordering::SeqCst);
    // 17:10 and 17:25: fifteen minutes, five of them quiet.
    w.tick(BASE + 200.0 - w.clock.now());
    w.tick(900.0);
    let row = w.store.get(&key).unwrap().unwrap();
    assert_eq!(
        row.get("usage_unavailable_seconds"),
        Some(&Value::Float(600.0)),
        "{row:?}"
    );
}

#[test]
fn clock_crossing_into_quiet_before_launch_stops_the_send() {
    let mut w = scratch("clock");
    let thread = limit(&mut w, BASE + 60.0);
    quiet(&mut w, "17:10", "08:00");
    let clock = w.clock.clone();
    w.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            clock.turn(2.0);
        }
    });
    w.tick(BASE + 199.0 - w.clock.now());
    assert!(w.engine.quiet_until(w.clock.now()).unwrap().is_some());
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    // It waits the quiet hours out as any other recovery, spends nothing on the launch that was refused, and goes once.
    w.tick(60.0);
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    let morning = w.engine.quiet_until(w.clock.now()).unwrap().unwrap();
    assert_eq!(row.get("next_retry_at"), Some(&Value::Float(morning)));
    assert_eq!(row.get("submitted_at"), Some(&Value::Null));
    w.tick(morning - w.clock.now());
    w.tick(60.0);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn a_clock_that_only_nears_quiet_hours_stops_nothing() {
    let mut w = scratch("near");
    limit(&mut w, BASE + 60.0);
    quiet(&mut w, "17:10", "08:00");
    let clock = w.clock.clone();
    w.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            clock.turn(0.5);
        }
    });
    w.tick(BASE + 199.0 - w.clock.now());
    assert!(w.engine.quiet_until(w.clock.now()).unwrap().is_none());
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

/// A plug whose channel takes `opening` seconds to reach Codex before it writes anything, as a session of its own does.
struct SlowChannel {
    clock: world::Clock,
    opening: f64,
    written: Arc<std::sync::atomic::AtomicU64>,
}

impl car_policy::plug::Plug for SlowChannel {
    fn sender(&self, _: &Value) -> car_policy::plug::Hook<Box<dyn car_policy::plug::Channel>> {
        Ok(car_policy::plug::Answer::Is(Box::new(SlowChannel {
            clock: self.clock.clone(),
            opening: self.opening,
            written: self.written.clone(),
        })))
    }
}

impl car_policy::plug::Channel for SlowChannel {
    fn send(&self, _: &str, _: &Str, _: Option<&str>, still: car_policy::plug::Still) -> Value {
        self.clock.turn(self.opening);
        let said: &[(&str, &str)] = if still() {
            self.written.fetch_add(1, Ordering::SeqCst);
            &[("outcome", "unknown")]
        } else {
            &[
                ("outcome", "not_started"),
                ("error_code", "queue_consent_refused"),
            ]
        };
        let said = said.iter();
        Value::Object(
            said.map(|(k, v)| (Str::from(*k), Value::from(*v)))
                .collect(),
        )
    }
}

/// An edition's channel that starts a session of its own reaches Codex seconds after the guard: it is asked again there.
#[test]
fn quiet_hours_that_begin_while_a_channel_opens_its_session_stop_the_send() {
    for (opening, sent) in [(2.0, 0), (0.5, 1)] {
        let written = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let mut w = World::new(&format!("car-v0629-fixlim-slow-{sent}"), &|_, _, clock| {
            Arc::new(Guarded::new(Box::new(SlowChannel {
                clock,
                opening,
                written: written.clone(),
            })))
        });
        let thread = limit(&mut w, BASE + 60.0);
        quiet(&mut w, "17:10", "08:00");
        w.tick(BASE + 199.0 - w.clock.now());
        assert_eq!(written.load(Ordering::SeqCst), sent);
        let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
        // Handed back unspent where it was stopped, and watched as any other send where it was not.
        assert_eq!(row.get("submitted_at") == Some(&Value::Null), sent == 0);
        w.tick(60.0);
        assert_eq!(written.load(Ordering::SeqCst), sent);
    }
}

// The local clock repeats 01:00 through 01:59. Try both choices of mktime for that hour.
struct FallBack {
    change: f64,
    later: bool,
}

impl LocalClock for FallBack {
    fn localtime(&self, t: f64) -> Py<Tm> {
        UtcClock.localtime(if t < self.change { t + 3600.0 } else { t })
    }

    fn mktime(&self, y: i64, m: i64, d: i64, h: i64, min: i64, s: i64) -> Py<f64> {
        let t = UtcClock.mktime(y, m, d, h, min, s)?;
        let boundary = self.change + if self.later { 0.0 } else { 3600.0 };
        Ok(if t < boundary { t - 3600.0 } else { t })
    }
}

#[test]
fn both_occurrences_of_one_thirty_are_quiet() {
    use car_policy::classify::quiet::quiet_until;
    let mut settings = car_machine::json::Map::new();
    settings.insert(Str::from("quiet_hours_start"), Value::from("01:15"));
    settings.insert(Str::from("quiet_hours_end"), Value::from("01:45"));
    let settings = Value::Object(settings);
    let change = UtcClock.mktime(2026, 11, 1, 1, 0, 0).unwrap();
    let mut inside = Vec::new();
    for later in [false, true] {
        let clock = FallBack { change, later };
        for now in [change - 1800.0, change + 1800.0] {
            let wall = clock.localtime(now).unwrap();
            assert_eq!((wall.hour, wall.min), (1, 30));
            inside.push(
                quiet_until(&Value::Float(now), &settings, &clock)
                    .unwrap()
                    .is_some(),
            );
        }
    }
    assert_eq!(inside, [true; 4]);
}

/// The clock leaves out 02:00 through 02:59. Try both answers mktime may give for that hour: an hour on, an hour back.
struct SpringAhead {
    change: f64,
    back: bool,
}

impl LocalClock for SpringAhead {
    fn localtime(&self, t: f64) -> Py<Tm> {
        UtcClock.localtime(if t < self.change { t } else { t + 3600.0 })
    }

    fn mktime(&self, y: i64, m: i64, d: i64, h: i64, min: i64, s: i64) -> Py<f64> {
        let t = UtcClock.mktime(y, m, d, h, min, s)?;
        let boundary = self.change + if self.back { 0.0 } else { 3600.0 };
        Ok(if t < boundary { t } else { t - 3600.0 })
    }
}

/// Every minute around both changes of the clock, in windows that start, end or lie in the hour concerned: a minute the
/// clock reads as inside is quiet, the end named is ahead, and it is where the clock reads the end (or, where the clock
/// never reads it, no more than the hour left out away). A minute far from the change is as it ever was.
#[test]
fn whatever_the_clock_reads_as_inside_is_quiet_across_both_changes() {
    use car_policy::classify::quiet::quiet_until;
    let change = UtcClock.mktime(2026, 11, 1, 1, 0, 0).unwrap();
    let ahead = UtcClock.mktime(2027, 3, 14, 2, 0, 0).unwrap();
    let clocks: [(&str, f64, Box<dyn LocalClock>); 4] = [
        (
            "first",
            change,
            Box::new(FallBack {
                change,
                later: false,
            }),
        ),
        (
            "second",
            change,
            Box::new(FallBack {
                change,
                later: true,
            }),
        ),
        (
            "on",
            ahead,
            Box::new(SpringAhead {
                change: ahead,
                back: false,
            }),
        ),
        (
            "back",
            ahead,
            Box::new(SpringAhead {
                change: ahead,
                back: true,
            }),
        ),
    ];
    for (start, end) in [
        ("01:15", "01:45"),
        ("22:00", "01:30"),
        ("01:30", "03:00"),
        ("01:40", "01:20"),
        ("02:30", "08:00"),
        ("23:00", "02:30"),
        ("02:15", "02:45"),
        ("22:00", "07:00"),
    ] {
        let mut settings = car_machine::json::Map::new();
        settings.insert(Str::from("quiet_hours_start"), Value::from(start));
        settings.insert(Str::from("quiet_hours_end"), Value::from(end));
        let settings = Value::Object(settings);
        let minute = |text: &str| -> i64 {
            text[..2].parse::<i64>().unwrap() * 60 + text[3..].parse::<i64>().unwrap()
        };
        let (from, to) = (minute(start), minute(end));
        for (name, at, clock) in &clocks {
            for step in -600..600_i32 {
                let now = at + f64::from(step) * 60.0;
                let wall = clock.localtime(now).unwrap();
                let read = wall.hour * 60 + wall.min;
                let inside = if from < to {
                    from <= read && read < to
                } else {
                    from <= read || read < to
                };
                let said = quiet_until(&Value::Float(now), &settings, clock.as_ref()).unwrap();
                let place = format!("{start} to {end}, {name}, {read} at {step}");
                assert!(!inside || said.is_some(), "{place}: not quiet");
                if step.abs() > 180 {
                    assert_eq!(said.is_some(), inside, "{place}");
                }
                // Held beyond that is only what had begun and is not over, where the clock is set back in between: no
                // quiet begins there at a time the clock reads as outside it.
                if *at != ahead && said.is_some() && !inside {
                    let before = quiet_until(&Value::Float(now - 60.0), &settings, clock.as_ref());
                    assert!(before.unwrap().is_some(), "{place}: begins here");
                }
                if let Some(until) = said {
                    assert!(until > now, "{place}: already over");
                    let then = clock.localtime(until).unwrap();
                    let left_out = *at == ahead && (120..180).contains(&to);
                    let off = (then.hour * 60 + then.min - to).abs();
                    assert!(
                        off == 0 || left_out && off <= 60,
                        "{place}: ends at {then:?}"
                    );
                }
            }
        }
    }
}

/// Between two rounds of a quiet quarter the clock reads a time outside it, and nothing is held.
#[test]
fn the_time_between_two_rounds_of_a_quiet_hour_is_not_quiet() {
    use car_policy::classify::quiet::quiet_until;
    let mut settings = car_machine::json::Map::new();
    settings.insert(Str::from("quiet_hours_start"), Value::from("01:15"));
    settings.insert(Str::from("quiet_hours_end"), Value::from("01:45"));
    let settings = Value::Object(settings);
    let change = UtcClock.mktime(2026, 11, 1, 1, 0, 0).unwrap();
    for later in [false, true] {
        let clock = FallBack { change, later };
        let ask = |at: f64| quiet_until(&Value::Float(change + at), &settings, &clock).unwrap();
        assert_eq!(ask(-1800.0), Some(change - 900.0));
        assert_eq!(ask(-900.0), None, "01:45, the first time round");
        assert_eq!(ask(0.0), None, "01:00, the second time round");
        assert_eq!(ask(900.5), Some(change + 2700.0));
        assert_eq!(ask(2700.0), None);
    }
}

#[test]
fn a_later_live_reset_starts_its_own_after_reset_day() {
    let mut w = scratch("reset");
    let first = BASE + 60.0;
    let thread = limit(&mut w, first);
    // Codex now reports another exhausted window. Stay limited into the next day.
    // Supply the newer reading through the same 30-second cache that a second task sees.
    let mut live = car_machine::json::Map::new();
    let second = first + 2.0 * 86400.0;
    live.insert(Str::from("available"), Value::Bool(false));
    live.insert(Str::from("reset_at"), Value::Float(second));
    w.clock.turn(199.0);
    w.engine
        .set_usage_cache(Some((w.clock.now(), Value::Object(live))));
    w.tick(0.0);
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    assert_eq!(row.get("next_retry_at"), Some(&Value::Float(second + 60.0)));
    w.sim.usage_out.store(2, Ordering::SeqCst);
    assert_eq!(row.get("reset_at"), Some(&Value::Float(second)));
    w.tick(second + 61.0 - w.clock.now());
    assert_eq!(
        w.state(&thread).0,
        "waiting_for_usage",
        "{:?}",
        w.state(&thread)
    );
    // The day runs from the second reset, and an older one read later does not set it back.
    let mut older = car_machine::json::Map::new();
    older.insert(Str::from("available"), Value::Bool(false));
    older.insert(Str::from("reset_at"), Value::Float(first));
    w.clock.turn(900.0);
    w.engine
        .set_usage_cache(Some((w.clock.now(), Value::Object(older))));
    w.tick(0.0);
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    assert_eq!(row.get("reset_at"), Some(&Value::Float(second)));
    w.tick(second + 86399.0 - w.clock.now());
    assert_eq!(w.state(&thread).0, "waiting_for_usage");
    w.tick(901.0);
    assert_eq!(given_up(&w, &thread), "usage_not_restored_after_reset");
}

/// A reading of a limit: the reset it names as a whole, and those of its exhausted windows.
fn reading(whole: Option<f64>, windows: &[Option<f64>]) -> Value {
    let time = |at: Option<f64>| at.map_or(Value::Null, Value::Float);
    let object = |pairs: Vec<(&str, Value)>| {
        Value::Object(pairs.into_iter().map(|(k, v)| (Str::from(k), v)).collect())
    };
    object(vec![
        ("available", Value::Bool(false)),
        ("reset_at", time(whole)),
        (
            "windows",
            Value::Array(
                windows
                    .iter()
                    .map(|at| {
                        object(vec![
                            ("used_percent", Value::from(100)),
                            ("reset_at", time(*at)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

/// The second look at usage, right before the claim, may be the one that finds the newer reset.
#[test]
fn a_later_reset_first_read_right_before_the_claim_is_kept_too() {
    let mut w = scratch("recheck");
    let first = BASE + 60.0;
    let second = first + 2.0 * 86400.0;
    let thread = limit(&mut w, first);
    w.clock.turn(199.0);
    let now = w.clock.now();
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    // What `dispatch` does once its own reading is no longer available.
    w.engine
        .set_usage_cache(Some((now, reading(Some(second), &[Some(second)]))));
    let app = w.engine.backend.app_identity().unwrap();
    let limits = w.engine.limits();
    let mut vector = car_policy::classify::gates::Vector::default();
    w.engine
        .dispatch(&row, &app, &mut vector, &limits, None, None, false, false)
        .unwrap();
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    assert_eq!(w.state(&thread).0, "waiting_for_usage");
    assert_eq!(row.get("reset_at"), Some(&Value::Float(second)), "{row:?}");
    assert_eq!(row.get("next_retry_at"), Some(&Value::Float(now + 900.0)));
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
}

/// Two exhausted windows, one of which names no reset: the whole names none, but nothing comes back before the other.
#[test]
fn a_window_that_names_no_reset_does_not_hide_the_one_that_does() {
    let mut w = scratch("windows");
    let first = BASE + 60.0;
    let thread = limit(&mut w, first);
    w.clock.turn(first + 25.0 * 3600.0 - w.clock.now());
    let (now, second) = (w.clock.now(), first + 48.0 * 3600.0);
    w.engine
        .set_usage_cache(Some((now, reading(None, &[Some(second), None]))));
    w.tick(0.0);
    assert_eq!(
        w.state(&thread).0,
        "waiting_for_usage",
        "{:?}",
        w.state(&thread)
    );
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    assert_eq!(row.get("reset_at"), Some(&Value::Float(second)));
}

/// Where no window names a later one, the day is over as before.
#[test]
fn windows_that_name_nothing_later_do_not_put_the_end_off() {
    let mut w = scratch("nothing-later");
    let first = BASE + 60.0;
    let thread = limit(&mut w, first);
    w.clock.turn(first + 25.0 * 3600.0 - w.clock.now());
    w.engine.set_usage_cache(Some((
        w.clock.now(),
        reading(None, &[Some(first - 3600.0), None]),
    )));
    w.tick(0.0);
    assert_eq!(given_up(&w, &thread), "usage_not_restored_after_reset");
}

#[cfg(windows)]
#[test]
fn existing_codex_databases_in_long_homes_are_readable() {
    let w = scratch("paths");
    let home = w.sim.home().root.clone();
    let original = home.join("state_5.sqlite");
    let open = |path: &std::path::Path| {
        car_codex::sql::connect(path)?.query_row("SELECT count(*) FROM threads", [], |row| {
            row.get::<_, i64>(0)
        })
    };
    let threads = open(&original).unwrap();
    let mut results = Vec::new();
    for length in [245, 280] {
        for ch in ['a', '한'] {
            let padding = length - original.to_string_lossy().encode_utf16().count() - 1;
            let copy = home
                .join(ch.to_string().repeat(padding))
                .join("state_5.sqlite");
            std::fs::create_dir(copy.parent().unwrap()).unwrap();
            std::fs::copy(&original, &copy).unwrap();
            assert_eq!(
                std::fs::read(&copy).unwrap(),
                std::fs::read(&original).unwrap()
            );
            results.push(open(&copy).ok());
            // As a junction to such a folder resolves where the PC takes no long path: in the extended form already.
            let extended = format!(r"\\?\{}", copy.display());
            results.push(open(std::path::Path::new(&extended)).ok());
        }
    }
    assert_eq!(results, [Some(threads); 8]);
}

/// Our own state in such a home: made there, written, closed, opened again and read by a second connection, at each
/// length about the limits (260, and SQLite's own `-journal` after the name) and well past them.
#[test]
fn our_own_state_in_a_long_home_opens_writes_and_opens_again() {
    use car_store::session::connect;
    let root = std::env::temp_dir().join(format!("car-v0629-fixlim-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let short = root.join("x").join("state.sqlite");
    let units = |path: &std::path::Path| path.to_string_lossy().encode_utf16().count();
    for length in [238, 239, 240, 247, 248, 251, 252, 259, 260, 261, 400] {
        let mut folder = root.clone();
        let mut left = length - units(&short) + 1;
        while left > 200 {
            folder.push("d".repeat(100));
            left -= 101;
        }
        folder.push("d".repeat(left));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("state.sqlite");
        assert_eq!(units(&file), length);
        let made = connect(&file).unwrap();
        made.execute_batch("CREATE TABLE t (x); BEGIN IMMEDIATE; INSERT INTO t VALUES (1); COMMIT")
            .unwrap_or_else(|error| panic!("{length}: {error}"));
        assert!(file.is_file(), "{length}");
        let other = connect(&file).unwrap();
        let rows: i64 = other
            .query_row("SELECT count(*) FROM t", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 1, "{length}");
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn due_after_wake_before_next_tick_is_not_a_sleep_hold() {
    let mut w = scratch("wake");
    let thread = limit(&mut w, BASE + 3551.0);
    w.engine
        .policy_values
        .insert(Str::from("ask_after_sleep_minutes"), Value::from("m30"));
    let since = w.clock.now();
    // Sleep starts at the previous reading. The first look comes 30 seconds after wake.
    let sleep = 3600.0;
    let wake = since + sleep;
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    assert_eq!(row.get("next_retry_at"), Some(&Value::Float(wake + 10.0)));
    w.clock.turn(sleep + 30.0);
    let held = w.engine.after_sleep(since, sleep, wake).unwrap();
    w.tick(0.0);
    assert_eq!((held, w.sim.sends.load(Ordering::SeqCst)), (0, 1));
}

type Heard = Arc<dyn Fn() + Send + Sync>;

/// This PC: its two counts, (since it started, awake), and who is told when it wakes.
#[derive(Clone, Default)]
struct Pc {
    counts: Arc<Mutex<(f64, f64)>>,
    heard: Arc<Mutex<Option<Heard>>>,
}

impl Pc {
    fn awake(&self, seconds: f64) {
        let mut counts = self.counts.lock().unwrap();
        counts.0 += seconds;
        counts.1 += seconds;
    }
    fn sleeps(&self, seconds: f64) {
        self.counts.lock().unwrap().0 += seconds;
    }
}

struct Ear;
impl Listener for Ear {
    fn start(&mut self) -> bool {
        true
    }
    fn stop(&mut self) {}
}

impl PowerPort for Pc {
    fn counts(&self) -> Counts {
        let counts = Arc::clone(&self.counts);
        Arc::new(move || Some(*counts.lock().unwrap()))
    }
    fn listener(&self, heard: Heard) -> Box<dyn Listener> {
        *self.heard.lock().unwrap() = Some(heard);
        Box::new(Ear)
    }
    fn keep_awake(&self, _: bool) -> bool {
        false
    }
    fn on_mains(&self) -> Option<bool> {
        None
    }
}

struct Told<'a>(&'a mut car_engine::Engine);
impl Sleeper for Told<'_> {
    fn after_sleep(&mut self, since: f64, slept: f64, woke: f64) -> Res<()> {
        self.0.after_sleep(since, slept, woke).unwrap();
        Ok(())
    }
}

/// The watcher's side of sleep over `w`'s engine, with Ask me after a sleep longer than 30 minutes, its first look made.
fn listening(w: &mut World, pc: &Pc) -> Waking {
    w.engine
        .policy_values
        .insert(Str::from("ask_after_sleep_minutes"), Value::from("m30"));
    pc.awake(600.0);
    let clock = w.clock.clone();
    let mut waking = Waking::new(
        Box::new(pc.clone()),
        Arc::new(|| Ok(())),
        Box::new(move || clock.now()),
    );
    assert_eq!(look(w, &mut waking), 0.0);
    waking
}

/// What the loop does before a tick. The seconds slept.
fn look(w: &mut World, waking: &mut Waking) -> f64 {
    let values = Value::Object(w.engine.policy_values.clone());
    waking
        .before(Some(&mut Told(&mut w.engine)), &values, &|_| {})
        .unwrap()
}

fn hold(w: &World, thread: &str) -> Value {
    let row = w.store.get(&w.record(thread)).unwrap().unwrap();
    row.get("hold").cloned().unwrap_or(Value::Null)
}

#[test]
fn forward_clock_correction_does_not_require_sleep_approval() {
    let mut w = scratch("ahead");
    let thread = limit(&mut w, BASE + 60.0);
    let pc = Pc::default();
    let mut waking = listening(&mut w, &pc);
    // The PC stays awake for one minute and its wall clock is corrected forward one hour.
    pc.awake(60.0);
    w.clock.turn(3660.0);
    let slept = look(&mut w, &mut waking);
    w.tick(0.0);
    assert_eq!(slept, 0.0);
    assert_eq!(hold(&w, &thread), Value::Null);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

/// The other way round: an hour asleep, the fast wall clock put back by most of it as the PC woke. It slept all the same.
#[test]
fn a_clock_put_back_does_not_hide_a_sleep() {
    let mut w = scratch("back");
    let thread = limit(&mut w, BASE + 60.0);
    let pc = Pc::default();
    let mut waking = listening(&mut w, &pc);
    pc.sleeps(3600.0);
    w.clock.turn(600.0);
    assert_eq!(look(&mut w, &mut waking), 3600.0);
    w.tick(0.0);
    assert_eq!(hold(&w, &thread), Value::from("after_sleep"));
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
}

/// An hour asleep, Windows' word of the wake, 30 seconds awake and only then the look: what fell due asleep waits for a
/// person, what fell due 10 seconds after the wake does not.
#[test]
fn the_hold_ends_where_windows_said_the_pc_woke() {
    let mut w = scratch("woke");
    let asleep = limit(&mut w, BASE + 1800.0);
    let awake = limit(&mut w, BASE + 3552.0);
    let pc = Pc::default();
    let mut waking = listening(&mut w, &pc);
    let since = w.clock.now();
    pc.sleeps(3600.0);
    let heard = pc.heard.lock().unwrap().clone().unwrap();
    heard();
    // A person comes 20 seconds later, and Windows says so a second time.
    pc.awake(20.0);
    heard();
    pc.awake(10.0);
    w.clock.turn(3630.0);
    let due = |w: &World, thread: &str| {
        w.store.get(&w.record(thread)).unwrap().unwrap()["next_retry_at"].clone()
    };
    assert_eq!(due(&w, &awake), Value::Float(since + 3610.0));
    assert_eq!(look(&mut w, &mut waking), 3600.0);
    assert_eq!(hold(&w, &asleep), Value::from("after_sleep"));
    assert_eq!(hold(&w, &awake), Value::Null);
}

/// The look before Windows says the PC woke still sees the sleep, whatever wake was told of before it.
#[test]
fn a_look_before_windows_says_so_holds_up_to_now() {
    let mut w = scratch("early");
    let thread = limit(&mut w, BASE + 7000.0);
    let pc = Pc::default();
    let mut waking = listening(&mut w, &pc);
    let heard = pc.heard.lock().unwrap().clone().unwrap();
    // A first sleep, told of; then a second, not yet.
    pc.sleeps(3600.0);
    heard();
    w.clock.turn(3600.0);
    assert_eq!(look(&mut w, &mut waking), 3600.0);
    assert_eq!(hold(&w, &thread), Value::Null);
    pc.sleeps(3600.0);
    w.clock.turn(3600.0);
    assert_eq!(look(&mut w, &mut waking), 3600.0);
    assert_eq!(hold(&w, &thread), Value::from("after_sleep"));
}

/// Retry now asks for a look, not for the task to go on: what fell due asleep waits for a person all the same, where the
/// click came after the wake and before the first look. One whose time had not come by the wake is still not held.
#[test]
fn retry_now_after_the_wake_does_not_let_a_held_task_go() {
    let mut w = scratch("pressed");
    let asleep = limit(&mut w, BASE + 1800.0);
    let awake = limit(&mut w, BASE + 3552.0);
    w.engine
        .policy_values
        .insert(Str::from("ask_after_sleep_minutes"), Value::from("m30"));
    let since = w.clock.now();
    let woke = since + 3600.0;
    w.clock.turn(3605.0);
    // The second one is due by its reset 10 seconds after the wake, and asked about 5 seconds later.
    for (thread, wait) in [(&asleep, 0.0), (&awake, 10.0)] {
        w.clock.turn(wait);
        let key = w.record(thread);
        let now = w.clock.now();
        assert!(w.store.request_retry_now(&key, now, "gui").unwrap().0);
    }
    w.clock.turn(15.0);
    let held = w.engine.after_sleep(since, 3600.0, woke).unwrap();
    assert_eq!(hold(&w, &asleep), Value::from("after_sleep"));
    assert_eq!(hold(&w, &awake), Value::Null);
    assert_eq!(held, 1);
}

/// The request file of `key`.
fn request_file(w: &World, key: &str) -> std::path::PathBuf {
    w.store
        .state_dir
        .join(car_store::schedule::USAGE_CHECKS)
        .join(key)
}

/// One click, one reading: a request answered "still limited" whose file outlived the watcher is not read for again.
#[test]
fn an_answered_request_is_not_read_for_twice() {
    let mut w = scratch("once");
    let thread = limit(&mut w, BASE + 7200.0);
    let key = w.record(&thread);
    w.sim.usage_out.store(2, Ordering::SeqCst);
    assert!(w.store.ask_usage_check(&key, BASE + 1.0, "retry").unwrap());
    let request = std::fs::read(request_file(&w, &key)).unwrap();
    w.tick(1.0);
    let limited = (Value::from("still_limited"), Value::Null);
    assert_eq!(said(&w, &key), limited);
    std::fs::write(request_file(&w, &key), &request).unwrap();
    // 40 seconds later the limit has lifted, and nobody asked again.
    w.sim.usage_out.store(0, Ordering::SeqCst);
    w.tick(40.0);
    assert!(!request_file(&w, &key).exists());
    assert_eq!(said(&w, &key), limited);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
}

/// The clock went back an hour after an answer: a new request is not taken for the one answered then.
#[test]
fn an_answer_from_before_the_clock_went_back_is_not_this_requests() {
    let mut w = scratch("hourback");
    let thread = limit(&mut w, BASE + 7200.0);
    let key = w.record(&thread);
    w.sim.usage_out.store(2, Ordering::SeqCst);
    w.clock.turn(3600.0);
    let first = w.clock.now();
    assert!(w.store.ask_usage_check(&key, first, "retry").unwrap());
    w.tick(1.0);
    assert_eq!(said(&w, &key).0, Value::from("still_limited"));
    w.clock.turn(-3600.0);
    let again = w.clock.now();
    assert!(w.store.ask_usage_check(&key, again, "retry").unwrap());
    w.tick(200.0);
    assert!(!request_file(&w, &key).exists());
    let busy = (Value::from("not_checked"), Value::from("busy"));
    assert_eq!(said(&w, &key), busy);
}

/// A second click while the first one's reading is being made stands for the next look, which answers it too.
#[test]
fn a_request_made_during_the_reading_is_not_taken_with_the_first() {
    let mut w = scratch("second");
    let thread = limit(&mut w, BASE + 7200.0);
    let key = w.record(&thread);
    w.sim.usage_out.store(2, Ordering::SeqCst);
    let asked = w.clock.now();
    assert!(w.store.ask_usage_check(&key, asked, "retry").unwrap());
    let (file, clock) = (request_file(&w, &key), w.clock.clone());
    let during = file.clone();
    meter::during("backend.usage", move || {
        clock.turn(3.0);
        std::fs::write(&during, format!("{:?} rescan", clock.now())).unwrap();
    });
    w.tick(1.0);
    assert!(file.exists(), "the second click went with the first");
    w.tick(1.0);
    assert!(!file.exists());
    let shown = w.store.usage_checks_shown(BASE).unwrap();
    let Some(Value::Object(entry)) = shown.get(key.as_str()) else {
        panic!("nothing said");
    };
    assert_eq!(entry.get("source"), Some(&Value::from("rescan")));
    assert_eq!(entry.get("read"), Some(&Value::from("still_limited")));
}
