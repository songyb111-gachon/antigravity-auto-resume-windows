//! What each conversation said of its used-up limits, kept while its file stays as it was.
use super::db::Db;
use super::steps::{Conversation, Stops};
use super::{Home, allowed};
use crate::files::{Fault, Stamp};
use app_contract::ids::ConversationId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

/// A pool is asked about for each conversation that waits, and each answer needs the stops of all of them: one that has
/// been read is not opened again while its database has the stamp it had then. One with rows in the log beside it, where
/// its newest steps stand, is opened every time.
#[derive(Debug, Default)]
pub struct Kept(Mutex<BTreeMap<ConversationId, (Stamp, Stops)>>);

impl Kept {
    pub(crate) fn stops(&self, home: &Home, id: &ConversationId) -> Result<Stops, Fault> {
        let still = || Db::still(&allowed(&home.steps(id)).ok()?);
        let before = still();
        if let Some(stamp) = &before
            && let Some((held, stops)) = self.all().get(id)
            && held == stamp
        {
            return Ok(stops.clone());
        }
        let stops = Conversation::open(home, id)?.stops()?;
        match before.filter(|stamp| still().as_ref() == Some(stamp)) {
            Some(stamp) => self.all().insert(id.clone(), (stamp, stops.clone())),
            None => self.all().remove(id),
        };
        Ok(stops)
    }
    /// Forget the conversations that are no longer listed.
    pub(crate) fn only<'a>(&self, listed: impl Iterator<Item = &'a ConversationId>) {
        let listed: BTreeSet<_> = listed.collect();
        self.all().retain(|id, _| listed.contains(id));
    }
    fn all(&self) -> std::sync::MutexGuard<'_, BTreeMap<ConversationId, (Stamp, Stops)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
