//! Rust twin of tests/test_home_suggestions.py ControlTests `test_three_added_it_says_so_and_a_fourth_is_refused`
//! (docs/rust/LEDGER-DIFFS-REVIEW.md C14), which the core proxy cannot carry: it patches `homefind.looks`,
//! `homefind.app_homes` and `userenv.codex_home`, Python functions car-control's home discovery never meets. Here the
//! same three answers come from the scratch host's seams (`installed`, `app_homes`, `account_codex_home`), and
//! car-control's own Control is asked: the account's folder is offered, three homes added say the list is full while
//! the folder is still offered, and a fourth is refused with nothing saved.

mod twin_common;

use std::path::Path;

use car_machine::json::{Map, Str, Value};

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::from(*key), value.clone());
    }
    Value::Object(map)
}

/// A folder that is a Codex home as the reference's fixture makes one.
fn codex_home(root: &Path, name: &str) -> String {
    let folder = root.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("state_5.sqlite"), b"").unwrap();
    folder.to_string_lossy().into_owned()
}

fn entry(path: &str, alias: &str) -> Value {
    object(&[("path", Value::from(path)), ("alias", Value::from(alias))])
}

#[test]
fn three_added_it_says_so_and_a_fourth_is_refused() {
    if car_config::names::lacks("homes") {
        return;
    }
    let made = twin_common::made("homes-full");
    let other = codex_home(&made.folder, "other");
    *made.host.account.lock().unwrap() = Some(other.clone());
    let offered = |full: bool| {
        object(&[
            ("on", Value::Bool(true)),
            ("path", Value::from(other.as_str())),
            ("full", Value::Bool(full)),
        ])
    };
    assert_eq!(made.control.home_suggestion().unwrap(), offered(false));
    let added: Vec<Value> = (0..car_policy::settings::homes::MAX_EXTRA)
        .map(|n| {
            entry(
                &codex_home(&made.folder, &format!("h{n}")),
                &format!("h{n}"),
            )
        })
        .collect();
    assert_eq!(added.len(), 3);
    made.control
        .update_settings(&object(&[("codex_homes", Value::Array(added.clone()))]))
        .expect("three homes");
    assert_eq!(made.control.home_suggestion().unwrap(), offered(true));
    let before = std::fs::read(made.control.settings_path()).unwrap();
    let mut four = added;
    four.push(entry(&other, "other"));
    assert!(
        made.control
            .update_settings(&object(&[("codex_homes", Value::Array(four))]))
            .is_err(),
        "a fourth is refused"
    );
    assert_eq!(
        std::fs::read(made.control.settings_path()).unwrap(),
        before,
        "nothing saved"
    );
}
