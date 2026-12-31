//! Snapshot the field before tracking. Neither a tree borrow nor a clipboard
//! lock survives into the nested message pump.
use super::*;
use crate::{
    controls::{Where, number::Number},
    edit::Editor,
    list::providers::{Part, Providers},
    paint::Skin,
    theme::{TextSize, Theme},
    tree::{Change, NodeId, Room, Tree},
};
use car_platform::ui::{
    Colour, Drawing, Drawn,
    clipboard::{Clipboard, System},
    edge::layer::Picture,
    r#loop::{self as events, Going, Until},
    painter::{Bitmap, Ground},
    popup,
    screen::Screens,
    text::{Reading, Typesetter},
    tray::layer::{Input as Message, Kind, Layer},
    window::Window,
};
use std::time::Instant;

fn key(n: u32) -> Option<Key> {
    Some(match n {
        0x20 => Key::Space,
        0x0d => Key::Enter,
        0x1b => Key::Escape,
        0x23 => Key::End,
        0x24 => Key::Home,
        0x25 => Key::Left,
        0x26 => Key::Up,
        0x27 => Key::Right,
        0x28 => Key::Down,
        _ => return None,
    })
}
impl Menu {
    pub fn layer_input(&mut self, at: Where<'_>, event: Message) -> Reply {
        let clock = at.clock;
        let s = at.scale;
        let pos = |(x, y): (i32, i32)| Point::new((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
        match event {
            Message::Letter(c) => self.mnemonic(clock, c),
            Message::Key(n) => key(n).map_or(Reply::Pass, |k| self.handle(at, Input::KeyDown(k))),
            Message::Move(p) => self.handle(at, Input::Move(pos(p))),
            Message::Leave => self.handle(at, Input::Leave),
            Message::Button { point, right, down } => {
                if down && !self.tray {
                    clock.hide_focus.set(true);
                }
                self.button(at, pos(point), right, down)
            }
            _ => Reply::Pass,
        }
    }
}

pub fn change(tree: &mut Tree, id: NodeId, mut f: impl FnMut(&mut Editor) -> Option<Change>) {
    if tree.get::<Editor>(id).is_some() {
        tree.change::<Editor>(id, f)
    } else {
        tree.change::<Number>(id, |n| f(n.editor()))
    }
}
pub fn apply(tree: &mut Tree, id: NodeId, action: edit::Action, owner: isize) {
    change(tree, id, |e| {
        e.run(action, &mut System(owner)).then_some(Change::Look)
    });
}

pub struct FieldMenu {
    items: Vec<Item>,
    anchor: Point,
    keyboard: bool,
    room: Room,
}
impl FieldMenu {
    pub fn new(e: &Editor, mouse: Option<Point>, room: Room, paste: bool) -> Drawn<Self> {
        Ok(Self {
            items: editor(e.menu(paste)),
            anchor: e.menu_at(mouse)?,
            keyboard: mouse.is_none(),
            room,
        })
    }
    pub fn from_tree(
        tree: &mut Tree,
        id: NodeId,
        mouse: Option<Point>,
        room: Room,
        owner: isize,
    ) -> Option<Self> {
        let mut request = None;
        change(tree, id, |e| {
            request = Self::new(e, mouse, room, System(owner).available()).ok();
            None
        });
        request
    }
    fn build(self, m: &Measuring<'_>) -> Menu {
        let shortcut = self
            .items
            .iter()
            .map(|item| {
                Words::new(&item.shortcut, Role::Body, Align::End, Margin::Kept)
                    .line(m, Role::Body)
                    .width
            })
            .fold(0., f32::max);
        Menu::new(
            "",
            self.items,
            Metrics {
                line: m.measure.font_height(Role::Body.style(m.text)),
                separator: 7.,
                check: 24.,
                arrow: 16.,
                shortcut: shortcut + exact(12., m.scale),
            },
        )
    }
    pub fn track(
        self,
        w: &Window,
        theme: &Theme,
        locale: &str,
        clock: Clock,
    ) -> Drawn<Option<edit::Action>> {
        let drawing = Drawing::new()?;
        let Room {
            scale,
            flow,
            width,
            height,
        } = self.room;
        let rtl = flow == Flow::RightToLeft;
        let setter = Typesetter::new(
            &drawing,
            locale,
            if rtl {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        let m = Measuring {
            measure: &setter,
            text: TextSize::default(),
            scale,
        };
        let (x, y) = popup::origin(w);
        let pointer = (
            x + (self.anchor.x * scale).round() as i32,
            y + (self.anchor.y * scale).round() as i32,
        );
        let owner = Pixels::new(x, y, width, height);
        let work = Screens::now()
            .of(Pixels::new(pointer.0, pointer.1, 1, 1))
            .map_or(owner, |s| s.work);
        let keyboard = self.keyboard;
        let mut menu = self.build(&m);
        let wide = menu.widths(&m).ideal;
        let card = place(
            pointer,
            (m.up(wide), m.up(menu.height(&m, wide))),
            owner,
            work,
            rtl,
        );
        if menu.uses_native(theme.is_contrast()) {
            let at = (card.x + if rtl { card.w } else { 0 }, card.y);
            return Ok(command(menu.native(w, at, flow)));
        }
        let skin = Skin::new(&drawing, theme.clone());
        menu.show(&clock, keyboard);
        let pad = m.up(34.);
        let size = (card.w + 2 * pad, card.h + 2 * pad);
        let rect = Rect::new(
            pad as f32 / scale,
            pad as f32 / scale,
            card.w as f32 / scale,
            card.h as f32 / scale,
        );
        let at = || Where {
            clock: &clock,
            flow,
            scale,
            rect,
        };
        let mut picture = Picture::new(size)?;
        let mut image = Bitmap::new(&drawing, size.0 as u32, size.1 as u32, scale, Ground::Clear)?;
        let layer = Layer::new(Kind::Menu, "", locale, true)?;
        let mut providers = Providers::default();
        let start = Instant::now();
        let mut answer = None;
        loop {
            clock.tick(start.elapsed());
            let (alpha, rise) = menu.frame(&clock, scale);
            if !menu.is_open() && alpha == 0 {
                break;
            }
            image.draw(|p| {
                p.clear(Colour::default());
                menu.paint(
                    &Paint {
                        painter: p,
                        skin: &skin,
                        setter: &setter,
                        clock: &clock,
                        flow,
                        text: m.text,
                        ground: skin.colour(Token::Canvas),
                    },
                    rect,
                );
            })?;
            picture.bytes().copy_from_slice(&image.pixels()?);
            let (nodes, focus) = providers.standalone(&menu, at());
            layer.update(nodes, focus);
            layer.body(Pixels::new(card.x, card.y + rise, card.w, card.h));
            layer.show(&picture, (card.x - pad, card.y - pad + rise), alpha)?;
            if menu.is_open() && alpha == 255 {
                events::rest(Until::Message);
            } else {
                events::rest(Until::Frame(&[]));
            }
            if let Going::Over(code) = events::pump() {
                events::stop(code);
                return Ok(None);
            }
            clock.tick(start.elapsed());
            let mut replies = Vec::new();
            for event in layer.take() {
                if matches!(
                    event,
                    Message::Dismiss
                        | Message::Lost { .. }
                        | Message::Settings
                        | Message::Hide
                        | Message::Key(9)
                ) {
                    menu.close(&clock);
                } else {
                    replies.push(menu.layer_input(at(), event))
                }
            }
            for req in layer.requests() {
                if let Some((_, Part::Item(i))) = providers.target(req.key) {
                    replies.push(menu.perform(&clock, *i, req.act))
                }
            }
            for reply in replies {
                if let Reply::Run(action) = reply {
                    answer = command(Some(action))
                }
            }
            if !menu.is_open() {
                layer.closing(true)
            }
        }
        Ok(answer)
    }
}
fn command(action: Option<Action>) -> Option<edit::Action> {
    match action {
        Some(Action::Edit(a)) => Some(a),
        _ => None,
    }
}
fn place((x, y): (i32, i32), (w, h): (i32, i32), owner: Pixels, work: Pixels, rtl: bool) -> Pixels {
    let below = owner.y + owner.h - y;
    let above = y - owner.y;
    let up = h > below && (h <= above || above > below);
    let x = if rtl { x - w } else { x };
    let y = if up { y - h } else { y };
    Pixels::new(
        x.min(work.x + work.w - w).max(work.x),
        y.min(work.y + work.h - h).max(work.y),
        w,
        h,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        clock::Motion,
        controls::number::Bounds,
        edit::{Field, Kind as FieldKind, TextField},
    };
    #[test]
    fn ledger_edit_place() {
        for percent in [100, 150, 200] {
            let px = |n| n * percent / 100;
            let owner = Pixels::new(0, 0, px(1000), px(600));
            let work = Pixels::new(0, 0, px(1200), px(800));
            for (y, height, top) in [
                (100, 200, 100),
                (450, 200, 250),
                (590, 200, 390),
                (300, 400, 300),
                (300, 280, 300),
                (280, 200, 280),
            ] {
                assert_eq!(
                    place((px(80), px(y)), (px(140), px(height)), owner, work, false),
                    Pixels::new(px(80), px(top), px(140), px(height))
                );
            }
        }
        let owner = Pixels::new(20, 100, 400, 300);
        let work = Pixels::new(0, 0, 800, 700);
        assert_eq!(
            place((300, 380), (140, 200), owner, work, false),
            Pixels::new(300, 180, 140, 200)
        );
        assert_eq!(
            place((300, 250), (140, 200), owner, work, true),
            Pixels::new(160, 250, 140, 200)
        );
        assert_eq!(
            place((20, 251), (140, 260), owner, work, true),
            Pixels::new(0, 0, 140, 260)
        );
        assert_eq!(
            place((780, 200), (140, 200), owner, work, false),
            Pixels::new(660, 200, 140, 200)
        );
    }
    #[test]
    fn ledger_edit_tree() {
        let room = Room {
            width: 500,
            height: 400,
            scale: 1.,
            flow: Flow::LeftToRight,
        };
        let mut log = Editor::new(Field::new(FieldKind::Log, ""));
        log.load("abc");
        log.select(0, 3);
        let drawing = Drawing::new().unwrap();
        let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
        let m = Measuring {
            measure: &setter,
            text: TextSize::default(),
            scale: 1.,
        };
        let req = FieldMenu::new(&log, None, room, false).unwrap();
        assert!(req.keyboard);
        let mut menu = req.build(&m);
        assert!(!menu.uses_native(false) && menu.uses_native(true));
        let owner = Clock::new(Motion::Nothing);
        let clock = owner.for_menu();
        let at = Where {
            rect: Rect::new(0., 0., 200., 240.),
            clock: &clock,
            scale: 1.,
            flow: room.flow,
        };
        menu.show(&clock, true);
        let mut p = Providers::default();
        let (nodes, focus) = p.standalone(&menu, at);
        assert_eq!(nodes.len(), 9);
        assert_eq!(nodes[2].said.role, access::Role::Separator);
        assert_eq!(nodes[7].said.role, access::Role::Separator);
        assert_eq!(nodes[3].said.ready, access::Ready::No);
        assert_eq!(focus, Some(nodes[4].key));
        assert_eq!(p.target(nodes[4].key).unwrap().1, &Part::Item(3));
        assert_eq!(
            menu.layer_input(at, Message::Key(13)),
            Reply::Run(Action::Edit(edit::Action::Copy))
        );
        menu.show(&clock, true);
        assert!(!owner.hide_focus.get());
        menu.layer_input(
            at,
            Message::Button {
                point: (5, 5),
                right: true,
                down: true,
            },
        );
        assert!(owner.hide_focus.get());
        let number = Number::new(
            "count",
            12,
            Bounds {
                least: 1,
                most: 100,
                step: 1,
            },
        );
        let mut tree = Tree::new(Default::default(), Some(Box::new(number)));
        let id = tree.root();
        let point = Point::new(17., 22.);
        let req = FieldMenu::from_tree(&mut tree, id, Some(point), room, 0).unwrap();
        assert_eq!(req.anchor, point);
        assert!(!req.keyboard);
        apply(&mut tree, id, edit::Action::All, 0);
        change(&mut tree, id, |e| {
            assert_eq!(e.selection().range(), 0..2);
            None
        });
    }
}
