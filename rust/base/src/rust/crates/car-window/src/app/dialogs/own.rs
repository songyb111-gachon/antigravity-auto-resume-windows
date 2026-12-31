//! A dialog of ours while it is open: its window, what happens to it, and its picture. While another is asked over it,
//! or a prompt of Windows' own, it is drawn and nothing more (`held`).
use super::*;
use car_ui::{
    dialog::{Height, Outcome},
    tree::NodeId,
};

fn dialog_scale(dpi: Dpi, text: f32) -> f32 {
    dpi.scale() * text
}
fn needs_frame(first: bool, seen: bool) -> bool {
    first || seen
}
#[test]
fn lifecycle_dialog_pointer_and_button_keep_the_same_centre() {
    let text = 1.5;

    for dots in [192, 96] {
        let dpi = Dpi::new(dots);
        let scale = dialog_scale(dpi, text);
        let centre = 81.;
        let x = centre * scale / dpi.scale();
        let event = input::to_tree(Event::Pointer(Pointer::Moved(ui::Point { x, y: x })), text);
        let Event::Pointer(Pointer::Moved(at)) = event else {
            panic!()
        };
        assert_eq!(at.x, centre);
    }
}

#[test]
fn lifecycle_hidden_dialog_waits_for_visibility_after_its_first_frame() {
    assert!(needs_frame(true, false));
    assert!(!needs_frame(false, false));
    assert!(needs_frame(false, true));
}

pub(super) struct Own {
    first: bool,
    pub(super) text: f32,
    pub(super) editing: Option<Box<editing::Editing>>,
    pub session: Rc<Session>,
    floats: Box<crate::app::floating::Floating>,
    pub(super) mail: Rc<RefCell<Mail>>,
    canvas: Box<Canvas>,
    /// Its own, on its own screen's scale: the window goes on measuring at another between two of its turns.
    pub(super) setter: Box<Typesetter>,
    down: Option<NodeId>,
    hover: Option<NodeId>,
    reader: Rc<access::Access>,
    providers: Rc<RefCell<car_ui::list::providers::Providers>>,
}
/// What a new dialog stands over: the window, or a dialog already open.
#[derive(Clone, Copy)]
pub(super) enum Under<'a> {
    Window(&'a Rc<Window>, Option<NodeId>),
    Dialog(&'a Own),
}
impl Own {
    pub fn drawing(&self) -> bool {
        needs_frame(
            self.first,
            self.session.with_window(|w| w.seen() && w.visible()) == Some(true),
        )
    }
    pub fn open(
        make: crate::page::Factory,
        under: Under<'_>,
        surface: &Surface<'_>,
        desk: Desk<'_>,
    ) -> Drawn<Self> {
        let Desk {
            clock,
            drawing,
            work,
            ..
        } = desk;
        let own = Box::new(surface.setter.for_edit());
        let setter = &*own;
        let mut d = make(
            setter,
            measure(setter, surface.room),
            surface.room,
            &surface.skin,
        )?;
        if d.manner.height != Height::Kept {
            let m = measure(setter, d.room);
            d.fit(setter, m, work)?;
        }
        let r = d.room;
        let files = d.manner.files;
        let mail = Rc::new(RefCell::new(Mail::default()));
        let theme = surface.skin.theme();
        let session = match under {
            Under::Window(owner, focus) => {
                Session::ask(owner, &mail, d, work, theme, clock.clone(), focus)?
            }
            Under::Dialog(own) => {
                own.session
                    .nested(&mail, d, work, theme)
                    .ok_or(ui::DrawError {
                        step: "the dialog under it is gone",
                        code: 0,
                    })??
            }
        };
        session.queue_input();
        if files {
            // Without it nothing can be dropped, and all else goes on.
            session.with_window(|w| w.take_files());
        }
        let floats = Box::new(
            session
                .with_window(crate::app::floating::Floating::new)
                .unwrap(),
        );
        let canvas = session
            .with_window(|w| {
                Canvas::new(
                    drawing,
                    w.host(),
                    Driver::OURS,
                    r.width as u32,
                    r.height as u32,
                    r.scale,
                )
            })
            .unwrap();
        let weak = Rc::downgrade(&session);
        let time = clock.clone();
        let providers = Rc::new(RefCell::new(car_ui::list::providers::Providers::default()));
        let routes = providers.clone();
        let reader = session
            .with_window(|window| {
                desktop::listen(window, surface.locale, move |a, w, l| {
                    weak.upgrade()?
                        .with_dialog(|d| {
                            a.get_object(w, l, || {
                                routes.borrow_mut().read(
                                    &d.tree,
                                    &time,
                                    d.name(),
                                    d.focus,
                                    d.room.flow,
                                )
                            })
                        })
                        .flatten()
                })
            })
            .unwrap()?;
        Ok(Self {
            first: true,
            text: surface.room.scale / desk.owner.dpi().scale(),
            editing: Some(Box::new(editing::Editing::new(&session))),
            reader,
            providers,
            hover: None,
            session,
            floats,
            mail,
            canvas: Box::new(canvas),
            setter: own,
            down: None,
        })
    }
    /// Whether something can be asked over it now: it is on the screen, and nothing is over it yet.
    pub fn free(&self) -> bool {
        // A test's windows are never on the screen.
        self.session
            .with_window(|w| w.enabled() && (cfg!(test) || w.visible()))
            == Some(true)
    }
    pub fn edit_menu(&mut self, surface: &Surface<'_>) {
        if let Some(edit) = &mut self.editing {
            edit.menu(&self.session, surface);
        }
    }
    /// What stood over it is answered: the keyboard is where it was before.
    pub fn regain(&self, clock: &Clock) {
        if self.session.with_window(|w| w.enabled() && w.foreground()) == Some(true) {
            self.session.with_dialog(|d| {
                if let Some(id) = d.focus {
                    d.focus(clock, id, By::Keyboard)
                }
            });
        }
    }
    /// The input context owns the last window reference after Session tears down the pair. Release the hold before restore.
    pub fn end(&mut self) {
        drop(self.editing.take());
    }
    pub fn turn(
        &mut self,
        (page, key): (Key, Key),
        held: bool,
        surface: &mut Surface<'_>,
        desk: Desk<'_>,
    ) -> Drawn<Option<Outcome>> {
        let (clock, data, drawing, work) = (desk.clock, desk.data, desk.drawing, desk.work);
        let Own {
            first,
            text,
            editing,
            session,
            floats,
            mail,
            canvas,
            setter,
            down,
            hover,
            reader,
            providers,
        } = self;
        if let Some(edit) = editing {
            edit.follow(session);
            if edit.take_changed() {
                surface.book.retry = None;
            }
            edit.pull(session, clock.now());
        }
        surface.book.dialog(page, key, session, None, data);
        let mut events = std::mem::take(&mut mail.borrow_mut().0);
        session.with_window(|w| events.extend(floats.events(w, w.dpi().scale())));
        for event in events {
            faults::heard(&event);
            let event = input::to_tree(event, *text);
            if let Some(edit) = editing
                && !held
            {
                let taken = edit.before(session, &event);
                // The page reads what was composed before this can answer for it.
                if edit.take_changed() {
                    surface.book.retry = None;
                    surface.book.dialog(page, key, session, None, data);
                }
                if taken {
                    continue;
                }
            }
            if held
                && matches!(
                    event,
                    Event::Key(_)
                        | Event::Pointer(_)
                        | Event::Text(_)
                        | Event::SystemChar(_)
                        | Event::Menu(_)
                        | Event::Files(_)
                )
            {
                continue;
            }
            let (outside, opened) = session
                .with_dialog(|d| {
                    (
                        super::floating::outside(&mut d.tree, clock, &event),
                        super::floating::combo(&d.tree).is_some(),
                    )
                })
                .unwrap_or_default();
            if outside || (!opened && session.dispatch(&event)) {
                continue;
            }
            if opened || !session.with_dialog(|d| turns(d, &event)).unwrap_or(false) {
                surface.book.dialog(page, key, session, Some(&event), data);
            }
            if opened {
                match &event {
                    Event::Key(k) if k.code == 9 => {
                        session.dispatch(&event);
                        continue;
                    }
                    Event::Key(_) | Event::Text(_) => continue,
                    Event::Pointer(p) => {
                        match p {
                            Pointer::Down { .. } => {
                                session.with_window(|w| capture(w, mail, true));
                            }
                            Pointer::Up { .. } => {
                                session.with_window(|w| capture(w, mail, false));
                                *down = None;
                            }
                            _ => {}
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            observe(session, clock, hover, *down, &event);
            match event {
                Event::Woken => {
                    for request in reader.take_requests() {
                        if held {
                            continue;
                        }
                        if let Some((id, act, part)) = session
                            .with_dialog(|d| {
                                super::scene::resolve(providers, &mut d.tree, clock, request)
                            })
                            .flatten()
                        {
                            if let Some(edit) = editing {
                                edit.complete(session);
                                if edit.take_changed() {
                                    surface.book.dialog(page, key, session, None, data);
                                }
                            }
                            let r = crate::page::DialogAction {
                                id,
                                act: act.clone(),
                                part,
                            };
                            if surface.book.dialog_access(page, key, session, &r) {
                                continue;
                            }
                            let done = session
                                .with_dialog(|d| asked::act(d, clock, &r))
                                .unwrap_or(asked::Done::No);
                            match done {
                                asked::Done::No => {}
                                asked::Done::Yes => {
                                    surface.book.dialog(page, key, session, None, data);
                                    continue;
                                }
                                asked::Done::Keys(keys) => {
                                    for k in keys {
                                        surface.book.dialog(
                                            page,
                                            key,
                                            session,
                                            Some(&Event::Key(k)),
                                            data,
                                        );
                                    }
                                    continue;
                                }
                            }
                            if session.with_dialog(|d| {
                                if d.tree.get::<car_ui::list::List>(id).is_none() {
                                    return false;
                                }
                                let at = car_ui::controls::Where {
                                    clock,
                                    rect: d.tree.rect(id),
                                    scale: d.room.scale,
                                    flow: d.room.flow,
                                };
                                d.tree.change::<car_ui::list::List>(id, |list| {
                                    list.perform(at, r.part.as_ref(), act.clone());
                                    Some(Change::Look)
                                });
                                true
                            }) == Some(true)
                                && act != access::Act::Focus
                            {
                                continue;
                            }
                            match act {
                                access::Act::Focus => {
                                    session.with_dialog(|d| d.focus(clock, id, By::Keyboard));
                                }
                                access::Act::Press | access::Act::Toggle | access::Act::Choose => {
                                    session.press(id)
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Event::Pointer(Pointer::Down {
                    at,
                    press: Press::Left,
                    ..
                }) => {
                    *down = session.with_dialog(|d| d.tree.at(at)).flatten();
                    session.with_window(|w| capture(w, mail, true));
                }
                Event::Pointer(Pointer::Up {
                    at,
                    press: Press::Left,
                }) => {
                    session.with_window(|w| capture(w, mail, false));
                    if let Some(id) = down.take()
                        && session.with_dialog(|d| d.tree.at(at)) == Some(Some(id))
                    {
                        if session.with_dialog(|d| Some(id) == d.maximise) == Some(true) {
                            session.with_window(|w| w.act(ui::frame::Button::Maximise));
                        } else {
                            session.press(id)
                        }
                    }
                }
                Event::Uncaptured => *down = None,
                Event::Resized { .. } | Event::Scaled(_) => {
                    if let Some(caption) = session
                        .with_dialog(|d| -> Drawn<_> {
                            let mut room = d.room;
                            match event {
                                Event::Scaled(dpi) => {
                                    room.scale = dialog_scale(dpi, *text);
                                    setter.forget();
                                    surface.skin.forget();
                                }
                                Event::Resized { size: (w, h), .. } if w > 0 && h > 0 => {
                                    room.width = w;
                                    room.height = h;
                                }
                                _ => return Ok(d.caption()),
                            }
                            let title = d.name().to_owned();
                            let m = measure(setter, room);
                            d.arrange(setter, m, room, &title)?;
                            canvas.resize(room.width as u32, room.height as u32, room.scale);
                            Ok(d.caption())
                        })
                        .transpose()?
                    {
                        session.with_window(|w| w.set_caption(caption));
                    }
                }
                _ => {}
            }
        }
        surface.book.settle(page, key, session, held);
        if let Some(answer) = session.take(session.ticket) {
            return Ok(Some(answer));
        }
        if session.take_call() {
            surface
                .book
                .deliver(page, Message::Answered(key, ResultOf::Called), data);
        }
        if !needs_frame(
            *first,
            session.with_window(|w| w.seen() && w.visible()) == Some(true),
        ) {
            floats.hide();
            return Ok(None);
        }
        follow(session, setter, canvas, work)?;
        session
            .with_window(|w| {
                session
                    .with_dialog(|d| {
                        let on = (&surface.skin, &**setter);
                        floats.update(w, on, drawing, clock, &d.tree, d.room)
                    })
                    .transpose()
            })
            .transpose()?;
        let shown = session
            .with_dialog(|d| {
                d.tree.settle(clock);
                d.tree.change_all(Change::Look);
                let areas = d.tree.take_dirty();
                let ground = surface.skin.colour(Token::Canvas);
                canvas.draw(clock.now(), &areas, &mut |p, area| {
                    p.fill(area, ground);
                    d.tree.paint(
                        &Paint {
                            painter: p,
                            skin: &surface.skin,
                            setter,
                            clock,
                            flow: d.room.flow,
                            text: TextSize::default(),
                            ground,
                        },
                        area,
                    );
                })
            })
            .transpose()?;
        if matches!(shown, Some(Shown::Yes)) {
            session.with_window(|w| w.drawn());
        }
        if let Some(edit) = editing {
            edit.follow(session);
        }
        if !cfg!(test) {
            session.show()?;
            *first = false;
        }
        session.with_dialog(|d| {
            if reader.is_asked() || floats.active() {
                let (nodes, focus) =
                    providers
                        .borrow_mut()
                        .read(&d.tree, clock, d.name(), d.focus, d.room.flow);
                providers.borrow_mut().publish(reader, &nodes, focus)
            }
        });
        Ok(None)
    }
}

/// What it shows changed: it is laid out again, and where its height goes with that (`Dialog::follow`) the window is made as
/// tall. A refusal may wrap to another line, and what is chosen, typed and scrolled in it stays.
fn follow(session: &Session, setter: &Typesetter, canvas: &mut Canvas, work: Pixels) -> Drawn<()> {
    let Some(area) = session.with_window(|w| w.place()) else {
        return Ok(());
    };
    let changed = session
        .with_dialog(|d| -> Drawn<_> {
            if !d.tree.is_stale(d.room) {
                return Ok(None);
            }
            // The screen it is on now: a person may have moved it since the window opened.
            let work = Screens::now().of(area).map_or(work, |m| m.work);
            let before = d.room;
            d.follow(setter, measure(setter, before), work)?;
            Ok((d.room != before).then(|| (d.room, d.caption(), d.manner.height, work)))
        })
        .transpose()?
        .flatten();
    let Some((room, caption, height, work)) = changed else {
        return Ok(());
    };
    session.with_window(|w| {
        let size = (
            room.width as f32 / room.scale,
            room.height as f32 / room.scale,
        );
        w.set_sizes(Sizes::new(size, size));
        w.move_to(stand(area, room.height, height == Height::Centred, work));
        w.set_caption(caption)
    });
    canvas.resize(room.width as u32, room.height as u32, room.scale);
    Ok(())
}
/// Where a dialog at `area` stands once it is `height` tall: about its middle or from its top, never past the screen's end.
fn stand(mut area: Pixels, height: i32, centred: bool, work: Pixels) -> Pixels {
    if centred {
        area.y += (area.h - height) / 2;
    }
    area.y = area.y.min(work.y + work.h - height).max(work.y);
    area.h = height;
    area
}
#[test]
fn a_dialog_grows_from_its_top_and_stays_on_the_screen() {
    let work = Pixels::new(0, 0, 1000, 800);
    let at = Pixels::new(100, 300, 400, 200);
    assert_eq!(stand(at, 300, false, work), Pixels::new(100, 300, 400, 300));
    assert_eq!(stand(at, 300, true, work), Pixels::new(100, 250, 400, 300));
    assert_eq!(stand(at, 600, false, work), Pixels::new(100, 200, 400, 600));
    assert_eq!(stand(at, 900, false, work).y, 0);
}

fn observe(
    session: &Session,
    clock: &Clock,
    hover: &mut Option<car_ui::tree::NodeId>,
    down: Option<car_ui::tree::NodeId>,
    event: &Event,
) {
    use car_ui::{
        controls::{Control, Input, Where, check::Check},
        dialog::{AnswerButton, Dialog},
        tree::NodeId,
    };
    let feed = |d: &mut Dialog, id: NodeId, input: Input| {
        let at = Where {
            clock,
            rect: d.tree.rect(id),
            flow: d.room.flow,
            scale: d.room.scale,
        };
        d.tree
            .change::<AnswerButton>(id, |b| b.handle(at, input).change);
        d.tree
            .change::<Spoken<Check>>(id, |b| b.0.handle(at, input).change);
        d.tree
            .change::<CaptionButton>(id, |b| b.handle(at, input).change);
    };
    session.with_dialog(|d| match event {
        Event::Pointer(Pointer::Down {
            at,
            press: Press::Left,
            ..
        }) => {
            if let Some(id) = d.tree.at(*at) {
                if d.stops().contains(&id) {
                    d.focus(clock, id, By::Pointer)
                }
                feed(d, id, Input::Down(*at))
            }
        }
        Event::Pointer(Pointer::Moved(at)) => {
            let next = down.or_else(|| d.tree.at(*at));
            if *hover != next
                && let Some(id) = hover.take()
            {
                feed(d, id, Input::Leave)
            }
            *hover = next;
            if let Some(id) = next {
                feed(d, id, Input::Move(*at))
            }
        }
        Event::Pointer(Pointer::Up {
            at,
            press: Press::Left,
        }) => {
            if let Some(id) = down {
                feed(d, id, Input::Up(*at))
            }
        }
        Event::Uncaptured | Event::Focus(false) | Event::Pointer(Pointer::Left) => {
            if let Some(id) = hover.take() {
                feed(d, id, Input::Leave)
            }
            if let Some(id) = down
                && !matches!(event, Event::Pointer(Pointer::Left))
            {
                feed(d, id, Input::Lost)
            }
        }
        Event::Pointer(Pointer::Wheel {
            at,
            notches,
            across: false,
            ..
        }) => {
            wheel(d, clock, *at, *notches, car_ui::scroll::Wheel::system());
        }
        _ => {}
    });
}

/// Whether an editor or a list is under a turn of the wheel. [`observe`] turns them, once: a page that did it too made
/// every notch two.
fn turns(d: &car_ui::dialog::Dialog, event: &Event) -> bool {
    let Event::Pointer(Pointer::Wheel {
        at, across: false, ..
    }) = event
    else {
        return false;
    };
    let mut node = d.tree.at(*at);
    while let Some(id) = node {
        if d.tree.get::<car_ui::edit::Editor>(id).is_some()
            || d.tree.get::<car_ui::list::List>(id).is_some()
        {
            return true;
        }
        node = d.tree.holder(id)
    }
    false
}

fn wheel(
    d: &mut car_ui::dialog::Dialog,
    clock: &Clock,
    at: ui::Point,
    notches: f32,
    policy: car_ui::scroll::Wheel,
) {
    let mut node = d.tree.at(at);
    while let Some(id) = node {
        let mut moved = false;
        d.tree.change::<car_ui::edit::Editor>(id, |editor| {
            moved = editor.wheel(notches, policy);
            moved.then_some(Change::Look)
        });
        let place = car_ui::controls::Where {
            clock,
            rect: d.tree.rect(id),
            flow: d.room.flow,
            scale: d.room.scale,
        };
        d.tree.change::<car_ui::list::List>(id, |list| {
            moved = list.wheel(place, (120. * notches) as i32, policy, false);
            moved.then_some(Change::Look)
        });
        if moved {
            return;
        }
        if d.tree.page(id).is_some() {
            d.tree
                .scroll(id, |p| p.wheel(clock, (120. * notches) as i32, policy));
            break;
        }
        node = d.tree.holder(id)
    }
}
#[cfg(test)]
mod wheel_tests;

#[cfg(test)]
#[path = "placement_tests.rs"]
mod placement_tests;
