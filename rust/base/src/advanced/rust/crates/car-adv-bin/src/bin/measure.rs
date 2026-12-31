//! `app\bin\codex-auto-resume-measure.exe`, the advanced edition's windowless measurement program (seat mwhelper): MW's
//! helper and heartbeat (`codex/wmi_escape.py`'s `_role`, `_helper_main` and `_heartbeat_main` of v0.6.26), which the
//! reference ran as pythonw on a two-line bootstrap. car-adv's `product::measuring::SystemChain` starts it, suspended
//! inside the job it built, as `helper <workdir> <program>`; the helper asks WMI to start `<program> heartbeat
//! <workdir>\heartbeat.json` outside the job. Windows GUI subsystem, as pythonw.exe is: no console, whoever starts it.
//! A panic ends the run with 1, as an uncaught exception ended pythonw (D15).
#![windows_subsystem = "windows"]

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let arguments: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let code = std::panic::catch_unwind(move || {
        car_adv::product::measuring::measure_program_main(arguments)
    })
    .unwrap_or(car_adv::product::ROLE_RAISED);
    std::process::exit(code);
}
