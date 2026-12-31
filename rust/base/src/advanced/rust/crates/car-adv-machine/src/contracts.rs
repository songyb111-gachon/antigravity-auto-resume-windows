//! What the credential and state adapters borrow from their callers.

/// A capability must be known before its secret can be addressed.
pub trait Membership: Sync {
    fn contains_capability(&self, id: &str) -> bool;
}

// The runtime already owns its registry through Arc. Borrow it without cloning.
impl<T: Membership + Send + ?Sized> Membership for std::sync::Arc<T> {
    fn contains_capability(&self, id: &str) -> bool {
        self.as_ref().contains_capability(id)
    }
}

/// The caller supplies the operating system's random source or a deterministic test counter.
pub trait Tokens: Send + Sync {
    fn hex(&self, count: usize) -> String;
}

/// A closed word as the store compares it: a member of one of `crate::vocabulary`'s enums (the one source of the
/// edition's closed words), or a word a caller lists itself (an `Alternative`'s, a point's).
pub trait Word<'a> {
    fn word(&self) -> &'a str;
}

impl<'a, T: crate::vocabulary::ClosedWord> Word<'a> for T {
    fn word(&self) -> &'a str {
        crate::vocabulary::ClosedWord::word(*self)
    }
}

impl<'a> Word<'a> for &'a str {
    fn word(&self) -> &'a str {
        self
    }
}
