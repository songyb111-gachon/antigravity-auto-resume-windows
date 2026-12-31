//! Where the real-engine guard is on this PC's package manager is not asked: the app is known by its place, as on a
//! Windows whose package manager cannot answer, and never as an app nobody installed.
use car_codex::system::{Platform, System};
use car_machine::domain::ids::codex_app_family;

#[test]
fn a_guarded_process_hears_no_answer_rather_than_an_empty_one() {
    // SAFETY: the only test of this program; nothing else reads the environment meanwhile.
    unsafe { std::env::set_var(car_platform::realengine::SWITCH, "1") };
    let system = Platform::default();
    assert!(system.package_records(&codex_app_family()).is_err());
}
