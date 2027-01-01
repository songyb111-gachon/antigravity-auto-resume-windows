use super::*;
use std::cell::Cell;

const SCOPE: &str = "one-install";

fn cut_at(cut: usize, run: impl FnOnce(&dyn Fn(&str))) {
    let n = Cell::new(0);
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run(&|step| {
            n.set(n.get() + 1);
            assert_ne!(cut, n.get(), "cut at {step}");
        })
    }));
    assert!(stopped.is_err() && cut == n.get());
}

#[test]
fn compensate_every_step() {
    let p = Product::Antigravity;
    let new = payload(p, V2);
    for beside in [false, true] {
        for first in [false, true] {
            let start = || {
                let (root, s) = home(p);
                if !first {
                    s.apply(install(&payload(p, V1)), None).unwrap();
                }
                let before = tree(&s.parent);
                (root, s, before)
            };
            let publish = |s: &Site, event: &dyn Fn(&str)| {
                s.publish_on(s.review(&[]).unwrap(), Some((&new, SCOPE)), beside, event)
                    .unwrap();
            };
            let restore =
                |s: &Site, event: &dyn Fn(&str)| s.restore_publication(SCOPE, event).unwrap();
            let (_root, s, before) = start();
            let a = Cell::new(0);
            let b = Cell::new(0);
            publish(&s, &|_| a.set(a.get() + 1));
            assert_ne!(tree(&s.parent), before);
            restore(&s, &|_| b.set(b.get() + 1));
            assert_eq!(tree(&s.parent), before);
            assert!(a.get() > 8 && b.get() > 2);
            for cut in 1..=a.get() {
                let (_root, s, before) = start();
                cut_at(cut, |event| publish(&s, event));
                restore(&s, &|_| {});
                assert_eq!(tree(&s.parent), before, "publish step {cut}");
            }
            for cut in 1..=b.get() {
                let (_root, s, before) = start();
                publish(&s, &|_| {});
                cut_at(cut, |event| restore(&s, event));
                restore(&s, &|_| {});
                assert_eq!(tree(&s.parent), before, "undo step {cut}");
            }
        }
    }
}

#[test]
fn scope_and_edits_survive() {
    let (_root, s) = home(Product::Antigravity);
    let files = payload(s.product, V2);
    s.publish_reviewed(s.review(&[]).unwrap(), Some((&files, SCOPE)), |_| {})
        .unwrap();
    let kept = tree(&s.parent);
    s.publish_reviewed(s.review(&[]).unwrap(), Some((&files, "other")), |_| {})
        .unwrap();
    s.restore_publication("other", |_| {}).unwrap();
    assert_eq!(tree(&s.parent), kept);
    s.restore_publication(SCOPE, |_| {}).unwrap();
    assert_eq!(tree(&s.parent), kept);
    let checked = s.review(&[]).unwrap();
    fs::write(s.target().join("mine"), b"personal").unwrap();
    let changed = tree(&s.parent);
    assert!(s.publish_reviewed(checked, None, |_| {}).is_err());
    s.restore_publication(SCOPE, |_| {}).unwrap();
    assert_eq!(tree(&s.parent), changed);
}

#[test]
fn a_changed_backup_never_replaces_the_live_copy() {
    let (_root, s) = home(Product::Antigravity);
    s.apply(install(&payload(s.product, V1)), None).unwrap();
    s.publish_reviewed(
        s.review(&[]).unwrap(),
        Some((&payload(s.product, V2), SCOPE)),
        |_| {},
    )
    .unwrap();
    let kept = tree(&s.parent);
    let previous = fs::read_dir(&s.state)
        .unwrap()
        .flatten()
        .map(|v| v.path().join("previous"))
        .find(|p| p.is_dir())
        .unwrap();
    fs::write(previous.join("unexpected"), b"other").unwrap();
    assert!(s.restore_publication(SCOPE, |_| {}).is_err());
    assert_eq!(tree(&s.parent), kept);
}

#[test]
fn the_first_publication_can_stop_while_making_the_roots() {
    for cut in 1..=4 {
        let root = Home::new();
        let s = site(&root.0, Product::Antigravity);
        let new = payload(s.product, V2);
        cut_at(cut, |event| {
            s.publish_reviewed(s.review(&[]).unwrap(), Some((&new, SCOPE)), event)
                .unwrap();
        });
        s.restore_publication(SCOPE, |_| {}).unwrap();
        assert!(!s.target().exists());
    }
}

#[test]
fn a_new_owner_after_review_keeps_their_copy() {
    let (_root, s) = home(Product::Antigravity);
    s.apply(install(&payload(s.product, V1)), None).unwrap();
    let checked = s.review(&[]).unwrap();
    s.apply(install(&payload(s.product, V2)), None).unwrap();
    let before = tree(&s.parent);
    assert!(s.publish_reviewed(checked, None, |_| {}).is_err());
    assert_eq!(tree(&s.parent), before);
}

#[test]
fn a_cut_while_writing_the_receipt_obeys_retention() {
    let (_root, s) = home(Product::Antigravity);
    let files = payload(s.product, V2);
    for _ in 0..3 {
        let cut = std::panic::catch_unwind(|| {
            s.publish_reviewed(s.review(&[]).unwrap(), Some((&files, SCOPE)), |step| {
                assert_ne!(step, "receipt")
            })
        });
        assert!(cut.is_err());
    }
    s.publish_reviewed(s.review(&[]).unwrap(), Some((&files, "latest")), |_| {})
        .unwrap();
    let drafts = fs::read_dir(&s.state)
        .unwrap()
        .flatten()
        .filter(|v| v.file_name().to_string_lossy().starts_with("draft-"))
        .count();
    assert_eq!(drafts, 2);
}

fn copies(s: &Site, prefix: &str) -> Vec<PathBuf> {
    fs::read_dir(&s.state)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path())
        .collect()
}

#[test]
fn failed_staging_also_prunes_drafts() {
    let (_root, s) = home(Product::Antigravity);
    let files = payload(s.product, V2);
    for _ in 0..4 {
        let before = copies(&s, "draft-");
        let result = s.publish_reviewed(s.review(&[]).unwrap(), Some((&files, SCOPE)), |event| {
            if event == "draft" {
                let new = copies(&s, "draft-")
                    .into_iter()
                    .find(|p| !before.contains(p))
                    .unwrap();
                fs::create_dir(new.join("next")).unwrap();
            }
        });
        assert!(result.is_err());
    }
    assert_eq!(copies(&s, "draft-").len(), 2);
}

#[test]
fn moving_stores_cannot_replay_a_receipt() {
    for remove in [true, false] {
        let (_root, mut s) = home(Product::Antigravity);
        let files = payload(s.product, V2);
        s.publish_reviewed(s.review(&[]).unwrap(), Some((&files, SCOPE)), |_| {})
            .unwrap();
        let original = s.parent.clone();
        if remove {
            s.publish_reviewed(s.review(&[]).unwrap(), None, |_| {})
                .unwrap();
            assert!(!s.state.join("setup.json").exists());
        }
        s.parent = s.parent.join("different");
        s.restore_publication(SCOPE, |_| {}).unwrap();
        if !remove {
            assert!(!s.state.join("setup.json").exists());
            assert_eq!(copies(&s, "retired-").len(), 1);
        }
        s.publish_reviewed(s.review(&[]).unwrap(), Some((&files, "next")), |_| {})
            .unwrap();
        s.parent = original;
        s.restore_publication(SCOPE, |_| {}).unwrap();
        assert_eq!(s.target().exists(), !remove);
    }
}

#[test]
fn late_edits_are_named_and_outside_retention() {
    for beside in [false, true] {
        let (_root, s) = home(Product::Antigravity);
        let files = payload(s.product, V2);
        s.apply(install(&payload(s.product, V1)), None).unwrap();
        let result = s
            .publish_on(
                s.review(&[]).unwrap(),
                Some((&files, SCOPE)),
                beside,
                |step| {
                    if step == "parked" {
                        let dir = if beside {
                            fs::read_dir(&s.parent)
                                .unwrap()
                                .flatten()
                                .find(|e| e.path().join("previous").exists())
                                .unwrap()
                                .path()
                        } else {
                            s.state.join("active")
                        };
                        fs::write(dir.join("previous/mine"), b"late").unwrap();
                    }
                },
            )
            .unwrap();
        let saved = copies(&s, "done-")
            .into_iter()
            .find(|p| p.join("previous/mine").exists())
            .unwrap();
        assert!(result.kept.contains(&saved));
        for _ in 0..4 {
            let out = s.apply(Action::Uninstall, None).unwrap();
            assert!(out.kept.contains(&saved));
            s.apply(install(&files), None).unwrap();
        }
        assert_eq!(fs::read(saved.join("previous/mine")).unwrap(), b"late");
    }
}
