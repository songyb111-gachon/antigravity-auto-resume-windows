//! The application owns the UI thread. No page pumps messages.
mod editing;
mod floating;
mod input;
mod placement;
mod preferences;
mod replacement;
mod setup;
#[cfg(test)]
mod tests;
mod update;

use crate::{
    bridge::{Answer, Client, Process},
    data::{Data, Read},
    faults,
    header::{COMMANDS, Layout, Shell},
    hero::Hero,
    page::{Book, Message},
    plug::WindowPlug,
    reopen::{self, Request},
    start::{self, View},
};
use car_platform::{
    registry::WinRegistry,
    ui::{
        self, Drawing, Drawn, Pixels, desktop,
        device::{Canvas, Driver, Shown},
        dpi::{Dpi, PerMonitor},
        frame::{Sizes, Stance},
        r#loop::{self as events, Going, Until},
        screen::{self, Screens},
        text::{Reading, Typesetter},
        window::{Cursor, Event, Id, Kind, Plan, Receiver, Show, Window},
    },
};
use car_ui::{
    access,
    chrome::{self, CaptionButton, Spoken},
    clock::{Clock, Motion, Pace, Quiet},
    controls::{By, tab::Tab},
    layout::Flow,
    light::Light,
    paint::Skin,
    theme::{Appearance, TextSize, Token},
    tree::{Change, Label, Paint, Room},
};
use input::{Action, Router};
use preferences::Preferences;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::Path,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const TITLE: &str = car_brand::names::NAME;

pub use opening::run;
#[doc(hidden)]
pub mod measure;
mod opening;
use opening::*;
pub mod arrival;
mod dialogs;
mod scene;
mod tabs;
use scene::{Scene, Surface};

fn open(
    root: &Path,
    mut request: Request,
    plug: &dyn WindowPlug,
    view: &View,
    mut opening_lock: Option<car_platform::sync::Mutex>,
    sample: Option<(Client, measure::Probe)>,
    next_start: &mut Option<Request>,
) -> Drawn<i32> {
    let screens = Screens::now();
    let (ordinary, anchor) = placement::restore(root, &screens, &mut request, sample.is_some());
    let Some(monitor) = screens.of(anchor.unwrap_or_else(desktop::pointer)) else {
        return Ok(1);
    };
    let prefs = if sample.is_some() {
        measure::preferences()
    } else {
        Preferences::read(root, &request, monitor, &WinRegistry::current_user())
    };
    let _fonts = prefs.text.dashboard();
    let factor = prefs.text.factor();
    let dpi = drawn_at(monitor.dpi, factor);
    let mut at = opening(monitor.work, dpi, &request, 0);
    let (client, mut probe) = match sample {
        Some((client, p)) => {
            at = p.offscreen(&screens, at)?;
            (client, Some(p))
        }
        None => {
            let Ok(client) = Client::start(Process::new(root)) else {
                return Ok(1);
            };
            plug.opens(root);
            (client, None)
        }
    };
    let (mut data, drawing, locale, rx) = initial_data(&client, Duration::from_secs(5))?;
    let flow = Flow::of(&locale);
    let fonts = probe.as_ref().map(|_| Instant::now());
    let setter = setter(&drawing, &locale, flow);
    let mut book = Book::default();
    let page = request.page.as_deref().unwrap_or("overview");
    let requested = book.start_edition(plug, page, &mut data, &locale);
    let mut room = Room {
        width: at.w,
        height: at.h,
        scale: dpi.scale(),
        flow,
    };
    let m = crate::page::measure(&setter, room);
    let row = crate::pages::needed(&data, &locale, plug, book.tabs_ready(), &m);
    measure::font_elapsed(&mut probe, fonts);
    if row > 0 {
        at = opening(monitor.work, dpi, &request, row);
        room.width = at.w;
    }
    let mut quiet = motion(&prefs);
    let clock = Rc::new(Clock::new(Motion::of(quiet)));
    let mail = Rc::new(RefCell::new(Mail::default()));
    let icons = probe
        .is_none()
        .then(|| ui::taskbar::Icon::installed(&root.join(car_brand::names::ICON)))
        .flatten();
    let plan = Plan {
        kind: Kind::Main,
        title: TITLE,
        at,
        sizes: Sizes::new(
            (monitor.dpi.dips(at.w), monitor.dpi.dips(at.h)),
            (800. * factor, 420. * factor),
        )
        .held_to(monitor.dpi.dips(row)),
        framed: Some(chrome::framed(&prefs.theme)),
    };
    let mut window = Rc::new(if let Some(p) = &mut probe {
        let w = Window::unshown(plan, &mail)?;
        p.made(&w, &screens)?;
        w
    } else {
        Window::new(plan, &mail)?
    });
    window.set_dark(prefs.theme.appearance() == Appearance::Dark);
    let behind = position(&request, probe.is_some(), || {
        window.stand_behind_front();
    });
    let mut surface = Surface {
        book,
        locale: &locale,
        plug,
        skin: Skin::new(&drawing, prefs.theme),
        egg_day: prefs.egg_day,
        setter,
        room,
        commands: COMMANDS.map(|b| window.word(b).unwrap_or_default()),
    };
    let mut canvas = Canvas::new(
        &drawing,
        window.host(),
        Driver::OURS,
        at.w as u32,
        at.h as u32,
        dpi.scale(),
    );
    let (complete, completed) = window.waker().channel();
    data.completed = Some(complete);
    let (post, answers) = window.waker().channel::<(Read, Answer)>();
    data.load(
        requested,
        request.section.as_deref().unwrap_or("general"),
        if probe.is_some() { 0 } else { stamp(root) },
        0,
    );
    let mut hero = heading(&locale, &data, plug);
    if probe.is_none() {
        preferences::local_version(root, &data, &locale, &mut hero);
    }
    let shell = surface.build(&data, &clock, &hero);
    window.track_caption_hover();
    window.set_caption(shell.header.caption.clone());
    surface.book.send(Message::Shown, &data);
    let mut dialogs = dialogs::Host::default();
    let mut installs = setup::Host::default();
    let mut floats = floating::Floating::new(&window);
    let mut initial = Scene {
        providers: Default::default(),
        shell,
        clock,
        hero,
        router: Router::default(),
    };
    let mut focus_later = initial.open_focus(&request, &data);
    surface.initial_focus(&mut initial, request.focus.as_deref());
    let state = Rc::new(RefCell::new(initial));
    let weak = Rc::downgrade(&state);
    let access = desktop::listen(&window, &locale, move |a, w, l| {
        let state = weak.upgrade()?;
        let s = state.try_borrow().ok()?;
        a.get_object(w, l, || s.read())
    })?;
    if let Some(p) = probe {
        return p.frames(
            &client,
            &mut data,
            &mut surface,
            &mut canvas,
            &mut state.borrow_mut(),
        );
    }
    let editing = editing::Editing::new(ui::ime::attach(&window));
    let mut taskbar = ui::taskbar::Button::new(window.number());
    if let Some(icons) = &icons {
        taskbar.originals(icons)
    }
    let mut mark = chrome::TaskbarMark::default();
    show(&window, &request, behind);
    let mut display = *monitor;
    let start = Instant::now();
    let canvas = mail
        .borrow_mut()
        .sizing(canvas, &state, &surface, &drawing, start);
    let mut tick = Duration::from_secs(1);
    let mut first = true;
    let mut arrival = arrival::Arrival::new(request.generation);
    let mut busy_hold = input::BusyHold::default();
    let mut repaint = true;
    let mut rebuild = false;
    let mut note = surface.book.note();
    let mut updates = update::Watch::new(root);
    let mut follow = replacement::Follow::new(&request, surface.skin.theme(), at, &data);
    follow.place = ordinary.then(|| placement::Place::new(at, monitor.dpi, request.maximized));
    let mut opens = Opens::default();
    let mut handoff = None::<replacement::Replacement>;
    let mut hold = None;
    // Kept across a turn that fails: what follows the event or the answer it failed on is still to come.
    let (mut line, mut heard, mut actions) = (VecDeque::new(), VecDeque::new(), VecDeque::new());
    let failed = Cell::new(false);
    data.queued_row = request.row.clone();
    if let View::Stuck(family) = view {
        data.stuck = Some(family.clone());
    }
    let turn = || {
        if let Going::Over(code) = events::pump() {
            return Ok(Some(code));
        }
        if handoff.is_some() {
            updates.poll(root, &mut surface.book, None, String::new);
        }
        if let Some(next) = handoff.as_mut() {
            opens.collect(&mail);
            match next.poll(&mut opens) {
                reopen::Handoff::Close => return Ok(Some(0)),
                reopen::Handoff::Resume => {
                    handoff = None;
                    drop(hold.take());
                    follow.resume();
                    tick = start.elapsed() + Duration::from_secs(1);
                }
                reopen::Handoff::Hold(ms) => {
                    let mut s = state.borrow_mut();
                    s.clock.tick(start.elapsed());
                    let mut target = canvas.borrow_mut();
                    let rest = replacement::hold(&window, &surface, &mut target, &mut s, &mail)?;
                    drop(target);
                    drop(s);
                    events::rest(Until::Time(rest.min(Duration::from_millis(ms))));
                    return Ok(None);
                }
            }
        }
        let now = start.elapsed();
        // Taken before anything that may fail, so that what fails at every second fails once a second.
        let due = now >= tick;
        if due {
            tick = now + Duration::from_secs(1);
        }
        if failed.take() {
            state.borrow_mut().shell.tree.change_all(Change::Look);
            repaint = true;
        }
        let ms = now.as_millis() as u64;
        data.now = desktop::seconds();
        state.borrow().clock.tick(now);
        // An external installer already waiting when Finish gets a click
        // must win before the pane attempts to start the new Dashboard.
        if surface.book.installation() == crate::page::Installation::Finished
            && updates.poll(root, &mut surface.book, Some(&mut dialogs), || {
                follow.record(&window, &state.borrow(), &data, plug)
            })
        {
            placement::save(updates.ordinary_close(), follow.place, root, &window);
            return Ok(Some(0));
        }
        let questioned = dialogs.reviewing();
        dialogs.step(
            &window,
            &mut surface,
            &mut state.borrow_mut(),
            &data,
            &drawing,
            display.work,
        )?;
        dialogs.edit_menu(&surface);
        if !dialogs.active() {
            installs.step(&window, &mut surface, quiet, factor, &data);
        }
        repaint |= editing.write(&state, &window, &mut surface, &data, false);
        repaint |= editing.pulled(&state, &window, &mut surface, &data);
        line.append(&mut mail.borrow_mut().0);
        state.borrow_mut().shell.nodes.owner = window.number();
        state.borrow_mut().shell.nodes.origin = Some(ui::popup::origin(&window));
        line.extend(floats.events(&window, window.dpi().scale()));
        while let Some(event) = line.pop_front() {
            if editing::finishes(&event) {
                repaint |= editing.write(&state, &window, &mut surface, &data, true);
            }
            match event {
                Event::Close | Event::EndSession => {
                    if dialogs.exit(&event, &mut surface.book, &data, installs.active()) {
                        return Ok(Some(0));
                    }
                }
                Event::Fault(_) => faults::heard(&event),
                Event::Seen(seen) => {
                    quiet.unseen = !seen;
                    state.borrow().clock.set_motion(Motion::of(quiet));
                    if seen {
                        state.borrow_mut().shell.tree.change_all(Change::Look);
                        repaint = true
                    }
                }
                Event::Resized {
                    size: (w, h),
                    stance,
                } if w > 0 && h > 0 => {
                    if let Some(place) = &mut follow.place {
                        place.resized(stance);
                    }
                    surface.room.width = w;
                    surface.room.height = h;
                    rebuild = true;
                }
                Event::Around(ui::window::Around::Power) => replacement::battery(
                    &mut quiet,
                    &state.borrow().clock,
                    car_platform::presence::battery_saver(),
                ),
                Event::Around(ui::window::Around::Settings) => {
                    let changed =
                        Preferences::read(root, &request, &display, &WinRegistry::current_user());
                    follow.text_changed(factor, changed.text.factor());
                    quiet.animations_off = !desktop::animations();
                    state.borrow().clock.set_motion(Motion::of(quiet));
                    if let Some(map) = data.observed.as_ref().or(data.settings.as_ref()) {
                        follow.observe(map, false, &display)
                    }
                    repaint = true;
                }
                Event::Scaled(d) => {
                    if let Some(next) = Screens::now().of(window.place()) {
                        display = *next;
                    }
                    let fitted = Preferences::fit(&display, &WinRegistry::current_user()).factor();
                    surface.room.scale = follow.monitor_scale(d, factor, fitted);
                    surface.setter.forget();
                    surface.skin.forget();
                    rebuild = true;
                }
                Event::Paint => {
                    state.borrow_mut().shell.tree.change_all(Change::Look);
                    repaint = true
                }
                Event::Open(ask) => opens.receive(ask, || {
                    dialogs.foreground_question(Window::come_forward)
                        || questioned
                        || dialogs.reviewing()
                }),
                Event::Woken => {
                    for request in access.take_requests() {
                        if !window.free() {
                            continue;
                        }
                        editing.write(&state, &window, &mut surface, &data, true);
                        if let Some(a) = state.borrow_mut().invoke(request, &mut surface, &data) {
                            a.queue(&mut actions, &mut surface.book, &data)
                        }
                    }
                    repaint = true;
                }
                event => {
                    if let Event::Focus(on) = event {
                        data.active = on
                    }
                    if !window.free() && !matches!(event, Event::Focus(false) | Event::Uncaptured) {
                        continue;
                    }
                    let event = input::to_tree(event, surface.room.scale / window.dpi().scale());
                    if floating::outside_scene(&mut state.borrow_mut(), &event) {
                        repaint = true;
                        continue;
                    }
                    let target = state.borrow_mut().aimed(&event);
                    let used = surface.route_with_menu(&state, &window, &data, &event, target);
                    if used {
                        repaint = true;
                        continue;
                    }
                    surface
                        .book
                        .send(Message::Input(event.clone(), target), &data);
                    let before = state.borrow().router.capture.is_some();
                    if let Some(a) = state.borrow_mut().input(event, &data.page) {
                        a.queue(&mut actions, &mut surface.book, &data)
                    }
                    let captured = state.borrow().router.capture.is_some();
                    if before != captured {
                        capture(&window, &mail, captured)
                    }
                    repaint = true;
                }
            }
        }
        floating::native(&state, &window, &mut surface, &data);
        while let Some(a) = actions.pop_front() {
            match a {
                Action::Caption(b) => window.act(b),
                Action::Page(name) if name == data.page => continue,
                Action::Page(name) => {
                    data.show(name, ms);
                    rebuild = true
                }
                Action::Refresh => data.f5(),
                Action::Content(key) => surface.book.send(Message::Press(key), &data),
                Action::Save => surface.book.send(Message::Press("save"), &data),
                Action::Restore => surface.book.send(Message::Press("restore"), &data),
                Action::Pill => arrival.press(&mut state.borrow_mut(), &surface, &mut data),
            }
        }
        if let Ok(answer) = rx.try_recv() {
            data.complete(Read::Strings, answer, ms);
            follow.late_words(&data);
        }
        heard.append(&mut answers.take());
        while let Some((read, answer)) = heard.pop_front() {
            repaint = true;
            if let Read::Recovered(id) = read {
                arrival.count(&locale, id, answer, now);
                continue;
            }
            if let Read::Page(id) = read {
                if id == 0 {
                    surface.book.words(plug, &mut data, &locale, answer, ms);
                } else {
                    surface.book.reply(id, answer, &mut data);
                }
                if std::mem::take(&mut surface.book.look_changed)
                    && let Some(map) = &data.observed
                {
                    follow.observe(map, false, &display);
                }
                continue;
            }
            data.complete(read, answer, ms);
            if read == Read::Strings {
                follow.late_words(&data);
            }
            if read == Read::Dashboard {
                plug.snapshot(data.snapshot.as_ref());
                surface.book.snapshot_changed(&data);
            }
            if read == Read::Observe
                && let Some(map) = &data.observed
            {
                follow.observe(map, false, &display);
            }
            if read == Read::Settings && !data.settings_failed {
                if let Some(map) = &data.settings {
                    follow.observe(map, true, &display);
                }
                if data.page == "settings" {
                    data.building_on_screen()
                }
                data.editors_ready();
            }
        }
        follow.motion(&mut quiet, &state.borrow().clock);
        for page in completed.take() {
            surface.book.deliver(page, Message::Tick, &data);
            repaint = true;
        }
        if due {
            surface.book.send(Message::Tick, &data)
        }
        surface.book.edition_turn(plug, &mut data, &locale);
        surface.book.flush(&mut data, ms);
        if let Some(on) = surface.book.capture.take() {
            capture(&window, &mail, on)
        }
        rebuild |= std::mem::take(&mut surface.book.rebuild);
        let pending = editing::pending_edits(&mut surface.book, &state.borrow(), &dialogs);
        if updates.poll(root, &mut surface.book, Some(&mut dialogs), || {
            follow.record(&window, &state.borrow(), &data, plug)
        }) {
            placement::save(updates.ordinary_close(), follow.place, root, &window);
            *next_start = opens.after_close(updates.ordinary_close());
            return Ok(Some(0));
        }
        follow.edits(pending);
        surface.book.deferred_note = follow.deferred_note();
        if data.page == "settings" && surface.book.note() != note {
            note = surface.book.note();
            rebuild = true
        }
        let free = window.free() && !dialogs.reviewing();
        if opens.activate(window.stance(), free, &surface.book, &mut data, ms) {
            window.come_forward();
            rebuild = true;
        }
        let next =
            (!plug.hold_reopen() && !updates.leaving() && !opens.blocked(&surface.book, &data))
                .then(|| follow.start(&window, &state.borrow(), &data, plug));
        if let Some(next) = next.flatten() {
            handoff = Some(next);
            hold = Some(window.hold_input());
            let pointer = state.borrow_mut().at_work();
            window.set_cursor(pointer);
            return Ok(None);
        }
        if due {
            repaint = true;
            replacement::battery(
                &mut quiet,
                &state.borrow().clock,
                car_platform::presence::battery_saver(),
            );
            let (year, month, day) = desktop::today();
            surface.follow_day(
                &mut state.borrow_mut(),
                car_ui::theme::Day::on(year, month, day),
            );
            data.tick(ms, stamp(root), false);
        }
        data.preview_due(ms);
        for (read, call) in data.drain() {
            let send = post.clone();
            if client
                .ask(call, move |answer| {
                    let _ = send.send((read, answer));
                })
                .is_err()
            {
                return Ok(Some(1));
            }
        }
        editing.leave(rebuild, &state, &window, &mut surface, &data);
        let mut hero = heading(&locale, &data, plug);
        let mut s = state.borrow_mut();
        if hero.version.is_empty() {
            hero.version.clone_from(&s.hero.version);
            hero.edition.clone_from(&s.hero.edition)
        }
        if rebuild || hero.version != s.hero.version || hero.edition != s.hero.edition {
            surface.commands = COMMANDS.map(|b| window.word(b).unwrap_or_default());
            let changed = surface.book.current() != Some(data.page.as_str());
            surface.hold_tabs(&window, &data);
            surface.rebuild(&mut s, &data, hero);
            if let Some(name) = focus_later
                && surface.book.settled()
            {
                if request.page.as_deref().is_none_or(|page| page == data.page) {
                    s.focus_page(name, By::Keyboard);
                }
                focus_later = None;
            }
            if changed {
                surface.book.send(Message::Shown, &data);
            }
            for id in s.shell.captions {
                s.shell.tree.change::<CaptionButton>(id, |b| {
                    b.refresh(&window);
                    Some(Change::Look)
                });
            }
            let caption = s.shell.header.caption.clone();
            drop(s);
            window.set_caption(caption);
            capture(&window, &mail, false);
            s = state.borrow_mut();
            canvas.borrow_mut().resize(
                surface.room.width as u32,
                surface.room.height as u32,
                surface.room.scale,
            );
            rebuild = false;
            repaint = true;
        } else if s.hero != hero {
            s.update(hero);
            repaint = true
        }
        let visible = first || window.seen();
        let arrival_wait = arrival.update(&mut s, &surface, &data, visible);
        surface.contents(&mut s, &data);
        repaint |= s.damage(visible);
        let held = {
            let Scene { shell, clock, .. } = &mut *s;
            busy_hold.follow(shell, clock, data.busy.waiting())
        };
        let cursor = s.pointer(held == Some(Duration::ZERO), surface.egg_day);
        if visible {
            floats.update(
                &window,
                (&surface.skin, &surface.setter),
                &drawing,
                &s.clock,
                &s.shell.tree,
                surface.room,
            )?;
        } else {
            floats.hide()
        }
        let tip_wait = floats.tips(&window, &surface, &drawing, &mut s, visible)?;
        // Drawn once the last frame is on its way, with the input there is by then.
        let shown = if visible && repaint && canvas.borrow().is_free() {
            repaint = false;
            Some(surface.paint(&mut canvas.borrow_mut(), &mut s)?)
        } else {
            None
        };
        mark.follow(crate::hero::taskbar(&data, desktop::seconds()));
        let next_mark = mark.update(
            &mut taskbar,
            &s.clock,
            quiet,
            window.stance() == Stance::Minimised,
            surface.skin.theme().day().map(|day| day.name()),
        );
        let pace = pace(visible, repaint, &s.clock);
        drop(s);
        window.set_cursor(cursor);
        editing.moved(&state, &window);
        if let Some(shown) = shown {
            match shown {
                Shown::Yes => {
                    window.drawn();
                    if first {
                        window.open_to_others(updates.accepts());
                        drop(opening_lock.take());
                        first = false
                    }
                }
                Shown::Covered => {
                    if let Some(w) = Rc::get_mut(&mut window) {
                        w.covered()
                    }
                }
            }
            let current = state.borrow();
            if access.is_asked() || floats.active() {
                let (nodes, focus) = current.read();
                current
                    .providers
                    .borrow_mut()
                    .publish(&access, &nodes, focus);
            }
        }
        if !mail.borrow().0.is_empty() {
            return Ok(None);
        }
        let animated = floats.active()
            || dialogs.drawing()
            || installs.active()
            || (!dialogs.active() && surface.book.asks() && dialogs::Host::can_open(&window))
            || surface.book.setup.is_some();
        let now = start.elapsed();
        let wait = data.wait(tick, now).min(editing.pull.wait(now));
        let delays = [
            arrival_wait,
            held.filter(|t| !t.is_zero()),
            tip_wait.filter(|t| !t.is_zero()),
            next_mark,
            animated.then_some(Duration::from_millis(16)),
        ];
        repaint |= rest(&canvas, pace, wait, delays);
        Ok(None)
    };
    Ok(faults::turns(turn, || failed.set(true)))
}
