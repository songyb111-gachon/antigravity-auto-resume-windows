mod r7_tick;
use car_policy::plug::Surface;

#[test]
fn one_tray_then_one_popup_status() {
    r7_tick::check(
        "one_tray_then_one_popup_status",
        None,
        None,
        |code, log, calls| {
            assert_eq!(code, 0, "{log}");
            assert_eq!(calls, [Surface::Tray, Surface::Status], "{log}");
        },
    );
}
