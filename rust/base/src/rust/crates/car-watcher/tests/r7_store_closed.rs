mod r7_tick;

#[test]
fn the_loop_can_close_its_store_with_the_icon_up() {
    r7_tick::check(
        "the_loop_can_close_its_store_with_the_icon_up",
        None,
        None,
        |code, log, calls| {
            assert_eq!(code, 0, "{log}");
            assert!(calls.contains(&car_policy::plug::Surface::Tray), "{log}");
        },
    );
}
