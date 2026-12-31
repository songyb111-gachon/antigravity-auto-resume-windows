//! Fixed-client, two-card top level. All slots are logical device pixels
//! until Tree makes the single mirror pass.
use crate::{
    Mode,
    sheet::Measures,
    window::{Action, TITLE, Window},
};
use car_platform::ui::{
    Colour, Pixels, Point, Rect,
    dpi::Dpi,
    frame::{Button as Command, Caption, Sizes, buttons},
    text::Setting,
    window::{Kind, Plan},
};
use car_ui::{
    access::{
        Key,
        kept::{Kept, Part},
    },
    chrome::{self, CaptionButton, Spoken},
    clock::Clock,
    controls::{
        self, Ability, By, Control, Input,
        button::{Button, Weight},
        choice::Group,
    },
    layout::{Flow, Measuring, Style},
    paint::Skin,
    theme::{self, Corner, Role, Theme, Token},
    tree::{Label, NodeId, Paint, Room, Tree, Widget},
};
use std::time::Duration;

struct Card;
impl Widget for Card {
    fn ground(&self, s: &Skin) -> Option<Colour> {
        Some(s.colour(Token::Card))
    }
    fn overhang(&self) -> f32 {
        static REACH: std::sync::LazyLock<f32> = std::sync::LazyLock::new(|| {
            ["light", "dark"]
                .into_iter()
                .flat_map(|name| car_brand::reach("card", Some(name), 1.).expect("card"))
                .max()
                .unwrap_or_default() as f32
                + 1.
        });
        *REACH
    }
    fn paint_lift(&self, p: &Paint<'_, '_>, r: Rect) {
        p.skin.card_lift(p.painter, r)
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        p.skin.card_face(p.painter, r);
        p.skin.accent_bar(
            p.painter,
            r,
            Corner::Card,
            p.skin.colour(Token::Accent),
            p.flow,
        )
    }
}
struct Version {
    name: String,
    number: String,
    edition: String,
}
impl Widget for Version {
    fn widths(&self, m: &Measuring<'_>) -> car_ui::layout::Widths {
        let main = Role::Body.style(m.text);
        let aside = theme::aside(main.size, m.text);
        let head = m.measure.extent(&self.number, &Setting::line(main));
        let (a, b) = car_ui::measure::padding(head.height, m.scale);
        let gap = m.measure.extent("x x", &Setting::line(main)).width
            - m.measure.extent("xx", &Setting::line(main)).width;
        let least = head.width
            + a
            + b
            + gap.max(1. / m.scale)
            + m.measure.extent(&self.edition, &Setting::line(aside)).width;
        car_ui::layout::Widths {
            least,
            ideal: least,
        }
    }
    fn height(&self, m: &Measuring<'_>, _: f32) -> f32 {
        m.measure.font_height(Role::Body.style(m.text))
    }
    fn ink(&self, s: &Skin) -> Option<Colour> {
        Some(s.colour(Token::Secondary))
    }

    fn name(&self) -> &str {
        &self.name
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        let main = Role::Body.style(p.text);
        let aside = theme::aside(main.size, p.text);
        let mut start = 0.;
        let mut base = 0.;
        let scale = p.painter.scale();
        for (index, (text, style)) in [(&self.number, main), (&self.edition, aside)]
            .into_iter()
            .enumerate()
        {
            let mut setting = Setting::line(style);
            let Ok(line) = p.setter.paragraph(text, &setting) else {
                return;
            };
            let extent = line.extent();
            let baseline = line.lines().first().map_or(extent.height, |l| l.baseline);
            if index == 0 {
                let (before, after) = car_ui::measure::padding(extent.height, scale);
                // The version is drawn LTR even in the mirrored header.
                start = if p.flow == Flow::RightToLeft {
                    after
                } else {
                    before
                };
                base = baseline;
            }
            setting.room = extent.width;
            let Ok(line) = p.setter.paragraph(text, &setting) else {
                return;
            };
            let at = p
                .flow
                .place(Rect::new(start, base - baseline, extent.width, r.h), r.w);
            p.painter.text(
                &line,
                Point::new(r.x + at.x, r.y + at.y),
                p.skin.colour(Token::Secondary),
            );
            // Like VersionLabel.Measure, measure an interior space. DirectWrite
            // omits a trailing space from the paragraph width.
            if index == 0 {
                let width = |s: &str| {
                    p.setter
                        .paragraph(s, &Setting::line(main))
                        .map_or(0., |line| line.extent().width)
                };
                let (before, after) = car_ui::measure::padding(extent.height, scale);
                start =
                    before + after + extent.width + (width("x x") - width("xx")).max(1. / scale);
            }
        }
    }
}
pub const COMMANDS: [Command; 3] = [Command::Minimise, Command::Maximise, Command::Close];
pub struct View {
    pub page: crate::Page,
    pub tree: Tree,
    pub room: Room,
    pub caption: Caption,
    pub commands: [NodeId; 3],
    pub actions: Vec<(Action, NodeId)>,
    pub body: NodeId,
    pub light: NodeId,
    pub bar: Option<NodeId>,
    pub choices: Option<Group>,
    pub list: Option<car_ui::combo::DropList>,
    pub inner: Pixels,
}
impl View {
    /// Group controls are bare Choices so W1 can update both when one
    /// is chosen. Give them the same spoken roles as other controls.
    pub fn read<'a>(
        &'a self,
        w: &Window,
        c: &Clock,
    ) -> (Vec<car_ui::access::Node<'a>>, Option<car_ui::access::Key>) {
        use car_ui::access::{self, Chosen, Focus, Role};
        let (mut nodes, mut focus) = access::read(&self.tree, c, TITLE, self.focus(w));
        for n in &mut nodes {
            let id = NodeId::of(n.key);
            if let Some(choice) = self.tree.get::<controls::choice::Choice>(id) {
                let said = choice.access();
                n.said.role = Role::Radio;
                n.said.help = said.help.into();
                n.said.press = Some(access::Press);
                n.said.chosen = Some(if choice.is_chosen() {
                    Chosen::Yes
                } else {
                    Chosen::No
                });
                if said.tab_stop {
                    n.said.focus = Focus::Can
                }
            }
            if Some(id) == self.bar {
                let at = (w.bar.shown(c) * 100.).round_ties_even();
                n.said.help = format!("{at}%").into();
                n.said.value = access::Value::Range {
                    at,
                    least: 0.,
                    most: 100.,
                    step: 1.,
                    edit: access::Edit::ReadOnly,
                };
            }
        }
        // Each status mark follows its label on the sheet. As in
        // ListSteps, the name also carries the state as its description.
        for index in 1..nodes.len() {
            let id = NodeId::of(nodes[index].key);
            if self.tree.get::<Spoken<controls::step::Step>>(id).is_some() {
                nodes[index].said.role = Role::Image;
                nodes[index - 1].said.help = nodes[index].said.name.clone();
            }
        }
        self.read_list(c, &mut nodes, &mut focus);
        (nodes, focus)
    }
    /// `read`, with the keys a client is told: a control goes on through every rebuild of its page, and the two buttons
    /// that stand on more than one page through those too. What a request for any other names is gone with its page.
    pub fn published<'a>(
        &'a self,
        w: &Window,
        c: &Clock,
        kept: &mut Kept,
    ) -> (Vec<car_ui::access::Node<'a>>, Option<Key>) {
        let (mut nodes, mut focus) = self.read(w, c);
        kept.tell(&mut nodes, &mut focus, |id| match self.action(id) {
            Some(a @ (Action::Cancel | Action::Back)) => Part::Control(format!("{a:?}")),
            Some(a) => Part::Control(format!("{:?} {a:?}", self.page)),
            None if self.tree.holder(id) == Some(self.body) => {
                Part::Page(format!("{:?}", self.page))
            }
            None => Part::Window,
        });
        (nodes, focus)
    }
    /// What a request is for now.
    pub fn asked(&self, w: &Window, c: &Clock, kept: &mut Kept, key: Key) -> Option<Key> {
        // The page may have been built anew since the client was last told of it.
        self.published(w, c, kept);
        if crate::language::item(key).is_none() {
            return kept.node(key).map(NodeId::key);
        }
        self.node(Action::Language)
            .filter(|&id| {
                self.tree
                    .get::<car_ui::combo::Combo>(id)
                    .is_some_and(car_ui::combo::Combo::is_open)
            })
            .map(|_| key)
    }
    pub fn node(&self, a: Action) -> Option<NodeId> {
        self.actions.iter().find(|p| p.0 == a).map(|p| p.1)
    }
    pub fn focus(&self, w: &Window) -> Option<NodeId> {
        w.focus.and_then(|a| self.node(a))
    }
    pub fn plan(&self, theme: &Theme, work: Pixels) -> Plan<'static> {
        self.plan_for(theme, work, None)
    }
    pub(crate) fn plan_for<'a>(
        &self,
        theme: &Theme,
        work: Pixels,
        owner: Option<&'a car_platform::ui::window::Window>,
    ) -> Plan<'a> {
        let Room {
            width,
            height,
            scale,
            ..
        } = self.room;
        Plan {
            kind: Kind::Installer { owner },
            title: TITLE,
            at: Pixels::new(
                work.x + (work.w - width) / 2,
                work.y + (work.h - height) / 2,
                width,
                height,
            ),
            sizes: Sizes::new((width as f32 / scale, height as f32 / scale), (0., 0.)),
            framed: Some(chrome::framed(theme)),
        }
    }
}
struct Mount {
    tree: Tree,
    slots: Vec<(NodeId, Pixels)>,
}
impl Mount {
    fn put(&mut self, holder: NodeId, rect: Pixels, w: Box<dyn Widget>) -> NodeId {
        let id = self
            .tree
            .add(holder, Style::default(), Some(w))
            .expect("parent on this sheet");
        self.slots.push((id, rect));
        id
    }
}
pub struct Layout<'a> {
    pub measure: Measuring<'a>,
    pub flow: Flow,
    pub theme: &'a Theme,
    /// The working height in pixels. Zero for an unconstrained still.
    pub work_height: i32,
    /// In the live window these come from Window::word.
    pub commands: [String; 3],
}
impl Layout<'_> {
    pub fn build(&self, w: &Window) -> View {
        let m = self.measure;
        m.measure.set_scale(m.scale);
        let px = |n: i32| (n as f32 * m.scale).round_ties_even() as i32;
        let pad = px(16);
        let width = px(600);
        let metrics = Measures {
            m,
            flow: self.flow,
            width: width - 4 * pad,
        };
        let h1 = metrics.line(Role::Display);
        let h2 = metrics.line(Role::Body);
        let lines = h1 + h2 + px(2);
        let head = lines.max(px(28)) + px(32);
        let sheet = metrics.sheet(w, w.page);
        let mut tallest = sheet.least();
        for &page in w.flow.pages() {
            if page != w.page {
                tallest = tallest.max(metrics.sheet(w, page).least())
            }
        }
        let button_h = px(car_brand::checkbox::LAYOUT.at("button_height").f() as i32);
        let needed = 4 * pad + head + px(32) + tallest + button_h;
        let floor = if self.work_height > 0 {
            px(600).min(self.work_height)
        } else {
            px(600)
        };
        let height = needed.max(floor);
        let room = Room {
            width,
            height,
            scale: m.scale,
            flow: self.flow,
        };
        let mut mount = Mount {
            tree: Tree::new(Style::default(), None),
            slots: vec![],
        };
        let root = mount.tree.root();
        let card = Pixels::new(pad, pad, width - 2 * pad, head);
        let header = mount.put(root, card, Box::new(Card));
        let dpi = Dpi::new((m.scale * 96.).round() as u32);
        let mut caption = chrome::header(card, dpi, self.flow, [h1, h2]).caption;
        if let Some(button) = &mut caption.maximise {
            button.on = false
        }
        let at = buttons::places(&COMMANDS, card, false, dpi);
        let keep = (width - 2 * pad - at[0].1.x + px(8)).max(0);
        let column =
            px(28).max(2 * (car_ui::light::extent(m.scale) * m.scale).round() as i32 + px(12));
        let x = 2 * pad + column + px(8);
        let top = 2 * pad + (head - 2 * pad - lines).max(0) / 2;
        let length = width - 2 * pad - x - keep;
        let light = mount.put(
            header,
            Pixels::new(2 * pad, 2 * pad, column, head - 2 * pad),
            Box::new(Spoken(w.light.clone())),
        );
        mount.put(
            header,
            Pixels::new(x, top, length, h1),
            Box::new(Label::new(TITLE, Role::Display, Token::Ink).one_line()),
        );
        let mut number = w.flow.facts.version.clone();
        if !number.is_empty() {
            number.insert(0, 'v')
        }
        let edition = w.words.say(w.flow.facts.edition.key());
        let name = format!("{number} {edition}");
        mount.put(
            header,
            Pixels::new(x, top + h1 + px(2), length, h2),
            Box::new(Version {
                name,
                number,
                edition,
            }),
        );
        let arrived = Clock::at_moment(Duration::ZERO);
        let commands = std::array::from_fn(|i| {
            let mut button = CaptionButton::new(COMMANDS[i], &self.commands[i], self.theme);
            if i == 1 {
                button.set_ability(&arrived, Ability::Off);
            }
            mount.put(header, at[i].1, Box::new(button))
        });
        let buttons_top = height - pad - button_h;
        let body_top = pad + head + pad;
        let body = mount.put(
            root,
            Pixels::new(pad, body_top, width - 2 * pad, buttons_top - pad - body_top),
            Box::new(Card),
        );
        let inner = Pixels::new(
            2 * pad,
            body_top + pad,
            metrics.width,
            buttons_top - body_top - 3 * pad,
        );
        let mut actions = vec![];
        let mut radio = vec![];
        let mut bar = None;
        for cell in sheet.place(inner) {
            let is_bar = cell.widget.as_ref().type_id()
                == std::any::TypeId::of::<Spoken<controls::progress::Progress>>();
            let id = mount.put(body, cell.rect, cell.widget);
            if is_bar {
                bar = Some(id)
            }
            if let Some(a) = cell.action {
                actions.push((a, id));
                if matches!(a, Action::Repair | Action::Remove) {
                    radio.push(id)
                }
            }
        }
        let choices = (!radio.is_empty()).then(|| {
            Group::new(
                &mut mount.tree,
                &arrived,
                radio,
                Some(usize::from(w.flow.mode == Mode::Uninstall)),
            )
        });
        let mut right = width - pad;
        let mut buttons = vec![];
        for (action, text) in w.buttons() {
            let mut b = Button::new(
                text,
                if action == Action::Forward {
                    Weight::Primary
                } else {
                    Weight::Plain
                },
            );
            if !w.enabled(action) {
                b.set_ability(&arrived, Ability::Off);
            }
            let wide = px(112).max(m.up(b.widths(&m).ideal));
            let tall = button_h.max(m.up(b.height(&m, wide as f32 / m.scale)));
            let rect = Pixels::new(right - wide, buttons_top, wide, tall);
            buttons.push((action, rect, b));
            right -= wide + px(9);
        }
        for (action, rect, b) in buttons.into_iter().rev() {
            let id = mount.put(root, rect, Box::new(Spoken(b)));
            actions.push((action, id));
        }
        mount.tree.arrange_slots(room, m, &mount.slots);
        caption.solid.push(mount.tree.pixels(body));
        for &(_, id) in &actions {
            caption.solid.push(mount.tree.pixels(id))
        }
        caption.mirrored = self.flow == Flow::RightToLeft;
        for (placed, id) in [
            &mut caption.minimise,
            &mut caption.maximise,
            &mut caption.close,
        ]
        .into_iter()
        .zip(commands)
        {
            if let Some(p) = placed {
                p.at = mount.tree.pixels(id)
            }
        }
        let mut v = View {
            page: w.page,
            tree: mount.tree,
            room,
            caption,
            commands,
            actions,
            light,
            body,
            bar,
            choices,
            list: None,
            inner,
        };
        v.list = v.measure_list(m);
        if let Some(a) = w.focus {
            v.input(
                a,
                &arrived,
                Input::Focus(if w.cues { By::Keyboard } else { By::Pointer }),
            );
        }
        v
    }
}
