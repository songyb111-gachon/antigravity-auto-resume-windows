//! What Windows' package manager says of a family: an account without the package is an answer, a call it refuses is not.
use car_platform::kernel;

#[test]
fn a_family_nobody_installed_is_an_answer_and_a_refused_call_is_none() {
    let nobody = "Nobody.Installed.This_0000000000000";
    assert_eq!(kernel::package_records(nobody), Some(Vec::new()));
    assert_eq!(kernel::package_records("no family name"), None);
    assert!(kernel::package_roots(nobody).is_empty());
    assert!(kernel::package_roots("no family name").is_empty());
}
