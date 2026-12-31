//! One test per process so the heap and USER counts belong to the work measured.
//! No tray or window is opened. A frame owns a real icon until its successor arrives.
#[path = "../../car-harness/tests/repeat/recorded.rs"]
mod meter;

use car_brand::tray_motion::*;
use car_platform::{files::file_identity, ownnumbers, ui::taskbar::Icon};

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

fn pump_looks() {
    let image = std::env::current_exe().unwrap();
    let original = file_identity(&image).unwrap();
    let before = meter::held();
    for _ in 0..20_000 {
        assert_eq!(file_identity(&image), Some(original));
    }
    assert_eq!(
        meter::held(),
        before,
        "checking the running image retained memory"
    );
}

fn frames() {
    let size = 20;
    let images = IconFrames::new(size, ICON_MOTION.at("tray_fine").i(), Some("christmas")).unwrap();
    let state = Some("watching");
    let head = icon_head_colour(state).unwrap();
    let (mut ms, mut last, mut made) = (0., None, 0);
    let mut current = None;
    let mut warm = None;
    for quarter in 1..=4 {
        while ms < 900_000. * f64::from(quarter) {
            let (at, level) = icon_frame(state, ms, false, images.fine).unwrap();
            let colour = icon_level_colour(head, level as f64).unwrap();
            if last.replace((at, colour)) != Some((at, colour)) {
                let pixels = images.compose(at, colour).unwrap();
                current = Some(Icon::new(size as u32, &pixels).unwrap());
                made += 1;
            }
            let pace = icon_frame_ms(state, ms, false, images.fine)
                .unwrap()
                .unwrap();
            assert!(pace > 0);
            ms += pace as f64;
        }
        let held = (
            meter::held_bytes(),
            ownnumbers::user_objects().unwrap(),
            ownnumbers::gdi_objects().unwrap(),
        );
        let first = *warm.get_or_insert(held);
        assert!(
            held.0 - first.0 < 512 * 1024,
            "live heap grew: {first:?} -> {held:?}"
        );
        assert_eq!((held.1, held.2), (first.1, first.2), "a frame kept handles");
    }
    assert!(made > 30_000, "only {made} changes in an hour");
    drop(current.unwrap());
    assert!(ownnumbers::user_objects().unwrap() < warm.unwrap().1);
}

#[test]
fn the_pump_and_an_hour_of_tray_frames_leave_no_growing_heap() {
    pump_looks();
    frames();
}
