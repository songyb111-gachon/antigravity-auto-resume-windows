#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

fn main() {
    let code = std::panic::catch_unwind(|| {
        let args = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        car_machine::stack::run_deep(move || {
            car_machine::caught::catch(|| car_tray::start::run(&args)).unwrap_or(1)
        })
    })
    .unwrap_or(1);
    std::process::exit(code);
}
