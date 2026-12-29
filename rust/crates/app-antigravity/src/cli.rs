//! Conversations of `agy`, the command-line tool, and one run of it that sends one continuation
//! (`advanced/.../engine/cli_sessions.py`, `cli_backend.py`, `cli_process.py`).
//!
//! `store` says which root a conversation belongs to and who has it open, `gate` whether it can take a run now, and
//! `run` what the run is started with and what its end proves. Starting `agy`, its pipes and its job object are the
//! caller's.
pub mod gate;
pub mod run;
pub mod store;

/// The folder of `agy`'s own store, beside the desktop's, and the word its rows carry
/// (`cli_sessions.CLI_DIRECTORY`).
pub const CLI_DIRECTORY: &str = "antigravity-cli";
/// How long a run has from its start to its message (`cli_process.START_SECONDS`).
pub const START_SECONDS: f64 = 45.0;
/// The longest first line `agy` may write (`cli_process.MAX_LINE`).
pub const MAX_LINE: usize = 256 * 1024;

/// Whether the client an edition sends through has a conversation ready (`loaded` of a backend).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loaded {
    Loaded,
    /// The relay is off.
    NotLoaded,
    /// A person has the conversation open in another client.
    Elsewhere,
    Unknown,
}
impl Loaded {
    /// The reference's word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Loaded => "loaded",
            Self::NotLoaded => "notLoaded",
            Self::Elsewhere => "elsewhere",
            Self::Unknown => "unknown",
        }
    }
}
