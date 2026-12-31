//! The relay writes a request and answers in files. Its boundary act is
//! Publish. Write to a pipe and Reply to a hook belong to other transports.
use antigravity_io::{
    clock::Clock,
    data::{Home, summaries::Summaries},
    files::{self, Fault, NotPublished, Sharing},
    home,
    relay::Folders,
};
use app_antigravity::relay::{
    MAX_RECORD, Outcome,
    document::{Identity, RelayStatus, Request},
    name::HomeKind,
    watcher::{LEGACY_BELIEVED, confirmed, withdraw},
    worker::Created,
};
use app_contract::{
    ids::{ConversationId, ProductId},
    traits::Undo,
};
use car_appjoin::{
    Filled,
    hands::{Answering, Did, Hands, Reply},
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

/// What became of the last request, and the relay it was for (`transport.last_relay_result`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Last(Arc<Mutex<Option<(Outcome, Identity)>>>);

impl Last {
    pub fn get(&self) -> Option<(Outcome, Identity)> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn set(&self, to: Option<(Outcome, Identity)>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = to;
    }
}

pub(crate) struct Relay {
    root: PathBuf,
    key: String,
    home: Home,
    clock: Arc<dyn Clock>,
    last: Last,
}

impl Relay {
    pub(crate) fn new(
        root: PathBuf,
        home: &Home,
        clock: Arc<dyn Clock>,
        last: Last,
    ) -> Result<Self, Fault> {
        Ok(Self {
            root,
            last,
            home: home.clone(),
            key: home::key(HomeKind::Relay, home.root())?,
            clock,
        })
    }

    // Bind the write to the same heartbeat and home even if the relay
    // restarted after preparation. Only the prepared request can name a file.
    fn bound(&self, what: &Filled) -> Option<Pending> {
        let Filled::Publish {
            file,
            answer_at,
            claim,
            body,
        } = what
        else {
            return None;
        };
        let folders = Folders::open(&self.root).ok()?;
        let RelayStatus::On(beat) = folders.status(|| self.clock.wall()) else {
            return None;
        };
        let id = claim.make.strip_prefix("claims\\")?;
        let request = Request::read(Some(body), id, self.clock.wall()).ok()?;
        let name = app_antigravity::relay::name::document_file(request.id())?;
        // Asked once more under the lock, as `transport._drop_guard` does. A conversation that began in `agy` is the
        // desktop's too once it was opened there: its stop was read from the desktop's own history, or there is none.
        let conversation = ConversationId::read(ProductId::Antigravity, request.conversation())?;
        let summary = Summaries::open(&self.home)
            .ok()?
            .one(&conversation)
            .ok()??;
        if !summary.is_idle() {
            return None;
        }
        (claim.body.is_empty()
            && request.relay() == beat.identity
            && request.model().is_none()
            && request.record_claim().is_none()
            && request.document().get("target_home_key")?.as_str()? == self.key
            && *file == format!("{}\\{name}", beat.drop_folder)
            && *answer_at == format!("results\\{name}"))
        .then(|| Pending {
            file: self.root.join(file),
            answer: self.root.join(answer_at),
            marker: self.root.join(&claim.make),
            durable: beat.drop_folder == app_antigravity::relay::document::ROUTED,
            request,
            clock: self.clock.clone(),
            last: self.last.clone(),
        })
    }
}

impl Hands for Relay {
    fn act(&self, what: &Filled) -> Did {
        // What an earlier relay answer said is over with this attempt.
        self.last.set(None);
        let Some(pending) = self.bound(what) else {
            return Did::Untouched("relay_unbound");
        };
        pending.heard(Outcome::Unanswered);
        pending.write()
    }

    // A delivered relay message has no queue id and cannot be withdrawn.
    fn undo(&self, _: &Undo, _: Duration) {}
}

struct Pending {
    file: PathBuf,
    answer: PathBuf,
    marker: PathBuf,
    durable: bool,
    request: Request,
    clock: Arc<dyn Clock>,
    last: Last,
}

impl Pending {
    fn heard(&self, end: Outcome) {
        self.last.set(Some((end, self.request.relay())));
    }

    fn write(self) -> Did {
        let (Some(folder), Some(name)) = (
            self.file.parent(),
            self.file.file_name().and_then(|n| n.to_str()),
        ) else {
            return Did::Untouched("relay_unbound");
        };
        if [&self.file, &self.answer, &self.marker]
            .iter()
            .any(|p| files::is_there(p) != Some(false))
        {
            return Did::Unclear("relay_id_in_use");
        }
        // Use the relay's .part and rename protocol. The generic core hand
        // needs hard links, which a restricted directory may not allow.
        let bytes = self.request.document().to_string();
        match files::write_whole(
            folder,
            name,
            bytes.as_bytes(),
            |wait| self.clock.sleep(wait),
            || {},
        ) {
            Ok(()) => Did::Done(Box::new(self)),
            Err(NotPublished::Before(_)) => Did::Untouched("request_not_written"),
            Err(NotPublished::AtTheName(_)) => {
                let _ = self.end(Duration::ZERO);
                Did::Unclear("publication_uncertain")
            }
        }
    }

    /// Nobody answered: take the request back. Only a marker of our own proves that the relay has not begun and never will.
    /// Then the engine is told so (`relay.request_send`: "withdrawn"), or the wait for the limit would end as "perhaps sent"
    /// each time the relay is away. Without it an answer may still have come at the last moment. To a relay in Python the
    /// marker says nothing (`watcher::confirmed`).
    fn end(&self, gone: Duration) -> Option<Reply> {
        let marker = files::make_marker(&self.marker);
        let at = self.clock.wall();
        let removed = marker == Created::Made && std::fs::remove_file(&self.file).is_ok();
        let end = withdraw(removed, marker, self.request.created_at(), at);
        match confirmed(end, self.durable, false) {
            Outcome::Withdrawn => {
                self.heard(Outcome::Withdrawn);
                Some(Reply {
                    bytes: self.request.late_answer(at).to_string().into_bytes(),
                    exit: None,
                })
            }
            _ => self.answered(gone),
        }
    }

    fn answered(&self, gone: Duration) -> Option<Reply> {
        let bytes = files::read(&self.answer, MAX_RECORD, Sharing::Everyone).ok()?;
        let end = self.request.read_answer(&bytes)?;
        let _ = std::fs::remove_file(&self.answer);
        let soon = gone.as_secs_f64() < LEGACY_BELIEVED;
        if confirmed(end, self.durable, soon) != end {
            return None;
        }
        self.heard(end);
        Some(Reply { bytes, exit: None })
    }
}

impl Answering for Pending {
    fn reply(self: Box<Self>, wait: Duration) -> Option<Reply> {
        let start = self.clock.steady();
        loop {
            let gone = self.clock.steady().saturating_sub(start);
            if let Some(reply) = self.answered(gone) {
                return Some(reply);
            }
            let left = wait.saturating_sub(gone);
            if left.is_zero() {
                return self.end(gone);
            }
            self.clock.sleep(left.min(Duration::from_millis(100)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_antigravity::relay::{
        Refusal,
        document::{REQUEST_FORMAT, RESULT_FORMAT},
    };
    use serde_json::json;

    const AT: f64 = 1_797_768_000.0;
    struct Still;
    impl Clock for Still {
        fn wall(&self) -> f64 {
            AT
        }
        fn steady(&self) -> Duration {
            Duration::ZERO
        }
        fn sleep(&self, _: Duration) {}
    }

    /// The watcher's own look at the relay goes by what the relay said last, and by whose word it was.
    #[test]
    fn the_last_answer_is_remembered_with_its_relay() {
        let scratch = crate::fixture::Scratch::new("last");
        let last = Last::default();
        assert_eq!(last.get(), None);
        let relay = Identity {
            pid: 7,
            started_at: AT - 60.0,
        };
        let id = "0123456789abcdef0123456789abcdef";
        let key = "a".repeat(64);
        let body = json!({"format": REQUEST_FORMAT, "request_id": id, "text": "Go on.",
            "conversation_id": "00000001-0000-4000-8000-000000000000",
            "relay_identity": [relay.pid, relay.started_at], "target_home_key": key,
            "created_at": AT, "expires_at": AT + 30.0});
        let at = |name: &str| scratch.0.join(name);
        let ask = |answer: Option<&str>| {
            for name in ["answer.json", "marker"] {
                let _ = std::fs::remove_file(at(name));
            }
            let request = Request::read(Some(body.to_string().as_bytes()), id, AT).unwrap();
            let pending = Pending {
                file: at("request.json"),
                answer: at("answer.json"),
                marker: at("marker"),
                durable: true,
                request,
                clock: Arc::new(Still),
                last: last.clone(),
            };
            pending.heard(Outcome::Unanswered);
            let Did::Done(waits) = pending.write() else {
                panic!()
            };
            if let Some(outcome) = answer {
                let row = json!({"format": RESULT_FORMAT, "request_id": id, "outcome": outcome,
                    "relay_identity": [relay.pid, relay.started_at], "target_home_key": key,
                    "finished_at": AT});
                std::fs::write(at("marker"), "").unwrap();
                std::fs::write(at("answer.json"), row.to_string()).unwrap();
                std::fs::remove_file(at("request.json")).unwrap();
            }
            waits.reply(Duration::ZERO);
            last.get()
        };
        let format = Outcome::Refused(Refusal::Format);
        assert_eq!(ask(Some("refused:format")), Some((format, relay)));
        assert_eq!(ask(None), Some((Outcome::Withdrawn, relay)));
        assert_eq!(ask(Some("sent")), Some((Outcome::Sent, relay)));
        // An answer that is none leaves the attempt as it was: nobody knows.
        assert_eq!(ask(Some("odd")), Some((Outcome::Unanswered, relay)));
    }
}
