//! The submission failures still to settle (`Memo::owed`): how many are kept while the state refuses to settle them.

use super::Memo;

/// A state that refuses for months would otherwise be given one more with each uncertain send.
const MOST: usize = 512;

impl Memo {
    /// One more to settle. Past `MOST` the one told of longest ago goes; what core still holds as uncertain is found
    /// again by its own state (`Arming::sweep`).
    pub(super) fn owe(&self, key: &str, told: f64, claimed: Option<f64>) {
        let mut owed = self.owed.borrow_mut();
        owed.insert(key.to_owned(), (told, claimed));
        if owed.len() > MOST
            && let Some(oldest) = owed
                .iter()
                .min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0))
                .map(|(key, _)| key.clone())
        {
            owed.remove(&oldest);
        }
    }
}

#[cfg(feature = "soak-probe")]
impl Memo {
    /// Counts for the runtime memory probe. Both collections stay private.
    pub fn probe_owed(&self) -> usize {
        self.owed.borrow().len()
    }

    pub fn probe_leaked_ids() -> usize {
        super::LEAKED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }
}

#[test]
fn failures_that_cannot_be_settled_are_kept_up_to_a_limit() {
    let memo = Memo::default();
    for each in 0..MOST + 3 {
        memo.owe(&format!("{:04}", 9999 - each), each as f64, None);
    }
    memo.owe("9000", 9999.0, Some(1.0));
    let owed = memo.owed.borrow();
    assert_eq!(owed.len(), MOST);
    assert!(!owed.contains_key("9999") && owed.contains_key("9000"));
    assert!(owed.contains_key(&format!("{:04}", 9999 - MOST - 2)));
}
