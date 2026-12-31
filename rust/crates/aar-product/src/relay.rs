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
    document::{RelayStatus, Request},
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
use std::{path::PathBuf, sync::Arc, time::Duration};

pub(crate) struct Relay {
    root: PathBuf,
    key: String,
    home: Home,
    clock: Arc<dyn Clock>,
}

impl Relay {
    pub(crate) fn new(root: PathBuf, home: &Home, clock: Arc<dyn Clock>) -> Result<Self, Fault> {
        Ok(Self {
            root,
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
        })
    }
}

impl Hands for Relay {
    fn act(&self, what: &Filled) -> Did {
        let Some(pending) = self.bound(what) else {
            return Did::Untouched("relay_unbound");
        };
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
}

impl Pending {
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
            Outcome::Withdrawn => Some(Reply {
                bytes: self.request.late_answer(at).to_string().into_bytes(),
                exit: None,
            }),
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
