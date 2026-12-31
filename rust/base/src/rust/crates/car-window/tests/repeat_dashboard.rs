//! The Dashboard's actions done again and again, and what its process holds read: tests/repeatcheck/repeatwindow.py for the
//! window in Rust.
//!
//! ```text
//! cargo test -p car-window --test repeat_dashboard                every action
//! CAR_REPEAT_ONLY=pages,opened cargo test ...                     these
//! cargo test -p car-window --test repeat_dashboard -- memory      private bytes at the first frame, after every page once
//!                                                                 and after 100 rounds
//! ```
#[path = "repeat/actions.rs"]
mod actions;
#[path = "../../car-harness/tests/repeat/desk.rs"]
mod desk;
#[path = "repeat/helper.rs"]
mod helper;
#[path = "../../car-harness/tests/repeat/recorded.rs"]
mod meter;
#[path = "../../car-harness/tests/repeat/program.rs"]
mod program;
#[path = "repeat/run.rs"]
mod run;
#[path = "../../car-harness/tests/repeat/windows.rs"]
mod windows;
#[path = "repeat/world.rs"]
mod world;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

fn main() {
    std::process::exit(run::main(&run::Edition {
        name: "repeat_dashboard",
        actions: &actions::ACTIONS,
        pages: actions::PAGES.len(),
        plug: || Box::new(car_window::plug::NoPlug),
        last: 0,
        more: |_, _| None,
    }))
}
