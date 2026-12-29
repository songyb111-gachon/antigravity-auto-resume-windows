use super::*;

fn trusted() -> Trust {
    Trust::fixture(|path, _| {
        let name = path.file_name()?.to_str()?;
        Some(Some(("Google LLC".into(), name.into())))
    })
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
