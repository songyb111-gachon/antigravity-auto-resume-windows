//! A view of one explicitly bound Codex home. Construct it where the
//! watcher already knows the root key, reader and paired transport.
//! It owns neither a polling loop nor consent to perform an act.
use crate::{
    LocalSource,
    transport::{Backend, Route},
};
use car_machine::app::{
    error::{Answer, Coverage, FaultKind, Found, Read, ReadFault, Reason},
    evidence::*,
    ids::*,
    traits::*,
};
use car_machine::json::{Map, Value};
use std::{cell::RefCell, time::Duration};

mod history;
mod meter;
mod reader;
mod scan;
mod sender;
mod tables;
pub use meter::usage_reply;
use sender::{Plan, Slot};
pub use tables::{ADD, CLI, DESKTOP, POOL, PRODUCT, SPEC};

fn word<'a>(map: &'a Map, key: &str) -> Option<&'a str> {
    match map.get(key)? {
        Value::Str(s) => s.as_str(),
        _ => None,
    }
}
fn int(map: &Map, key: &str) -> Option<i64> {
    match map.get(key)? {
        Value::Int(n) => n.as_i64(),
        _ => None,
    }
}
fn number(map: &Map, key: &str) -> Option<f64> {
    match map.get(key)? {
        Value::Float(n) => Some(*n),
        Value::Int(n) => n.to_string().parse().ok(),
        _ => None,
    }
}
fn time(map: &Map, key: &str) -> Option<Time> {
    Time::new(number(map, key)?)
}
fn yes(map: &Map, key: &str) -> Option<bool> {
    match map.get(key)? {
        Value::Bool(v) => Some(*v),
        _ => None,
    }
}
fn malformed() -> ReadFault {
    ReadFault::new(FaultKind::Malformed, "codex_invalid_row")
}
fn missing() -> ReadFault {
    ReadFault::new(FaultKind::Unavailable, "codex_unreadable")
}
fn wrong() -> ReadFault {
    ReadFault {
        kind: FaultKind::Malformed,
        reason: Reason::NOT_THE_QUESTION,
    }
}
fn unknown<T>() -> Answer<T> {
    Answer::Unknown(Reason::NOT_LOOKED_AT)
}

struct Pair {
    build: Answer<BuildId>,
    process: Answer<Option<ProcessStamp>>,
    companion: Answer<Option<ProcessStamp>>,
    owner: Answer<Ownership>,
    route: Option<Route>,
}

// Only the process side is substituted in the on-disk tests. Even there
// Codex reads the real databases, rollouts, payloads and wire replies.
trait Endpoint {
    fn look(&mut self, id: Option<&str>) -> Read<Pair>;
    fn limits(&mut self) -> Read<Map>;
    fn plan(&mut self, id: &str, route: Route) -> Read<Plan>;
    fn deletion(&mut self, id: &str, queued: &str) -> Read<Plan>;
}

// FILETIME is in 100 ns ticks since 1601. Two adjacent ticks can round to
// the same Time. Keep the original integer for every identity comparison.
fn stamp(value: &Value) -> Option<ProcessStamp> {
    let Value::Object(row) = value else {
        return None;
    };
    let pid = u32::try_from(int(row, "pid")?).ok()?;
    let ticks = u64::try_from(int(row, "created")?).ok()?;
    let elapsed = ticks.checked_sub(116_444_736_000_000_000)?;
    let time = Time::new(elapsed as f64 / 10_000_000.0)?;
    ProcessStamp::with_ticks(pid, time, ticks)
}

fn server(pair: &Value) -> Option<ProcessStamp> {
    let Value::Object(row) = pair else {
        return None;
    };
    stamp(row.get("server")?)
}

impl Endpoint for Backend {
    fn look(&mut self, id: Option<&str>) -> Read<Pair> {
        let paired = self.app_identity().map_err(|_| missing())?;
        let companion = paired.as_ref().and_then(server);
        let (main, _) = self.recovery_from(paired, id).map_err(|_| missing())?;
        let closed = self.app_look == Some("closed");
        let holder = match (id, &main) {
            (Some(id), Value::Object(_)) => self.loaded(id, &main).ok(),
            (Some(id), Value::Null) if closed => self.holder(id).ok(),
            _ => None,
        };
        let owner = match holder {
            Some("loaded") => Answer::Known(Ownership::Exact),
            Some("notLoaded" | "ours" | "none") => Answer::Known(Ownership::Closed),
            Some("session" | "elsewhere") => Answer::Known(Ownership::Elsewhere),
            _ => Answer::of(None, "loaded_state_unknown"),
        };
        let observed = |value: Option<ProcessStamp>| {
            if closed {
                Answer::Known(None)
            } else {
                Answer::of(value.map(Some), "identity_unverified")
            }
        };
        Ok(Pair {
            owner,
            process: observed(stamp(&main)),
            companion: observed(companion),
            // A managed daemon without remote support blocks the CLI before a claim.
            route: self.last_route().filter(|_| self.queue_ready()),
            build: Answer::of(
                self.engine_version.as_deref().and_then(BuildId::read),
                "engine_version_unknown",
            ),
        })
    }
    fn limits(&mut self) -> Read<Map> {
        self.usage().map_err(|_| missing())
    }
    fn plan(&mut self, id: &str, route: Route) -> Read<Plan> {
        self.queue_plan(id, route)
    }
    fn deletion(&mut self, id: &str, queued: &str) -> Read<Plan> {
        self.delete_plan(id, queued)
    }
}

/// The clock is sampled at the beginning of a look, before any slow work.
/// No handle or answer from a check survives the batch.
pub struct Codex<'a> {
    source: &'a LocalSource,
    scope: Scope,
    endpoint: RefCell<&'a mut dyn Endpoint>,
    clock: &'a dyn Fn() -> Time,
    proof: Option<(Conversation, TurnId, Proof)>,
    slot: RefCell<Slot>,
    tasks: (bool, bool),
}

impl<'a> Codex<'a> {
    /// The launcher supplies the root key for this resolved home. Never
    /// combine an engine of one home with the databases of another.
    pub fn new(
        source: &'a LocalSource,
        root: RootId,
        backend: &'a mut Backend,
        clock: &'a dyn Fn() -> Time,
    ) -> Read<Self> {
        if !car_config::winpath::same_path(&source.home, &backend.codex_home) {
            return Err(wrong());
        }
        Self::bind(source, root, backend, clock)
    }

    fn bind(
        source: &'a LocalSource,
        root: RootId,
        endpoint: &'a mut dyn Endpoint,
        clock: &'a dyn Fn() -> Time,
    ) -> Read<Self> {
        if SPEC.identities.root(root.as_str()).as_ref() != Some(&root) {
            return Err(wrong());
        }
        Ok(Self {
            source,
            scope: Scope {
                surface: DESKTOP,
                root,
            },
            endpoint: RefCell::new(endpoint),
            clock,
            proof: None,
            slot: RefCell::default(),
            tasks: (false, false),
        })
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    pub fn application(&self) -> Application<'_> {
        Application {
            reader: Some(self),
            sender: Some(self),
            meter: Some(self),
            pending: Some(self),
            activity: Some(self),
        }
    }

    /// Optional, like the watcher's two task guards. A fingerprint may
    /// require looking at the project's HEAD, so leave it off unless asked.
    pub fn task_guards(mut self, fingerprint: bool, tokens: bool) -> Self {
        self.tasks = (fingerprint, tokens);
        self
    }

    /// Compatibility for callers that bind the proof before building a request.
    /// A proof on the request always takes precedence.
    pub fn following(
        mut self,
        conversation: Conversation,
        turn: TurnId,
        proof: Proof,
    ) -> Read<Self> {
        self.require(conversation.scope())?;
        let valid = match &proof {
            Proof::Marker(m) => m.product() == PRODUCT,
            Proof::Client(c) => c.product() == PRODUCT && Form::Uuid.accepts(c.as_str()),
            Proof::Turn => false,
        };
        if !valid || turn.product() != PRODUCT {
            return Err(wrong());
        }
        self.proof = Some((conversation, turn, proof));
        Ok(self)
    }

    fn require(&self, scope: &Scope) -> Read<()> {
        if self.scope == *scope {
            Ok(())
        } else {
            Err(wrong())
        }
    }
    fn endpoint(&self) -> Read<std::cell::RefMut<'_, &'a mut dyn Endpoint>> {
        self.endpoint.try_borrow_mut().map_err(|_| missing())
    }
    fn conversation(&self, id: &str) -> Option<Conversation> {
        Conversation::new(self.scope.clone(), ConversationId::read(PRODUCT, id)?)
    }
}

#[cfg(test)]
#[path = "../../tests/app_codex/mod.rs"]
mod tests;
