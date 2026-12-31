//! The one setting of the app the product looks at: what it does with a message sent while a turn runs
//! (`userSettings.queuedMessageDeliveryStrategy` in `<home>/.gemini/config/config.json`, measured 2026-12-31 on Desktop
//! 2.43.1). The file is the person's: nothing else of it is returned or kept, and nothing ever writes it.
use crate::json_input::parse_unique;

/// Largest `config.json` that is read.
pub const MAX_CONFIG_BYTES: usize = 1 << 20;
/// As deep as serde_json reads.
const LEVELS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueuedDelivery {
    /// It waits for the end of the running turn. Also where a readable file does not name the setting.
    WhenIdle,
    /// The running turn takes it in after its current tool call.
    NextInvocation,
    /// A damaged file, one with a key twice, or a value nobody has seen.
    Unknown,
}

pub fn queued_delivery(raw: &[u8]) -> QueuedDelivery {
    chosen(raw).unwrap_or(QueuedDelivery::Unknown)
}

fn chosen(raw: &[u8]) -> Option<QueuedDelivery> {
    if raw.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let config = parse_unique(raw, LEVELS)?;
    let Some(settings) = config.as_object()?.get("userSettings") else {
        return Some(QueuedDelivery::WhenIdle);
    };
    let Some(strategy) = settings.as_object()?.get("queuedMessageDeliveryStrategy") else {
        return Some(QueuedDelivery::WhenIdle);
    };
    match strategy.as_str()? {
        "MESSAGE_DELIVERY_STRATEGY_WHEN_IDLE" => Some(QueuedDelivery::WhenIdle),
        "MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION" => Some(QueuedDelivery::NextInvocation),
        _ => None,
    }
}
