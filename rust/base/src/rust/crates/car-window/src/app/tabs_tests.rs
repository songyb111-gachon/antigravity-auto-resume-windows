use super::*;

#[test]
fn a_window_is_widened_from_its_left_edge_and_stays_on_the_screen() {
    let work = Pixels::new(-1000, 20, 1600, 900);
    let at = Pixels::new(-900, 60, 1000, 600);
    assert_eq!(widened(at, 1200, work), Pixels { w: 1200, ..at });
    assert_eq!(widened(at, 900, work), at, "never made narrower");
    let right = Pixels::new(-450, 60, 1000, 600);
    assert_eq!(widened(right, 1200, work), Pixels::new(-600, 60, 1200, 600));
    assert_eq!(
        widened(right, 5000, work),
        Pixels::new(-1000, 60, 1600, 600)
    );
}

#[test]
fn it_opens_as_wide_as_its_tabs_take_or_the_screen_is() {
    let request = Request::default();
    let open = |scale: f32, row| {
        let dpi = Dpi::new((96. * scale) as u32);
        opening(Pixels::new(0, 0, 1920, 1040), dpi, &request, row)
    };
    for scale in [1f32, 1.5] {
        let usual = open(scale, 0);
        assert_eq!(usual.w, (1000. * scale) as i32);
        assert_eq!(open(scale, usual.w), usual);
        let wide = open(scale, 1701);
        assert_eq!((wide.x, wide.w), ((1920 - 1701) / 2, 1701), "in the middle");
        assert_eq!(open(scale, 3000).w, 1920);
    }
    // One that was narrower comes back as wide as they take.
    let request = Request {
        bounds: Some(Pixels::new(100, 100, 820, 600)),
        ..Default::default()
    };
    let back = opening(Pixels::new(0, 0, 1920, 1040), Dpi::new(96), &request, 1100);
    assert_eq!((back.x, back.w), (100, 1100));
}

/// The least the window may be dragged to grows with its tabs and never comes back; the standard one's stays.
#[test]
fn the_least_width_only_grows() {
    let edges = car_platform::ui::frame::Edges::default();
    let dpi = Dpi::new(144);
    let least = |s: Sizes| s.least(dpi, edges, (3000, 2000)).0;
    let sizes = Sizes::new((1000., 618.), (800., 420.));
    assert_eq!(least(sizes.held_to(0.)), 1200);
    let held = sizes.held_to(900.);
    assert_eq!(least(held), 1350);
    assert_eq!(least(held.held_to(850.)), 1350);
    assert_eq!(held.kept(), sizes.kept());
    assert_eq!(held.least(dpi, edges, (1300, 2000)).0, 1300);
    let mut data = Data::default();
    data.page = "overview".into();
    let setter = setter(&Drawing::new().unwrap(), "en", Flow::LeftToRight);
    let room = Room {
        width: 1000,
        height: 618,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let m = crate::page::measure(&setter, room);
    assert_eq!(
        pages::needed(&data, "en", &crate::plug::NoPlug, true, &m),
        0
    );
}

#[test]
fn oversized_opening_and_restore_keep_the_visible_frame_in_the_work_area() {
    let work = Pixels::new(-1280, 40, 1280, 720);
    for dpi in [Dpi::new(192), Dpi::new(216)] {
        assert_eq!(opening(work, dpi, &Request::default(), 5000), work);
        let mut request = Request {
            bounds: Some(Pixels::new(100, 300, 8000, 6000)),
            ..Request::default()
        };
        assert_eq!(opening(work, dpi, &request, 0), work);
        // Only invisible resize borders may extend past the monitor.
        request.frame = [12, 0, 12, 12];
        assert_eq!(
            opening(work, dpi, &request, 0),
            Pixels::new(-1292, 40, 1304, 732)
        );
    }
}
