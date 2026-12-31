//! Additional basenames only, within the marked state directory and under the caller's plain-file check.
use super::{pid, temporary_or_aside};

pub(super) fn owned(name: &str) -> bool {
    car_machine::domain::profiles::THIS
        .state_files
        .iter()
        .any(|&(file, prefix)| name == file || temporary_or_aside(name, prefix, ".tmp"))
}

pub(super) fn with_pid(name: &str, prefix: &str, suffix: &str) -> bool {
    name.strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(suffix))
        .is_some_and(pid)
}
