//! The marketplace engine's measured routes are specific to that app.
use car_config::names;

pub(super) const APP_LABEL: &str = if names::IS_CODEX {
    "ChatGPT app"
} else {
    names::APP_TITLE
};
pub(super) const SERVER_LABEL: &str = if names::IS_CODEX { "codex" } else { names::APP };
pub(super) const ENGINE_LABEL: &str = if names::IS_CODEX {
    "codex engine"
} else {
    "engine"
};
pub(super) const EXE_LABEL: &str = names::APP_EXE;
pub(super) const HOME_LABEL: &str = if names::IS_CODEX {
    "codex home"
} else {
    "app home"
};

pub const UNMATCHED_APP: &str = if names::IS_CODEX {
    "running, but its Codex server could not be matched"
} else {
    "running, but its server could not be matched"
};
pub const ELSEWHERE_SHORT: &str = if names::IS_CODEX {
    "its server runs from another official Codex engine, which the watcher takes up"
} else {
    "the server uses a different engine"
};
pub const CLOSED_APP: &str = "not running (not a problem: recoveries wait until it opens)";
pub const CLOSED_ENGINE: &str = if names::IS_CODEX {
    "not found while the ChatGPT app is closed (not a problem: it is looked for again when the app opens)"
} else {
    "not found while the app is closed"
};
pub const HISTORY_NOT_YET: &str = if names::IS_CODEX {
    "not created yet (Codex makes it with the first saved conversation)"
} else {
    "not created yet"
};

/// `_ENGINE_WORDS[word]` as the reference has it: the words of an engine reached through `codex queue`.
pub(super) fn engine_words_on_queue(word: Option<&str>) -> (&'static str, &'static str) {
    match word {
        Some("verified") => (
            "verified by the registry data in force: a real recovery on this build confirmed it",
            "verified: its local checks pass, and the registry data in force verifies this build",
        ),
        Some("checked") => (
            "checked: local checks pass, and the maintainer's checks passed on this build",
            "checked: its local checks pass, and the registry data in force records the maintainer's checks passing on this build; no real recovery has verified it yet",
        ),
        Some("structurally_compatible") => (
            "compatible: local checks pass; the registry data in force does not verify this build",
            "compatible: its local checks pass - `codex queue` still offers --thread/--message - and the registry data in force does not verify this build",
        ),
        Some("incompatible") => (
            "local checks pass, but the registry data in force marks this build incompatible",
            "its local checks pass, but the registry data in force marks this build incompatible; nothing is sent while that data is in force",
        ),
        Some("failed_here") => (
            "a local check failed here, on a build the registry data in force vouches for",
            "a local check failed here, on a build the registry data in force vouches for",
        ),
        _ => (
            "local checks pass",
            "its local checks pass - `codex queue` still offers --thread/--message",
        ),
    }
}

#[test]
fn diagnostic_labels_match_the_selected_app() {
    use super::engine_words;
    if names::IS_CODEX {
        assert_eq!(
            format!("{APP_LABEL:<17}: {EXE_LABEL}"),
            "ChatGPT app      : codex.exe"
        );
        assert_eq!(
            format!("{ENGINE_LABEL:<17}: {SERVER_LABEL}"),
            "codex engine     : codex"
        );
        assert_eq!(format!("{HOME_LABEL:<17}:"), "codex home       :");
    } else {
        assert_eq!(APP_LABEL, names::APP_TITLE);
        assert_eq!(EXE_LABEL, names::APP_EXE);
        assert_eq!(SERVER_LABEL, names::APP);
        for route in [true, false] {
            assert_eq!(engine_words(None, route).1, "compatibility unknown");
            let report = format!(
                "{:?} {UNMATCHED_APP} {CLOSED_ENGINE} {HISTORY_NOT_YET} {ELSEWHERE_SHORT}",
                engine_words(Some("structurally_compatible"), route)
            );
            assert!(!report.to_lowercase().contains("codex") && !report.contains("ChatGPT"));
        }
    }
}
