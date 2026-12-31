//! `keep_going`'s code (seat S7.2e1b; `engine/keepgoing.py`): a conversation a person picked keeps going after a turn
//! that ended well, up to the count they chose, and stops on no progress, a finished plan or an active goal - at P8 and
//! P2.
//!
//! P8's errand, at most once a minute while a conversation is kept going: each one's latest turn - completed with no
//! error, idle IDLE_FOR since, not continued already - gets one continuation of the edition's own words; or its row is
//! stopped, said why (`state/continuations.py` keep_going). Until MK passes, no more than UNMEASURED_COUNT. P2 is
//! empty_response's. Its seams are [`super::emptyreply::LookWorld`]'s.
//!
//! v0.6.27 beta.2 (seat nt-a; NARROW-TRY-DESIGN 2.5 KG, DECISIONS.md "The seven narrowed capabilities" Q-A, Q-B): made
//! with a [`Narrowing`] (the product's world only), a Codex MK has no verdict for (or only a FAIL made on another Codex)
//! checks the plan reading itself instead of keeping to three: a conversation whose plan reads with every step's status a
//! word the reader knows gets the person's count, and the engine's record gains a verified reading; a plan with a status
//! the reader does not know keeps to three and the record a contradicted one (which closes the route); a conversation
//! with no plan gets the person's count only where the engine's record holds K verified readings in a row
//! (`crate::proof::Route::KeepGoingFullCount`). A PASS or a FAIL on the engine in force answers exactly v0.6.26's.

use std::sync::{Arc, Mutex, PoisonError};

use car_codex::values::PROGRESS_ITEM_TYPES;
use car_config::Paths;
use car_machine::json::Value;
use car_policy::plug::{Errand, Guards, HookFailed, View};

use super::emptyreply::{
    Continuations, LookWorld, count, due, enabled, int, key_of, kinds_of, part, rebind,
    waiting_records, word,
};
use super::narrowlook::{Narrowing, Unsettled};
use crate::capabilities::{Binding, Code, Raised, Said, Spoke};
use crate::control::keepgoing::allowed;
use crate::engine::continued::words_pass;
use crate::proof::{Outcome, Route};
use crate::state::scoped::Scoped;
use crate::state::sql::{self, Row};
use crate::vocabulary::{ContinuationKind, GoalStatus, KeepReason, KeepState, Measurement};

pub const CAPABILITY: &str = crate::control::keepgoing::CAPABILITY;
pub const WORDS_KEY: &str = "continue.keep_going";
pub const IDLE_FOR: f64 = 60.0;
pub const LOOK_EVERY: f64 = 60.0;
/// A plan's step statuses read cleanly: at least one step, and every status a word the reader knows (`turns.rs` maps any
/// other to `unknown`) - what MK observes.
pub fn plan_reads_cleanly(statuses: &[String]) -> bool {
    !statuses.is_empty()
        && statuses
            .iter()
            .all(|status| crate::codex::turns::STEP_STATUSES.contains(&status.as_str()))
}

/// What one plan reading tells the engine's record of the KG route (seat nt-a): verified where it reads cleanly,
/// contradicted where a status is a word the reader does not know, nothing where there is no plan or no step.
pub fn plan_outcome(statuses: Option<&[String]>) -> Outcome {
    match statuses {
        Some(statuses) if plan_reads_cleanly(statuses) => Outcome::Verified,
        Some(statuses) if !statuses.is_empty() => Outcome::Contradicted,
        _ => Outcome::Void,
    }
}

/// `allowed` on a Codex where MK is unsettled (seat nt-a, KG): the person's count where this conversation's plan reads
/// cleanly, or - with no plan - where the engine's record opened the route; else no more than UNMEASURED_COUNT.
pub fn allowed_unsettled(count: i64, statuses: Option<&[String]>, unsettled: &Unsettled) -> i64 {
    let full = match statuses {
        Some(statuses) => plan_reads_cleanly(statuses),
        None => unsettled.decision.wide,
    };
    allowed(count, full)
}

fn is_on_row(row: &Row) -> bool {
    sql::py_eq(sql::get(row, "state"), &word(KeepState::On.as_str()))
}

/// A row's int column (`count`, `used`); Err where it is none (the reference's compare would raise).
fn column(row: &Row, name: &str) -> Result<i64, ()> {
    match sql::get(row, name) {
        Value::Int(held) => held.as_i64().ok_or(()),
        _ => Err(()),
    }
}

/// `KeepGoing(paths, home=None)`.
pub struct KeepGoing {
    pub paths: Paths,
    binding: Option<Binding>,
    world: LookWorld,
    looked: Arc<Mutex<Option<f64>>>,
    narrowing: Option<Narrowing>,
}

struct Look {
    binding: Binding,
    world: LookWorld,
    looked: Arc<Mutex<Option<f64>>>,
    narrowing: Option<Narrowing>,
}

impl Errand for Look {
    fn run(&self, view: &dyn View, _guards: &mut Guards<'_>) -> Result<Value, HookFailed> {
        // Seat nt-a: the route's standing and the store's answer are read before the look takes its state, and what its
        // plan readings came to is kept after it lets go (outside the capability's own state, GFR-N1).
        let unsettled = self
            .narrowing
            .as_ref()
            .and_then(|narrowing| narrowing.unsettled(Route::KeepGoingFullCount, view.now()));
        let mut seen = Vec::new();
        let looked = self
            .binding
            .with(|scoped| self.look(scoped, view, unsettled.as_ref(), &mut seen));
        if let (Some(narrowing), Some(unsettled)) = (&self.narrowing, &unsettled) {
            narrowing.keep(unsettled, &seen, view.now());
        }
        match looked {
            Some(Err(())) => Err(HookFailed),
            _ => Ok(Value::Null),
        }
    }
}

impl Look {
    /// `look(view)`: every conversation kept going, looked at; one that cannot be read is looked at again in a minute.
    /// Err is a raise out of the errand (the rows that cannot be read).
    /// `unsettled`: MK's route on an unsettled Codex (seat nt-a; None: v0.6.26's look); `seen` gathers what each plan
    /// reading on it came to.
    fn look(
        &self,
        scoped: &Scoped<'_>,
        view: &dyn View,
        unsettled: Option<&Unsettled>,
        seen: &mut Vec<Outcome>,
    ) -> Result<(), ()> {
        let handle = Continuations { scoped };
        if !handle.on() {
            return Ok(());
        }
        let now = scoped.now();
        *self.looked.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
        let measured = scoped.passed(&word(Measurement::Mk.as_str()));
        // A PASS here is v0.6.26's whatever the store says; only a code made with a Narrowing ever has `unsettled`.
        let unsettled = unsettled.filter(|_| !measured);
        for row in handle.kept().map_err(|_| ())? {
            if !is_on_row(&row) {
                continue;
            }
            let _ = self.one(scoped, &handle, view, &row, now, measured, unsettled, seen);
        }
        Ok(())
    }

    /// `_one`: Err is the reference's raise, caught by `look` (nothing this look).
    #[allow(clippy::too_many_arguments)]
    fn one(
        &self,
        scoped: &Scoped<'_>,
        handle: &Continuations<'_, '_>,
        view: &dyn View,
        row: &Row,
        now: f64,
        measured: bool,
        unsettled: Option<&Unsettled>,
        seen: &mut Vec<Outcome>,
    ) -> Result<(), ()> {
        let thread = sql::get(row, "thread_id").clone();
        match enabled(view, &thread) {
            None => return Err(()),
            Some(false) => return stop(scoped, handle, &thread, KeepReason::ConversationOff),
            Some(true) => {}
        }
        let looks = self.world.looks.as_ref();
        let Ok(Some(turn)) = looks.latest(&thread) else {
            return Ok(());
        };
        match turn.status.as_str() {
            "inProgress" | "other" => return Ok(()),
            "interrupted" => return stop(scoped, handle, &thread, KeepReason::ByPerson),
            "failed" => return stop(scoped, handle, &thread, KeepReason::Failed),
            _ if turn.errored => return stop(scoped, handle, &thread, KeepReason::Failed),
            _ => {}
        }
        let Some(completed) = turn.completed_at else {
            return Ok(());
        };
        if now - (completed as f64) < IDLE_FOR {
            return Ok(());
        }
        let key = key_of(&[CAPABILITY.to_owned(), part(&thread), turn.turn_id.clone()]);
        if handle.get(&key).map_err(|_| ())?.is_some() {
            return Ok(());
        }
        let kinds = kinds_of(&turn);
        if !PROGRESS_ITEM_TYPES
            .iter()
            .any(|kind| kinds.get(*kind).copied().unwrap_or(0) != 0)
        {
            return stop(scoped, handle, &thread, KeepReason::NoProgress);
        }
        let goal = looks.goal(&thread).map_err(|_| ())?;
        if goal.as_deref() == Some(GoalStatus::Active.as_str()) {
            return stop(scoped, handle, &thread, KeepReason::GoalActive);
        }
        let statuses = match looks.plan_statuses(&thread) {
            Ok(statuses) => statuses,
            Err(_) => return stop(scoped, handle, &thread, KeepReason::PlanUnreadable),
        };
        if unsettled.is_some() {
            seen.push(plan_outcome(statuses.as_deref()));
        }
        if statuses
            .as_ref()
            .is_some_and(|statuses| statuses.iter().all(|status| status == "completed"))
        {
            return stop(scoped, handle, &thread, KeepReason::PlanDone);
        }
        let count_chosen = column(row, "count")?;
        let limit = match unsettled {
            Some(unsettled) => allowed_unsettled(count_chosen, statuses.as_deref(), unsettled),
            None => allowed(count_chosen, measured),
        };
        if column(row, "used")? >= limit {
            return stop(scoped, handle, &thread, KeepReason::CountSpent);
        }
        let words = self.world.text(WORDS_KEY);
        if words_pass(&words)
            && handle
                .add(
                    &key,
                    ContinuationKind::KeepGoing,
                    &thread,
                    &words,
                    &int(turn.ordinal),
                    &Value::from(1),
                )
                .map_err(|_| ())?
        {
            count(scoped, "found");
        }
        Ok(())
    }
}

/// `_stop`: the conversation's row stopped, said why; counted when it was.
fn stop(
    scoped: &Scoped<'_>,
    handle: &Continuations<'_, '_>,
    thread: &Value,
    reason: KeepReason,
) -> Result<(), ()> {
    if handle.stop_kept(reason.as_str(), thread).map_err(|_| ())? != 0 {
        count(scoped, "stopped");
    }
    Ok(())
}

impl KeepGoing {
    pub fn new(paths: Paths, world: LookWorld) -> KeepGoing {
        KeepGoing {
            paths,
            binding: None,
            world,
            looked: Arc::new(Mutex::new(None)),
            narrowing: None,
        }
    }

    /// The product's (seat nt-a): MK's route checked by the plan reading itself on an unsettled Codex.
    pub fn narrowed(paths: Paths, world: LookWorld, narrowing: Narrowing) -> KeepGoing {
        KeepGoing {
            narrowing: Some(narrowing),
            ..KeepGoing::new(paths, world)
        }
    }
}

impl Code for KeepGoing {
    fn bind(&mut self, binding: Binding) -> Option<Result<(), Raised>> {
        self.binding = Some(binding);
        Some(Ok(()))
    }

    /// P8: the look, at most once a minute, while a conversation is kept going.
    fn tick(&mut self, _view: &dyn View) -> Spoke {
        let Some(binding) = &self.binding else {
            return Ok(Said::Defer);
        };
        let found = binding.with(|scoped| {
            let rows = Continuations { scoped }.kept().ok()?;
            Some((rows.iter().any(is_on_row), scoped.now()))
        });
        let Some(Some((any, now))) = found else {
            return Ok(Said::Defer);
        };
        let looked = *self.looked.lock().unwrap_or_else(PoisonError::into_inner);
        if !any || !due(looked, now, LOOK_EVERY) {
            return Ok(Said::Defer);
        }
        Ok(Said::Errand(Box::new(Look {
            binding: rebind(binding),
            world: self.world.clone(),
            looked: self.looked.clone(),
            narrowing: self.narrowing.clone(),
        })))
    }

    /// P2: every continuation of this capability waiting, with its words.
    fn records(&mut self, _view: &dyn View) -> Spoke {
        waiting_records(self.binding.as_ref())
    }
}

/// `make(paths)`: the capability's code with the world a code made from `paths` alone has.
pub fn make(paths: &Paths) -> Option<Box<dyn Code>> {
    make_with(paths, LookWorld::bare())
}

/// `KeepGoing(paths, home=...)` with an entry point's or a test's own world.
pub fn make_with(paths: &Paths, world: LookWorld) -> Option<Box<dyn Code>> {
    Some(Box::new(KeepGoing::new(paths.clone(), world)))
}

/// The product's (v0.6.27 beta.2, seat nt-a): [`make_with`] and the narrowed route's seams.
pub fn make_narrowed(
    paths: &Paths,
    world: LookWorld,
    narrowing: Narrowing,
) -> Option<Box<dyn Code>> {
    Some(Box::new(KeepGoing::narrowed(
        paths.clone(),
        world,
        narrowing,
    )))
}
