//! Worker delivery and shutdown. Only a completed run can offer another attempt.
use super::*;

impl Session {
    pub(super) fn start(&mut self, flow: Flow) {
        let Some(work) = self
            .task
            .take()
            .or_else(|| self.retry.as_ref().map(|make| make()))
        else {
            return;
        };
        self.run = Run::default();
        let send = self.send.clone();
        let root = self.root.clone();
        let updates = Updates(send);
        let relay = flow.relay;
        let observe = self.observe;
        let result = car_machine::stack::try_spawn_deep("setup run", move || {
            let (code, shortcut) = catch_unwind(AssertUnwindSafe(|| {
                let code = work(flow, &updates);
                let shortcut = code == 0 && observe(&root);
                (code, shortcut)
            }))
            .unwrap_or((crate::NOT_STARTED, false));
            updates.tell(Delivery::Ended { code, shortcut });
            code
        });
        if let Ok(worker) = result {
            // The progress relay only reads stdin. Its installer lives elsewhere.
            self.worker = (!relay).then_some(worker);
        } else {
            self.run.tell(Delivery::Ended {
                code: crate::NOT_STARTED,
                shortcut: false,
            })
        }
    }
    pub(super) fn effect(&mut self, n: &mut impl Target, effect: Effect) {
        match effect {
            Effect::Start => self.start(n.flow()),
            Effect::Shortcut(change) => self.shortcut(n, change),
            Effect::Guide => installer::guide(),
            Effect::Answer(yes) => {
                if let Some(reply) = self.answer.take() {
                    let _ = reply.send(yes);
                }
            }
            Effect::Language | Effect::Closed | Effect::None => {}
        }
    }
    fn shortcut(&mut self, n: &mut impl Target, change: Shortcut) {
        let send = self.send.clone();
        let root = self.root.clone();
        let run = self.change;
        self.changing = car_machine::stack::try_spawn_deep("setup shortcut", move || {
            let (code, said) = catch_unwind(|| run(&root, change)).unwrap_or((1, String::new()));
            let _ = send.send(Message::Changed(code, said));
        })
        .ok();
        if self.changing.is_none() {
            n.deliver(|w, c| w.changed(c, 1, ""));
        }
    }
    pub(super) fn batch(receive: &mpsc::Receiver<Message>) -> impl Iterator<Item = Message> {
        receive.try_iter().take(1024)
    }
    pub(super) fn turn(&mut self, n: &mut impl Target, receive: &mpsc::Receiver<Message>) {
        for message in Self::batch(receive) {
            match message {
                Message::Tell(d) => self.run.tell(d),
                Message::Notes(notes, answer) => {
                    n.deliver(|w, c| {
                        w.ask(c, notes);
                        Effect::None
                    });
                    if n.notes() && self.answer.is_none() {
                        self.answer = Some(answer)
                    } else {
                        let _ = answer.send(false);
                    }
                }
                Message::Changed(code, said) => {
                    n.deliver(|w, c| w.changed(c, code, &said));
                }
            }
        }
        if self.run.waiting() {
            n.deliver(|w, c| self.run.hear(w, c));
        }
    }
    pub(super) fn respond(
        &mut self,
        n: &mut Native,
        response: Response,
        event: Option<&Event>,
    ) -> Drawn<()> {
        if let Some(action) = response.menu {
            menu(n, action, event)?
        }
        self.effect(n, response.effect);
        Ok(())
    }
}

fn menu(n: &mut Native, action: Action, event: Option<&Event>) -> Drawn<()> {
    use car_platform::ui::clipboard;
    use car_ui::{menu::field::FieldMenu, tree::Change};
    let s = n.scene.borrow();
    let Some(id) = s.view.node(action) else {
        return Ok(());
    };
    let Some(edit) = s.view.tree.get::<crate::log::Log>(id) else {
        return Ok(());
    };
    let mouse = if let Some(Event::Menu(at)) = event {
        *at
    } else {
        None
    };
    let menu = FieldMenu::new(edit, mouse, s.view.room, false)?;
    let theme = s.skin.theme().clone();
    let locale = s.window.words.0;
    let menu_clock = s.clock.for_menu();
    drop(s);
    if let Some(choice) = menu.track(&n.handle, &theme, locale, menu_clock)? {
        n.scene
            .borrow_mut()
            .view
            .tree
            .change::<crate::log::Log>(id, |editor| {
                editor.run(choice, &mut clipboard::System(n.handle.number()));
                Some(Change::Look)
            });
    }
    Ok(())
}

impl Session {
    pub(super) fn after_draw(
        &mut self,
        receive: &mut mpsc::Receiver<Message>,
        result: Drawn<Option<Finished>>,
    ) -> Drawn<Option<Finished>> {
        if result.is_err()
            && let Some(code) = self.finish(receive)
        {
            return Ok(Some(Finished {
                code: Some(code),
                dashboard: false,
                log: String::new(),
            }));
        }
        result
    }
    pub(super) fn finish(&mut self, receive: &mut mpsc::Receiver<Message>) -> Option<i32> {
        // Decline both a displayed question and any still queued or arriving.
        self.answer.take();
        *receive = mpsc::channel().1;
        if let Some(change) = self.changing.take() {
            let _ = change.join();
        }
        self.worker
            .take()
            .map(|run| run.join().unwrap_or(crate::NOT_STARTED))
    }
}

impl Live {
    /// Dashboard jobs can start a fresh worker with the same request.
    /// Only the held-files finish page can request another run.
    pub fn open_repeatable(
        window: Window,
        over: &Over<'_>,
        work: impl FnOnce(Flow, &Updates) -> i32 + Clone + Send + 'static,
    ) -> Drawn<Option<Self>> {
        if Some(car_brand::product_text!(setup_held, ""))
            .filter(|s| !s.is_empty())
            .is_none()
        {
            return Self::open(window, Some(over), work);
        }
        let mut opened = Self::open(window, Some(over), work.clone())?;
        if let Some(live) = &mut opened {
            live.allow_retry(Box::new(move || Box::new(work.clone())));
        }
        Ok(opened)
    }

    pub(super) fn allow_retry(&mut self, make: Box<dyn Fn() -> Work>) {
        self.native.scene.borrow_mut().window.one_shot = false;
        self.session.retry = Some(make);
    }
}
