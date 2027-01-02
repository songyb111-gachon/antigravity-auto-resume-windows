//! The product classifies relay reachability. The window supplies only the translation.
use super::*;

impl Words<'_> {
    pub(crate) fn keeps_relay() -> bool {
        matches!(car_brand::product_text!(relay, ""), "yes")
    }

    pub(crate) fn relay(&self, status: &Map) -> Option<String> {
        let desktop = object(status, "desktop")?;
        let reading = text(desktop, "relay_word")
            .or_else(|| text(desktop, "relay"))
            .filter(|s| !s.is_empty());
        if reading.is_none() && Self::keeps_relay() {
            return Some(self.s("diag.unknown"));
        }
        let state = reading.unwrap_or("unknown");
        Some(
            self.data
                .lookup(self.locale, &format!("desktop.relay.{state}"))
                .unwrap_or_else(|| state.to_owned()),
        )
    }
}
