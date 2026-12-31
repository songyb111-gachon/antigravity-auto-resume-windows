//! InstallerWords uses the same compiled catalogs as the Dashboard.
use crate::{Flow, Mode, NOT_STARTED, STILL_RUNNING};
use car_machine::json::Value;
use car_words::l10n;

#[derive(Debug, Clone, Copy)]
pub struct Words(pub &'static str);
impl Words {
    pub fn new(locale: &str) -> Self {
        Self(l10n::normalize(locale).unwrap_or("en"))
    }
    /// Resolve the stored choice against the supplied UI preferences only.
    pub fn resolve(stored: Option<&str>, preferred: &[String]) -> Self {
        Self(l10n::resolve(stored, &|_| None, &|| preferred.to_vec()))
    }
    pub fn say(self, key: &str) -> String {
        l10n::text(key, self.0, &[]).unwrap_or_else(|| key.to_string())
    }
    pub fn fill(self, key: &str, fields: &[(&str, &str)]) -> String {
        let mut text = self.say(key);
        for &(name, value) in fields {
            text = text.replace(
                &format!("{{{name}}}"),
                &l10n::embedded(&Value::from(value), self.0),
            );
        }
        text
    }
    pub fn step(self, key: &str) -> String {
        let key = format!("installer.step.{key}");
        l10n::text(&key, self.0, &[]).unwrap_or_else(|| self.say("installer.step.starting"))
    }
    pub fn versions(self, f: &Flow) -> String {
        if f.facts.from.is_empty() {
            format!("v{}", f.facts.version)
        } else {
            self.fill(
                "installer.update.heading",
                &[("from", &f.facts.from), ("to", &f.facts.version)],
            )
        }
    }
    pub fn exit(self, code: i32) -> String {
        self.fill("installer.done.exit_code", &[("code", &code.to_string())])
    }
    pub fn headline(self, f: &Flow, code: i32) -> String {
        let key = match code {
            0 if f.another => "installer.done.installed_version",
            0 if f.mode == Mode::Update => "installer.done.updated_to",
            0 if f.repair() => "installer.done.repaired",
            0 if f.updates_installed() => "installer.done.updated",
            0 if f.mode == Mode::Uninstall => "installer.done.removed",
            0 => "installer.done.installed",
            STILL_RUNNING if f.mode == Mode::Uninstall => "installer.done.still_removing",
            STILL_RUNNING => "installer.done.still_running",
            NOT_STARTED => "installer.done.not_started",
            _ => "installer.done.failed",
        };
        self.fill(
            key,
            &[("version", &f.facts.version), ("code", &code.to_string())],
        )
    }
    pub fn explain(self, code: i32) -> Option<String> {
        Some(self.say(match code {
            14 => "installer.done.edition_kept",
            40..=46 => "installer.done.setup_stopped",
            _ => return None,
        }))
    }
}
