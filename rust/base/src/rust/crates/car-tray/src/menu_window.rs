//! One stack of keyboard and pointer menus. The root owns keyboard
//! activation and sends it to the deepest open child.
#[cfg(test)]
use crate::stage::Layer;
use crate::{
    access,
    icon::Content,
    menu,
    paint::{self, Canvas, dips},
    plan::*,
    wire::{get, number, text},
    words::{flag, say},
};
use car_machine::json::Value;
#[cfg(not(test))]
use car_platform::ui::tray::layer::Layer;
use car_platform::ui::{
    Drawn,
    edge::layer::Picture,
    popup::Entry,
    screen::Monitor,
    tray::{
        Tracking,
        layer::{self, Input, Kind},
    },
};
use car_ui::{
    clock::Clock,
    controls::{Input as Event, Key, Where},
    menu::{Action, Menu, Reply},
    tree::Widget,
};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

pub fn native(entries: &[Value]) -> Vec<Entry> {
    entries
        .iter()
        .map(|v| Entry {
            title: text(v, "text").into(),
            enabled: flag(v, "enabled"),
            checked: flag(v, "checked"),
            rule: matches!(v, Value::Null),
            command: number(get(v, "id")).unwrap_or_default() as usize,
            children: native(list(get(v, "items"))),
        })
        .collect()
}
pub(crate) struct Native {
    tracker: Arc<Tracking>,
    reply: mpsc::Receiver<Option<u32>>,
}
impl Drop for Native {
    fn drop(&mut self) {
        self.tracker.cancel();
    }
}
impl Native {
    #[cfg(test)]
    pub fn open(
        _: &[Value],
        _: (i32, i32),
        _: Option<bool>,
        _: &crate::pump::Actions,
    ) -> Option<Self> {
        crate::stage::NATIVE.set(crate::stage::NATIVE.get() + 1);
        None
    }
    #[cfg(not(test))]
    pub fn open(
        entries: &[Value],
        point: (i32, i32),
        row_rtl: Option<bool>,
        actions: &crate::pump::Actions,
    ) -> Option<Self> {
        let entries = native(entries);
        let bell = actions.waker();
        Self::start(
            move |owner| owner.track(&entries, point, row_rtl.unwrap_or(false), row_rtl.is_some()),
            move || {
                bell.wake();
            },
        )
    }
    pub(crate) fn start(
        track: impl FnOnce(&Tracking) -> Option<u32> + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) -> Option<Self> {
        let (tx, reply) = mpsc::channel();
        let tracker = Arc::new(Tracking::default());
        let owner = tracker.clone();
        car_machine::stack::try_spawn_deep("car-menu", move || {
            let id = car_machine::caught::catch(|| track(&owner)).ok().flatten();
            let _ = tx.send(id);
            let _ = car_machine::caught::catch(wake);
        })
        .ok()?;
        Some(Self { reply, tracker })
    }
    /// Whether the person went to another program's window to close it.
    pub fn left(&self) -> bool {
        self.tracker.left()
    }
    pub fn poll(&self) -> Option<Option<u32>> {
        match self.reply.try_recv() {
            Ok(id) => Some(id),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(None),
        }
    }
}
fn control<'a>(plan: &Plan, clock: &'a Clock) -> Where<'a> {
    let scale = plan.scale as f32;
    Where {
        clock,
        rect: dips(plan.card, scale),
        flow: menu::flow(plan),
        scale,
    }
}
fn route(menu: &mut Menu, plan: &Plan, clock: &Clock, event: Input) -> Reply {
    menu.layer_input(control(plan, clock), event)
}
struct Page {
    layer: Layer,
    plan: Plan,
    entries: Vec<Value>,
    menu: Menu,
    origin: (i32, i32),
    picture: Option<Picture>,
    last: Option<(u8, i32)>,
}
struct Shared {
    canvas: Canvas,
    monitor: Monitor,
    title: String,
    press: String,
    locale: String,
    settings: Value,
}
impl Shared {
    fn make(
        &self,
        entries: Vec<Value>,
        anchor: BoxPx,
        scale: Option<f64>,
        row: bool,
        first: bool,
        clock: &Clock,
    ) -> Drawn<Page> {
        let work = self.monitor.work;
        let plan = self.canvas.layout(&self.monitor, scale, |s| {
            menu::layout(&entries, s, &self.locale, &self.canvas, Some(work.w))
        })?;
        let mut menu = menu::control(&entries, &self.title, &self.canvas, plan.scale);
        menu.delay = layer::delay();
        let child = scale.is_some();
        let origin = menu::place(&menu, &plan, edges(work), anchor, child);
        let layer = Layer::new(
            if child { Kind::Child } else { Kind::Menu },
            &self.title,
            &self.locale,
            row,
        )?;
        menu.show(clock, false);
        if first {
            menu.handle(control(&plan, clock), Event::KeyDown(Key::Home));
        }
        let mut page = Page {
            layer,
            plan,
            entries,
            menu,
            origin,
            picture: None,
            last: None,
        };
        page.show(self, clock)?;
        Ok(page)
    }
}
impl Page {
    fn show(&mut self, shared: &Shared, clock: &Clock) -> Drawn<(u8, i32)> {
        let s = self.plan.scale as f32;
        let frame = self.menu.frame(clock, s);
        if self.picture.is_none() || self.last != Some(frame) {
            let at = (self.origin.0, self.origin.1 + frame.1);
            let (nodes, focus) = access::menu(
                &self.plan,
                &shared.title,
                &shared.press,
                access::WHOLE,
                self.menu.current(),
                self.menu.child(),
            );
            self.layer.update(nodes, focus);
            if self.picture.is_none() {
                self.picture = Some(shared.canvas.paint(&self.plan, clock, |p| {
                    self.menu.paint(p, dips(self.plan.card, s))
                })?)
            }
            if let Some(pic) = &self.picture {
                self.layer.show(pic, at, frame.0)?
            }
            self.last = Some(frame)
        }
        Ok(frame)
    }
    fn beside(&self, i: usize) -> BoxPx {
        let (x, y) = self.origin;
        let r = rect(&self.plan.items[i], "rect");
        let c = self.plan.card;
        [x + c[0], y + r[1], x + c[2], y + r[3]]
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Chosen(u32),
    Dismissed,
    Left,
}
pub struct MenuWindow {
    pages: Vec<Page>,
    shared: Shared,
    outcome: Option<Outcome>,
    done: bool,
}
impl MenuWindow {
    /// For a popup row, pass numbered entries and remember its foreground window.
    pub fn open(
        entries: Vec<Value>,
        c: &Content,
        point: (i32, i32),
        row: bool,
        clock: &Clock,
    ) -> Drawn<Self> {
        let (x, y) = point;
        let anchor = [x, y, x + 1, y + 1];
        let shared = Shared {
            canvas: Canvas::new(&c.locale, &c.settings, &c.letters)?,
            monitor: paint::screen(anchor)?,
            title: say(&c.catalog, "tray.title", car_brand::names::NAME),
            press: say(&c.catalog, "popup.a11y_press", ""),
            locale: c.locale.clone(),
            settings: c.settings.clone(),
        };
        // Screen selection needs an area, but placement is at the pointer
        // itself, even when the menu must go above it.
        let root = shared.make(entries, [x, y, x, y], None, row, false, clock)?;
        Ok(Self {
            pages: vec![root],
            shared,
            outcome: None,
            done: false,
        })
    }
    pub fn follow_settings(&mut self, settings: &Value) {
        self.shared.settings = settings.clone();
        self.recolour();
    }
    fn recolour(&mut self) {
        use car_ui::theme::{Design, Theme};
        let settings = &self.shared.settings;
        let design = Design::named(text(settings, "design")).unwrap_or_default();
        self.shared
            .canvas
            .skin
            .set_theme(Theme::new(paint::appearance(settings), design, None));
        for page in &mut self.pages {
            page.picture = None
        }
    }
    #[cfg(test)]
    pub(crate) fn press_for_tests(&self, keys: impl IntoIterator<Item = Input>) {
        self.pages[0].layer.events.borrow_mut().extend(keys)
    }
    pub fn visible(&self) -> bool {
        self.pages[0].menu.is_open()
    }
    pub fn done(&self) -> bool {
        self.done
    }
    pub fn take(&mut self) -> Option<Outcome> {
        self.outcome.take()
    }
    fn truncate(&mut self, n: usize) {
        while self.pages.len() > n {
            self.pages.pop();
        }
    }
    fn finish(&mut self, clock: &Clock, result: Outcome, restore: bool) {
        self.truncate(1);
        let root = &mut self.pages[0];
        root.menu.close(clock);
        root.layer.closing(restore);
        self.outcome = Some(result);
    }
    fn reply(&mut self, clock: &Clock, level: usize, reply: Reply, first: bool) -> Drawn<()> {
        if reply == Reply::Pass {
            return Ok(());
        }
        self.pages[level].picture = None;
        match reply {
            Reply::Child(i) => {
                self.truncate(level + 1);
                let parent = &self.pages[level];
                let entries = list(get(&parent.entries[i], "items")).to_owned();
                let child = self.shared.make(
                    entries,
                    parent.beside(i),
                    Some(parent.plan.scale),
                    false,
                    first,
                    clock,
                )?;
                self.pages.push(child)
            }
            Reply::Close => self.finish(clock, Outcome::Dismissed, true),
            Reply::Run(Action::Command(id)) => self.finish(clock, Outcome::Chosen(id), true),
            Reply::Changed if self.pages[level].menu.child().is_none() => self.truncate(level + 1),
            _ => {}
        }
        Ok(())
    }
    fn input(&mut self, clock: &Clock, mut level: usize, event: Input) -> Drawn<()> {
        let keyboard = matches!(event, Input::Key(_) | Input::Letter(_));
        if keyboard {
            level = self.pages.len() - 1;
        }
        match event {
            Input::Lost { to_owner } => self.finish(
                clock,
                if to_owner {
                    Outcome::Dismissed
                } else {
                    Outcome::Left
                },
                false,
            ),
            Input::Hide => self.finish(clock, Outcome::Left, false),
            Input::Settings => self.recolour(),
            Input::Dismiss | Input::Key(0x12 | 0x79) => {
                self.finish(clock, Outcome::Dismissed, true)
            }
            Input::Key(n)
                if level > 0
                    && (n == 0x1b
                        || n == if self.pages[level].plan.rtl {
                            0x27
                        } else {
                            0x25
                        }) =>
            {
                self.truncate(level);
                let parent = &mut self.pages[level - 1];
                parent.menu.child_closed();
                parent.picture = None
            }
            _ => {
                let page = &mut self.pages[level];
                let reply = route(&mut page.menu, &page.plan, clock, event);
                self.reply(clock, level, reply, keyboard)?
            }
        }
        Ok(())
    }
    pub fn tick(&mut self, clock: &Clock) -> Drawn<Option<Duration>> {
        let mut level = 0;
        while self.visible() && level < self.pages.len() {
            for event in self.pages[level].layer.take() {
                self.input(clock, level, event)?;
                if !self.visible() || level >= self.pages.len() {
                    break;
                }
            }
            if !self.visible() || level >= self.pages.len() {
                break;
            }
            for request in self.pages[level].layer.requests() {
                if let Some(i) = access::index(request.key) {
                    let reply = self.pages[level].menu.perform(clock, i, request.act);
                    self.reply(clock, level, reply, true)?;
                    if !self.visible() {
                        break;
                    }
                }
            }
            if !self.visible() {
                break;
            }
            let reply = self.pages[level].menu.rested(clock);
            self.reply(clock, level, reply, false)?;
            level += 1;
        }
        let mut wait = None;
        for p in &mut self.pages {
            let (alpha, _) = p.show(&self.shared, clock)?;
            if !p.menu.is_open() && alpha == 0 {
                self.done = true
            }
            if alpha != if p.menu.is_open() { 255 } else { 0 } {
                wait = Some(Duration::from_millis(16))
            }
            if let Some(d) = p.menu.deadline() {
                let t = d.saturating_sub(clock.now());
                wait = Some(wait.map_or(t, |w| w.min(t)))
            }
        }
        Ok(wait)
    }
}
#[cfg(test)]
mod tests;
impl Drop for MenuWindow {
    fn drop(&mut self) {
        self.truncate(0)
    }
}
