//! Seat proxy5j2: `with_environ` - an environment said with a bridge call is read in place of this process's own,
//! for that call only (moved out of surfaces.rs whole, its I15 pin).

use super::*;

#[test]
fn a_said_environment_is_read_in_place_of_this_process_s_own() {
    let korean: HashMap<String, String> =
        [("CODEX_AUTO_RESUME_LANG".to_owned(), "ko".to_owned())].into();
    assert_eq!(
        with_environ(Some(korean), || locale(&Value::from("system"))),
        "ko"
    );
    let posix: HashMap<String, String> = [("LANG".to_owned(), "ja_JP.UTF-8".to_owned())].into();
    assert_eq!(
        with_environ(Some(posix), || locale(&Value::from("system"))),
        "ja"
    );
    // a named language is the window's, whatever the environment says
    let korean: HashMap<String, String> =
        [("CODEX_AUTO_RESUME_LANG".to_owned(), "ko".to_owned())].into();
    assert_eq!(
        with_environ(Some(korean), || locale(&Value::from("de"))),
        "de"
    );
}

#[test]
fn the_said_environment_ends_with_its_call() {
    let korean: HashMap<String, String> =
        [("CODEX_AUTO_RESUME_LANG".to_owned(), "ko".to_owned())].into();
    with_environ(Some(korean), || {
        with_environ(None, || {
            assert!(ENVIRON.with(|held| held.borrow().is_none()));
        });
        assert!(ENVIRON.with(|held| held.borrow().is_some()));
    });
    assert!(ENVIRON.with(|held| held.borrow().is_none()));
}
