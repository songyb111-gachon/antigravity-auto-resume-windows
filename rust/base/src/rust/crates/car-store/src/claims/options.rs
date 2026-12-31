//! The typed construction and legacy fields of a correlation request.

use car_machine::domain::states::RecordState;
use car_machine::json::Value;

/// `correlate`'s keywords.
#[derive(Clone, Debug)]
pub struct Correlate {
    pub client_id: Value,
    pub status: Value,
    /// Compatibility field for older callers; typed callers use `Correlate::new`.
    pub state: String,
    pub reason: Value,
    pub after_user_work: bool,
    pub user_joined: bool,
    pub extra_event: Option<String>,
}

impl Default for Correlate {
    fn default() -> Self {
        Self::new(RecordState::TurnStarted)
    }
}

impl Correlate {
    pub fn new(state: RecordState) -> Self {
        Correlate {
            client_id: Value::Null,
            status: Value::Null,
            state: state.as_str().into(),
            reason: Value::Null,
            after_user_work: false,
            user_joined: false,
            extra_event: None,
        }
    }
}
