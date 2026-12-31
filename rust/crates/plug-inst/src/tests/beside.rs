use super::*;
use std::cell::Cell;

fn across(s: &Site, action: Action<'_>, event: impl Fn(&str)) -> Result<Outcome> {
    transaction::run_on(s, action, None, &[], event, true)
}

fn exercise(first: bool, remove: bool) {
    let product = Product::Antigravity;
    let old = payload(product, V1);
    let new = payload(product, V2);
    let request = || {
        if remove {
            Action::Uninstall
        } else {
            force(&new)
        }
    };
    let setup = || {
        let (root, site) = home(product);
        if !first {
            site.apply(install(&old), None).unwrap();
            fs::write(site.target().join("mine"), b"keep").unwrap();
            fs::create_dir(site.target().join("empty")).unwrap();
        }
        (root, site)
    };
    let (_home, sample) = setup();
    let count = Cell::new(0);
    let before = tree(&sample.parent);
    across(&sample, request(), |_| count.set(count.get() + 1)).unwrap();
    let after = tree(&sample.parent);
    assert!(count.get() > 5);
    for cut in 1..=count.get() {
        let (_root, site) = setup();
        let step = Cell::new(0);
        let original = (!first).then(|| tree(&site.target()));
        let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            across(&site, request(), |event| {
                step.set(step.get() + 1);
                if step.get() == cut {
                    panic!("cut after {event}");
                }
            })
        }));
        assert!(stopped.is_err(), "missed cut {cut}");
        let result = across(&site, request(), |_| {}).unwrap();
        assert!(!site.state.join("active").exists());
        assert_eq!(
            tree(&site.parent).keys().collect::<Vec<_>>(),
            after.keys().collect::<Vec<_>>()
        );
        if !remove {
            for (path, bytes) in &new {
                assert_eq!(&fs::read(site.target().join(path)).unwrap(), bytes);
            }
        }
        if !first {
            let archive = fs::read_dir(&site.state)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .find(|path| path.join("previous/mine").exists())
                .expect("missing previous");
            assert_eq!(fs::read(archive.join("previous/mine")).unwrap(), b"keep");
            assert!(archive.join("previous/empty").is_dir());
            assert_eq!(tree(&archive.join("previous")), original.unwrap());
        }
        assert!(
            result
                .archive
                .iter()
                .chain(result.recovered.iter())
                .all(|p| p.starts_with(&site.state))
        );
    }
    assert_ne!(before, after);
}

#[test]
fn first_publication() {
    exercise(true, false);
}

#[test]
fn upgrade() {
    exercise(false, false);
}

#[test]
fn uninstall() {
    exercise(false, true);
}

#[test]
fn interrupted_copy_must_match_before_any_discard() {
    let (_home, s) = home(Product::Antigravity);
    s.apply(install(&payload(s.product, V1)), None).unwrap();
    let previous = tree(&s.target());
    let stop = std::panic::catch_unwind(|| {
        across(&s, Action::Uninstall, |event| assert_ne!(event, "verified"))
    });
    assert!(stop.is_err());
    let work = fs::read_dir(&s.parent)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join("previous").exists())
        .unwrap();
    assert!(!work.join("plugin.json").exists());
    let saved = s.state.join(r"active\previous\plugin.json");
    let bytes = fs::read(&saved).unwrap();
    fs::write(&saved, b"corrupt").unwrap();
    assert!(across(&s, Action::Uninstall, |_| {}).is_err());
    assert_eq!(tree(&work.join("previous")), previous);
    fs::write(&saved, bytes).unwrap();
    let out = across(&s, Action::Uninstall, |_| {}).unwrap();
    assert_eq!(tree(&out.archive.unwrap().join("previous")), previous);
    assert!(!work.exists());
}

#[test]
fn rollback_can_be_interrupted_too() {
    let (_home, s) = home(Product::Antigravity);
    let old = payload(s.product, V1);
    s.apply(install(&old), None).unwrap();
    let before = tree(&s.parent);
    let new = payload(s.product, V2);
    for at in ["parked", "restored", "verified", "discarded"] {
        let stop =
            std::panic::catch_unwind(|| across(&s, install(&new), |event| assert_ne!(event, at)));
        assert!(stop.is_err(), "missed {at}");
    }
    across(&s, install(&old), |_| {}).unwrap();
    assert_eq!(tree(&s.parent), before);
}
