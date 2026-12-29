#![windows_subsystem = "windows"]

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    antigravity_plugin::stop_hook();
}
