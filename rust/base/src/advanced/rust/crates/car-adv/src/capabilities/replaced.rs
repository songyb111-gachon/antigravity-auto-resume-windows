//! A code's own method a test replaced on the reference's class (test seam, seat proxy5h): `patch.object(WindowAnchor,
//! "_stamp", noted)` replaces it for every code of the class, and the code's own calls then meet the replacement - which
//! may call the method it replaced. The advanced proxy installs [`install`] once and answers, for the request being
//! answered, whether `capability`'s `method` is replaced now and, if so, what the replacement answers (`on`: whether
//! the code's `Scoped` has the capability on, None where the code has none). The product installs nothing.

use std::sync::OnceLock;

use car_machine::json::Value;

use super::Raised;

/// `Class.<method>(code, *args)` as the test replaced it: None where it replaced nothing (the code's own then).
pub type Asked =
    dyn Fn(&str, &str, Vec<Value>, Option<bool>) -> Option<Result<Value, Raised>> + Send + Sync;

static ASKED: OnceLock<Box<Asked>> = OnceLock::new();

/// A test seam, given once (advserve).
pub fn install(asked: Box<Asked>) {
    let _ = ASKED.set(asked);
}

/// What the test's replacement of `capability`'s `method` answers, where it replaced it.
pub(crate) fn asked(
    capability: &str,
    method: &str,
    args: Vec<Value>,
    on: Option<bool>,
) -> Option<Result<Value, Raised>> {
    ASKED
        .get()
        .and_then(|asked| asked(capability, method, args, on))
}
