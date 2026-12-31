//! Two options that answer one question in two ways: `uninstall --purge --keep-state` is refused before anything is
//! touched, in the words argparse has for a pair that excludes each other. The tag's parsers have no such pair.

use crate::argparse::{Exit, Namespace, Parser, error};

/// What was parsed, unless both options of the one pair are on. No parser but `uninstall`'s has both.
pub(crate) fn checked(
    parser: &Parser,
    namespace: Namespace,
    extras: Vec<String>,
) -> Result<(Namespace, Vec<String>), Exit> {
    if namespace.get("purge").on() && namespace.get("keep_state").on() {
        return Err(error(
            parser,
            "argument --purge: not allowed with argument --keep-state",
        ));
    }
    Ok((namespace, extras))
}
