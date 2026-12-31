use super::*;

struct Elsewhere(Vec<String>);

impl car_policy::plug::Plug for Elsewhere {
    fn served_elsewhere(&self) -> Result<Vec<String>, car_policy::plug::HookFailed> {
        Ok(self.0.clone())
    }
}

/// Seat guardfix (coreport2's seam left): the watcher's own `engine_moved` takes the plug's engines where core's
/// pairing saw none, as the command line's does and v0.6.26 final's `_served_elsewhere` does.
#[test]
fn the_plugs_engines_are_taken_where_cores_pairing_saw_none() {
    let plug = Guarded::new(Box::new(Elsewhere(vec![r"C:\plug\codex.exe".to_owned()])));
    assert_eq!(
        served_or_plugs(Vec::new(), &plug),
        vec![r"C:\plug\codex.exe".to_owned()]
    );
    assert_eq!(
        served_or_plugs(vec![r"C:\core\codex.exe".to_owned()], &plug),
        vec![r"C:\core\codex.exe".to_owned()],
        "core's own look comes first"
    );
    assert!(served_or_plugs(Vec::new(), &Guarded::null()).is_empty());
}
