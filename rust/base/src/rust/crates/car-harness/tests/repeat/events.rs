//! Every event kind a watcher meets, as a repeatable action over one engine (tests/rustdiff/soak.py's DAY and the
//! failures around it), then all of them in one world in a seeded random order. Each edition's test runs these with
//! its own plug.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use car_policy::plug::Guarded;

use crate::meter::{self, Bounded, Found, Seeded, asked, plant, wanted};
use crate::world::{self, Clock, World};

pub type Plug = dyn Fn(&Path, &Path, Clock) -> Arc<Guarded>;

/// One action: its name, the seam of the test's world it passes (where its own fault is planted), and one round of it.
pub struct Event {
    pub name: &'static str,
    pub seam: &'static str,
    pub round: fn(&mut World),
}

/// Ticks until `thread`'s record has ended or says it waits for a person, at most `most`.
fn settle(world: &mut World, thread: &str, most: usize) {
    for _ in 0..most {
        world.tick(65.0);
        let (state, _) = world.state(thread);
        if !state.is_empty()
            && car_machine::vocab_gen::domain_states::TERMINAL.contains(&state.as_str())
        {
            break;
        }
    }
}

/// A failure, the wait, the continuation, its turn, the settled record; then an hour of the day passes.
fn usage_limit(world: &mut World, thread: &str, outcome: u8) {
    let now = world.clock.now();
    world.sim.outcome.store(outcome, Ordering::SeqCst);
    world.codex(|codex| codex.fail_usage(thread, now, now + 600.0));
    world.tick(1.0);
    world.watch(1.0);
    world.clock.turn(700.0);
    settle(world, thread, 12);
    world.sim.outcome.store(world::ACCEPTED, Ordering::SeqCst);
    end(world, thread);
}

/// The person writes in the conversation: what is still waiting there ends, and the history stays a person's length.
fn end(world: &mut World, thread: &str) {
    world.clock.turn(3600.0);
    let now = world.clock.now();
    world.codex(|codex| {
        codex.complete(thread, now);
        codex.trim(thread, 12);
    });
    world.tick(30.0);
    world.tick(30.0);
}

/// Codex's codes of one kind, the next one each time: what is sent again, and what is left to the person.
const PASSING: [&str; 4] = [
    "serverOverloaded",
    "rateLimitExceeded",
    "httpConnectionFailed",
    "responseStreamDisconnected",
];
const REFUSED: [&str; 3] = ["badRequest", "cyberPolicy", "responseTooManyFailedAttempts"];

fn fails(world: &mut World, codes: &[&str]) {
    let thread = world.conversation();
    let code = codes[world.turn % codes.len()];
    world.met.insert(format!("code {code}"));
    let now = world.clock.now();
    world.codex(|codex| codex.fail_with(&thread, now, code));
    world.tick(1.0);
    settle(world, &thread, 6);
    end(world, &thread);
}

fn sends(world: &mut World, outcome: u8) {
    let thread = world.conversation();
    usage_limit(world, &thread, outcome);
}

/// One task failing again after each continuation: the turns of one conversation, each a try of the same work.
fn again_and_again(world: &mut World, outcome: u8) {
    let thread = world.new_conversation();
    let now = world.clock.now();
    world.sim.outcome.store(outcome, Ordering::SeqCst);
    world.codex(|codex| codex.fail_usage(&thread, now, now + 60.0));
    for _ in 0..24 {
        world.tick(700.0);
        let (state, _) = world.state(&thread);
        if state.ends_with("_exhausted") {
            break;
        }
    }
    world.sim.outcome.store(world::ACCEPTED, Ordering::SeqCst);
    world.codex(|codex| codex.archive(&thread));
}

#[path = "asked.rs"]
mod asked_history;
pub use asked_history::helper;

pub const EVENTS: [Event; 33] = [
    Event {
        name: "event-tick",
        seam: "tick",
        round: |world| world.tick(30.0),
    },
    Event {
        name: "event-watch",
        seam: "watch",
        round: |world| world.watch(1.0),
    },
    Event {
        name: "event-usage-limit",
        seam: "backend.send",
        round: |world| sends(world, world::ACCEPTED),
    },
    Event {
        name: "event-usage-limit-new-conversation",
        seam: "backend.loaded",
        round: |world| {
            let thread = world.new_conversation();
            usage_limit(world, &thread, world::ACCEPTED);
            world.codex(|codex| codex.archive(&thread));
        },
    },
    Event {
        name: "event-transient",
        seam: "log",
        round: |world| fails(world, &PASSING),
    },
    Event {
        name: "event-unauthorized",
        seam: "log",
        round: |world| fails(world, &["unauthorized"]),
    },
    Event {
        name: "event-bad-request",
        seam: "log",
        round: |world| fails(world, &REFUSED),
    },
    Event {
        name: "event-other-error",
        seam: "log",
        round: |world| fails(world, &["other"]),
    },
    Event {
        name: "event-new-conversation",
        seam: "tick",
        round: |world| {
            let thread = world.new_conversation();
            let now = world.clock.now();
            world.codex(|codex| codex.complete(&thread, now));
            world.tick(30.0);
        },
    },
    Event {
        name: "event-app-cycle",
        seam: "backend.app_identity",
        round: |world| {
            let thread = world.conversation();
            world.close_app();
            let now = world.clock.now();
            world.codex(|codex| codex.fail_usage(&thread, now, now + 60.0));
            world.tick(1.0);
            world.tick(200.0);
            world.open_app();
            settle(world, &thread, 8);
            end(world, &thread);
        },
    },
    Event {
        name: "event-not-loaded",
        seam: "backend.loaded",
        round: |world| {
            let thread = world.conversation();
            world
                .sim
                .unloaded
                .lock()
                .expect("unloaded")
                .insert(thread.clone());
            let now = world.clock.now();
            world.codex(|codex| codex.fail_usage(&thread, now, now + 60.0));
            world.tick(1.0);
            world.tick(200.0);
            world.tick(65.0);
            world.sim.unloaded.lock().expect("unloaded").clear();
            settle(world, &thread, 8);
            end(world, &thread);
        },
    },
    Event {
        name: "event-still-limited",
        seam: "backend.usage",
        round: |world| {
            let thread = world.conversation();
            let now = world.clock.now();
            world.sim.usage_out.store(1, Ordering::SeqCst);
            world.codex(|codex| codex.fail_usage(&thread, now, now + 60.0));
            world.tick(1.0);
            world.tick(200.0);
            world.tick(65.0);
            world.sim.usage_out.store(0, Ordering::SeqCst);
            world.clock.turn(1900.0);
            settle(world, &thread, 8);
            end(world, &thread);
        },
    },
    Event {
        name: "event-left-in-queue",
        seam: "backend.send",
        round: |world| sends(world, world::QUEUED),
    },
    Event {
        name: "event-send-not-started",
        seam: "backend.send",
        round: |world| sends(world, world::NOT_STARTED),
    },
    Event {
        name: "event-send-unknown",
        seam: "backend.send",
        round: |world| sends(world, world::UNKNOWN),
    },
    Event {
        name: "event-send-raised",
        seam: "backend.send",
        round: |world| sends(world, world::RAISED),
    },
    Event {
        name: "event-recovery-turn-fails",
        // Not backend.send: the advanced edition's daily limit on sends lets only some rounds reach it.
        seam: "log",
        round: |world| sends(world, world::TURN_FAILS),
    },
    Event {
        name: "event-turn-does-nothing",
        seam: "backend.send",
        round: |world| sends(world, world::NO_PROGRESS),
    },
    Event {
        name: "event-turn-stopped",
        seam: "backend.send",
        round: |world| sends(world, world::STOPPED),
    },
    Event {
        name: "event-turn-joined",
        seam: "backend.send",
        round: |world| sends(world, world::JOINED),
    },
    Event {
        // It never says it ended: a day later its outcome is called unknown.
        name: "event-turn-never-ends",
        seam: "backend.send",
        round: |world| {
            let thread = world.new_conversation();
            let now = world.clock.now();
            world.sim.outcome.store(world::RUNS_ON, Ordering::SeqCst);
            world.codex(|codex| codex.fail_usage(&thread, now, now + 60.0));
            world.tick(1.0);
            world.tick(200.0);
            world.tick(65.0);
            world.tick(90_000.0);
            world.sim.outcome.store(world::ACCEPTED, Ordering::SeqCst);
            settle(world, &thread, 2);
            world.codex(|codex| codex.archive(&thread));
        },
    },
    Event {
        // Each continuation does some work and fails again, until the limit on tries ends the task.
        name: "event-tries-used-up",
        seam: "backend.send",
        round: |world| again_and_again(world, world::FAILS_LATE),
    },
    Event {
        // Each one fails with nothing done, until the limit on those ends it sooner.
        name: "event-nothing-done-again-and-again",
        seam: "backend.send",
        round: |world| again_and_again(world, world::TURN_FAILS),
    },
    Event {
        // A limit that names no reset is asked about every quarter of an hour, and given up on after
        // usage_never_available_seconds (a week; the world's 5400 s).
        name: "event-limit-without-a-reset",
        seam: "backend.usage",
        round: |world| {
            let thread = world.new_conversation();
            let now = world.clock.now();
            world.sim.usage_out.store(2, Ordering::SeqCst);
            world.codex(|codex| codex.fail_with(&thread, now, "usageLimitExceeded"));
            world.tick(1.0);
            // A look a little under its gap (1.5 times the conservative poll) apart, until it is given up on.
            for _ in 0..8 {
                world.tick(1300.0);
                if world.state(&thread).0 == "terminal_failure" {
                    break;
                }
            }
            world.sim.usage_out.store(0, Ordering::SeqCst);
            world.codex(|codex| codex.archive(&thread));
        },
    },
    Event {
        name: "event-timeout",
        seam: "log",
        round: |world| {
            let thread = world.conversation();
            let now = world.clock.now();
            world.codex(|codex| {
                codex.fail_saying(
                    &thread,
                    now,
                    "{\"requestEnded\": {\"httpStatusCode\": 408}}",
                )
            });
            world.tick(1.0);
            settle(world, &thread, 6);
            end(world, &thread);
        },
    },
    Event {
        // The app-server says lines longer than are read and lines nobody asked for (car-codex appserver `said`).
        name: "event-app-server-says",
        seam: "app-server line",
        round: |_| {
            let long = format!("{{\"method\": \"{}\"}}", "m".repeat(300));
            for _ in 0..80 {
                car_codex::appserver::said(&long);
            }
            meter::passed("app-server line");
        },
    },
    Event {
        name: "event-user-writes-first",
        seam: "log",
        round: |world| {
            let thread = world.conversation();
            let now = world.clock.now();
            world.codex(|codex| codex.fail_usage(&thread, now, now + 600.0));
            world.tick(1.0);
            world.codex(|codex| codex.complete(&thread, now + 5.0));
            world.tick(30.0);
            world.tick(30.0);
            end(world, &thread);
        },
    },
    Event {
        name: "event-archived",
        seam: "log",
        round: |world| {
            let thread = world.new_conversation();
            let now = world.clock.now();
            world.codex(|codex| codex.fail_usage(&thread, now, now + 60.0));
            world.tick(1.0);
            world.codex(|codex| codex.archive(&thread));
            world.clock.turn(200.0);
            settle(world, &thread, 4);
        },
    },
    Event {
        name: "event-turned-off-and-on",
        seam: "tick",
        round: |world| {
            let now = world.clock.now();
            let _ = world.store.set_enabled(false, now);
            world.tick(30.0);
            let _ = world.store.set_enabled(true, now + 30.0);
            world.tick(30.0);
        },
    },
    Event {
        name: "event-history-asked",
        seam: "history pages",
        round: asked_history::history,
    },
    Event {
        name: "event-history-asked-fails",
        seam: "history restart",
        round: asked_history::restart,
    },
    Event {
        name: "event-queue-asked",
        seam: "queue pages",
        round: asked_history::queue,
    },
    Event {
        name: "event-history-unreadable",
        seam: "log",
        round: |world| {
            let history = world.codex(|codex| codex.root.join("thread_history_1.sqlite"));
            let aside = history.with_extension("aside");
            std::fs::rename(&history, &aside).expect("aside");
            world.clock.turn(30.0);
            let _ = world.engine.tick();
            std::fs::rename(&aside, &history).expect("back");
            meter::passed("log");
            world.tick(30.0);
        },
    },
];

/// The rounds of one action before it is judged: N. Its planted fault leaves something in every round, so fewer do.
pub const ROUNDS: u64 = 4;
const PLANTED: usize = 2;
/// Its fault is measured from the call where the action's own first reading is: a table with a limit that is still
/// warming before that rises beside the fault, and hid it from the rule (12-29, `LocalSource::accepted`).
const WARMED: usize = ROUNDS as usize - PLANTED;

/// The engine's own memories that have a limit.
pub const BOUNDED: [(&str, &str); 13] = [
    (
        "Engine::collect_one",
        "the newest 20000 turns taken up (car-engine detect.rs SKIPS_KEPT, `passed_known`)",
    ),
    (
        "Engine::sighted",
        "REMEMBERED proofs seen in the queue, then it starts again (car-engine resend.rs `seen_queued`)",
    ),
    (
        "Engine::traceless",
        "REMEMBERED uncertain sends found nowhere, then it starts again (car-engine resend.rs `no_trace`)",
    ),
    (
        "Engine::after_send",
        "REMEMBERED uncertain sends whose original this engine made, each gone with its record's wait (car-engine resend.rs `own_sends`)",
    ),
    (
        "Engine::unadmit",
        "512 failures left alone, then it starts again (car-engine relaxed.rs `unadmitted`)",
    ),
    (
        "Engine::announce",
        "4096 announcements, then it starts again (car-engine announce.rs `announced`)",
    ),
    (
        "Engine::say_passed_over",
        "the newest 20000 turns passed over (car-engine detect.rs SKIPS_KEPT)",
    ),
    (
        "Engine::skip",
        "the newest 20000 turns passed over (car-engine detect.rs SKIPS_KEPT)",
    ),
    (
        "detect::turn_key",
        "the newest 20000 turns passed over (car-engine detect.rs SKIPS_KEPT)",
    ),
    (
        "Engine::corroborated",
        "512 failures found to be no usage limit, then it starts again (car-engine detect.rs `uncorroborated`)",
    ),
    (
        "Engine::loaded",
        "512 conversations' last look, then it starts again (car-engine freshness.rs `loaded_cache`)",
    ),
    (
        "Lags::fold",
        "512 conversations seen behind their history, the longest ago forgotten (car-engine lags.rs LAGS_KEPT)",
    ),
    (
        "LocalSource::accepted",
        "the last turn taken by each of 1024 conversations, the oldest let go first (car-codex source/changes.rs OWNERS_HELD)",
    ),
];

fn one(
    edition: &str,
    event: &Event,
    plug: &Plug,
    bounded: &Bounded,
    rounds: usize,
    warmed: usize,
) -> Found {
    let mut world = World::new(&format!("{edition}-{}", event.name), plug);
    let cache = world.cache();
    for _ in 0..warmed {
        (event.round)(&mut world);
    }
    let found = meter::check(event.name, rounds, bounded, &*cache, &mut || {
        (event.round)(&mut world)
    });
    for each in &world.met {
        println!("    met: {each}");
    }
    found
}

/// Every action in an order the seed gives, `rounds` times over, in ONE world: what only a mixture keeps.
pub fn mixed(edition: &str, plug: &Plug, bounded: &Bounded, seed: u64, rounds: usize) -> Found {
    let mut world = World::new(&format!("{edition}-mix"), plug);
    let cache = world.cache();
    // Each broken database must stay broken, without disabling detection in the ordinary home.
    let mut broken = std::collections::BTreeMap::new();
    let mut order = Seeded(seed);
    let name = format!("events mixed, seed {seed}");
    meter::check(&name, rounds, bounded, &*cache, &mut || {
        for each in order.order(EVENTS.len()) {
            let event = &EVENTS[each];
            let home = if event.name.contains("-asked") {
                broken
                    .entry(event.name)
                    .or_insert_with(|| World::new(&format!("{edition}-mix-{each}"), plug))
            } else {
                &mut world
            };
            (event.round)(home);
        }
    })
}

/// The name that asks for the mix.
pub const MIX: &str = "events-mixed";

/// The whole check for one edition: each action alone, each action's planted fault, the mix.
pub fn all(edition: &str, plug: &Plug, bounded: &Bounded, rounds: u64) {
    let names = EVENTS.iter().map(|event| event.name).chain([MIX]);
    if meter::spread(names) {
        return;
    }
    let rounds = asked("CAR_REPEAT_ROUNDS", rounds) as usize;
    let mut wrong: Vec<String> = Vec::new();
    for event in EVENTS.iter().filter(|event| wanted(event.name)) {
        let began = Instant::now();
        let found = one(edition, event, plug, bounded, rounds, 0);
        println!("{}", found.told());
        if !found.kept.is_empty() {
            wrong.push(format!("{edition}: kept: {}", found.told()));
        }
        // Its own fault: the world keeps 48 bytes each time this action passes its seam, and the check says so.
        plant(event.seam);
        let found = one(edition, event, plug, bounded, PLANTED, WARMED);
        plant("");
        if found.kept.is_empty() || !found.named("planted_leak") {
            wrong.push(format!(
                "{edition}: {}: the fault planted at {} was not caught: {}",
                event.name,
                event.seam,
                found.told()
            ));
        }
        println!(
            "    {:.1} s, its planted fault at {} included",
            began.elapsed().as_secs_f64(),
            event.seam
        );
    }
    if wanted(MIX) {
        let began = Instant::now();
        let seed = asked("CAR_REPEAT_SEED", 20_261_219);
        println!("events mixed: CAR_REPEAT_SEED={seed} replays this order");
        let found = mixed(
            edition,
            plug,
            bounded,
            seed,
            asked("CAR_REPEAT_MIX", 1) as usize,
        );
        println!(
            "{}\n    {:.1} s",
            found.told(),
            began.elapsed().as_secs_f64()
        );
        if !found.kept.is_empty() {
            wrong.push(format!("{edition}: kept by the mix: {}", found.told()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}
