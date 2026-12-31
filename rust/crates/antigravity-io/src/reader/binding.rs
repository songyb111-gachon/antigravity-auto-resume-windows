//! Content-free binding for an ordinary message into a fully idle conversation
//! (`source.message_claim_binding` with `_last_error_told`).
use super::Desktop;
use crate::data::picture::Need;
use crate::data::steps::Conversation as StepsDb;
use crate::data::transcript;
use app_antigravity::listing;
use app_antigravity::passed::{Around, ErrorStep, judge};
use app_antigravity::steps::LatestError;
use app_antigravity::task::{BindingInput, LastError, message_claim_binding};
use app_contract::evidence::Conversation;
use app_contract::ids::PoolId;

/// Content-free fingerprint of an idle conversation, matching Python's `message_claim_binding`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageClaimBinding {
    pub blocked_pool: PoolId,
    pub relay_binding: String,
}

impl Desktop<'_> {
    /// The stop and absence of this marker must come from one settled picture.
    pub fn unmarked_stop(
        &self,
        id: &app_contract::ids::ConversationId,
        marker: &str,
    ) -> Option<app_antigravity::passed::Record> {
        use app_contract::{error::Answer, evidence::Copies};
        let picture = self.look(&self.summaries().ok()?, id, Need::Everything);
        let proof = super::history::counts(&picture, marker).ok()?;
        if !matches!(proof.copies, Answer::Known(Copies::None))
            || picture
                .transcript
                .as_ref()
                .ok()?
                .as_ref()?
                .parsed
                .markers
                .iter()
                .any(|m| m == marker)
        {
            return None;
        }
        super::stop::standing(id, &picture, self.now().ok()?)
    }

    /// Return `{blocked_pool, relay_binding}` matching Python's `AntigravitySource.message_claim_binding`,
    /// or `None` whenever the conversation is not idle, behind, unreadable, or still blocked by an unlifted limit.
    pub fn message_claim_binding(
        &self,
        conversation: &Conversation,
        marker: &str,
        words: &str,
        home_key: &str,
        lifted: Option<f64>,
    ) -> Option<MessageClaimBinding> {
        self.here(conversation.scope()).ok()?;
        let now = self.now().ok()?.seconds();
        let id = conversation.id();
        let summaries = self.summaries().ok()?;
        let picture = self.look(&summaries, id, Need::Everything);
        if !picture.settled {
            return None;
        }
        let summary = picture.summary.as_ref().ok()?.as_ref()?;
        let row = summary.row.as_deref()?;
        if listing::is_counted_elsewhere(
            row,
            self.cli_engine,
            transcript::is_present(&self.home, id),
        ) {
            return None;
        }
        let parsed = &picture.transcript.as_ref().ok()?.as_ref()?.parsed;
        let steps = picture.steps.as_ref().ok()?.as_ref()?;
        let step_rows = StepsDb::open(&self.home, id).ok()?.step_summaries().ok()?;
        // Verify the step summary read matches the settled snapshot in `picture.steps`.
        if step_rows.len() != steps.all.len()
            || !steps.all.iter().zip(&step_rows).all(|(a, b)| {
                i64::try_from(a.index).ok() == Some(b.idx)
                    && i64::try_from(a.step_type).ok() == Some(b.step_type)
            })
        {
            return None;
        }
        let judged = match &steps.latest {
            LatestError::NoError => None,
            LatestError::Unknown => return None,
            LatestError::Found(found) => {
                let err_step = steps.error.as_ref()?;
                let judged = judge(
                    &ErrorStep {
                        step_index: err_step.index,
                        payload: err_step.payload.as_deref(),
                        status: &err_step.status,
                        times: &err_step.times,
                        user_index: found.user_index,
                    },
                    &Around {
                        conversation: id.as_str(),
                        transcript: Some(parsed),
                        summary: Some(row),
                        latest_turn_step: steps.latest_turn(),
                        allow_subagent: false,
                        now,
                    },
                )?;
                Some(judged)
            }
        };
        let last_error = match &judged {
            None => LastError::None,
            Some(j) => LastError::Judged(j),
        };
        let bound = message_claim_binding(&BindingInput {
            thread: id.as_str(),
            row: Some(row),
            idle: summary.is_idle(),
            parsed: Some(parsed),
            steps: &step_rows,
            last_error,
            marker,
            words,
            home_key,
            now,
            lifted,
        })?;
        Some(MessageClaimBinding {
            blocked_pool: PoolId::read(bound.blocked_pool.as_str())?,
            relay_binding: bound.relay_binding,
        })
    }
}
