//! Typed conversion of a legacy read error without changing Plug signatures.

use super::ReadFailed;

impl From<ReadFailed> for car_machine::lax::Fault {
    fn from(error: ReadFailed) -> Self {
        Self::from_class(error.0)
    }
}
