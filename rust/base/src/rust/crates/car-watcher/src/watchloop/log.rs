//! The two log messages common to every adapter.
const LOG_HOME: &str = car_config::product_text!(log_home, "this Codex home");
pub const LOG_ADAPTER: &str = car_config::product_text!(log_adapter, "initialising Codex adapter");

pub(super) fn busy(word: &str, pid: u32) -> String {
    format!("another engine or process holds {LOG_HOME} ({word}); refusing to run (pid {pid})")
}

#[test]
fn product_watch_log_words() {
    let option = |key| {
        car_config::names::THIS
            .entries()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value)
    };
    let home = option("log_home").unwrap_or("this Codex home");
    assert_eq!(
        busy("taken", 7),
        format!("another engine or process holds {home} (taken); refusing to run (pid 7)")
    );
    assert_eq!(
        LOG_ADAPTER,
        option("log_adapter").unwrap_or("initialising Codex adapter")
    );
}
