//! The real maintenance answer parser, with its drawing and runner dependencies
//! replaced by inert types. No window is created.
#![allow(dead_code)]
mod bootstrap {
    pub enum End { Done(i32), Running, Incomplete, Failed }
    pub struct Output { pub end: End, pub printed: String, pub errors: String }
}
mod display {
    pub struct Words<'a>(pub &'a str);
    impl Words<'_> {
        pub fn s(&self, key: &str) -> String { key.into() }
        pub fn field(&self, key: &str, _: &str, _: impl ToString) -> String { key.into() }
        pub fn clock_time(&self, _: f64) -> String { String::new() }
    }
}
mod worker {
    pub fn plugin_repair() -> bool {
        !car_brand::names::IS_CODEX && car_brand::product_text!(setup_plugin, "") == "yes"
    }
}
#[path = "../../../base/src/rust/crates/car-window/src/maintenance/answer.rs"]
mod answer;

#[path = "../../../crates/aar-bin/tests/support/card.rs"]
mod card;

fn main() {
    card::product_reasons();
    let output = std::fs::read_to_string(std::env::args_os().nth(1).unwrap()).unwrap();
    assert_eq!(answer::Repair::parse(1, &output, "").key,
               car_brand::product_text!(setup_held_word, ""));
    if let Some(path) = std::env::args_os().nth(2) {
        let other = std::fs::read_to_string(path).unwrap();
        let result = answer::Repair::parse(1, &other, "");
        assert_eq!(result.key, "diag.repair_failed");
        assert!(result.detail.contains("Close the program using the plugin files"));
    }
    let reply = answer::Update::parse(0, "compatibility: refreshed 9\nupdate: current 0.1.4", "");
    assert_eq!(reply.compat.as_deref(), Some("refreshed 9"));
}
