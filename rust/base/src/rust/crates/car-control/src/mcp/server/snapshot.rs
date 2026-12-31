//! What the server reads whole for the panel: its snapshot.

use car_policy::classify::reasons::RECOVERABLE;

use super::*;

impl Server<'_> {
    /// `_snapshot()`: everything the settings panel needs, in one read. v0.6.29: a list of what waits that is refused -
    /// an older watcher still owning the state, a store that is busy - leaves the rest of the panel, as the
    /// Dashboard's own read does (`commands::dashboard`): no rows, and `pending_error` says why, `pending_error_code`
    /// in the closed words. v0.6.26 refused the whole panel then, so the page that explains a pending upgrade was the
    /// one thing nobody could see.
    pub(super) fn snapshot(&self) -> Out<Value> {
        let facts = self
            .control
            .observe_configured(|settings| self.set_language(settings))?;
        let settings = facts.settings.clone();
        let status = self.status_from(facts)?;
        let schema = Value::Array(self.control.describe_settings());
        let (pending, unread) = match self.control.list_pending(false, None) {
            Ok(rows) => (rows, None),
            Err(Failure::Control(error)) => (Vec::new(), Some((error.message, error.code))),
            Err(Failure::Other(_)) => (
                Vec::new(),
                Some((GENERIC_ERROR.into(), FALLBACK_CODE.into())),
            ),
        };
        let host = std::sync::Arc::clone(&self.control.host);
        let environ = |name: &str| host.environ(name);
        let windows = || host.windows_languages();
        let mut endonyms = Map::new();
        for (locale, name) in car_words::l10n::offered_endonyms() {
            endonyms.insert(Str::from(locale), Value::from(name));
        }
        let mut snapshot = object([
            ("status", status),
            ("schema", schema),
            ("settings", Value::Object(settings)),
            ("pending", Value::Array(pending)),
            (
                "reasons",
                Value::Array(RECOVERABLE.iter().map(|each| Value::from(*each)).collect()),
            ),
            ("endonyms", Value::Object(endonyms)),
            (
                "system_language",
                Value::from(car_words::l10n::from_system(&environ, &windows)),
            ),
        ]);
        if let (Value::Object(map), Some((why, code))) = (&mut snapshot, unread) {
            map.insert(Str::from("pending_error"), Value::Str(why));
            map.insert(Str::from("pending_error_code"), Value::from(code));
        }
        Ok(snapshot)
    }
}
