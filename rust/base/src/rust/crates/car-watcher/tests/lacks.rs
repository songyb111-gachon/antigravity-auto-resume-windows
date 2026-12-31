use car_config::names::lacks;
use car_machine::json::from_str;
use car_watcher::checkup::{lines, summary};

#[test]
fn checkup_lacks_even_when_given_an_old_reading() {
    let result = from_str(r#"{"summary":"cloud","cloud_tasks":7,"codex":{"engine_found":true,"version":"test-version"},"homes":[{}]}"#).unwrap();
    let said = lines(&result, 0., "en").join("\n");
    assert_eq!(said.contains("test-version"), !lacks("engine"), "{said}");
    assert_eq!(
        said.to_lowercase().contains("cloud"),
        !lacks("cloud"),
        "{said}"
    );
    assert_eq!(
        summary(&[], true, &7_i64.into()) == "cloud",
        !lacks("cloud")
    );
}
