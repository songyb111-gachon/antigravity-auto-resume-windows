//! `codex-auto-resume.exe`, the advanced edition's console program (PLAN 1.7): car-bin's dispatcher with this
//! edition's plug (`edition.load(paths)`: car-adv's `product::plug`) and its own roles, looked at before the standard
//! ones (seat S7.3d):
//!
//! | first word | the reference | here |
//! |---|---|---|
//! | `courier` | `python -m codex_auto_resume_advanced.courier` (`courier/__main__.py` `main`) | [`roles::courier`] |
//! | `hook` | `python -m codex_auto_resume_advanced.hook` (`hook/handler.py` `main`), started by the hook's launcher | [`roles::hook`] |
//!
//! Every other word is the standard edition's (the bridge, the MCP server, plugin_setup's commands, the command line),
//! over the advanced plug.

mod roles;

fn main() {
    // Windows' preferred UI languages for the plug's cards and catalogs: the reader the standard core reads (portfixb).
    car_adv::product::install_windows_languages(car_platform::languages::preferred_ui_languages);
    std::process::exit(car_bin::main_for(roles::ROLES, car_adv::product::plug));
}
