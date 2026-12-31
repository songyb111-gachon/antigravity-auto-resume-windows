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
    MAX_RECORD,
    document::{RelayStatus, Request},
    name::HomeKind,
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
        // The desktop can list agy conversations too. Recheck the origin
        // and idleness under the guard even when the history was complete.
        let conversation = ConversationId::read(ProductId::Antigravity, request.conversation())?;
        let summary = Summaries::open(&self.home)
            .ok()?
            .one(&conversation)
            .ok()??;
        if !summary.is_idle()
            || summary.row.as_ref()?.column("source").as_str()
                == Some("CORTEX_TRAJECTORY_SOURCE_CLI")
        {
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
                self.end();
                Did::Unclear("publication_uncertain")
            }
        }
    }

    fn end(&self) {
        // Only our own exclusive claim proves the relay cannot still take it.
        if files::make_marker(&self.marker) == Created::Made {
            let _ = std::fs::remove_file(&self.file);
        }
    }

    fn answered(&self) -> Option<Reply> {
        let bytes = files::read(&self.answer, MAX_RECORD, Sharing::Everyone).ok()?;
        self.request.read_answer(&bytes)?;
        let _ = std::fs::remove_file(&self.answer);
        Some(Reply { bytes, exit: None })
    }
}

impl Answering for Pending {
    fn reply(self: Box<Self>, wait: Duration) -> Option<Reply> {
        let start = self.clock.steady();
        loop {
            if let Some(reply) = self.answered() {
                return Some(reply);
            }
            let left = wait.saturating_sub(self.clock.steady().saturating_sub(start));
            if left.is_zero() {
                self.end();
                return self.answered();
            }
            self.clock.sleep(left.min(Duration::from_millis(100)));
        }
    }
}
