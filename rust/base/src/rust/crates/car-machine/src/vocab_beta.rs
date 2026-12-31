//! The beta vocabulary of `domain/public.py` (v0.6.27 betas, GOAL-FALLBACK-DESIGN 2.4 and section 3) and of
//! `domain/vocabulary.py` (NU11-13-DESIGN 1.3): hand-written.
//!
//! `vocab_gen.rs` stays what the v0.6.26 tag generates (`gen_tables.py --check`, `diffs_leaves_machine`); the words a
//! beta adds join it here, and the functions below read both. Every word here is an intended difference from v0.6.26.
//! The reasons are never written with the NULL plug (the standard edition): only P23's NOT_CONFIRMED makes one. The
//! send's error word is core's second send route's, compiled off (`SECOND_ROUTE`) until MQR passes and the maintainer says yes.
//!
//! The take-back of #70's Goal channel follows the `SESSION_WITHDRAWALS` precedent (v0.6.16-beta.4): its shown reason
//! `channel_not_taken` is new, and what is stored as the withdrawal's own word is `not_delivered_on_open` - a word every
//! schema-5 reader knows, releasable and an undetermined wait - so a v0.6.26 reader after a downgrade settles the row
//! the same way and never meets a word it refuses (D13: the schemas stay frozen).

use crate::vocab::Node;
use crate::vocab_gen::domain_public as tag;

/// The shown reason of a continuation taken back because Codex did not take it in time (P23's NOT_CONFIRMED).
pub const CHANNEL_NOT_TAKEN: &str = "channel_not_taken";

pub mod domain_public {
    use super::*;

    /// `REASONS` a beta added (a reason the engine writes; the store's journal keeps it by its word).
    pub const REASONS: &[&str] = &[CHANNEL_NOT_TAKEN];
    /// `CHANNEL_WITHDRAWALS`: a take-back of the Goal channel's try, by its shown reason, as the word stored (beside the
    /// tag's `SESSION_WITHDRAWALS`).
    pub static CHANNEL_WITHDRAWALS: Node =
        Node::Map(&[(CHANNEL_NOT_TAKEN, Node::Str("not_delivered_on_open"))]);
    /// `UNDETERMINED_WAITS` a beta added: a running turn that has not recorded who started it holds the take-back.
    pub const UNDETERMINED_WAITS: &[&str] = &[CHANNEL_NOT_TAKEN];
}

/// The send's error word for an App Server add Codex refused before acting (-32600/-32601/-32602; NU11-13-DESIGN 1.3):
/// `not_started`, written only by the second send route.
pub const QUEUE_ADD_REFUSED: &str = "queue_add_refused";

pub mod domain_vocabulary {
    use super::*;

    /// `SendError` words a beta added: every `error_code` a send answers is one of the tag's or one of these.
    pub const SEND_ERRORS: &[&str] = &[QUEUE_ADD_REFUSED];
}

/// Whether `word` is a send's error word (`SendError`, the tag's and a beta's).
pub fn is_send_error(word: &str) -> bool {
    crate::vocab_gen::domain_vocabulary::SendError::parse(word).is_some()
        || domain_vocabulary::SEND_ERRORS.contains(&word)
}

/// Additional reason codes with text in this product's catalog.
pub fn extra_reasons() -> impl Iterator<Item = &'static str> {
    product_text!(extra_reasons, "").split_ascii_whitespace()
}

/// Whether `word` is a reason (`machine.REASONS`, the tag's and a beta's).
pub fn is_reason(word: &str) -> bool {
    tag::REASONS.contains(&word)
        || domain_public::REASONS.contains(&word)
        || extra_reasons().any(|code| code == word)
}

/// Whether a running turn that has not recorded who started it holds back a take-back for `reason`
/// (`UNDETERMINED_WAITS`, the tag's and a beta's).
pub fn undetermined_wait(reason: &str) -> bool {
    tag::UNDETERMINED_WAITS.contains(&reason) || domain_public::UNDETERMINED_WAITS.contains(&reason)
}

/// The withdrawal's stored word for a shown reason: `SESSION_WITHDRAWALS.get(reason)`, then
/// `CHANNEL_WITHDRAWALS.get(reason)`, else the reason itself.
pub fn stored_withdrawal(reason: &str) -> &str {
    [
        &tag::SESSION_WITHDRAWALS,
        &domain_public::CHANNEL_WITHDRAWALS,
    ]
    .into_iter()
    .find_map(|map| map.get(reason).and_then(|node| node.as_str()))
    .unwrap_or(reason)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vocab_gen::domain_reason_vocabulary::ReasonCode;
    use crate::vocab_gen::domain_vocabulary::SendError;

    #[test]
    fn the_send_error_words_are_the_tags_and_the_routes_refusal() {
        for word in domain_vocabulary::SEND_ERRORS {
            assert!(SendError::parse(word).is_none());
            assert!(is_send_error(word));
        }
        for word in SendError::ALL {
            assert!(is_send_error(word.as_str()));
        }
        assert!(is_send_error("queue_add_refused"));
        assert!(!is_send_error("queue_add_refused_"));
        assert!(!is_send_error(""));
    }

    #[test]
    fn the_beta_words_are_new_and_stored_as_words_every_reader_knows() {
        for word in domain_public::REASONS {
            assert!(!tag::REASONS.contains(word));
            assert!(ReasonCode::parse(word).is_none());
            assert!(!tag::WITHDRAW_REASONS.contains(word));
            assert!(is_reason(word));
        }
        let stored = stored_withdrawal(CHANNEL_NOT_TAKEN);
        assert_eq!(stored, "not_delivered_on_open");
        assert!(tag::WITHDRAW_REASONS.contains(&stored));
        assert!(tag::RELEASABLE_WITHDRAWALS.contains(&stored));
        assert!(tag::UNDETERMINED_WAITS.contains(&stored));
        assert!(undetermined_wait(CHANNEL_NOT_TAKEN));
    }

    #[test]
    fn the_tag_words_read_as_the_tag_reads_them() {
        assert_eq!(stored_withdrawal("session_ended"), "window_ended");
        assert_eq!(
            stored_withdrawal("session_expired"),
            "not_delivered_on_open"
        );
        for word in [
            "expired",
            "cancel",
            "not_loaded",
            "paused",
            "channel_not_taken_",
            "",
        ] {
            assert_eq!(stored_withdrawal(word), word);
        }
        for word in tag::REASONS {
            assert!(is_reason(word));
        }
        assert!(!is_reason("other"));
        for word in tag::UNDETERMINED_WAITS {
            assert!(undetermined_wait(word));
        }
        assert!(!undetermined_wait("not_loaded"));
        assert!(!undetermined_wait("paused"));
    }
}
