use super::{Arc, CodexReads, Mutex, Paths, Raised, TurnSeen, Value};
use crate::codex::turns::Turns;
use car_codex::{source::LocalSource, system::PolicyOs};

/// The product's reads: car-adv's `codex::turns` and car-codex's `LocalSource`, over car-codex's `PolicyOs`.
#[derive(Default)]
pub struct SystemCodex {
    chains: Option<Arc<Mutex<car_codex::chains::ChainMemory>>>,
}

impl SystemCodex {
    fn turns(&self, home: &str) -> Turns {
        Turns::new(home, Arc::new(PolicyOs)).with_chains(self.chains.clone())
    }

    fn reader(&self, home: &str) -> Result<LocalSource, Raised> {
        LocalSource::new(Arc::new(PolicyOs), home, self.chains.clone())
            .map_err(|_| Raised::new("SourceError"))
    }
}

fn turns_raise(_: crate::codex::turns::Failure) -> Raised {
    Raised::new("TurnsUnavailable")
}

impl CodexReads for SystemCodex {
    fn for_watcher(&self, paths: &Paths) -> Option<Arc<dyn CodexReads>> {
        // The same memory as the watcher's core, even before it has looked at this conversation.
        let file = std::path::Path::new(&paths.split_chains_file);
        Some(Arc::new(Self {
            chains: Some(car_codex::chains::memory(Some(file), true)),
        }))
    }

    fn running(&self, home: &str, paths: &Paths) -> Result<Vec<String>, Raised> {
        let booted = crate::codex::turns::booted_of(std::path::Path::new(&paths.state_dir));
        self.turns(home).running(&booted).map_err(turns_raise)
    }
    fn latest(&self, home: &str, thread: &str) -> Result<Option<TurnSeen>, Raised> {
        let found = self
            .turns(home)
            .latest(&Value::from(thread))
            .map_err(turns_raise)?;
        Ok(found.map(|turn| TurnSeen {
            status: turn.status,
            ordinal: car_machine::json::Int::parse(&turn.ordinal.to_string())
                .map_or(Value::Null, Value::Int),
            turn_id: Value::from(turn.turn_id),
        }))
    }
    fn between(
        &self,
        home: &str,
        thread: &str,
        after: &Value,
        before: &Value,
    ) -> Result<i64, Raised> {
        self.turns(home)
            .between(&Value::from(thread), after, before)
            .map_err(turns_raise)
    }
    fn source(&self, home: &str) -> Result<(), Raised> {
        self.reader(home).map(|_| ())
    }
    fn source_latest(
        &self,
        home: &str,
        thread: &str,
        widened: bool,
    ) -> Result<Option<Value>, Raised> {
        let mut source = self.reader(home)?;
        if widened {
            source.widened.insert("every_desktop".to_owned());
        }
        source
            .latest(thread)
            .map(|found| found.map(Value::Object))
            .map_err(|_| Raised::new("SourceError"))
    }
}
