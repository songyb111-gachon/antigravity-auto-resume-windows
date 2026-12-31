//! The whole process is counted, so this binary has just one test.
#[path = "../../car-harness/src/bench/alloc.rs"]
mod alloc;

#[global_allocator]
static COUNTING: alloc::Counting = alloc::Counting;

#[test]
fn twenty_thousand_image_checks_allocate_at_most_64_kib() {
    let path = std::env::current_exe().unwrap();
    let identity = car_platform::files::file_identity(&path).unwrap();
    let probe = car_platform::files::image_probe(&path);
    alloc::start();
    for _ in 0..20_000 {
        assert_eq!(probe(), Some(identity));
    }
    let counts = alloc::stop();
    assert!(counts.bytes <= 65_536, "{counts:?}");

    let folder = std::env::temp_dir().join(format!(
        "car-image-{}",
        car_platform::random::token_hex(8).unwrap()
    ));
    std::fs::create_dir(&folder).unwrap();
    let image = folder.join("image");
    let probe = car_platform::files::image_probe(&image);
    let missing = probe();
    std::fs::write(&image, b"first").unwrap();
    let first = probe();
    std::fs::rename(&image, folder.join("before")).unwrap();
    let gone = probe();
    std::fs::write(&image, b"second").unwrap();
    let second = probe();
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!((missing, gone), (None, None));
    assert_ne!(first.unwrap(), second.unwrap());
}
