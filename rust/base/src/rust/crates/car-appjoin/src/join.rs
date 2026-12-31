//! What a product hands over, and the few questions both halves of the adapter ask the same way.

use crate::hands::Hands;
use crate::memory::{Memory, Stop};
use car_machine::app::error::{Answer, FaultKind, Found, Read, ReadFault};
use car_machine::app::evidence::{Check, Conversation, Instance, Scope};
use car_machine::app::ids::{ConversationId, KindId, RouteId, Time};
use car_machine::app::spec::{self, Edition, FailureKind, RouteSpec, Spec};
use car_machine::app::traits::{Application, CheckRequest, Reader, check};
use car_machine::pyval::Py;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

/// The word every read that gave no answer becomes. The engine holds at it.
pub(crate) const UNREAD: &str = "SourceError";

/// The product's parts. They are lent for one question at a time, so a part may be made anew for each, of borrowed pieces.
pub trait App {
    /// Fixed for the lifetime of a join.
    fn rules(&self) -> crate::Rules {
        crate::Rules::default()
    }

    /// For reusable steps only. Return the occurrence identity time from the
    /// very observation that produced this check. If the two cannot be tied
    /// together, the stop is unreadable until the next successful check.
    fn step_identity(&self, _seen: &Check) -> Answer<Time> {
        Answer::of(None, "step_not_identified")
    }

    /// True only if each file request, answer and claim path is permanently
    /// single-use, including after expiry and restart, or if custom hands verify
    /// and remove the exact request by handle. Applies to both timeout and undo.
    fn safe_relay_cleanup(&self) -> bool {
        false
    }

    fn with(&self, ask: &mut dyn FnMut(&Application<'_>));
}

/// Everything a product gives the adapter.
pub struct Parts {
    pub spec: &'static Spec,
    /// The one surface and root this engine watches. Another home is another engine.
    pub scope: Scope,
    pub edition: Edition,
    /// The route a continuation goes by.
    pub route: RouteId,
    pub app: Box<dyn App>,
    pub hands: Box<dyn Hands>,
    /// The engine's own clock: seconds since 1970.
    pub clock: Box<dyn Fn() -> f64>,
}

/// Why a product cannot be joined at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotJoined {
    /// The product's tables do not agree with each other.
    Tables,
    /// The scope is another product's.
    Scope,
    /// The route is not in the tables, is of another surface, or is not this edition's.
    Route,
    /// The engine knows a used-up limit by one word, `usage_limit`. A table that calls it otherwise, or calls something
    /// else that, would be waited for by the wrong rules.
    LimitWord,
}

pub struct Join {
    pub(crate) spec: &'static Spec,
    pub(crate) scope: Scope,
    pub(crate) edition: Edition,
    pub(crate) route: &'static RouteSpec,
    pub(crate) rules: crate::Rules,
    pub(crate) app: Box<dyn App>,
    pub(crate) hands: Box<dyn Hands>,
    clock: Box<dyn Fn() -> f64>,
    pub(crate) memory: RefCell<Memory>,
    /// The kinds a person chose beyond the standard ones.
    pub(crate) kinds: RefCell<BTreeSet<String>>,
    /// The conversation the next usage is for, and what the last reading was of.
    pub(crate) subject: RefCell<Option<String>>,
    pub(crate) reading: RefCell<Option<(String, String)>>,
}

impl Join {
    pub fn new(parts: Parts) -> Result<Rc<Self>, NotJoined> {
        let spec = parts.spec;
        if !spec::validate(spec).is_empty() {
            return Err(NotJoined::Tables);
        }
        if parts.scope.product() != spec.product.id {
            return Err(NotJoined::Scope);
        }
        let limit = |word: &str| word == "usage_limit";
        if spec
            .failures
            .iter()
            .any(|rule| limit(rule.category.as_str()) != (rule.kind == FailureKind::Limit))
        {
            return Err(NotJoined::LimitWord);
        }
        let route = spec
            .routes
            .iter()
            .find(|route| route.id == parts.route && route.surface == parts.scope.surface)
            .filter(|route| {
                route.edition == Edition::Standard || parts.edition == Edition::Advanced
            })
            .ok_or(NotJoined::Route)?;
        Ok(Rc::new(Self {
            spec,
            scope: parts.scope,
            edition: parts.edition,
            route,
            rules: parts.app.rules(),
            app: parts.app,
            hands: parts.hands,
            clock: parts.clock,
            memory: RefCell::default(),
            kinds: RefCell::default(),
            subject: RefCell::default(),
            reading: RefCell::default(),
        }))
    }

    /// The conversations the last scan could not read. Each one is held by its own look; this is for a person to see.
    pub fn unread(&self) -> Vec<(String, &'static str)> {
        self.memory.borrow().unread.clone()
    }

    pub(crate) fn now(&self) -> Py<Time> {
        Time::new((self.clock)()).ok_or(UNREAD)
    }

    /// Lend the parts to `ask`. A part that lends nothing, or lends twice, has given no answer.
    pub(crate) fn ask<T>(&self, mut ask: impl FnMut(&Application<'_>) -> Py<T>) -> Py<T> {
        let mut found = None;
        let mut times = 0_u32;
        self.app.with(&mut |app| {
            times = times.saturating_add(1);
            if times == 1 {
                found = Some(ask(app));
            }
        });
        found.filter(|_| times == 1).unwrap_or(Err(UNREAD))
    }

    pub(crate) fn read<T>(&self, mut ask: impl FnMut(&dyn Reader) -> Read<T>) -> Py<T> {
        self.ask(|app| ask(app.reader.ok_or(UNREAD)?).map_err(|_| UNREAD))
    }

    pub(crate) fn conversation(&self, thread: &str) -> Py<Conversation> {
        ConversationId::read(self.spec.product.id, thread)
            .and_then(|id| Conversation::new(self.scope.clone(), id))
            .ok_or(UNREAD)
    }

    /// The newest stop known of this conversation. Without one there is nothing to ask the app about.
    pub(crate) fn stop(&self, thread: &str) -> Py<Stop> {
        self.memory.borrow().newest(thread).cloned().ok_or(UNREAD)
    }

    /// A new look at a conversation, by its newest known stop.
    pub(crate) fn look(&self, thread: &str) -> Py<(Stop, Check)> {
        let stop = self.stop(thread)?;
        let seen = self.look_at(thread, &stop)?;
        // A restored row may belong to an older history. Movement away from it
        // says nothing about whether the current failure itself has been superseded.
        if let Answer::Known(event) = &seen.current
            && *event != stop.anchor.event
        {
            let current = self.memory.borrow().event(thread, event.as_str()).cloned();
            if let Some(current) = current {
                let checked = self.look_at(thread, &current)?;
                if !checked.current.holds(|now| now == event) {
                    return Err(UNREAD);
                }
                return self.identify(thread, current, checked);
            }
        }
        self.identify(thread, stop, seen)
    }

    pub(crate) fn look_at(&self, thread: &str, stop: &Stop) -> Py<Check> {
        let request = CheckRequest {
            conversation: self.conversation(thread)?,
            stop: stop.anchor.clone(),
            not_older_than: self.now()?,
        };
        self.read(|reader| {
            // Asked after the part has looked. A clock that cannot be read then puts the answer in the future: a fault.
            let after = || Time::new((self.clock)()).unwrap_or(request.not_older_than);
            check(reader, std::slice::from_ref(&request), after)
                .pop()
                .unwrap_or(Err(ReadFault::new(FaultKind::Malformed, "no_answer")))
        })
    }

    /// The one installation this engine watches: what the look saw, else the only one the app names in this scope.
    pub(crate) fn instance(&self, seen: Option<&Check>) -> Py<Option<Instance>> {
        if let Some(Answer::Known(instance)) = seen.map(|seen| &seen.instance) {
            return if instance.scope == self.scope {
                Ok(Some(instance.clone()))
            } else {
                Err(UNREAD)
            };
        }
        let found: Found<Instance> = self.read(|reader| reader.discover())?;
        match found.only(|one| one.scope == self.scope) {
            Answer::Known(one) => Ok(one.cloned()),
            Answer::Unknown(_) => Err(UNREAD),
        }
    }

    /// Whether conversations of this kind are watched: those of the standard edition, and in the advanced one those a
    /// person chose.
    pub(crate) fn watches(&self, kind: &Answer<KindId>) -> Answer<bool> {
        self.watches_with(kind, &self.kinds.borrow())
    }

    pub(crate) fn watches_with(
        &self,
        kind: &Answer<KindId>,
        chosen: &BTreeSet<String>,
    ) -> Answer<bool> {
        let standard = self.spec.may_watch(kind, Edition::Standard);
        if self.edition == Edition::Standard || standard.holds(|yes| *yes) {
            return standard;
        }
        let chosen = kind.as_ref().map(|kind| chosen.contains(kind.as_str()));
        Answer::every([self.spec.may_watch(kind, Edition::Advanced), chosen])
    }

    /// Why nothing can be sent at all, by the tables: the route waits for a number nobody measured, or has no words.
    pub fn shut(&self) -> Option<&'static str> {
        if !self.route.words {
            return Some("route_without_words");
        }
        self.route.unmeasured().map(|why| why.as_str())
    }

    /// Whether everything the route needs was seen to hold in the installation that is there now.
    pub(crate) fn proven(&self, seen: Option<&Check>) -> bool {
        let Ok(Some(instance)) = self.instance(seen) else {
            return false;
        };
        self.read(|reader| reader.probe(&instance, &self.route.id))
            .is_ok_and(|probe| probe.proves(self.route.evidence).holds(|yes| *yes))
    }
}
