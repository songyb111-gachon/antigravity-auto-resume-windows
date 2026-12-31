//! Top-level host. The setup and Dashboard loops own the receiver, the
//! supplied icons and the decision to show the prepared first frame.
//! No window is created by a layout, a render job or a stand-in.
use crate::log::Log as Editor;
use crate::{
    input::{Response, Router},
    view::{COMMANDS, Layout, View},
    window::{Action, Effect, Window},
};
use car_platform::ui::{
    Drawing, Drawn, Pixels, clipboard, desktop,
    device::{Canvas, Driver, Shown},
    taskbar,
    text::{Reading, Typesetter},
    window::{Cursor, Event, Pointer, Receiver, Show, Window as Handle},
};
use car_ui::{
    access::{self, Act},
    chrome::{CaptionButton, Spoken},
    clock::{Clock, Motion},
    combo::Combo,
    controls::{By, progress::Progress},
    edit::Clicks,
    layout::{Flow, Measuring},
    paint::Skin,
    theme::{Appearance, TextSize, Theme, Token},
    tree::{Change, Paint},
};
use std::{cell::RefCell, rc::Rc};

pub fn typesetter(drawing: &Drawing, locale: &str, flow: Flow) -> Typesetter {
    Typesetter::new(
        drawing,
        locale,
        match flow {
            Flow::LeftToRight => Reading::LeftToRight,
            Flow::RightToLeft => Reading::RightToLeft,
        },
    )
}

pub struct Scene {
    pub window: Window,
    pub view: View,
    pub clock: Clock,
    pub router: Router,
    pub setter: Typesetter,
    pub skin: Skin,
    work: Pixels,
    reveal: crate::reveal::Reveal,
    kept: RefCell<access::kept::Kept>,
}
impl Scene {
    fn read(&self) -> (Vec<access::Node<'_>>, Option<access::Key>) {
        self.view
            .published(&self.window, &self.clock, &mut self.kept.borrow_mut())
    }
    fn refresh(&mut self, commands: [String; 3], scale: f32) {
        let mut next = Layout {
            measure: Measuring {
                measure: &self.setter,
                text: TextSize::default(),
                scale,
            },
            flow: Flow::of(self.window.words.0),
            theme: self.skin.theme(),
            work_height: self.work.h,
            commands,
        }
        .build(&self.window);
        self.reveal.refit(&self.clock, &mut self.view, &mut next);
        self.view = next;
    }
    /// Update a count and the appended tail in place. Refit only on a step,
    /// page or close-policy change. Keep the same tree for pointer motion.
    fn advance(&mut self, old: usize) {
        if let Some(id) = self.view.bar {
            self.view.tree.change::<Spoken<Progress>>(id, |bar| {
                bar.0 = self.window.bar.clone();
                Some(Change::Look)
            })
        }
        if self.window.log.len() > old
            && let Some(id) = self.view.node(Action::Log)
        {
            self.view.tree.change::<Editor>(id, |e| {
                e.append(&self.window.log[old..]);
                Some(Change::Look)
            })
        }
    }
}
pub struct Native {
    pub scene: Rc<RefCell<Scene>>,
    pub canvas: Canvas,
    pub access: Rc<access::Access>,
    pub handle: Handle,
    drawing: Drawing,
}
impl Native {
    /// A hidden, unowned main window. Keep the icons alive past the handle.
    pub fn prepare<R: Receiver + 'static>(
        window: Window,
        receiver: &Rc<RefCell<R>>,
        theme: Theme,
        scale: f32,
        work: Pixels,
        motion: Motion,
        icons: Option<&(taskbar::Icon, taskbar::Icon)>,
    ) -> Drawn<Self> {
        Self::prepare_for(window, receiver, theme, scale, work, motion, (icons, None))
    }

    pub(crate) fn prepare_for<R: Receiver + 'static>(
        window: Window,
        receiver: &Rc<RefCell<R>>,
        theme: Theme,
        scale: f32,
        work: Pixels,
        motion: Motion,
        (icons, owner): (Option<&(taskbar::Icon, taskbar::Icon)>, Option<&Handle>),
    ) -> Drawn<Self> {
        let drawing = Drawing::new()?;
        let locale = window.words.0;
        let flow = Flow::of(locale);
        let setter = typesetter(&drawing, locale, flow);
        let mut view = Layout {
            measure: Measuring {
                measure: &setter,
                text: TextSize::default(),
                scale,
            },
            flow,
            theme: &theme,
            work_height: work.h,
            commands: Default::default(),
        }
        .build(&window);
        let handle = Handle::new(view.plan_for(&theme, work, owner), receiver)?;
        handle.set_dark(theme.appearance() == Appearance::Dark);
        handle.set_caption(view.caption.clone());
        for id in view.commands {
            view.tree.change::<CaptionButton>(id, |b| {
                b.refresh(&handle);
                Some(Change::Look)
            });
        }
        if let Some(icons) = icons {
            taskbar::Button::new(handle.number()).originals(icons)
        }
        let canvas = Canvas::new(
            &drawing,
            handle.host(),
            Driver::OURS,
            view.room.width as u32,
            view.room.height as u32,
            scale,
        );
        let scene = Rc::new(RefCell::new(Scene {
            window,
            reveal: crate::reveal::Reveal::new(&view),
            kept: RefCell::default(),
            view,
            clock: Clock::new(motion),
            router: Router::default(),
            setter,
            skin: Skin::new(&drawing, theme),
            work,
        }));
        let weak = Rc::downgrade(&scene);
        let access = desktop::listen(&handle, locale, move |a, w, l| {
            let scene = weak.upgrade()?;
            let s = scene.try_borrow().ok()?;
            a.get_object(w, l, || s.read())
        })?;
        Ok(Self {
            scene,
            canvas,
            access,
            handle,
            drawing,
        })
    }
    /// The program loop calls this once, after installing its receiver.
    /// Return Start only after submitting the first complete progress frame.
    pub fn show(&mut self) -> Drawn<Effect> {
        let effect = self.deliver(Window::shown);
        Self::present(|how| {
            self.handle.show(how);
            self.paint()
        })?;
        Ok(effect)
    }

    // The caller's launch hint (including minimised) never hides a removal or refusal.
    fn present<T>(show: impl FnOnce(Show) -> T) -> T {
        show(Show::Normal)
    }

    /// The host chooses wakeups from Clock::take_pace, Bar::wakes and
    /// runner::HEAR_INTERVAL. Time can settle a glide but never starts work.
    pub fn tick(&mut self, now: std::time::Duration) -> Effect {
        self.deliver(|w, c| {
            c.tick(now);
            w.tick(c)
        })
    }
    pub fn refit(&mut self, scale: f32, work: Pixels) {
        let mut s = self.scene.borrow_mut();
        s.work = work;
        let locale = s.window.words.0;
        s.setter = typesetter(&self.drawing, locale, Flow::of(locale));
        s.refresh(
            COMMANDS.map(|b| self.handle.word(b).unwrap_or_default()),
            scale,
        );
        self.handle.set_caption(s.view.caption.clone());
        Self::install(&s.view, self.handle.place(), |at| {
            self.handle.set_sizes(s.view.plan(s.skin.theme(), at).sizes);
            self.handle.move_to(at)
        });
    }
    fn install(view: &View, mut at: Pixels, resize: impl FnOnce(Pixels)) {
        if (at.w, at.h) != (view.room.width, view.room.height) {
            at.w = view.room.width;
            at.h = view.room.height;
            resize(at)
        }
    }
    fn rebuild(&mut self) {
        let (scale, work) = {
            let s = self.scene.borrow();
            (s.view.room.scale, s.work)
        };
        self.refit(scale, work);
    }
    /// One bounded batch from the worker, or a clock tick. The callback
    /// mutates only the value model, never an HWND.
    pub fn deliver(&mut self, run: impl FnOnce(&mut Window, &Clock) -> Effect) -> Effect {
        let mut s = self.scene.borrow_mut();
        let Scene { window, clock, .. } = &mut *s;
        let layout = |w: &Window| {
            (
                w.page,
                w.progress.step,
                w.warning,
                w.running(),
                w.log_shown,
                w.code,
                w.words.0,
            )
        };
        let before = layout(window);
        let old = window.log.len();
        let effect = run(window, clock);
        let changed = layout(window) != before;
        s.advance(old);
        if changed {
            drop(s);
            self.rebuild();
        }
        effect
    }
    pub fn event(&mut self, event: &Event, clicks: &Clicks) -> Drawn<Response> {
        let mut s = self.scene.borrow_mut();
        let Scene {
            router,
            view,
            window,
            clock,
            ..
        } = &mut *s;
        car_ui::controls::touch::cues(&mut view.tree, clock, event);
        if let Event::Caption(button, look) = *event
            && let Some(i) = COMMANDS.iter().position(|b| *b == button)
        {
            view.tree
                .change::<CaptionButton>(view.commands[i], |b| b.non_client(clock, look));
        }
        if let Event::Pointer(Pointer::Moved(at)) = event {
            let cursor = match view.hit(*at).filter(|a| window.enabled(*a)) {
                Some(Action::Log | Action::Notes) => Cursor::Text,
                Some(_) => Cursor::Hand,
                None => Cursor::Arrow,
            };
            self.handle.set_cursor(cursor);
        }
        let result = router.event(
            view,
            window,
            clock,
            event,
            clicks,
            &mut clipboard::System(self.handle.number()),
        )?;
        drop(s);
        if let Some(on) = result.capture {
            self.handle.capture(on)
        }
        if result.layout {
            self.rebuild()
        }
        Ok(result)
    }
    pub fn request(&mut self, mut request: access::Request) -> Drawn<Response> {
        let mut s = self.scene.borrow_mut();
        let Scene {
            window,
            clock,
            view,
            kept,
            ..
        } = &mut *s;
        let mut response = Response::default();
        let Some(key) = view.asked(window, clock, kept.get_mut(), request.key) else {
            return Ok(response);
        };
        request.key = key;
        if let Some(index) = crate::language::item(request.key) {
            if let Some(id) = view.node(Action::Language) {
                view.tree.change::<Combo>(id, |picker| {
                    picker.perform(clock, request.act, Some(index));
                    Some(Change::Look)
                });
                response = view.invoke(window, Action::Language, clock);
            }
            drop(s);
            if response.layout {
                self.rebuild()
            }
            return Ok(response);
        }
        let Some((id, act)) = access::perform(&mut view.tree, clock, request) else {
            return Ok(response);
        };
        if let Some(i) = view.commands.iter().position(|&key| key == id) {
            if act == Act::Press && i != 1 {
                drop(s);
                self.handle.act(COMMANDS[i])
            }
            return Ok(response);
        }
        if let Some(a) = view.action(id)
            && window.enabled(a)
        {
            if act == Act::Focus {
                view.focus_on(window, Some(a), clock, By::Keyboard)
            } else if matches!(a, Action::Log | Action::Notes) {
                let mut done = Ok(false);
                view.tree.change::<Editor>(id, |e| {
                    done = e.perform(act);
                    Some(Change::Look)
                });
                done?;
            } else if a == Action::Language {
                view.tree.change::<Combo>(id, |picker| {
                    picker.perform(clock, act, None);
                    Some(Change::Look)
                });
                view.update_list();
            } else if matches!(act, Act::Press | Act::Toggle | Act::Choose) {
                response = view.invoke(window, a, clock)
            }
        }
        drop(s);
        if response.layout {
            self.rebuild()
        }
        Ok(response)
    }
    /// One complete swap-chain frame, including both cards and all their
    /// children. A new sheet can never be seen half populated.
    pub fn paint(&mut self) -> Drawn<Shown> {
        let mut s = self.scene.borrow_mut();
        let room = s.view.room;
        self.canvas
            .resize(room.width as u32, room.height as u32, room.scale);
        let now = s.clock.now();
        let shown = s.frame(|areas, paint| self.canvas.draw(now, areas, paint))?;
        self.access.update(|| s.read());
        drop(s);
        match shown {
            Shown::Yes => self.handle.drawn(),
            Shown::Covered => self.handle.covered(),
        }
        Ok(shown)
    }
}

impl Scene {
    fn frame(
        &mut self,
        submit: impl FnOnce(
            &[car_platform::ui::Rect],
            &mut dyn FnMut(&car_platform::ui::painter::Painter<'_>, car_platform::ui::Rect),
        ) -> Drawn<Shown>,
    ) -> Drawn<Shown> {
        let Scene {
            view,
            clock,
            skin,
            setter,
            reveal,
            ..
        } = self;
        let room = view.room;
        view.tree.settle(clock);
        let ground = skin.colour(Token::Canvas);
        let areas = view.tree.take_dirty();
        let shown = submit(&areas, &mut |p, area| {
            p.fill(area, ground);
            let paint = Paint {
                painter: p,
                skin,
                setter,
                clock,
                flow: room.flow,
                text: TextSize::default(),
                ground,
            };
            view.tree.paint(&paint, area);
            reveal.paint(view, &paint);
            view.paint_list(&paint)
        })?;
        reveal.settle(clock);
        Ok(shown)
    }
}

#[cfg(test)]
#[path = "frames.rs"]
mod frames;
