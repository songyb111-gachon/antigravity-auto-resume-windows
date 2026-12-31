//! Dialog bounds are based on the frame a person sees.
use car_platform::ui::{Pixels, window::modal::centred};

#[test]
fn visible_dialog_stays_centred_until_each_work_edge() {
    let work = Pixels::new(-1600, 40, 1600, 900);
    for (left, top, x, y) in [
        (-1200, 190, -1000, 340),
        (-1151, 221, -951, 371),
        (-1900, 210, -1600, 360),
        (-400, 210, -400, 360),
        (-1200, -200, -1000, 40),
        (-1200, 700, -1000, 640),
        (-4000, -2000, -1600, 40),
    ] {
        let owner = Pixels::new(left, top, 800, 600);
        assert_eq!(
            centred(owner, work, (400, 300)),
            Pixels::new(x, y, 400, 300)
        );
    }
}
