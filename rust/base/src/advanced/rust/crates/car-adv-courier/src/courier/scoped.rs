//! Courier handles borrowed from a capability's store view.

use crate::state::errors::Result;
use crate::state::scoped::Scoped;
use crate::state::sql::Row;

pub trait CourierScoped {
    /// push_notices' view of the outbox.
    fn outbox(&self) -> super::outbox::OutboxHandle<'_>;
    /// The status feed's last reading, read always.
    fn feed(&self) -> Result<Option<Row>>;
}

impl CourierScoped for Scoped<'_> {
    fn outbox(&self) -> super::outbox::OutboxHandle<'_> {
        super::outbox::OutboxHandle {
            state: self.state,
            capability: &self.capability,
            on: self.on,
        }
    }

    fn feed(&self) -> Result<Option<Row>> {
        super::feed::read(self.state)
    }
}
