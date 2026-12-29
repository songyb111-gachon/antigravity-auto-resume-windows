#![windows_subsystem = "windows"]
use antigravity_io::relay::worker::Asked;
use antigravity_plugin::{Model, Store};
use app_antigravity::relay::worker::Evidence;
use std::process::ExitCode;

// The shared store is not linked yet. Never call the worker's launch
// callback without its lock and evidence. The worker answers refused:consent.
struct NoStore;
impl Store for NoStore {
    fn under_lock(&self, _: &Asked, _: &mut dyn FnMut(Evidence<'_>)) -> bool {
        false
    }
    fn model(&self, _: &Asked) -> Option<Model<'_>> {
        None
    }
}

#[test]
fn missing_store_never_enters_the_guard() {
    let asked = Asked {
        conversation: "0a1b2c3d-0001-4000-8000-000000000001".into(),
        text: "Continue".into(),
        model: None,
        created_at: 1.,
        record_claim: None,
    };
    assert!(!NoStore.under_lock(&asked, &mut |_| panic!("unexpected consent")));
    assert!(NoStore.model(&asked).is_none());
}

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|_| {}));
    if std::env::args_os().len() != 2 {
        return ExitCode::FAILURE;
    }
    ExitCode::from(std::panic::catch_unwind(|| antigravity_plugin::sidecar(&NoStore)).unwrap_or(1))
}
