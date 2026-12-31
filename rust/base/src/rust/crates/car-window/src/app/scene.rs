use super::*;
/// The UIA callbacks take short immutable borrows. A sizing beat may draw
/// the tree, but never borrows the page or an open dialog.
pub(super) struct Scene {
    pub(super) providers: RefCell<car_ui::list::providers::Providers>,
    pub(super) shell: Shell,
    pub(super) router: Router,
    pub(super) clock: Rc<Clock>,
    pub(super) hero: Hero,
}
pub(super) fn resolve(
    providers: &RefCell<car_ui::list::providers::Providers>,
    tree: &mut car_ui::tree::Tree,
    clock: &Clock,
    request: access::Request,
) -> Option<(
    car_ui::tree::NodeId,
    access::Act,
    Option<car_ui::list::providers::Part>,
)> {
    use car_ui::{list::List, tree::NodeId};
    if let Some((owner, part)) = providers.borrow().target(request.key) {
        let id = NodeId::of(owner);
        return tree
            .holds(id)
            .then(|| (id, request.act, Some(part.clone())));
    }
    // A key whose control is gone leads nowhere, whatever stands in that place now.
    let id = providers.borrow().node(request.key)?;
    if tree.get::<List>(id).is_some() {
        return Some((id, request.act, None));
    }
    let request = access::Request {
        key: id.key(),
        ..request
    };
    access::perform(tree, clock, request).map(|(id, a)| (id, a, None))
}
impl Scene {
    pub(super) fn open_focus<'a>(&mut self, request: &'a Request, data: &Data) -> Option<&'a str> {
        let target = request
            .focus
            .as_deref()
            .and_then(|s| s.strip_prefix("page."))
            .unwrap_or(&data.page);
        // Its tab may stand already, on the words of the last answer: the page itself is shown with this one's.
        let page = request.page.as_deref();
        let waits = page.is_some_and(|p| p != data.page && data.extra_pages.contains(&p));
        let delayed =
            data.extra_pages.contains(&target) && (waits || !self.shell.names.contains(&target));
        self.focus_page(if delayed { &data.page } else { target }, By::Pointer);
        if let Some(id) = request
            .focus
            .as_deref()
            .and_then(|key| self.shell.nodes.id(key))
        {
            self.router
                .focus(&mut self.shell, &self.clock, id, By::Keyboard);
        }
        if let Some([restore, save]) = self.shell.footer
            && let Some(which @ ("restore" | "save")) = request.focus.as_deref()
        {
            self.router.focus(
                &mut self.shell,
                &self.clock,
                if which == "restore" { restore } else { save },
                By::Keyboard,
            );
        }

        if delayed {
            request.focus.as_deref()?.strip_prefix("page.")
        } else {
            None
        }
    }

    /// Whose the page's controls are, for what a screen reader is told of them.
    fn shows(&mut self, data: &Data) {
        let mut page = data.page.clone();
        if page == "settings" {
            page.push('/');
            page.push_str(&data.section)
        }
        self.providers.get_mut().page = Some((self.shell.page, page))
    }
    /// During the native sizing loop, keep the mounted controls. The normal
    /// rebuild chooses new tab breaks and padding once the drag ends.
    pub(super) fn sizing(&mut self, setter: &Typesetter, (width, height): (i32, i32)) {
        let sh = &mut self.shell;
        let (dx, dy) = (width - sh.room.width, height - sh.room.height);
        let room = Room {
            width,
            height,
            ..sh.room
        };
        if !sh.tree.is_stale(room) {
            return;
        }
        let foot = sh.footer.and_then(|[id, _]| sh.tree.holder(id));
        let mut slots = sh.slots.clone();
        for (id, rect) in &mut slots {
            if *id == sh.page {
                rect.h = (rect.h + dy).max(0);
            } else if Some(*id) == foot || foot.is_some_and(|f| sh.tree.holder(*id) == Some(f)) {
                rect.y += dy;
            }
            if sh.captions.contains(id)
                || Some(*id) == sh.pill
                || sh.footer.is_some_and(|buttons| buttons.contains(id))
            {
                rect.x += dx;
            } else if *id != sh.light && !sh.tabs.contains(id) {
                rect.w = (rect.w + dx).max(0);
            }
        }
        sh.tree
            .arrange_slots(room, crate::page::measure(setter, room), &slots);
    }
    pub(super) fn damage(&mut self, visible: bool) -> bool {
        let dirty = self.shell.tree.dirty();
        if dirty && !visible {
            self.shell.tree.change_all(Change::Look)
        }
        dirty
    }
    pub(super) fn read(&self) -> (Vec<access::Node<'_>>, Option<access::Key>) {
        self.providers.borrow_mut().read(
            &self.shell.tree,
            &self.clock,
            TITLE,
            self.router.focus,
            self.shell.room.flow,
        )
    }
    pub(super) fn focus_page(&mut self, name: &str, by: By) {
        if let Some(i) = self.shell.names.iter().position(|&n| n == name) {
            let id = self.shell.tabs[i];
            self.router.focus(&mut self.shell, &self.clock, id, by);
        }
    }
    pub(super) fn input(&mut self, event: Event, page: &str) -> Option<Action> {
        self.router.route(&mut self.shell, &self.clock, event, page)
    }
    pub(super) fn invoke(
        &mut self,
        request: access::Request,
        surface: &mut Surface<'_>,
        data: &Data,
    ) -> Option<Action> {
        // The page may have been built anew since the client was last told of it.
        self.read();
        let (id, act, part) = resolve(&self.providers, &mut self.shell.tree, &self.clock, request)?;
        if let Some(key) = self.shell.nodes.aim(id)
            && !self.shell.nodes.buttons.contains(&id)
        {
            let sh = &mut self.shell;
            surface.book.perform(
                match &part {
                    Some(target) => Message::Virtual(key, act.clone(), target.clone()),
                    None => Message::Access(key, act.clone()),
                },
                &mut crate::page::View {
                    tree: &mut sh.tree,
                    host: sh.page,
                    nodes: &mut sh.nodes,
                    data,
                    locale: surface.locale,
                    theme: surface.skin.theme(),
                    clock: &self.clock,
                    room: surface.room,
                    measure: crate::page::measure(&surface.setter, surface.room),
                    plug: surface.plug,
                },
            );
            if part.is_some() && (act != access::Act::Focus || key == "pending.menu") {
                return None;
            }
        }
        self.router
            .accessible(&mut self.shell, &self.clock, id, act)
    }
    /// The control an event is meant for: the one under the pointer, or the one with the keyboard.
    pub(super) fn aimed(&mut self, event: &Event) -> Option<crate::page::Key> {
        use ui::window::Pointer::{Down, Moved, Up};
        let id = match event {
            Event::Pointer(Down { at, .. } | Moved(at) | Up { at, .. }) | Event::Menu(Some(at)) => {
                self.shell.tree.at(*at)
            }
            _ => self.router.focus,
        };
        id.and_then(|id| self.shell.nodes.aim(id))
    }
    pub(super) fn pointer(&self, busy: bool, day: Option<car_ui::theme::Day>) -> Cursor {
        let presses =
            |id| self.shell.tabs.contains(&id) || (Some(id) == self.shell.pill && day.is_some());
        if busy {
            Cursor::Wait
        } else if self.router.hover.is_some_and(presses) {
            Cursor::Hand
        } else {
            Cursor::Arrow
        }
    }
    /// The header while another window is waited for in this one's place: the working light, as for an action.
    /// And the pointer over it.
    pub(super) fn at_work(&mut self) -> Cursor {
        self.update(Hero {
            light: crate::hero::working(self.hero.light),
            ..self.hero.clone()
        });
        Cursor::Starting
    }
    pub(super) fn update(&mut self, hero: Hero) {
        if self.hero == hero {
            return;
        }
        let s = &mut self.shell;
        s.tree.change::<Spoken<Light>>(s.light, |l| {
            l.0.set(&self.clock, &hero.headline, hero.light)
        });
        s.labels_changed |= self.hero.headline != hero.headline || self.hero.detail != hero.detail;
        for (id, text) in s.labels.into_iter().zip([&hero.headline, &hero.detail]) {
            s.tree.change::<Label>(id, |l| l.set_text(text))
        }
        self.hero = hero;
    }
}

pub(super) struct Surface<'a> {
    pub(super) book: crate::page::Book,
    pub(super) locale: &'a str,
    pub(super) plug: &'a dyn WindowPlug,
    pub(super) skin: Skin,
    // The press still has its words in high contrast, where Theme has no art.
    pub(super) egg_day: Option<car_ui::theme::Day>,
    pub(super) setter: Typesetter,
    pub(super) room: Room,
    pub(super) commands: [String; 3],
}
impl Surface<'_> {
    pub(super) fn follow_day(&mut self, s: &mut Scene, day: Option<car_ui::theme::Day>) {
        if day == self.egg_day {
            return;
        }
        self.egg_day = day;
        let t = self.skin.theme();
        let next = car_ui::theme::Theme::new(t.appearance(), t.design(), day);
        self.skin.set_theme(next);
        s.shell.tree.change_all(Change::Look);
        s.shell.place_day(
            self.skin.theme(),
            crate::page::measure(&self.setter, self.room),
        );
    }

    pub(super) fn build(&mut self, data: &Data, clock: &Clock, hero: &Hero) -> Shell {
        Layout {
            locale: self.locale,
            room: self.room,
            measure: crate::page::measure(&self.setter, self.room),
            theme: self.skin.theme(),
            clock,
            commands: self.commands.clone(),
            dirty: self.book.dirty(),
            note: self.book.note(),
        }
        .mount(data, hero, self.plug, &mut self.book)
    }
    pub(super) fn rebuild(&mut self, s: &mut Scene, data: &Data, hero: Hero) {
        self.book.remember(&s.shell, s.router.focus);
        let mut next = self.build(data, &s.clock, &hero);
        let mut by = By::Pointer;
        // Retain the previous selection curve across a switch.
        if next.room == s.shell.room {
            for (i, &id) in next.tabs.iter().enumerate() {
                if let Some(old) = s
                    .shell
                    .tabs
                    .get(i)
                    .filter(|_| s.shell.names[i] == next.names[i])
                    .and_then(|&id| s.shell.tree.get::<Spoken<Tab>>(id))
                {
                    use car_ui::controls::Control;
                    if next.names[i] == data.page
                        && s.router.focus == Some(s.shell.tabs[i])
                        && old.0.touch().shows_ring(&s.clock)
                    {
                        by = By::Keyboard;
                    }
                    next.tree.change::<Spoken<Tab>>(id, |tab| {
                        tab.0.continue_selection(&s.clock, &old.0)
                    });
                }
            }
        }
        if let Some(old) = s.shell.tree.get::<Spoken<Light>>(s.shell.light) {
            next.tree.change::<Spoken<Light>>(next.light, |l| {
                l.0 = old.0.clone();
                l.0.set(&s.clock, &hero.headline, hero.light);
                Some(Change::Look)
            });
        }
        let places = crate::page::Places::read(&mut s.shell.tree, &s.shell.nodes);
        places.give(&mut next.tree, &next.nodes);
        s.shell = next;
        s.shows(data);
        s.router = Router::default();
        s.hero = hero;
        s.focus_page(&data.page, by);
    }
    /// Release the owner borrow while the field menu pumps window messages.
    pub(super) fn route_with_menu(
        &mut self,
        state: &RefCell<Scene>,
        window: &Window,
        data: &Data,
        event: &Event,
        target: Option<crate::page::Key>,
    ) -> bool {
        let used = self.route(&mut state.borrow_mut(), data, event, target);
        let request = state.borrow_mut().shell.nodes.menu_request.take();
        if let Some((id, menu)) = request {
            let menu_clock = {
                let mut s = state.borrow_mut();
                let Scene {
                    shell,
                    router,
                    clock,
                    ..
                } = &mut *s;
                router.focus(shell, clock, id, By::Pointer);
                clock.for_menu()
            };
            if let Ok(Some(choice)) = menu.track(window, self.skin.theme(), self.locale, menu_clock)
            {
                let mut s = state.borrow_mut();
                s.shell.nodes.menu_choice = Some((id, choice));
                self.route(&mut s, data, event, target);
                s.shell.nodes.menu_choice = None;
            }
        }
        used
    }
    pub(super) fn route(
        &mut self,
        s: &mut Scene,
        data: &Data,
        event: &Event,
        target: Option<crate::page::Key>,
    ) -> bool {
        let sh = &mut s.shell;
        sh.nodes.point(event, &sh.tree, &s.clock);
        let used = self.book.input(
            event,
            target,
            &mut crate::page::View {
                tree: &mut sh.tree,
                host: sh.page,
                nodes: &mut sh.nodes,
                data,
                locale: self.locale,
                theme: self.skin.theme(),
                clock: &s.clock,
                room: self.room,
                measure: crate::page::measure(&self.setter, self.room),
                plug: self.plug,
            },
        );
        if matches!(event, Event::Pointer(ui::window::Pointer::Down { .. })) {
            self.take_focus(s)
        }
        used
    }
    /// Where a page asked for the keyboard to go.
    fn take_focus(&mut self, s: &mut Scene) {
        let shell = &mut s.shell;
        if let Some(id) = self.book.take_focus(shell) {
            s.router.focus(shell, &s.clock, id, By::Keyboard);
        }
    }
    pub(super) fn initial_focus(&mut self, initial: &mut Scene, key: Option<&str>) {
        if let Some(id) = key.and_then(|key| initial.shell.nodes.id(key)) {
            initial
                .router
                .focus(&mut initial.shell, &initial.clock, id, By::Keyboard);
            if initial.router.focus == Some(id) {
                return;
            }
        }
        // An editor that is not built yet, or a button the first status has still to offer.
        if let Some(name) = key.filter(|s| s.starts_with("setting.") || *s == "start") {
            self.book.reopen_focus = Some(name.to_owned());
        }
    }
    pub(super) fn contents(&mut self, s: &mut Scene, data: &Data) {
        s.shows(data);
        let shell = &mut s.shell;
        shell.nodes.focused = s.router.focus;
        let measure = crate::page::measure(&self.setter, self.room);
        self.book.update(&mut crate::page::View {
            tree: &mut shell.tree,
            host: shell.page,
            nodes: &mut shell.nodes,
            data,
            locale: self.locale,
            theme: self.skin.theme(),
            clock: &s.clock,
            room: self.room,
            measure,
            plug: self.plug,
        });
        if let Some([_, save]) = shell.footer {
            use car_ui::controls::button::{Button, Weight};
            let weight = if self.book.dirty() {
                Weight::Primary
            } else {
                Weight::Plain
            };
            shell
                .tree
                .change::<Spoken<Button>>(save, |b| b.0.set_weight(weight));
        }
        if shell.tree.is_stale(self.room) {
            shell.tree.arrange_slots(self.room, measure, &shell.slots);
            shell.place_day(self.skin.theme(), measure);
        }
        if shell.labels_changed {
            shell.header_tips(&measure, &s.clock);
        }
        if let Some(id) = shell.pill {
            let theme = self.skin.theme();
            shell
                .tree
                .change::<Spoken<car_ui::controls::pill::Pill>>(id, |p| {
                    p.0.follow(&s.clock, theme, self.egg_day)
                });
        }
        if let Some(name) = &self.book.reopen_focus {
            let waiting = shell
                .tabs
                .iter()
                .zip(&shell.names)
                .any(|(&id, &name)| name == data.page && s.router.focus == Some(id));
            let answered = if name == "start" {
                data.status.is_some()
            } else {
                data.settings.is_some()
            };
            if !waiting {
                self.book.reopen_focus = None;
            } else if answered
                && let Some(key) = self.book.reopen_focus.take()
                && let Some(id) = shell.nodes.id(&key)
            {
                s.router.focus(shell, &s.clock, id, By::Keyboard);
            }
        }
        if let Some(id) = shell.nodes.focused
            && s.router.focus != Some(id)
        {
            s.router.focus(shell, &s.clock, id, By::Keyboard);
        }
        if s.router
            .focus
            .is_some_and(|id| shell.nodes.buttons.contains(&id) && !shell.nodes.stops.contains(&id))
            && let Some(&id) = shell.nodes.stops.first()
        {
            s.router.focus(shell, &s.clock, id, By::Keyboard);
        }
        self.take_focus(s)
    }
    pub(super) fn paint(&self, canvas: &mut Canvas, s: &mut Scene) -> Drawn<Shown> {
        Self::draw(&self.skin, &self.setter, canvas, s)
    }
    pub(super) fn draw(
        skin: &Skin,
        setter: &Typesetter,
        canvas: &mut Canvas,
        s: &mut Scene,
    ) -> Drawn<Shown> {
        let tree = &mut s.shell.tree;
        tree.settle(&s.clock);
        let areas = tree.take_dirty();
        let ground = skin.colour(Token::Canvas);
        canvas.draw(s.clock.now(), &areas, &mut |p, area| {
            p.fill(area, ground);
            let paint = Paint {
                painter: p,
                skin,
                setter,
                clock: &s.clock,
                flow: s.shell.room.flow,
                text: TextSize::default(),
                ground,
            };
            tree.paint(&paint, area);
            crate::day::paint(&paint, s.shell.hero, s.shell.pill.map(|id| tree.rect(id)));
        })
    }
}
