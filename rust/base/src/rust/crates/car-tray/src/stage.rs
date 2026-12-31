//! Memory endpoints for host tests. No Explorer calls, tray registration,
//! real watcher, power queries, or visible HWND.
use crate::{
    pump::{Actions, Core},
    wire::Action,
};
use car_machine::json::Value;
use car_platform::ui::{
    Drawn, Pixels,
    tray::{Change, Message},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::Path,
    sync::{Arc, mpsc},
};

pub mod desktop {
    use super::*;
    pub fn today() -> (i64, i64, i64) {
        DAY.get()
    }
    pub fn animations() -> bool {
        true
    }
    pub fn pointer() -> Pixels {
        POINTER.get()
    }
    pub fn contrast() -> Option<[car_platform::ui::Colour; 7]> {
        CONTRAST.get().then_some([Colour::rgb(10, 20, 30); 7])
    }
}
pub mod presence {
    use super::*;
    thread_local! {pub static ALLOWED:Cell<bool>=const{Cell::new(true)};pub static SAVER:Cell<Option<bool>>=const{Cell::new(None)};}
    pub fn still() -> bool {
        SAVER.get().unwrap_or(false)
    }
}
#[derive(Default)]
pub struct Tray {
    pub missing: Cell<bool>,
    pub calls: RefCell<Vec<Change>>,
    pub system_tip: Cell<bool>,
    pub refuse: Cell<bool>,
    pub messages: RefCell<VecDeque<Message>>,
    pub refused: RefCell<VecDeque<Change>>,
}
impl Tray {
    pub fn on_session_end(&self, _: impl FnOnce() + 'static) {}
    pub fn new(_: &Path) -> Drawn<Self> {
        Ok(Self::default())
    }
    pub fn rect(&self) -> Option<Pixels> {
        (!self.missing.get()).then_some(Pixels::new(898, 660, 20, 20))
    }
    pub fn prefer_dark(&self, _: bool) -> bool {
        true
    }
    pub fn timer(&self, _: usize, _: Option<u32>) {}
    pub fn frame_size(&self) -> Option<i32> {
        None
    }
    pub fn notify(&self, change: Change, _: &str, system: bool) -> bool {
        self.system_tip.set(system);
        self.calls.borrow_mut().push(change);
        if self.refused.borrow().front() == Some(&change) {
            self.refused.borrow_mut().pop_front();
            return false;
        }
        !self.refuse.take()
    }
    pub fn replace(&mut self, _: Option<Image>, change: Change, text: &str, system: bool) -> bool {
        self.notify(change, text, system)
    }
    pub fn take(&self) -> VecDeque<Message> {
        self.messages.take()
    }
}
struct Sink(mpsc::Sender<Action>);
impl Core for Sink {
    fn next(&self, _: u32) -> Option<String> {
        None
    }
    fn stop(&self) -> i32 {
        0
    }
    fn post(&self, action: Action) -> Value {
        let card = matches!(action, Action::NoticeAction(_));
        let _ = self.0.send(action);
        if card {
            return crate::wire::object([("ok", true.into()), ("result", "refused".into())]);
        }
        crate::wire::object([("ok", true.into())])
    }
}
pub fn actions() -> (Actions, mpsc::Receiver<Action>) {
    let (tx, rx) = mpsc::channel();
    (Actions::isolated(Arc::new(Sink(tx))), rx)
}

use car_platform::ui::{
    Colour, DrawError,
    access::{Key, Node, Request},
    edge::layer::Picture,
    tray::layer::{Input, Kind},
};
thread_local! {
    pub static NATIVE:Cell<usize>=const{Cell::new(0)};
    pub static ERROR:Cell<Option<&'static str>>=const{Cell::new(None)};
    pub static POINTER:Cell<Pixels>=const{Cell::new(Pixels::new(900,670,1,1))};
    pub static TEXT:Cell<f64>=const{Cell::new(1.)};
    pub static DAY:Cell<(i64,i64,i64)>=const{Cell::new((2026,5,9))};
    pub static CONTRAST:Cell<bool>=const{Cell::new(false)};
}

type PresentedFrame = ((i32, i32), u8);

#[derive(Default)]
pub struct Layer {
    pub events: RefCell<VecDeque<Input>>,
    pub requests: RefCell<Vec<Request>>,
    pub nodes: std::rc::Rc<RefCell<Vec<Node<'static>>>>,
    pub focus: Cell<Option<Key>>,
    pub closing: Cell<bool>,
    pub frames: std::rc::Rc<RefCell<Vec<PresentedFrame>>>,
    pub body: Cell<Pixels>,
    pub plain_rows: Cell<Option<i32>>,
}
impl Layer {
    // Observe the actual collections without keeping a window alive for the assertion.
    pub fn release_check(&self) -> impl FnOnce() + use<> {
        let nodes = std::rc::Rc::downgrade(&self.nodes);
        let frames = std::rc::Rc::downgrade(&self.frames);
        move || {
            assert!(nodes.upgrade().is_none(), "accessibility nodes still held");
            assert!(frames.upgrade().is_none(), "presented frames still held");
        }
    }

    pub fn new(_: Kind, _: &str, _: &str, _: bool) -> Drawn<Self> {
        if let Some(step) = ERROR.take() {
            return Err(DrawError { step, code: 0 });
        }
        Ok(Self::default())
    }
    pub fn update(&self, nodes: Vec<Node<'static>>, focus: Option<Key>) {
        self.nodes.replace(nodes);
        self.focus.set(focus);
    }
    pub fn body(&self, body: Pixels) {
        self.body.set(body)
    }
    pub fn hide_card(&self) {}
    pub fn closing(&self, _: bool) {
        self.closing.set(true)
    }
    pub fn show(&self, _: &Picture, at: (i32, i32), alpha: u8) -> Drawn<()> {
        self.frames.borrow_mut().push((at, alpha));
        Ok(())
    }
    pub fn plain_popup(&self, p: &mut Picture, at: (i32, i32), _: Colour, _: bool) -> Drawn<bool> {
        self.show(p, at, 255)?;
        Ok(self.plain_rows.get() == Some(p.size().1))
    }
    pub fn requests(&self) -> Vec<Request> {
        self.requests.take()
    }
    pub fn take(&self) -> VecDeque<Input> {
        self.events.take()
    }
}
pub fn catalog(locale: &str) -> Value {
    Value::Object(
        car_words::l10n::catalog(locale)
            .into_iter()
            .map(|(key, s)| (car_machine::json::Str::new(&key), s.into()))
            .collect(),
    )
}
pub fn icon() -> crate::icon::Icon {
    let (actions, _) = actions();
    let mut icon = crate::icon::Icon::create(&Value::Null, actions.clone()).unwrap();
    actions.log.flush(std::time::Duration::from_secs(1));
    icon.content.catalog = catalog("en");
    icon.content.settings = crate::wire::object([("theme", "dark".into())]);
    icon
}

#[derive(Default)]
pub struct Placement {
    pub hidden: bool,
}
impl Placement {
    pub fn hidden(&self) -> bool {
        self.hidden
    }
}
pub struct Image(pub Vec<u8>);
impl Image {
    pub fn new(size: u32, data: &[u8]) -> Option<Self> {
        assert_eq!(data.len(), (size * size * 4) as usize);
        Some(Self(data.to_vec()))
    }
}
