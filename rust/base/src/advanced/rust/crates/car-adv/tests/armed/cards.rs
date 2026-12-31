//! The world this edition's cards reach, stood in for the repeat check: no courier is started, no account asked, no
//! Codex restarted and no secret of this PC's kept, but each says yes, so the cards do the work they do for a person.

use std::sync::Arc;

use car_adv_codex::codex::{account, restart, swap};
use car_adv_control::surfaces::{World, install_world};
use car_machine::json;

/// Installed before the watcher starts, whose own is then refused: the first one given is kept.
pub fn install() {
    let signed_in =
        r#"{"account": {"type": "chatgpt", "email": "someone@example.com", "planType": "plus"}}"#;
    let standing = World {
        code: Arc::new(|| "123456".to_owned()),
        start: Arc::new(|_| true),
        run: Arc::new(|_, _| Some(0)),
        running: Arc::new(|| false),
        watcher: Arc::new(|| true),
        addresses: Some(Arc::new(|| vec!["192.0.2.7".to_owned()])),
        token: Arc::new(|| "a".repeat(43)),
        account_read: Arc::new(move |_| account::parse(&json::from_str(signed_in).expect("json"))),
        account_switch: Arc::new(|_| account::SIGNED_IN),
        restart_busy: Arc::new(|_| Vec::new()),
        restart_run: Arc::new(|_| (restart::RESTARTED, None)),
        accounts_put_in: Arc::new(|_, _, _, _| Ok(swap::SWITCHED)),
        accounts_busy: Arc::new(|_| false),
        ..World::bare()
    };
    assert!(
        install_world(standing),
        "the cards' world was already given"
    );
}
