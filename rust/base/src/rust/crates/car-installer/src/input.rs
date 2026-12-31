//! The native host supplies the same window events as the offscreen driver.
//! Buttons, check marks and links retain their own hover and press clocks.
use crate::log::Log as Editor;
use crate::{
    view::View,
    window::{Action, Close, Effect, Window},
};
use car_platform::ui::{
    Drawn, Point,
    clipboard::Clipboard,
    window::{Event, Pointer, Press},
};
use car_ui::{
    chrome::Spoken,
    clock::Clock,
    combo::Combo,
    controls::{
        self, By, Input, Key, button::Button, check::Check, choice::Choice, switch::Switch,
    },
    edit::{Clicks, Reply},
    tree::{Change as Dirty, NodeId},
};

#[derive(Default)]
pub struct Router {
    over: Option<Action>,
    held: Option<Action>,
}
#[derive(Default, Debug)]
pub struct Response {
    pub effect: Effect,
    /// Rebuild and present once before dispatching the effect.
    pub layout: bool,
    pub capture: Option<bool>,
    pub menu: Option<Action>,
}
impl View {
    pub fn action(&self, id: NodeId) -> Option<Action> {
        self.actions.iter().find(|p| p.1 == id).map(|p| p.0)
    }
    pub(crate) fn hit(&self, p: Point) -> Option<Action> {
        self.action(self.tree.at(p)?)
    }
    pub fn input(&mut self, a: Action, c: &Clock, input: Input) -> bool {
        let Some(id) = self.node(a) else { return false };
        let flow = self.room.flow;
        macro_rules! tell {
            ($t:ty) => {
                controls::tell::<$t>(&mut self.tree, id, c, flow, input)
                    .event
                    .is_some()
            };
        }
        use Action::*;
        match a {
            Forward | Back | Cancel => tell!(Spoken<Button>),
            Repair | Remove => tell!(Choice),
            Guide | Toggle => tell!(crate::sheet::SheetLink),
            SignIn => tell!(Spoken<Switch>),
            Language => tell!(Combo),
            Log | Notes => {
                self.tree.change::<Editor>(id, |e| {
                    match input {
                        Input::Focus(_) => e.focus(c, true),
                        Input::Blur => e.focus(c, false),
                        _ => return None,
                    }
                    Some(Dirty::Look)
                });
                false
            }
            _ => tell!(Spoken<Check>),
        }
    }
    pub fn focus_on(&mut self, w: &mut Window, a: Option<Action>, c: &Clock, by: By) {
        if let Some(old) = w.focus
            && Some(old) != a
        {
            self.input(old, c, Input::Blur);
        }
        w.cues = by == By::Keyboard;
        w.focus = a;
        if let Some(a) = a {
            self.input(a, c, Input::Focus(by));
        }
    }
    pub fn invoke(&mut self, w: &mut Window, a: Action, c: &Clock) -> Response {
        if !w.enabled(a) {
            return Response::default();
        }
        if a == Action::Language {
            self.update_list();
            let mut changed = None;
            if let Some(id) = self.node(a) {
                changed = self
                    .tree
                    .get::<Combo>(id)
                    .and_then(Combo::selected)
                    .and_then(|i| car_words::l10n::OFFERED.get(i))
                    .copied()
                    .filter(|&s| s != w.words.0);
            }
            if let Some(locale) = changed {
                w.language(locale);
                return Response {
                    layout: true,
                    ..Response::default()
                };
            }
        }
        let effect = if a == Action::Language {
            Effect::None
        } else {
            w.press(a, c)
        };
        Response {
            layout: !matches!(
                a,
                Action::Guide | Action::Language | Action::Log | Action::Notes
            ),
            effect,
            ..Response::default()
        }
    }
    fn editor(
        &mut self,
        id: NodeId,
        event: &Event,
        c: &Clock,
        clicks: &Clicks,
        clipboard: &mut dyn Clipboard,
    ) -> Drawn<Reply> {
        let mut reply = Ok(Reply::Pass);
        self.tree.change::<Editor>(id, |e| {
            reply = e.route(event, c, clicks, clipboard);
            Some(Dirty::Look)
        });
        reply
    }
}
impl Router {
    pub fn event(
        &mut self,
        v: &mut View,
        w: &mut Window,
        c: &Clock,
        event: &Event,
        clicks: &Clicks,
        clipboard: &mut dyn Clipboard,
    ) -> Drawn<Response> {
        use Action::*;
        let mut response = Response::default();
        if let Some(capture) = v.list_event(event, c, clicks.wheel, w.focus == Some(Language)) {
            if capture == Some(false) && self.held.take() == Some(Language) {
                v.input(Language, c, Input::Lost);
            }
            let mut handled = v.invoke(w, Language, c);
            handled.capture = capture;
            return Ok(handled);
        }
        let mut target = w.focus;
        let mut input = None;
        let mut invoke = None;
        match *event {
            Event::Close | Event::EndSession => {
                response.effect = w.close(if matches!(event, Event::Close) {
                    Close::User
                } else {
                    Close::Shutdown
                });
                response.layout = true;
                return Ok(response);
            }
            Event::Pointer(Pointer::Moved(p)) => {
                target = self.held.or_else(|| v.hit(p));
                if self.over != target
                    && let Some(old) = self.over
                {
                    v.input(old, c, Input::Leave);
                }
                self.over = target;
                input = Some(Input::Move(p));
            }
            Event::Pointer(Pointer::Left) => {
                if let Some(old) = self.over.take() {
                    v.input(old, c, Input::Leave);
                }
                return Ok(response);
            }
            Event::Pointer(Pointer::Down {
                at,
                press: Press::Left,
                ..
            }) => {
                target = v.hit(at).filter(|&a| w.enabled(a));
                if target.is_some() {
                    self.held = target;
                    response.capture = Some(true);
                    v.focus_on(w, target, c, By::Pointer);
                    input = Some(Input::Down(at));
                }
            }
            Event::Pointer(Pointer::Up {
                at,
                press: Press::Left,
            }) => {
                target = self.held.take();
                response.capture = Some(false);
                input = Some(Input::Up(at));
            }
            Event::Pointer(Pointer::Wheel { at, .. }) => target = v.hit(at),
            Event::Menu(Some(at)) => target = v.hit(at),
            Event::Uncaptured => {
                target = self.held.take();
                input = Some(Input::Lost)
            }
            Event::Focus(on) => {
                input = Some(if on {
                    Input::Focus(if w.cues { By::Keyboard } else { By::Pointer })
                } else {
                    Input::Blur
                })
            }
            Event::Key(k) if k.code == 9 && k.down => {
                if let Some(old) = target {
                    v.input(old, c, Input::Blur);
                }
                if target == Some(Language) {
                    response = v.invoke(w, Language, c);
                    w.focus = target;
                }
                w.tab(k.held.shift);
                v.focus_on(w, w.focus, c, By::Keyboard);
                return Ok(response);
            }
            Event::Key(k) => {
                w.cues = true;
                if let Some(old) = target {
                    v.input(old, c, Input::Cues);
                }
                let key = match k.code {
                    13 => Some(Key::Enter),
                    27 => Some(Key::Escape),
                    32 => Some(Key::Space),
                    35 => Some(Key::End),
                    36 => Some(Key::Home),
                    37 => Some(Key::Left),
                    38 => Some(Key::Up),
                    39 => Some(Key::Right),
                    40 => Some(Key::Down),
                    _ => None,
                };
                if let Some(key) = key {
                    if k.down
                        && matches!(target, Some(Repair | Remove))
                        && matches!(key, Key::Left | Key::Right | Key::Down | Key::Up)
                    {
                        invoke = Some(if target == Some(Repair) {
                            Remove
                        } else {
                            Repair
                        });
                    } else if k.down
                        && key == Key::Enter
                        && !matches!(target, Some(Notes | Log))
                        && !(target == Some(Language)
                            && v.node(Language)
                                .and_then(|id| v.tree.get::<Combo>(id))
                                .is_some_and(Combo::is_open))
                    {
                        invoke = Some(match target {
                            Some(a @ (Cancel | Back | Guide | Toggle)) => a,
                            _ => Forward,
                        });
                    } else {
                        input = Some(if k.down {
                            Input::KeyDown(key)
                        } else {
                            Input::KeyUp(key)
                        })
                    }
                }
            }
            _ => {}
        }
        if let Some(a) = target
            && let Some(id) = v.node(a)
        {
            if matches!(a, Log | Notes) {
                // DefWindowProc sends WM_CONTEXTMENU for Apps and Shift+F10.
                if matches!(v.editor(id, event, c, clicks, clipboard)?, Reply::Menu)
                    && matches!(event, Event::Menu(_))
                {
                    response.menu = Some(a)
                }
            } else if let Some(input) = input
                && v.input(a, c, input)
            {
                invoke = Some(a)
            } else if a == Language && v.tree.get::<Combo>(id).is_some_and(Combo::is_open) {
                v.update_list()
            }
        }
        if let Some(a) = invoke {
            let mut handled = v.invoke(w, a, c);
            handled.capture = response.capture;
            return Ok(handled);
        }
        Ok(response)
    }
}
