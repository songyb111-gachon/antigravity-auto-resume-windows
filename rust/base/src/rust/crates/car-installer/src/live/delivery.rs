//! The worker can update the current window. It needs no other UI.
use super::*;
use car_ui::clock::Clock;
pub(super) trait Target {
    fn deliver(&mut self, run: impl FnOnce(&mut Window, &Clock) -> Effect) -> Effect;
    fn flow(&self) -> Flow;
    fn notes(&self) -> bool;
    fn close_from(&mut self, why: installer::Close) -> Effect {
        let why = match why {
            installer::Close::User => Close::User,
            installer::Close::TaskManager => Close::TaskManager,
            installer::Close::Owner => Close::Owner,
        };
        self.deliver(|w, _| w.close(why))
    }
}
impl Target for Native {
    fn deliver(&mut self, run: impl FnOnce(&mut Window, &Clock) -> Effect) -> Effect {
        Native::deliver(self, run)
    }
    fn flow(&self) -> Flow {
        self.scene.borrow().window.flow.clone()
    }
    fn notes(&self) -> bool {
        self.scene.borrow().window.page == crate::Page::Notes
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Facts, Page, Words};
    impl Target for Window {
        fn deliver(&mut self, run: impl FnOnce(&mut Window, &Clock) -> Effect) -> Effect {
            run(self, &Clock::at_moment(Duration::ZERO))
        }
        fn flow(&self) -> Flow {
            self.flow.clone()
        }
        fn notes(&self) -> bool {
            self.page == Page::Notes
        }
    }
    #[test]
    fn card_boundary_dashboard_retry_only_before_changes() {
        for another in [true, false] {
            for (line, code) in [
                ("", 1),
                ("update: handover 1 2 1", 1),
                ("pick: handover 2 standard 1", 1),
                ("", crate::LATER),
                ("", crate::HANDED_OVER),
                ("", crate::STILL_RUNNING),
            ] {
                let mut w = Window::new(Flow::update(Facts::default(), another), Words::new("en"));
                w.modal = true;
                w.deliver(Window::shown);
                w.deliver(|w, c| {
                    w.hear(c, "[x]  Example held before changes");
                    w.hear(c, line);
                    Effect::None
                });
                assert!(!w.held());
                w.deliver(|w, c| w.ended(c, code, false));
                let sample = matches!(
                    car_brand::product_text!(report_version, ""),
                    "sample_version"
                );
                assert_eq!(w.held(), sample && line.is_empty() && code == 1);
            }
        }
    }

    #[test]
    fn setup_product_restarts_the_worker_and_delivery_queue() {
        if !matches!(
            car_brand::product_text!(report_version, ""),
            "sample_version"
        ) {
            return;
        }
        let (mut session, rx) = answers::flood();
        let mut w = Window::new(Flow::update(Facts::default(), true), Words::new("en"));
        session.task = Some(Box::new(|_, updates| {
            updates.line("[x]  Example held before changes");
            1
        }));
        session.retry = Some(Box::new(|| {
            Box::new(|_, updates| {
                updates.line("another run");
                9
            })
        }));
        let start = w.deliver(Window::shown);
        session.effect(&mut w, start);
        assert_eq!(session.worker.take().unwrap().join().unwrap(), 1);
        session.turn(&mut w, &rx);
        assert!(w.held());
        let again = w.deliver(|w, c| w.press(Action::Forward, c));
        session.effect(&mut w, again);
        assert_eq!(session.worker.take().unwrap().join().unwrap(), 9);
        session.turn(&mut w, &rx);
        assert!(w.log.contains("Example held") && w.log.contains("another run"));
        assert_eq!(w.code, Some(9));
        assert!(!w.held());
    }

    #[test]
    fn live_pick_ignores_close_until_the_worker_delivers_its_code() {
        let mut w = Window::new(Flow::update(Facts::default(), true), Words::new("en"));
        w.modal = true;
        let (mut session, rx) = answers::flood();
        let (tx, hold) = mpsc::channel();
        session.task = Some(Box::new(move |_, _| hold.recv().unwrap()));
        session.observe = |_| false;
        let effect = w.deliver(Window::shown);
        session.effect(&mut w, effect);
        for why in [
            installer::Close::TaskManager,
            installer::Close::Owner,
            installer::Close::User,
        ] {
            let effect = w.close_from(why);
            session.effect(&mut w, effect);
            session.turn(&mut w, &rx);
            assert!(w.running() && w.code.is_none() && !w.closed && w.warning);
        }
        tx.send(0).unwrap();
        assert_eq!(session.worker.take().unwrap().join().unwrap(), 0);
        session.turn(&mut w, &rx);
        assert_eq!((w.code, w.page, w.closed), (Some(0), Page::Finish, false));
        assert_eq!(w.close_from(installer::Close::User), Effect::Closed);
        assert_eq!(w.close_from(installer::Close::User), Effect::None);
    }
    #[test]
    fn finished_update_and_pick_survive_external_close_and_restore_until_user_close() {
        let clock = Clock::at_moment(Duration::ZERO);
        for pick in [false, true] {
            let mut w = Window::new(Flow::update(Facts::default(), pick), Words::new("en"));
            w.modal = true;
            w.shown(&clock);
            w.ended(&clock, 0, false);
            let parent = Parent::default();
            parent.notify(false, Signal::Close);
            let follow = Follow::default();
            assert_eq!(w.close_from(installer::Close::TaskManager), Effect::None);
            assert_eq!(parent.0.borrow().len(), 1);
            for why in parent.0.take() {
                assert_eq!(why, Close::Owner);
                assert_eq!(w.close(why), Effect::None);
            }
            for hidden in [false, true, false] {
                assert_eq!(follow.restore(&w, hidden), Some(hidden));
                assert_eq!((w.code, w.page, w.closed), (Some(0), Page::Finish, false));
            }
            assert_eq!(w.close_from(installer::Close::User), Effect::Closed);
            assert_eq!(follow.restore(&w, true), None);
            assert_eq!(w.code, Some(0));
        }
    }
    #[test]
    fn live_shortcut_delivery_never_starts_another_installation() {
        for code in [0, 3, 1] {
            let (mut session, rx) = answers::flood();
            session.task = Some(Box::new(|_, _| panic!("unexpected installation")));
            session.change = match code {
                0 => |_, _| (0, String::new()),
                3 => |_, _| (3, "occupied".into()),
                _ => |_, _| (1, "failed".into()),
            };
            let mut w = Window::new(Flow::setup(Facts::default(), &[]), Words::new("en"));
            w.deliver(|w, c| w.ended(c, 0, false));
            for action in [Action::Shortcut, Action::Forward] {
                let effect = w.deliver(|w, c| w.press(action, c));
                session.effect(&mut w, effect);
            }
            session.changing.take().unwrap().join().unwrap();
            session.turn(&mut w, &rx);
            assert_eq!((w.closed, w.running()), (code == 0, false));
            assert_eq!(w.notices.desktop_taken, code == 3);
            assert_eq!(w.notices.desktop_failed, code == 1);
            if code != 0 {
                let effect = w.deliver(|w, c| w.press(Action::Forward, c));
                assert_eq!(effect, Effect::Closed);
                session.effect(&mut w, effect);
            }
            assert!(
                session.task.is_some() && session.worker.is_none() && session.changing.is_none()
            );
        }
    }
}
