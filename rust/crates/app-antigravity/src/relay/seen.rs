//! Whether this version of the product has seen the relay on, remembered across updates (`relay.RelaySeen`).
//!
//! After an update the plugin's relay is replaced only when Antigravity itself restarts. Where the version before had
//! seen it on and this one has not, a person is told so while Antigravity runs.
use super::document::read_object;
use crate::version_word::{self, version_word};
use serde_json::{Value, json};

/// The kept file's format tag (`relay.RELAY_SEEN_FORMAT`).
pub const SEEN_FORMAT: &str = "antigravity-auto-resume/relay-seen/1";
/// Largest kept file (`relay.RELAY_SEEN_MAX_BYTES`).
pub const SEEN_MAX_BYTES: usize = 4096;

/// What is kept between runs: version words and a flag, never a path (`relay.read_relay_seen`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kept {
    pub code_version: Option<String>,
    pub last_seen_version: Option<String>,
    pub updated_from: Option<String>,
    pub unseen_after_update: bool,
}
impl Kept {
    /// Read the kept file, `None` for one that is damaged or of another format.
    pub fn read(raw: &[u8]) -> Option<Self> {
        if raw.len() > SEEN_MAX_BYTES {
            return None;
        }
        let row = read_object(raw).filter(|row| row["format"].as_str() == Some(SEEN_FORMAT))?;
        Some(Self {
            code_version: version_word::read(&row["code_version"]),
            last_seen_version: version_word::read(&row["last_seen_version"]),
            updated_from: version_word::read(&row["updated_from"]),
            unseen_after_update: row["unseen_after_update"].as_bool().unwrap_or(false),
        })
    }
    /// The document to keep, with keys in Python's sorted order.
    pub fn document(&self) -> Value {
        json!({
            "code_version": self.code_version,
            "format": SEEN_FORMAT,
            "last_seen_version": self.last_seen_version,
            "unseen_after_update": self.unseen_after_update,
            "updated_from": self.updated_from,
        })
    }
    /// Exact bytes written by Python's `write_json_atomic` (`sort_keys=True`, compact separators).
    pub fn encode(&self) -> Option<Vec<u8>> {
        let bytes = serde_json::to_vec(&self.document()).ok()?;
        (bytes.len() <= SEEN_MAX_BYTES).then_some(bytes)
    }
}

/// The watcher's memory of the relay for one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelaySeen {
    version: Option<String>,
    kept: Kept,
    /// Whether this version has seen the relay on. True as well where the version is unknown: then nothing is said.
    pub seen_current: bool,
    /// The version that saw it last, while this one has not.
    pub updated_from: Option<String>,
}
/// What one look found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// The version before the update, where a person should restart Antigravity.
    pub restart_after: Option<String>,
    /// What to keep now, where it changed.
    pub keep: Option<Kept>,
    /// Whether this look transitioned from seen/hidden to telling the user to restart.
    pub newly_unseen: bool,
}
impl RelaySeen {
    /// `kept` is what the last run left, `None` for nothing readable (`RelaySeen.__init__`).
    pub fn new(kept: Option<Kept>, version: Option<&str>) -> Self {
        let kept = kept.unwrap_or_default();
        let version = version.and_then(version_word);
        let seen_current = version.is_none() || kept.last_seen_version == version;
        let changed = kept.code_version.is_some() && kept.code_version != version;
        let updated_from = if seen_current || kept.last_seen_version.is_none() {
            None
        } else if changed {
            kept.updated_from
                .clone()
                .or_else(|| kept.last_seen_version.clone())
        } else {
            kept.updated_from.clone()
        };
        Self {
            version,
            kept,
            seen_current,
            updated_from,
        }
    }
    /// One look (`RelaySeen.look`). `desktop_open` is whether Antigravity is known to run: closed, there is nothing to
    /// restart. An unknown answer to either question says nothing and forgets nothing.
    pub fn look(&mut self, relay_on: Option<bool>, desktop_open: Option<bool>) -> Look {
        if self.version.is_none() {
            return Look {
                restart_after: None,
                keep: None,
                newly_unseen: false,
            };
        }
        let mut last_seen_version = self.kept.last_seen_version.clone();
        if relay_on == Some(true) {
            self.updated_from = None;
            self.seen_current = true;
            last_seen_version = self.version.clone();
        }
        let restart_after = self
            .updated_from
            .clone()
            .filter(|_| desktop_open == Some(true) && !self.seen_current)
            .filter(|_| last_seen_version.is_some());
        let newly_unseen = restart_after.is_some() && !self.kept.unseen_after_update;
        let state = Kept {
            code_version: self.version.clone(),
            last_seen_version,
            updated_from: self.updated_from.clone(),
            unseen_after_update: restart_after.is_some(),
        };
        let keep = (state != self.kept).then(|| state.clone());
        self.kept = state;
        Look {
            restart_after,
            keep,
            newly_unseen,
        }
    }
}
