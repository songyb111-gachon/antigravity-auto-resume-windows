//! Product choices beyond the tables shared with readers.
#[derive(Default, Clone, Copy)]
pub struct Rules {
    /// A turn id can name the same position after a person edits a message.
    /// Every distinct attempt must have its own stable identity time and the
    /// reader must supply that time for the stop still standing at every check.
    pub reusable_steps: bool,
    /// A positive reading must be taken since detection and be at most this old.
    pub sample_age: Option<std::time::Duration>,
    /// A fresh positive reading may lift a strictly earlier quota stop for a
    /// transient failure. Requires a sample age and complete limit history.
    pub lifted_limit: bool,
    /// Both observations can omit the account only where the product accepts
    /// unattributed usage in this scope. A named mismatch is never permitted.
    pub allow_anonymous: bool,
    /// No queue can be inspected by the engine. The sender itself must wait,
    /// withdraw and report any possibly taken request as uncertain.
    pub no_queue: bool,
    /// Before doing anything with a request, every relay must exclusively
    /// create the same claim file and retain it permanently, across restarts.
    /// A lost race must prevent all delivery, even from an already open file.
    pub exclusive_claim: bool,
    /// Delay before asking again when a live refresh has actually begun.
    /// The meter reports Unknown("refresh_pending") until it finishes.
    pub refresh_delay: Option<std::time::Duration>,
    /// Only explicitly mapped windows have a meaning in the stored reading.
    pub windows: &'static [WindowLabel],
}

/// The heartbeat vocabulary for one product window. Bucket and slot must
/// be allowed by the product's usage codec.
#[derive(Clone, Copy)]
pub struct WindowLabel {
    pub pool: &'static str,
    pub id: &'static str,
    pub bucket: &'static str,
    pub slot: &'static str,
}
