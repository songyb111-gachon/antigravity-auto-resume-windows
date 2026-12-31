//! Whose a process is: the one comparison `ipc_pipe` makes of a pipe's server and `kernel` of every process it lists.
//!
//! Windows names the processes of every session, and an account may let every other one ask about its own. So a process
//! that can be asked is not yet this account's: its token's user is compared with this process's. One whose token
//! cannot be read is not ours. A program of ours that runs elevated is: its user is the same.

use std::sync::OnceLock;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::EqualSid;

use crate::kernel::NamedProcess;
use crate::win;

/// TOKEN_QUERY.
pub(crate) const TOKEN_QUERY: u32 = 0x0008;
/// TokenUser: TOKEN_USER, whose SID points into the buffer it is read into.
const TOKEN_USER: i32 = 1;

fn user_of(token: HANDLE) -> Option<Vec<u64>> {
    win::token_information(token, TOKEN_USER, 1..=65536)
}

/// This process's own user, read once: it never changes. A read that failed is not kept.
fn own_user() -> Option<&'static [u64]> {
    static OWN: OnceLock<Vec<u64>> = OnceLock::new();
    if let Some(own) = OWN.get() {
        return Some(own);
    }
    let read = user_of(win::CURRENT_PROCESS_TOKEN)?;
    Some(OWN.get_or_init(|| read))
}

/// Whether the token's user is this account; false where either cannot be read.
pub(crate) fn token_is_ours(token: HANDLE) -> bool {
    let (Some(theirs), Some(own)) = (user_of(token), own_user()) else {
        return false;
    };
    // SAFETY: two SIDs inside live buffers.
    unsafe { EqualSid(win::sid_at(&theirs), win::sid_at(own)) }.is_ok()
}

/// Whether the process `process` opens (for limited query) runs as this account.
pub(crate) fn runs_as_us(process: HANDLE) -> bool {
    win::token_of(process, TOKEN_QUERY).is_some_and(|token| token_is_ours(token.raw()))
}

/// One row of `kernel::processes_named`, by one rule for this PC's list and the stand-in one: None where it was not asked for. A
/// process of another account answers as one Windows would not open, whatever its owner lets everyone ask: the Codex app
/// and the engine another person runs here are theirs, and nothing of theirs is started or waited for.
pub(crate) fn listed(
    mut each: NamedProcess,
    named: bool,
    kinds: &[String],
    ours: impl FnOnce() -> bool,
) -> Option<NamedProcess> {
    let kind = each.family.as_ref().map(|family| family.to_lowercase());
    let by_family = each.path.is_some() && kind.is_some_and(|kind| kinds.contains(&kind));
    if (named || by_family) && !ours() {
        (each.path, each.created, each.family) = (None, None, None);
    }
    (named || by_family && each.path.is_some()).then_some(each)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::Handle;
    use windows::Win32::Security::{ImpersonateAnonymousToken, RevertToSelf, TOKEN_ACCESS_MASK};
    use windows::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

    /// The token of the one other user every Windows has at hand: ANONYMOUS LOGON.
    fn anonymous() -> Handle {
        let mut token = HANDLE::default();
        // SAFETY: this test's own thread, put back before anything is judged; a valid out parameter.
        let opened = unsafe {
            ImpersonateAnonymousToken(GetCurrentThread()).expect("an anonymous thread");
            let opened = OpenThreadToken(
                GetCurrentThread(),
                TOKEN_ACCESS_MASK(TOKEN_QUERY),
                true,
                &mut token,
            );
            RevertToSelf().expect("this account again");
            opened
        };
        opened.expect("the thread's token");
        Handle::new(token).expect("a token")
    }

    #[test]
    fn this_process_is_ours_and_another_user_s_token_or_none_is_not() {
        assert!(runs_as_us(win::CURRENT_PROCESS));
        assert!(!token_is_ours(anonymous().raw()));
        assert!(!runs_as_us(HANDLE::default()), "nothing to ask is not ours");
    }
}
