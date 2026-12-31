//! The router supplies the system double-click interval and rectangle in
//! client DIPs. Capture belongs to the window until Up or Uncaptured.
use super::{Bar, Editor, Reply};
use crate::clock::Clock;
use car_platform::ui::{
    Drawn, Point,
    clipboard::Clipboard,
    window::{Event, Pointer, Press},
};
use std::time::Duration;

pub struct Clicks {
    pub wheel: crate::scroll::Wheel,
    pub interval: Duration,
    pub width: f32,
    pub height: f32,
}

impl Clicks {
    pub fn system(scale: f32) -> Self {
        let (ms, w, h) = car_platform::ui::popup::double_click((96. * scale).round() as u32);
        Self {
            interval: Duration::from_millis(ms.into()),
            width: w as f32 / scale,
            height: h as f32 / scale,
            wheel: crate::scroll::Wheel::system(),
        }
    }
}

impl Editor {
    pub fn route(
        &mut self,
        event: &Event,
        clock: &Clock,
        clicks: &Clicks,
        c: &mut dyn Clipboard,
    ) -> Drawn<Reply> {
        use Reply::{Menu, Pass, Taken};
        let changed = self.receive();
        let mut reply = Taken;
        match *event {
            Event::Woken if changed => {}
            Event::Key(k) => return self.key(k, c),
            Event::Again if self.entering => {
                self.insert("\n");
            }
            Event::Again => reply = Pass,
            Event::Text(ch) => {
                self.type_char(ch);
            }
            Event::Focus(on) => self.focus(clock, on),
            Event::Menu(_) => reply = Menu,
            Event::Pointer(Pointer::Wheel {
                notches,
                across: false,
                ..
            }) => {
                if !self.wheel(notches, clicks.wheel) {
                    reply = Pass;
                }
            }
            Event::Pointer(Pointer::Down {
                press: Press::Left,
                at,
                twice,
                held,
            }) => {
                self.focus(clock, true);
                if self.track().is_some_and(|r| r.contains(at)) {
                    self.bar(clock, at, Bar::Down);
                } else {
                    let third = self.double.take().is_some_and(|(p, t)| {
                        clock.now().saturating_sub(t) <= clicks.interval
                            && (at.x - p.x).abs() * 2. <= clicks.width
                            && (at.y - p.y).abs() * 2. <= clicks.height
                    });
                    let n = if twice {
                        self.double = Some((at, clock.now()));
                        2
                    } else if third {
                        3
                    } else {
                        1
                    };
                    self.press(at, n, held.shift)?;
                }
            }
            Event::Pointer(Pointer::Moved(at)) => {
                if self.drag.is_some() {
                    self.drag(at)?;
                } else {
                    self.bar(clock, at, Bar::Move);
                }
            }
            Event::Pointer(Pointer::Up {
                press: Press::Left,
                at,
            }) => {
                self.release();
                self.bar(clock, at, Bar::Release);
            }
            Event::Uncaptured => {
                self.release();
                self.bar(clock, Point::new(-1., -1.), Bar::Release);
            }
            Event::Beat => {
                if !self.tick_drag()? {
                    reply = Pass;
                }
            }
            _ => reply = Pass,
        }
        Ok(reply)
    }
}
