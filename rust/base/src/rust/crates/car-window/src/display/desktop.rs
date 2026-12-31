//! The product classifies relay reachability. The window supplies only the translation.
use super::*;

impl Words<'_> {
    pub(crate) fn relay(&self, status: &Map) -> Option<String> {
        let desktop = object(status, "desktop")?;
        let state = text(desktop, "relay_word")
            .or_else(|| text(desktop, "relay"))
            .filter(|s| !s.is_empty())
            .unwrap_or("unknown");
        Some(
            self.data
                .lookup(self.locale, &format!("desktop.relay.{state}"))
                .unwrap_or_else(|| state.to_owned()),
        )
    }
}
