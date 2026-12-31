use car_surface::notice_inbox::Pending;
use car_watcher::toasts::Toasts;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

#[test]
fn a_product_can_wait_for_its_last_notice() {
    let pending = Pending::default();
    let shown = Arc::new(AtomicBool::new(false));
    let seen = shown.clone();
    let notices = Toasts::new(
        Arc::new(move |_, _| {
            seen.store(true, Ordering::Release);
            Ok(true)
        }),
        Arc::new(|_| {}),
    )
    .tracked(&pending);
    assert!(notices.call("test", &Default::default()));
    pending.wait(Duration::from_secs(5));
    assert!(shown.load(Ordering::Acquire));
}
