//! Stand-alone program. W4b supplies the resource and the three archive constants.
#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

fn main() {
    let code = std::panic::catch_unwind(|| {
        // Nothing before these two may call into a DLL of build.rs LATE.
        let guarded = car_platform::setup::system32_only();
        let late = if guarded {
            car_platform::setup::load_late()
        } else {
            Ok(())
        };
        car_machine::stack::run_deep(move || {
            car_installer::carrier::entry(guarded, late, car_installer::live::setup)
        })
    })
    .unwrap_or(1);
    std::process::exit(code);
}
