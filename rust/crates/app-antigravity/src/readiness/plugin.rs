//! Whether the plugin that carries the relay is installed, and why a relay does not answer (`relay.plugin_copy`,
//! `compat/views.relay_word`). It explains: a relay that beats is never refused for what is said here.
use crate::relay::document::{RelayStatus, read_object};

/// Which edition a plugin was made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Standard,
    Advanced,
}
impl Edition {
    /// The word in the plugin's own file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Advanced => "advanced",
        }
    }
}
/// The plugin in Antigravity's folder (`relay.plugin_copy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginCopy {
    /// It could not be read, or is not this product's.
    Unreadable,
    Missing,
    /// It is bound to another installation of this product.
    OtherInstallation(Edition),
    /// It belongs to this installation. `matches` is whether it was made for the edition that is installed.
    Present {
        edition: Edition,
        matches: bool,
    },
}
impl PluginCopy {
    /// The reference's word for its state.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unreadable => "unreadable",
            Self::Missing => "missing",
            Self::OtherInstallation(_) => "other_installation",
            Self::Present { .. } => "present",
        }
    }
}
/// The plugin's folder as it was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginFolder<'a> {
    Missing,
    /// It is a link or lies behind one, or could not be looked at.
    Unsafe,
    There {
        plugin_json: Option<&'a [u8]>,
        sidecar_json: Option<&'a [u8]>,
        /// Whether the folder `bound_home` names is this installation's own, asked of Windows and never of the text.
        same_home: Option<bool>,
    },
}
/// The installation a plugin's sidecar says it serves, for the caller to compare with its own. `None` for one that is
/// no text or no full path with a drive letter.
pub fn bound_home(sidecar_json: &[u8]) -> Option<String> {
    let row = read_object(sidecar_json)?;
    let home = row["env"]["ANTIGRAVITY_AUTO_RESUME_RELAY_HOME"].as_str()?;
    crate::folder::is_local(home).then(|| home.to_owned())
}
/// Read the plugin's own files (`relay.plugin_copy`).
pub fn plugin_copy(folder: PluginFolder<'_>, installed: Edition) -> PluginCopy {
    let PluginFolder::There {
        plugin_json,
        sidecar_json,
        same_home,
    } = folder
    else {
        return if folder == PluginFolder::Missing {
            PluginCopy::Missing
        } else {
            PluginCopy::Unreadable
        };
    };
    let named = plugin_json
        .and_then(read_object)
        .is_some_and(|row| row["name"].as_str() == Some("antigravity-auto-resume"));
    let edition = sidecar_json.and_then(read_object).and_then(|row| {
        let word = row["env"]["ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION"].as_str()?;
        [Edition::Standard, Edition::Advanced]
            .into_iter()
            .find(|edition| edition.as_str() == word)
    });
    let Some(edition) = edition.filter(|_| named) else {
        return PluginCopy::Unreadable;
    };
    if same_home == Some(true) && sidecar_json.and_then(bound_home).is_some() {
        PluginCopy::Present {
            edition,
            matches: edition == installed,
        }
    } else {
        PluginCopy::OtherInstallation(edition)
    }
}

/// The relay's state as a person can act on it (`views.relay_word`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayWord {
    On,
    /// Antigravity runs, and this product's plugin does not answer.
    NoAnswer,
    AppClosed,
    /// No relay beats, and it is not known whether Antigravity runs.
    Off,
    Stale,
}
impl RelayWord {
    /// The reference's word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::NoAnswer => "no_answer",
            Self::AppClosed => "app_closed",
            Self::Off => "off",
            Self::Stale => "stale",
        }
    }
}
/// `app_runs` is `None` where no executable of the app was found at all.
pub fn relay_word(relay: &RelayStatus, app_runs: Option<bool>) -> RelayWord {
    match (relay, app_runs) {
        (RelayStatus::On(_), _) => RelayWord::On,
        (_, Some(true)) => RelayWord::NoAnswer,
        (_, Some(false)) => RelayWord::AppClosed,
        (RelayStatus::Off, None) => RelayWord::Off,
        (RelayStatus::Stale, None) => RelayWord::Stale,
    }
}
