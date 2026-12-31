//! Retrying editor reads without replaying a settings action.
use super::*;

impl Data {
    pub(crate) fn reload_defaults(&mut self, schema: Vec<Value>) {
        // Restore has already committed. The old values are no longer an editor fallback.
        self.settings = None;
        self.schema = Some(schema);
        self.ask(Read::Settings)
    }
    pub(crate) fn description_failed(&mut self) {
        self.settings = None;
        self.schema = None;
        self.settings_failed = true;
        self.settings_error = Some(String::new());
    }
    pub(super) fn retry_initial(&mut self) {
        if self.settings_failed && self.settings.is_none() && !self.busy.waiting() {
            use Read::{Describe, Settings};
            self.ask(if self.schema.is_some() {
                Settings
            } else {
                Describe
            });
        }
    }
    pub fn f5(&mut self) {
        if self.page == "settings"
            && self.settings_failed
            && self.schema.is_some()
            && !self.busy.waiting()
        {
            self.ask(Read::Settings);
        } else {
            self.retry_initial();
        }
        self.refresh()
    }
}
