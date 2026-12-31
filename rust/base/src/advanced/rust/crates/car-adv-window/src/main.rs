#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

fn main() {
    let code = std::panic::catch_unwind(|| {
        let args = std::env::args().skip(1).collect::<Vec<_>>();
        car_window::app::run(&args, &car_adv_window::Advanced::default())
    })
    .unwrap_or(1);
    std::process::exit(code);
}
