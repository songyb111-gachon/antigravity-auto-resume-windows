//! The repeat check over the Rust engine, advanced edition (v0.6.28 stages 3 and 4): the same events as the standard
//! edition's (src/rust/crates/car-harness/tests/repeat/events.rs), asked of an engine whose plug is this edition's, with
//! the installation's own options on the world's clock.

mod armed;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/events.rs"]
mod events;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/meter.rs"]
mod meter;
#[path = "armed/plugged.rs"]
mod plugged;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/world.rs"]
mod world;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

fn main() {
    if events::helper() {
        return;
    }
    // The edition's own worlds read the registry and the Credential Manager: private hives and no secret store here.
    let hives = std::env::temp_dir().join(format!("car-repeat-hives-{}", std::process::id()));
    // SAFETY: this program has this one test, and nothing else reads the environment yet.
    unsafe {
        for guard in [
            "CAR_NO_REAL_ENGINE",
            "CAR_NO_REAL_LAUNCH",
            "CAR_NO_REAL_POWER",
            "CAR_NO_REAL_SECRETS",
            "CAR_NO_REAL_NETWORK",
            "CAR_NO_REAL_PROCESSES",
            "CAR_NO_REAL_TOAST",
            "CAR_NO_REAL_IPC",
        ] {
            std::env::set_var(guard, "1");
        }
        std::env::set_var("CAR_NO_REAL_REGISTRY", &hives);
    }
    assert_eq!(
        car_platform::registry::private_for_this_process(),
        Ok(true),
        "no registry of this PC is read or written"
    );
    let noted =
        "4096 lines written once, then it starts again (car-adv runtime/mod.rs NOTED_LIMIT)";
    let bounded: Vec<(&str, &str)> = events::BOUNDED
        .into_iter()
        .chain(
            ["Runtime::once", "Runtime::paired", "Runtime::noted_once"].map(|each| (each, noted)),
        )
        .collect();
    // A tick with the plug's capabilities on takes ten times the standard one in a test build: half the rounds.
    events::all(
        "advanced",
        &|base, codex, clock| plugged::plug(base, codex, clock, armed::LOOKING),
        &bounded,
        events::ROUNDS / 2,
    );
}
