//! Read one stable picture for the task and its possible continuations.
use super::{Desktop, Need, told};
use crate::data::steps::{Conversation as Database, Steps};
use crate::files::Fault;
use app_antigravity::passed::ErrorStep;
use app_antigravity::steps::LatestError;
use app_antigravity::turns::{self, Turns};
use app_contract::error::Read;
use app_contract::evidence::Conversation;

fn newest(steps: &Steps) -> Read<Option<ErrorStep<'_>>> {
    match &steps.latest {
        LatestError::Unknown => Err(told(Fault::Malformed)),
        LatestError::NoError => Ok(None),
        LatestError::Found(found) => {
            let e = steps.error.as_ref().ok_or_else(|| told(Fault::Malformed))?;
            Ok(Some(ErrorStep {
                step_index: e.index,
                payload: e.payload.as_deref(),
                status: &e.status,
                times: &e.times,
                user_index: found.user_index,
            }))
        }
    }
}

impl Desktop<'_> {
    pub fn turns(&self, conversation: &Conversation) -> Read<Turns> {
        self.here(conversation.scope())?;
        let picture = self.look(&self.summaries()?, conversation.id(), Need::Everything);
        if !picture.settled {
            return Err(told(Fault::Changed));
        }
        let row = picture
            .summary
            .map_err(told)?
            .and_then(|s| s.row)
            .ok_or_else(|| told(Fault::Malformed))?;
        let text = picture
            .transcript
            .map_err(told)?
            .ok_or_else(|| told(Fault::NotFound))?;
        let steps = picture
            .steps
            .map_err(told)?
            .ok_or_else(|| told(Fault::NotFound))?;
        Turns::read(
            row,
            text.parsed,
            newest(&steps)?.as_ref(),
            steps.latest_turn(),
            self.now()?.seconds(),
        )
        .ok_or_else(|| told(Fault::Malformed))
    }

    pub fn at_capacity(&self, conversation: &Conversation, ordinal: u64) -> Read<bool> {
        self.here(conversation.scope())?;
        let steps = Database::open(&self.home, conversation.id())
            .and_then(|db| db.steps())
            .map_err(told)?;
        Ok(turns::at_capacity(newest(&steps)?.as_ref(), ordinal))
    }
}
