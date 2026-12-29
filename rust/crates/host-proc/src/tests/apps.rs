use super::*;
use antigravity_io::relay::{
    child::Launcher,
    worker::{Asked, Ground, Standing},
};
use app_antigravity::relay::worker::Evidence;

fn trusted() -> Trust {
    Trust::fixture(|path, _| {
        let name = path.file_name()?.to_str()?;
        Some(Some(("Google LLC".into(), name.into())))
    })
}
struct Other;
impl Ground for Other {
    fn app_alive(&self) -> Option<bool> {
        panic!()
    }
    fn launcher(&self) -> Option<Launcher> {
        panic!()
    }
    fn plugin_enabled(&self) -> Option<bool> {
        Some(true)
    }
    fn standing(&self, _: &Asked) -> Standing {
        Standing::default()
    }
    fn model_permitted(&self, _: &Asked) -> Option<bool> {
        None
    }
    fn under_lock(&self, _: &Asked, _: &mut dyn FnMut(Evidence<'_>)) -> bool {
        false
    }
}

#[test]
fn discovery() {
    let h = Home::new();
    let trusted = trusted();
    let default = h.copy("Programs/Antigravity/Antigravity.exe");
    let extra = h.copy("custom/ANTIGRAVITY.exe");
    assert_eq!(
        discover(&selected(&[]), &trusted, &h.0),
        Installation::Default(default.clone())
    );
    let a = h.tree("a", &[&extra], &[]);
    let b = h.tree("b", &[&extra], &[]);
    let snap = selected(&[&a, &b]);
    assert_eq!(
        discover(&snap, &trusted, &h.0),
        Installation::Running(extra)
    );
    assert_eq!(
        discover(&snap, &Trust::default(), &h.0),
        Installation::Unknown
    );
    let c = h.tree("c", &[&default], &[]);
    assert_eq!(
        discover(&selected(&[&a, &b, &c]), &trusted, &h.0),
        Installation::Ambiguous
    );
    win::deny_child(&a.child);
    assert_eq!(discover(&snap, &trusted, &h.0), Installation::Unknown);
}

#[test]
fn relay_parents() {
    let h = Home::new();
    let app = h.copy("Custom/Antigravity.exe");
    let server = h.copy("Custom/resources/bin/language_server.exe");
    let relay = h.copy("relay.exe");
    let t = h.tree("running", &[&app, &server, &relay], &[]);
    let mut snap = selected(&[&t]);
    let trust = trusted();
    let me = id(&snap, t.ids[2]);
    let binding = Binding::bind(&snap, me, &trust).unwrap();
    assert_eq!(binding.app_alive(), Some(true));
    let ground = RelayGround {
        binding: &binding,
        other: &Other,
        agentapi_ready: &|| Some(true),
    };
    assert!(ground.launcher().is_some());
    assert_eq!(ground.plugin_enabled(), Some(true));
    assert!(
        RelayGround {
            agentapi_ready: &|| None,
            ..ground
        }
        .launcher()
        .is_none()
    );
    assert!(Binding::bind(&snap, me, &Trust::default()).is_none());
    let one_bad = Trust::fixture(|path, _| {
        if named(path, "language_server.exe") {
            Some(None)
        } else {
            Some(Some(("Google LLC".into(), "Antigravity.exe".into())))
        }
    });
    assert!(Binding::bind(&snap, me, &one_bad).is_none());
    snap.0.get_mut(&t.ids[1]).unwrap().id.created += 1;
    assert_ne!(binding.check(&snap), Some(true));
    snap.0.remove(&t.ids[0]);
    assert_eq!(binding.check(&snap), None);
    let other = h.copy("Elsewhere/resources/bin/language_server.exe");
    let wrong = h.tree("wrong", &[&app, &other, &relay], &[]);
    let wrong_snap = selected(&[&wrong]);
    assert!(Binding::bind(&wrong_snap, id(&wrong_snap, wrong.ids[2]), &trust).is_none());
}
