//! Rust twin of tests/test_cli.py `test_switching_a_conversation_off_tells_the_editions_plug_and_switching_it_on_does_not`
//! (Integration 16, item a; seat amend2's port gap): the tag test hands the command line a plug of its own through a
//! patch of `edition.plug`, which car-core-stub cannot see. Here car-bin's command line runs in process with a
//! recording plug through the edition's factory, on tests/twin_machine's guarded machine: `enable` tells it nothing,
//! `disable` tells it the conversation is off, and so does `cancel` - v0.6.26 `commands/records.py` `cmd_cancel` calls
//! `_told_off(app, thread_id)` after `store.cancel_thread`, as `cmd_disable` does after `set_thread_enabled`.

mod twin_machine;

use std::sync::Mutex;

use car_policy::plug::{Edition, Guarded, HookFailed, Plug};
use twin_machine::{Knobs, Recording, cli, fresh, guards, machine, nothing_else_reached};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Told;

impl Plug for Told {
    fn edition(&self) -> Edition {
        Edition::Standard
    }
    fn badge(&self) -> &'static str {
        ""
    }
    fn conversation_off(&self, thread_id: &str) -> Result<(), HookFailed> {
        TOLD.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(thread_id.to_owned());
        Ok(())
    }
}

fn told(_paths: &car_config::Paths) -> Guarded {
    Guarded::new(Box::new(Told))
}

#[test]
fn switching_a_conversation_off_tells_the_editions_plug_and_switching_it_on_does_not() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let place = guards("cancel");
    let home = fresh(&place, "home");
    let home = home.to_string_lossy().into_owned();
    let on = machine(Knobs::new(), Recording::new(), told, &[]);
    TOLD.lock().unwrap().clear();

    let (code, out, err) = cli(&on, &["--home", &home, "enable", THREAD]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        TOLD.lock().unwrap().is_empty(),
        "switching a conversation on tells the plug nothing"
    );
    let (code, out, err) = cli(&on, &["--home", &home, "disable", THREAD]);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, err) = cli(&on, &["--home", &home, "cancel", THREAD]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains(&format!("thread {THREAD} cancelled and disabled")),
        "{out}"
    );
    assert_eq!(
        *TOLD.lock().unwrap(),
        vec![THREAD.to_owned(), THREAD.to_owned()],
        "the disable and the cancel each tell the edition's plug the conversation is off"
    );
    nothing_else_reached(&place);
}
