//! An engine another account could change, held from a new look at its signature to its start.

use car_platform::engine::{self, Held};
use car_platform::spawn::{Child, Spawn, SpawnError, SystemStarter};

use super::*;

/// What every start of an engine asks first, and keeps until the process exists and no longer - Codex updates itself by
/// moving that file -: `program` held as it is, and still an
/// official engine by what is there now, where another account could have changed it (car-platform `engine`). Elsewhere
/// nothing is read again. A program that is no engine any more is an `OSError`, and what was known of it is forgotten:
/// the next look says of it what it says of every engine that is not trusted.
pub(crate) fn hold_engine(
    system: &dyn System,
    program: &str,
    test: bool,
) -> std::result::Result<Held, SpawnError> {
    engine::held(program, test, &|path| {
        let place = car_platform::paths::normcase(path);
        state().official.retain(|((each, ..), _)| *each != place);
        official_engine(system, path).0
    })
}

/// `SystemStarter::start_listed_guarded` of an engine, held as [`hold_engine`] holds it until the process exists.
pub fn start_engine(
    system: &dyn System,
    spawn: &Spawn,
    test: bool,
) -> std::result::Result<Child, SpawnError> {
    let _held = match spawn.argv().first() {
        Some(program) => Some(hold_engine(system, program, test)?),
        None => None,
    };
    SystemStarter.start_listed_guarded(spawn, test)
}

/// [`start_engine`] by this PC's own signatures, for a caller that is handed no [`System`].
pub fn start_engine_here(spawn: &Spawn, test: bool) -> std::result::Result<Child, SpawnError> {
    start_engine(&crate::system::Platform::new(), spawn, test)
}
