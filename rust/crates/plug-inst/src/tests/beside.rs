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

/// A power cut keeps a file's new length and gives zeros where nothing was written yet. That is still this step's copy.
#[test]
fn a_copy_torn_by_a_power_cut_is_written_again() {
    let (_home, s) = home(Product::Antigravity);
    s.apply(install(&payload(s.product, V1)), None).unwrap();
    let previous = tree(&s.target());
    let stop = std::panic::catch_unwind(|| {
        across(&s, Action::Uninstall, |event| {
            assert_ne!(event, "copied-file")
        })
    });
    assert!(stop.is_err());
    let copies = s.state.join(r"active\previous");
    let first = tree(&copies).into_iter().find(|(_, data)| data.len() > 8);
    let (name, bytes) = first.expect("the file the copy stopped at");
    let saved = copies.join(name);
    let mut torn = bytes.clone();
    torn[bytes.len() / 2..].fill(0);
    // One byte more than the source is not a cut, whatever it is.
    fs::write(&saved, [&torn[..], b"\0"].concat()).unwrap();
    assert!(across(&s, Action::Uninstall, |_| {}).is_err());
    fs::write(&saved, &torn).unwrap();
    let out = across(&s, Action::Uninstall, |_| {}).unwrap();
    assert_eq!(tree(&out.archive.unwrap().join("previous")), previous);
    // Only the other plugin the home begins with.
    assert_eq!(fs::read_dir(&s.parent).unwrap().count(), 1);
}

/// A read-only attribute on a file of the old plugin stops neither the step across drives nor the pruning of old copies.
#[test]
fn a_read_only_file_goes_with_the_old_plugin() {
    for beside in [true, false] {
        let (_home, s) = home(Product::Antigravity);
        let versions = [payload(s.product, V1), payload(s.product, V2)];
        s.apply(install(&versions[0]), None).unwrap();
        for turn in 1..=4 {
            let file = s.target().join("plugin.json");
            let mut rights = fs::metadata(&file).unwrap().permissions();
            rights.set_readonly(true);
            fs::set_permissions(&file, rights).unwrap();
            let next = force(&versions[turn % 2]);
            let out = transaction::run_on(&s, next, None, &[], |_| {}, beside).unwrap();
            assert_eq!(out.kept, Vec::<PathBuf>::new(), "{beside} {turn}");
            assert_eq!(fs::read_dir(&s.parent).unwrap().count(), 2);
        }
        let done = fs::read_dir(&s.state).unwrap().flatten();
        let done = done.filter(|one| one.file_name().to_string_lossy().starts_with("done-"));
        let done: Vec<_> = done.map(|one| one.path()).collect();
        assert!(done.len() <= 3, "{done:?}");
        // The test's own folder is removed by a plain call, which a read-only file would stop.
        for folder in done {
            let file = folder.join(r"previous\plugin.json");
            if let Ok(found) = fs::metadata(&file) {
                let mut rights = found.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                rights.set_readonly(false);
                fs::set_permissions(&file, rights).unwrap();
            }
        }
    }
}
