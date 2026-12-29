use super::{Refreshed, Selected, Source, Verdict, is_version};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Executable {
    Running,
    DefaultFolder,
    NotFound,
}

/// Only validated version text and closed words can reach the log.
#[derive(PartialEq, Eq)]
pub struct Announcement {
    pub word: Verdict,
    version: Option<String>,
    executable: Executable,
    source: Source,
    sequence: Option<u32>,
    refreshed: Refreshed,
}
impl Announcement {
    pub fn new(found: &Selected, version: Option<&str>, executable: Executable) -> Self {
        Self {
            word: found.verdict(version),
            version: version.filter(|v| is_version(v)).map(str::to_owned),
            executable,
            source: found.source,
            sequence: found.sequence(),
            refreshed: found.refreshed,
        }
    }
    pub fn say(&self, mut log: impl FnMut(&str)) {
        if let Refreshed::Refused(reason) = self.refreshed {
            log(&format!(
                "compatibility: the refreshed data could not be used ({}); it is ignored",
                reason.as_str()
            ));
        }
        let where_from = match self.executable {
            Executable::Running => "running app",
            Executable::DefaultFolder => "default folder",
            Executable::NotFound => "not found",
        };
        log(&format!(
            "compatibility: {} for Desktop {} ({}; data {} #{})",
            self.word.as_str(),
            self.version.as_deref().unwrap_or("unknown"),
            where_from,
            self.source.as_str(),
            self.sequence.map_or_else(|| "-".into(), |n| n.to_string())
        ));
    }
}
