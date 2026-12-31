use super::*;
// SoftChrome.cs 2185-96, 2295-2315, 2861-74. InstallerWindow.cs 1663.
// DashboardActions.cs 179-218 keeps the result local to each ShowDialog.
#[test]
fn every_order() {
    use std::cell::Cell;
    struct Pair<'a>(&'a Cell<bool>, &'a Cell<bool>);
    impl Drop for Pair<'_> {
        fn drop(&mut self) {
            self.0.set(false);
            self.1.set(false);
        }
    }
    use Action::*;
    let events = [
        Open,
        Minimise,
        Restore,
        Move,
        Resize,
        Scale,
        ThemeChanged,
        VeilFailed,
        Close,
        Shutdown,
        OwnerClosed,
        Lost,
        ReceiverGone,
        Accept,
        Child,
        Return,
    ];
    for bits in 0..64 {
        let (visible, hidden, child, ended) =
            (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
        for &a in &events {
            for &b in &events {
                for &c in &events {
                    let state = State {
                        visible,
                        hidden,
                        child,
                        ended,
                        bare: bits & 16 != 0,
                        deferred: bits & 32 != 0,
                    };
                    let current = Cell::new(state);
                    let mail = Cell::new(None);
                    let held = Cell::new(!ended);
                    let veil = Cell::new(visible && !hidden && !ended && !state.bare);
                    let resources = RefCell::new((!ended).then(|| Pair(&held, &veil)));
                    let mut count = usize::from(ended);
                    for e in [a, b, c] {
                        let prior = current.get();
                        session::transition(&current, &mail, &resources, e);
                        let state = current.get();
                        let result = mail.take();
                        let expected = if prior.ended {
                            None
                        } else {
                            match e {
                                Shutdown | OwnerClosed | Lost | ReceiverGone => {
                                    Some(Outcome::Cancel)
                                }
                                Close if !prior.child => Some(Outcome::Cancel),
                                Accept if !prior.child => Some(Outcome::Accept),
                                _ => None,
                            }
                        };
                        assert_eq!(result, expected, "{prior:?} {e:?}");
                        if result.is_some() {
                            count += 1;
                        }
                        assert_eq!(state.ended, !held.get());
                        assert!(count <= 1);
                        if state.ended {
                            assert!(!veil.get());
                            assert!(!state.visible);
                            continue;
                        }
                        match e {
                            Minimise => assert!(state.hidden),
                            Restore => assert!(!state.hidden),
                            Scale | ThemeChanged => assert!(state.deferred),
                            Move | Resize => {
                                assert_eq!(state.visible, prior.visible)
                            }
                            VeilFailed => assert!(state.bare),
                            Child => assert!(state.child),
                            Return => assert!(!state.child),
                            Open => assert!(state.visible),
                            _ => {}
                        }
                        veil.set(state.visible && !state.hidden && !state.bare);
                    }
                    session::transition(&current, &mail, &resources, Shutdown);
                    if mail.take().is_some() {
                        count += 1;
                    }
                    assert_eq!(count, 1);
                    assert!(resources.borrow().is_none());
                    assert!(!held.get() && !veil.get());
                }
            }
        }
    }
}
#[test]
fn different_owners() {
    let mut a = Queue::default();
    let mut b = Queue::default();
    let x = a.ask(1, None).unwrap();
    let y = b.ask(1, None).unwrap();
    assert_ne!(x, y);
    assert!(!a.finish(y) && !b.finish(x));
    assert!(a.finish(x) && b.finish(y));
}
