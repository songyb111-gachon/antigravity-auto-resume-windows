//! File-only, offscreen counterpart of InstallerRender. No native window.
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [path] = args.as_slice() else {
        std::process::exit(2)
    };
    let path = std::path::PathBuf::from(path);
    let code = car_machine::stack::run_deep(move || car_installer::render_job::run(&path));
    std::process::exit(code)
}
