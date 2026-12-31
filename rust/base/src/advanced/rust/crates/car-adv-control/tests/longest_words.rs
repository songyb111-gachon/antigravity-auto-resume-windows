//! The message editors tell how long a message may be with *Longer messages* on (discussion #84). The window depends on no
//! crate that knows, so what it says is held to the core's own bound here, from its source.

const WINDOW: &str = include_str!("../../car-adv-window/src/model.rs");

#[test]
fn the_window_tells_the_longest_message_the_core_takes() {
    let most = car_policy::classify::continuation::prompt_limit();
    let says = format!("pub const LONGEST_WORDS: usize = {most};");
    assert!(WINDOW.contains(&says), "{says}");
    let ordinary = car_adv_control::control::resets::SHORT_LIMIT;
    let says = format!("pub const ORDINARY_WORDS: usize = {ordinary};");
    assert!(WINDOW.contains(&says), "{says}");
}
