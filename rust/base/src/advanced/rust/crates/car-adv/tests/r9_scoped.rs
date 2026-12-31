//! The courier borrows the store view and reads the current feed on every call.
use std::cell::Cell;
use std::sync::Arc;

use car_adv_courier::courier::scoped::CourierScoped;
use car_adv_courier::courier::{feed, outbox};
use car_adv_store::state::scoped::Scoped;
use car_adv_store::state::{AdvancedState, sql};
use car_config::Paths;

#[derive(Debug)]
struct Scratch;

impl car_config::Links for Scratch {
    fn is_symlink(&self, path: &std::path::Path) -> bool {
        car_platform::links::is_symlink(path)
    }
}

impl car_adv_store::state::seam::Tokens for Scratch {
    fn hex(&self, count: usize) -> String {
        "ab".repeat(count)
    }
}

#[test]
fn courier_borrows_the_live_view_until_the_last_owner_closes() {
    let home = std::env::temp_dir().join(format!("car-v0629-r9-scoped-{}", std::process::id()));
    std::fs::create_dir(&home).unwrap();
    let root = home.to_str().unwrap();
    let paths = Paths::new(
        Some(root),
        root,
        &|_| None,
        car_config::Os::here(false, Arc::new(Scratch)),
    )
    .unwrap();
    let state = Arc::new(AdvancedState::new(
        paths,
        Arc::new(car_adv_policy::registry::shipped(false).unwrap()),
        Box::new(|| 123.0),
        Arc::new(Scratch),
    ));
    let last = Arc::clone(&state);
    let enabled = Cell::new(false);
    let scope = Scoped {
        state: &state,
        capability: sql::string(outbox::CAPABILITY),
        on: Some(&|| enabled.get()),
        verdict: None,
        armed: None,
    };
    let handle = scope.outbox();
    assert!(std::ptr::eq(handle.state, scope.state));
    assert!(std::ptr::eq(handle.capability, &scope.capability));
    assert!(!handle.on.unwrap()());
    enabled.set(true);
    assert!(handle.on.unwrap()());

    assert!(scope.feed().unwrap().is_none());
    feed::save(&last, feed::UNKNOWN, 123.0).unwrap();
    let first = scope.feed().unwrap().unwrap();
    feed::touch(&last, 124.0).unwrap();
    let second = scope.feed().unwrap().unwrap();
    assert_ne!(first, second);
    assert_eq!(Some(second), feed::read(&last).unwrap());
    drop(state);
    assert!(feed::read(&last).unwrap().is_some());
    drop(last);
    std::fs::remove_dir_all(home).unwrap();
}
