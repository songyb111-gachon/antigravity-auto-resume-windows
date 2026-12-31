//! The runner as `Sender` (src/traits.rs) tells it, step by step, over a store in memory. It is made small and is no engine: it
//! shows that the order can be followed with what the boundary gives.
use super::app::App;
use super::common::filled;
use super::sending;
use super::shapes::*;
use car_machine::app::error::*;
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::spec::*;
use car_machine::app::traits::*;
use std::cell::{Cell, RefCell};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// It is in the conversation: seen by its proof.
    Proven,
    /// The act was done and nothing proves what came of it. The reservation stays open.
    Unclear,
    /// The stop is over; the reservation is closed.
    Over,
    /// Nothing was done, for this reason; the reservation is given back.
    Waits(&'static str),
    /// Consent is gone, or another reservation is open.
    NotAllowed,
}

/// One conversation's reservation and consent. `lock_waits` is how long each taking of the write lock takes.
#[derive(Default)]
pub struct Store {
    pub open: Cell<Option<Time>>,
    pub reservations: Cell<u32>,
    pub pause_at: Cell<Option<f64>>,
    pub lock_waits: RefCell<Vec<f64>>,
}

impl Store {
    fn consent(&self, app: &App) -> bool {
        let pause = self.pause_at.get();
        pause.is_none_or(|pause| app.clock.get() < pause)
    }

    fn reserve(&self, app: &App) -> Option<Time> {
        if self.open.get().is_some() || !self.consent(app) {
            return None;
        }
        self.reservations.set(self.reservations.get() + 1);
        self.open.set(Some(app.now()));
        self.open.get()
    }

    fn locked(&self, app: &App) {
        let mut waits = self.lock_waits.borrow_mut();
        if !waits.is_empty() {
            app.pass(waits.remove(0));
        }
    }
}

fn ask(app: &App) -> Read<Check> {
    let request = CheckRequest {
        conversation: app.conversation.clone(),
        stop: app.stop.anchor(),
        not_older_than: app.now(),
    };
    check(app, &[request], || app.now()).remove(0)
}

/// Step 3: why nothing may be done now, if so.
fn last_look(app: &App, route: &RouteSpec) -> Result<Check, End> {
    let look = ask(app).map_err(|_| End::Waits("unread"))?;
    match look.still_stopped() {
        Answer::Known(false) => return Err(End::Over),
        Answer::Known(true) => {}
        Answer::Unknown(_) => return Err(End::Waits("not_known_stopped")),
    }
    if !look.open_to(route.owner).holds(|yes| *yes) {
        return Err(End::Waits("not_open"));
    }
    let pool = look.pool.clone().needed();
    let quota = QuotaKey {
        owner: look.account.clone(),
        pool: pool.map_err(|_| End::Waits("no_pool"))?,
    };
    let usage = app.usage(look.conversation.scope(), &quota);
    let live = usage.map_err(|_| End::Waits("no_usage"))?.live;
    if !live.as_ref().and_then(Live::some_left).holds(|yes| *yes) {
        return Err(End::Waits("no_usage"));
    }
    let nothing = app.application().nothing_waits(&look.conversation);
    if !nothing.holds(|yes| *yes) {
        return Err(End::Waits("something_waits"));
    }
    Ok(look)
}

fn act(app: &App, route: &RouteSpec, prepared: &Prepared, words: &str) {
    assert!(words.chars().count() <= route.max_chars as usize);
    match prepared.act() {
        Act::Start(start) => {
            let line = sending::command_line(prepared, words);
            let home = start.home.as_ref().map(|home| home.value.clone());
            app.done(home, line);
        }
        Act::Write(write) => {
            let Place::Helper(helper) = write.to else {
                panic!("{prepared:?}");
            };
            let text = filled(&write.body, words, MARKER, CLIENT);
            app.write_to_helper(helper, text);
        }
        _ => panic!("{prepared:?}"),
    }
}

/// One send. `words` has the marker already where the marker is the proof.
pub fn send(app: &App, store: &Store, route: &RouteSpec, proof: &Proof, words: &str) -> End {
    // 1. The reservation.
    let Some(reserved_at) = store.reserve(app) else {
        return End::NotAllowed;
    };
    let ends = |end: End| {
        store.open.set(None);
        end
    };
    'prepare: for _ in 0..3 {
        // 2. `PrepareRequest.check` wants a look of its own, before the last one.
        let Ok(first) = ask(app) else {
            return ends(End::Waits("unread"));
        };
        let now = app.now();
        let request = PrepareRequest {
            check: &first,
            cause: Cause::Stop(&app.stop),
            route,
            proof,
            reserved_at,
            not_before: now,
            now,
        };
        let Ok(prepared) = app.prepare(&request) else {
            return ends(End::Waits("not_prepared"));
        };
        for _ in 0..3 {
            // 3. The last look, with no lock held.
            let look = match last_look(app, route) {
                Ok(look) => look,
                Err(end) => {
                    app.drop_prepared(prepared);
                    return ends(end);
                }
            };
            // 4. The write lock: consent, the reservation, the times; then the act, once.
            store.locked(app);
            if !store.consent(app) || store.open.get() != Some(reserved_at) {
                app.drop_prepared(prepared);
                return ends(End::NotAllowed);
            }
            match prepared.timing(&look, app.now()) {
                Timing::LookAgain => continue,
                Timing::PrepareAgain => {
                    app.drop_prepared(prepared);
                    continue 'prepare;
                }
                Timing::Act => act(app, route, &prepared, words),
            }
            // 5. No lock. The reply, or none.
            let receipt = app.receipt(&prepared, &reply(app, route));
            return if proven(app, route, proof, &receipt) {
                ends(End::Proven)
            } else {
                End::Unclear
            };
        }
        app.drop_prepared(prepared);
        return ends(End::Waits("no_time"));
    }
    ends(End::Waits("no_time"))
}

/// The reply, if it comes while the route waits for it.
fn reply<'a>(app: &'a App, route: &RouteSpec) -> WireReply<'a> {
    let longest = route.reply_wait.expect("measured").as_secs_f64();
    app.pass(app.takes.get().min(longest));
    match &app.answers {
        Some(text) if app.takes.get() <= longest => WireReply {
            bytes: text.as_bytes(),
            exit: app.exit,
        },
        _ => WireReply {
            bytes: b"",
            exit: None,
        },
    }
}

/// Whether what was sent is known to have arrived. It can be asked again at any later moment.
pub fn proven(app: &App, route: &RouteSpec, proof: &Proof, receipt: &Answer<Receipt>) -> bool {
    let began = match (proof, receipt) {
        (Proof::Turn, Answer::Known(Receipt::Began(turn))) => Some(turn),
        _ => None,
    };
    let request = HistoryRequest {
        proof: None,
        conversation: app.conversation.clone(),
        after: app.stop.anchor(),
        outcome_of: began.cloned(),
    };
    let Ok(history) = app.history(&request) else {
        return false;
    };
    let from = |one: &Message| one.origin.holds(|origin| *origin == route.arrives_as);
    let arrived = |test: &dyn Fn(&Message) -> bool| {
        let found = history.messages.any(|one| from(one) && test(one));
        found.holds(|yes| *yes)
    };
    match proof {
        Proof::Marker(marker) => arrived(&|one| one.markers == [marker.clone()]),
        Proof::Client(id) => arrived(&|one| one.client_id.as_ref() == Some(id)),
        Proof::Turn => began.is_some_and(|turn| {
            let end = history.outcome.as_ref();
            end.and_then(|end| end.proves(turn, &app.stop))
                .holds(|yes| *yes)
        }),
    }
}
