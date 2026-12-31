use car_brand::names::{EXE_PATH, LAUNCHER};

#[test]
fn native_launcher_is_the_packaged_program() {
    assert_eq!(EXE_PATH.rsplit('/').next(), Some(LAUNCHER));
}
