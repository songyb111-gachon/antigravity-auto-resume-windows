//! Rust twin of tests/test_notice_stay.py SettingTests `test_a_save_where_an_edition_s_kind_has_no_box_keeps_it`
//! (docs/rust/LEDGER-DIFFS-REVIEW.md D8), which the core proxy cannot carry: the test registers an edition's kind in its own
//! Python process, which car-policy's registry never sees. Here the kind is registered in car-policy's own registry
//! (`notice_kinds::register`, as the advanced edition's plug registers its nine), in a test binary of its own since the
//! registry is the process's: the standard edition's Control (NULL) saves the kinds it lists and keeps a stored id it
//! lists no kind for, through a save of another setting too; once that kind is listed here, ticking it off takes it
//! away.

mod twin_common;

use car_machine::json::{Map, Str, Value};
use car_policy::settings::notice_kinds;

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::from(*key), value.clone());
    }
    Value::Object(map)
}

fn kinds(ids: &[&str]) -> Value {
    Value::Array(ids.iter().map(|id| Value::from(*id)).collect())
}

#[test]
fn a_save_where_an_editions_kind_has_no_box_keeps_it() {
    let made = twin_common::made("kept-kinds");
    let os = car_control::host::Host::os(&*made.host);
    car_policy::settings::update(
        &*os,
        &made.control.settings_path(),
        &object(&[(notice_kinds::FIELD, kinds(&["interruption", "near_limit"]))]),
    )
    .expect("seeded as the edition left it");
    let saved = made
        .control
        .update_settings(&object(&[(notice_kinds::FIELD, kinds(&["starting"]))]))
        .unwrap();
    assert_eq!(
        saved.get(notice_kinds::FIELD),
        Some(&kinds(&["starting", "near_limit"])),
        "the edition's id is carried through"
    );
    assert_eq!(
        car_policy::settings::load(&*os, &made.control.settings_path())
            .unwrap()
            .get(notice_kinds::FIELD),
        Some(&kinds(&["starting", "near_limit"]))
    );
    let other = made
        .control
        .update_settings(&object(&[("notifications", Value::Bool(true))]))
        .unwrap();
    assert_eq!(
        other.get(notice_kinds::FIELD),
        Some(&kinds(&["starting", "near_limit"]))
    );
    let said: Map = car_words::l10n::LOCALES
        .iter()
        .map(|locale| {
            (
                Str::from(*locale),
                Value::from(format!("A made-up kind ({locale})")),
            )
        })
        .collect();
    notice_kinds::register(
        &Value::from("near_limit"),
        &kinds(&["near_limit"]),
        &Value::Object(said),
    )
    .expect("registered");
    let ticked = made
        .control
        .update_settings(&object(&[(notice_kinds::FIELD, kinds(&["starting"]))]))
        .unwrap();
    assert_eq!(
        ticked.get(notice_kinds::FIELD),
        Some(&kinds(&["starting"])),
        "listed here, so ticked off here"
    );
}
