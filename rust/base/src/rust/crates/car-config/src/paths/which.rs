//! Borrowed, typed selectors for the existing path fields.

use std::path::Path;

use super::Paths;

/// Selects one of the owned paths, including the entry script and icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Home,
    StateDir,
    LogsDir,
    SettingsFile,
    CompatReportFile,
    CompatCacheFile,
    FailureSeenFile,
    StatusFile,
    SelfCheckFile,
    SplitChainsFile,
    CodexLayoutFile,
    PowerActionFile,
    OnceWordsFile,
    EditionLeftFile,
    AdvancedDir,
    AccountsDir,
    LogFile,
    ErrorLog,
    CodexStartLog,
    EntryScript,
    IconFile,
}

impl Paths {
    /// Borrow the selected path without allocating or changing its spelling.
    pub fn path(&self, which: Which) -> &Path {
        Path::new(match which {
            Which::Home => &self.home,
            Which::StateDir => &self.state_dir,
            Which::LogsDir => &self.logs_dir,
            Which::SettingsFile => &self.settings_file,
            Which::CompatReportFile => &self.compat_report_file,
            Which::CompatCacheFile => &self.compat_cache_file,
            Which::FailureSeenFile => &self.failure_seen_file,
            Which::StatusFile => &self.status_file,
            Which::SelfCheckFile => &self.self_check_file,
            Which::SplitChainsFile => &self.split_chains_file,
            Which::CodexLayoutFile => &self.codex_layout_file,
            Which::PowerActionFile => &self.power_action_file,
            Which::OnceWordsFile => &self.once_words_file,
            Which::EditionLeftFile => &self.edition_left_file,
            Which::AdvancedDir => &self.advanced_dir,
            Which::AccountsDir => &self.accounts_dir,
            Which::LogFile => &self.log_file,
            Which::ErrorLog => &self.error_log,
            Which::CodexStartLog => &self.codex_start_log,
            Which::EntryScript => &self.entry_script,
            Which::IconFile => &self.icon_file,
        })
    }
}

#[cfg(test)]
pub(super) fn assert_all(paths: &Paths) {
    for (which, spelling) in [
        (Which::Home, &paths.home),
        (Which::StateDir, &paths.state_dir),
        (Which::LogsDir, &paths.logs_dir),
        (Which::SettingsFile, &paths.settings_file),
        (Which::CompatReportFile, &paths.compat_report_file),
        (Which::CompatCacheFile, &paths.compat_cache_file),
        (Which::FailureSeenFile, &paths.failure_seen_file),
        (Which::StatusFile, &paths.status_file),
        (Which::SelfCheckFile, &paths.self_check_file),
        (Which::SplitChainsFile, &paths.split_chains_file),
        (Which::CodexLayoutFile, &paths.codex_layout_file),
        (Which::PowerActionFile, &paths.power_action_file),
        (Which::OnceWordsFile, &paths.once_words_file),
        (Which::EditionLeftFile, &paths.edition_left_file),
        (Which::AdvancedDir, &paths.advanced_dir),
        (Which::AccountsDir, &paths.accounts_dir),
        (Which::LogFile, &paths.log_file),
        (Which::ErrorLog, &paths.error_log),
        (Which::CodexStartLog, &paths.codex_start_log),
        (Which::EntryScript, &paths.entry_script),
        (Which::IconFile, &paths.icon_file),
    ] {
        assert_eq!(paths.path(which), Path::new(spelling));
    }
}
