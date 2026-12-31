//! Virtual children of a list and the two pop-out trees. Build only in
//! Access's read callback. Keep one Providers per window, including while
//! nobody listens. Resolve children here before access::perform.
use super::{Clock, Event, List, Rect, Where, Widget};
use crate::{
    access::kept::Kept,
    access::{
        self, Act, Checked, Chosen, Focus, Key, Node, Opened, Press, Ready, Role, Said, Scroll,
        Step,
    },
    combo::Combo,
    menu::Menu,
    scroll::Extents,
    tree::{NodeId, Tree},
};
use car_platform::ui::{Pixels, frame::Bounds};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Heading(usize),
    Row(String),
    Cell(String, usize),
    Item(usize),
    Menu(usize),
    Entry(usize, usize),
    Drop,
    Choice(usize),
}
/// The visible row label appended to the accessible name of its buttons.
/// A row can keep short button captions even when names must stand alone.
pub struct ButtonContext(pub String);
impl Widget for ButtonContext {}

#[derive(Default)]
pub struct Providers {
    next: u64,
    routes: HashMap<Key, Told>,
    old: HashMap<Told, Key>,
    /// Origin of the owner client area in device pixels on the screen.
    pub screen: (i32, i32),
    requested: HashMap<Key, String>,
    requested_choice: HashMap<Key, usize>,
    popups: HashMap<Key, Role>,
    /// What of the owner tree is a page's own, and which page. The rest is the window's.
    pub page: Option<(NodeId, String)>,
    kept: Kept,
}
pub use car_platform::ui::access::Popup as Notice;
/// A virtual child as it was told of: what holds it, where it stands there, and which one of those that can stand there it
/// is - the opening of a menu, the value of a choice. Another one in the same place is another element.
type Told = (Key, Part, String);
// The isolated reader and the owner may be queried in either order.
const ISOLATED: Key = Key(u64::MAX);
fn pixels(r: Rect, s: f32) -> Pixels {
    let [x, y, w, h] = [r.x, r.y, r.w, r.h].map(|d| (d * s).round() as i32);
    Pixels::new(x, y, w, h)
}
fn node<'a>(key: Key, parent: Key, said: Said<'a>, at: Pixels, clip: Pixels) -> Node<'a> {
    let shown = at.common(clip);
    Node {
        key,
        parent: Some(parent),
        said,
        at,
        shown: if shown.w <= 0 || shown.h <= 0 {
            Pixels::default()
        } else {
            shown
        },
        scroll: None,
    }
}
fn scroll(e: Extents, offset: i32) -> Option<Scroll> {
    e.overflows().then(|| Scroll {
        at: f64::from(offset) / f64::from(e.range()),
        view: f64::from(e.viewport) / f64::from(e.extent),
    })
}
fn choice(text: &str, chosen: bool) -> Said<'_> {
    Said {
        focus: Focus::Can,
        chosen: Some(if chosen { Chosen::Yes } else { Chosen::No }),
        ..Said::new(Role::Row, text)
    }
}

impl Providers {
    /// Return transitions once, including on the last update (empty nodes).
    /// The host delivers close while the corresponding provider is still alive.
    pub fn notices(&mut self, nodes: &[Node<'_>]) -> Vec<Notice> {
        let mut events = vec![];
        let mut now = HashMap::new();
        for n in nodes {
            let event = match n.said.role {
                Role::Tip => Notice::TipOpened(n.key),
                Role::Menu => Notice::MenuOpened(n.key),
                _ => continue,
            };
            if self.popups.get(&n.key) != Some(&n.said.role) {
                events.push(event)
            }
            now.insert(n.key, n.said.role);
        }
        for (&k, &role) in &self.popups {
            if now.get(&k) != Some(&role) {
                events.push(if role == Role::Tip {
                    Notice::TipClosed(k)
                } else {
                    Notice::MenuClosed(k)
                })
            }
        }
        self.popups = now;
        events
    }
    /// Publish once per update. Supply an empty tree before hiding the window.
    pub fn publish(&mut self, access: &access::Access, nodes: &[Node<'_>], focus: Option<Key>) {
        let events = self.notices(nodes);
        for &e in &events {
            if matches!(e, Notice::MenuClosed(_) | Notice::TipClosed(_)) {
                access.popup(e, &[], None)
            }
        }
        access.update(|| (nodes.iter().cloned(), focus));
        for e in events {
            if matches!(e, Notice::MenuOpened(_) | Notice::TipOpened(_)) {
                access.popup(e, nodes, focus)
            }
        }
    }
    pub fn request_row(&mut self, owner: Key, id: impl Into<String>) {
        self.requested.insert(owner, id.into());
    }
    pub fn request_choice(&mut self, owner: Key, i: usize) {
        self.requested_choice.insert(owner, i);
    }
    fn begin(&mut self, isolated: bool) {
        self.old.clear();
        self.old.extend(
            self.routes
                .extract_if(|_, (owner, ..)| (*owner == ISOLATED) == isolated)
                .map(|(k, (owner, part, which))| {
                    let part = match part {
                        Part::Choice(_) => Part::Choice(0),
                        part => part,
                    };
                    ((owner, part, which), k)
                }),
        );
    }
    fn key(&mut self, owner: Key, part: Part) -> Key {
        self.key_of(owner, part, String::new())
    }
    fn key_of(&mut self, owner: Key, part: Part, which: String) -> Key {
        // Where a choice stands may change while it is the same one.
        let was = match part {
            Part::Choice(_) => (owner, Part::Choice(0), which),
            _ => (owner, part.clone(), which),
        };
        let key = self.old.remove(&was).unwrap_or_else(|| {
            // Low word u32::MAX cannot name an allocated tree slot.
            self.next += 1;
            Key((self.next << 32) | u64::from(u32::MAX))
        });
        self.routes.insert(key, (owner, part, was.2));
        key
    }
    /// The owner's own key, and which part of it.
    pub fn target(&self, key: Key) -> Option<(Key, &Part)> {
        self.routes.get(&key).map(|(owner, part, _)| {
            let own = self.kept.node(*owner).map_or(*owner, NodeId::key);
            (own, part)
        })
    }
    /// The node of the owner tree a key was told for.
    pub fn node(&self, key: Key) -> Option<NodeId> {
        self.kept.node(key)
    }
    /// access::read with virtual rows appended after their parent nodes.
    pub fn read<'a>(
        &mut self,
        tree: &'a Tree,
        clock: &Clock,
        title: &'a str,
        focus: Option<NodeId>,
        flow: crate::layout::Flow,
    ) -> (Vec<Node<'a>>, Option<Key>) {
        self.begin(false);
        let (mut nodes, mut focused) = access::read(tree, clock, title, focus);
        // Whose row a button is of is part of what it is: the same words on another row are another button.
        for n in &mut nodes {
            if n.said.role != Role::Button {
                continue;
            }
            let Some(row) = tree.holder(NodeId::of(n.key)) else {
                continue;
            };
            if let Some(context) = tree.get::<ButtonContext>(row) {
                n.said.name = format!("{} {}", n.said.name, context.0).into();
            }
        }
        let page = self.page.as_ref();
        self.kept.tell(&mut nodes, &mut focused, |id| {
            let inside = |top| {
                std::iter::successors(Some(id), |id| tree.holder(*id)).any(|holder| holder == top)
            };
            let page = page.filter(|(top, _)| inside(*top)).map(|p| p.1.clone());
            match (tree.whose(id), page) {
                (whose, page) if !whose.is_empty() => access::kept::Part::Of(whose, page),
                (_, Some(name)) => access::kept::Part::Page(name),
                _ => access::kept::Part::Window,
            }
        });
        let scale = tree.scale();
        for index in 0..nodes.len() {
            let owner = nodes[index].key;
            let Some(id) = self.kept.node(owner) else {
                continue;
            };
            let at = Where {
                clock,
                scale,
                rect: tree.rect(id),
                flow,
            };
            let clip = nodes[index].shown;
            if let Some(list) = tree.get::<List>(id) {
                let v = list.view(at);
                let bar = &list.bars.borrow()[0];
                nodes[index].scroll = scroll(bar.extents(), bar.offset(clock));
                let body = pixels(v.body, scale).common(clip);
                let header = Pixels::new(body.x, clip.y, body.w, clip.h);
                for (j, (col, &head)) in list.columns.iter().zip(&v.heads).enumerate() {
                    let key = self.key(owner, Part::Heading(j));
                    let mut said = Said::new(Role::Text, &col.title);
                    if j < list.sort_limit {
                        said.press = Some(Press);
                    }
                    if list.sortable && j < list.sort_limit {
                        said.focus = Focus::Can;
                        if focus == Some(id) && list.heading_focus == Some(j) {
                            focused = Some(key);
                        }
                        let status = match col.descending {
                            Some(false) => "sort.ascending",
                            Some(true) => "sort.descending",
                            None if list.columns.iter().any(|c| c.descending.is_some()) => "",
                            None => "sort.default",
                        };
                        if !status.is_empty() {
                            said.item_status = car_words::l10n::text(status, &list.locale, &[])
                                .unwrap_or_default()
                                .into();
                        }
                    }
                    nodes.push(node(key, owner, said, pixels(head, scale), header))
                }
                if list.wait.waiting() {
                    continue;
                }
                let requested = self
                    .requested
                    .remove(&owner)
                    .and_then(|k| list.index.get(&k).copied());
                let mut rows: Vec<_> = v
                    .rows()
                    .take_while(|&i| i < list.rows.len())
                    .chain(
                        [list.selected, list.focused, requested]
                            .into_iter()
                            .flatten(),
                    )
                    .collect();
                rows.sort_unstable();
                rows.dedup();
                for i in rows {
                    let row = &list.rows[i];
                    let key = self.key(owner, Part::Row(row.key.clone()));
                    let selected = list.selected == Some(i);
                    if list.heading_focus.is_none() && list.focused == Some(i) && focus == Some(id)
                    {
                        focused = Some(key)
                    }
                    let mut said = choice(row.first(), selected);
                    said.ready = nodes[index].said.ready;
                    said.place = Some((i, list.rows.len()));
                    said.press = Some(Press);
                    let visible = v.rows().contains(&i);
                    let bounds = |r| {
                        if visible {
                            pixels(v.cell(i, r), scale)
                        } else {
                            Pixels::default()
                        }
                    };
                    nodes.push(node(key, owner, said, bounds(v.body), body));
                    for (j, (col, &head)) in list.columns.iter().zip(&v.heads).enumerate() {
                        let mut said =
                            Said::new(Role::Text, row.cells.get(j).map_or("", String::as_str));
                        said.help = col.title.as_str().into();
                        if col.switch
                            && let Some(on) = row.switch
                        {
                            said.role = Role::Switch;
                            said.name = col.title.as_str().into();
                            said.help = row.first().into();
                            said.checked = Some(if on { Checked::On } else { Checked::Off });
                            if !list.switches[&row.key].press.is_ready() {
                                said.ready = Ready::No
                            }
                        }
                        let cell = self.key(owner, Part::Cell(row.key.clone(), j));
                        nodes.push(node(cell, key, said, bounds(head), body));
                    }
                }
            } else if let Some(c) = tree.get::<Combo>(id) {
                let origin = c.position().map_or((0, 0), |d| {
                    (
                        d.card.x - self.screen.0,
                        d.card.y - self.screen.1 + c.frame(clock).1,
                    )
                });
                let picked = self.append(&mut nodes, owner, c, clock, origin);
                if focus == Some(id) && picked.is_some() {
                    focused = picked
                }
            } else if let Some(menu) = tree.get::<Menu>(id) {
                self.menu_entries(menu, at, owner, None, clip, &mut nodes, &mut focused);
            } else if let Some(c) = tree.widget(id).and_then(Widget::combo) {
                let c = c.borrow();
                let origin = c
                    .position()
                    .map_or((0, 0), |p| (p.card.x, p.card.y + c.frame(clock).1));
                let mut entries = vec![];
                let selected = self.append(&mut entries, owner, &c, clock, origin);
                if focus == Some(id) && selected.is_some() {
                    focused = selected
                }
                nodes.extend(entries.into_iter().map(|n| Node {
                    said: n.said.into_owned(),
                    ..n
                }));
            }
        }
        let root = nodes[0].key;
        // A silent layer contributes just its open menus. No second
        // accessible tree is attached to the non-activating picture.
        tree.walk(|seen| {
            let Some(widget) = seen.widget else { return };
            let owner = seen.id.key();
            let mut depth = 0;
            // What holds a menu is told by the key it is known by, which outlives the tree it stands in.
            let mut parent = root;
            widget.menus(&mut |menu, rect| {
                let root = self.key_of(owner, Part::Menu(depth), menu.opening().to_string());
                let rect = rect.moved(0., menu.frame(clock, scale).1 as f32 / scale);
                let clip = pixels(rect, scale);
                nodes.push(node(root, parent, Said::new(Role::Menu, ""), clip, clip));
                self.menu_entries(
                    menu,
                    Where {
                        clock,
                        rect,
                        scale,
                        flow,
                    },
                    owner,
                    Some((root, depth)),
                    clip,
                    &mut nodes,
                    &mut focused,
                );
                depth += 1;
                parent = root;
            });
        });
        self.old.clear();
        (nodes, focused)
    }
    /// A menu in its own HWND uses the same item identities and semantics
    /// as one projected through its owner.
    pub(crate) fn standalone(
        &mut self,
        menu: &Menu,
        at: Where<'_>,
    ) -> (Vec<Node<'static>>, Option<Key>) {
        self.begin(true);
        let clip = pixels(at.rect, at.scale);
        let mut root = node(ISOLATED, ISOLATED, menu.said().into_owned(), clip, clip);
        root.parent = None;
        let mut nodes = vec![root];
        let mut focus = None;
        self.menu_entries(menu, at, ISOLATED, None, clip, &mut nodes, &mut focus);
        (nodes, focus)
    }

    #[allow(clippy::too_many_arguments)]
    fn menu_entries(
        &mut self,
        menu: &Menu,
        at: Where<'_>,
        owner: Key,
        layer: Option<(Key, usize)>,
        clip: Pixels,
        nodes: &mut Vec<Node<'_>>,
        focused: &mut Option<Key>,
    ) {
        let scale = at.scale;
        for (i, (item, r)) in menu
            .items()
            .iter()
            .zip(menu.rows(at.rect, scale))
            .enumerate()
        {
            let mut said = Said::new(
                if item.is_rule() {
                    Role::Separator
                } else {
                    Role::MenuItem
                },
                &item.label,
            );
            said.help = item.shortcut.as_str().into();
            if item.usable() {
                said.focus = Focus::Can;
                said.press = Some(Press)
            } else if !item.is_rule() {
                said.ready = Ready::No
            }
            if item.marked {
                said.checked = Some(Checked::On)
            }
            if !item.children.is_empty() {
                said.opened = Some(if menu.child() == Some(i) {
                    Opened::Open
                } else {
                    Opened::Closed
                })
            }
            let key = self.key_of(
                owner,
                layer.map_or(Part::Item(i), |(_, level)| Part::Entry(level, i)),
                menu.opening().to_string(),
            );
            if menu.current() == Some(i) {
                *focused = Some(key)
            }
            nodes.push(node(
                key,
                layer.map_or(owner, |(k, _)| k),
                said.into_owned(),
                pixels(r, scale),
                clip,
            ))
        }
    }

    /// Standalone projection for a probe. In the owner tree read() already
    /// includes the list beneath its field, even while collapsed.
    pub fn choices<'a>(
        &mut self,
        c: &'a Combo,
        clock: &Clock,
        origin: (i32, i32),
    ) -> (Vec<Node<'a>>, Option<Key>) {
        self.begin(true);
        let mut nodes = vec![Node {
            key: ISOLATED,
            parent: None,
            at: Pixels::default(),
            shown: Pixels::default(),
            said: c.said(),
            scroll: None,
        }];
        let focus = self.append(&mut nodes, ISOLATED, c, clock, origin);
        self.old.clear();
        (nodes, focus)
    }
    fn append<'a>(
        &mut self,
        nodes: &mut Vec<Node<'a>>,
        owner: Key,
        c: &'a Combo,
        clock: &Clock,
        origin: (i32, i32),
    ) -> Option<Key> {
        let requested = self
            .requested_choice
            .remove(&owner)
            .filter(|&i| i < c.items().len());
        let root = self.key(owner, Part::Drop);
        let Some(d) = c.position().filter(|_| c.is_open()) else {
            nodes.push(node(
                root,
                owner,
                Said::new(Role::List, c.name()),
                Pixels::default(),
                Pixels::default(),
            ));
            if let Some(i) = requested {
                let key = self.key_of(owner, Part::Choice(i), c.known(i));
                nodes.push(node(
                    key,
                    root,
                    choice(&c.items()[i], false),
                    Pixels::default(),
                    Pixels::default(),
                ));
            }
            return None;
        };
        let place = |r| {
            let mut p = pixels(r, d.scale);
            p.x += origin.0;
            p.y += origin.1;
            p
        };
        let at = Pixels::new(origin.0, origin.1, d.card.w, d.card.h);
        let clip = place(d.column);
        let offset = c.offset(clock);
        nodes.push(Node {
            key: root,
            parent: Some(owner),
            at,
            shown: at,
            said: Said::new(Role::List, c.name()),
            scroll: scroll(
                Extents {
                    viewport: clip.h,
                    extent: c.items().len() as i32 * d.pitch - (d.pitch - d.pill),
                },
                offset,
            ),
        });
        let first = (offset / d.pitch) as usize;
        let end = ((offset + clip.h + d.pitch - 1) / d.pitch) as usize;
        let mut items: Vec<_> = (first..end.min(c.items().len()))
            .chain([c.highlight()])
            .chain(requested)
            .collect();
        items.sort_unstable();
        items.dedup();
        let mut focused = None;
        for i in items {
            let key = self.key_of(owner, Part::Choice(i), c.known(i));
            let active = i == c.highlight();
            if active {
                focused = Some(key)
            }
            let mut said = choice(&c.items()[i], active);
            said.press = Some(Press);
            said.place = Some((i, c.items().len()));
            nodes.push(node(key, root, said, place(d.item(i, offset)), clip))
        }
        focused
    }
}
impl List {
    /// Use the stable row key again on delivery. A refresh since the request
    /// must never direct it to whoever now occupies the old row.
    pub fn perform(&mut self, at: Where<'_>, part: Option<&Part>, act: Act) -> Option<Event> {
        if !self.touch.is_ready()
            || (self.wait.waiting() && !matches!(part, Some(Part::Heading(_))))
        {
            return None;
        }
        let v = self.view(at);
        let (key, column) = match part {
            Some(Part::Heading(j)) if act == Act::Focus => {
                self.focus_heading(at, *j);
                return None;
            }
            Some(Part::Heading(j))
                if act == Act::Press && *j < self.columns.len().min(self.sort_limit) =>
            {
                return Some(Event::Heading(*j));
            }
            Some(Part::Row(k)) => (k, None),
            Some(Part::Cell(k, c)) => (k, Some(*c)),
            None => {
                let b = &mut self.bars.get_mut()[0];
                let e = b.extents();
                let step = |n| match n {
                    Step::LineOn => 1,
                    Step::LineBack => -1,
                    Step::PageBack => -e.viewport,
                    Step::PageOn => e.viewport,
                };
                let target = match act {
                    Act::ScrollTo(to) => (to.clamp(0., 1.) * f64::from(e.range())).round() as i32,
                    Act::ScrollBy(n) => b.target() + step(n),
                    _ => return None,
                };
                b.jump(target);
                self.rehit(at);
                return None;
            }
            _ => return None,
        };
        let i = *self.index.get(key)?;
        self.heading_focus = None;
        self.show(at, i);
        if let Some(j) = column {
            let head = v.heads.get(j)?;
            let b = &mut self.bars.get_mut()[1];
            let dx = if at.flow == crate::layout::Flow::LeftToRight {
                head.x - v.body.x
            } else {
                v.body.end_x() - head.end_x()
            };
            let start = b.offset(at.clock) + (dx * at.scale).round() as i32;
            b.jump(b.extents().reveal(
                b.target(),
                start,
                start + (head.w * at.scale).round() as i32,
                0,
            ));
        }
        match act {
            Act::Choose => self.choose(at, i),
            Act::Focus => {
                self.focused = Some(i);
                None
            }
            Act::Press => Some(Event::Open(key.clone())),
            Act::Toggle
                if column.is_some_and(|j| self.columns[j].switch)
                    && self.busy.is_none()
                    && self.switches.get(key)?.press.is_ready() =>
            {
                Some(Event::Toggle(key.clone()))
            }
            _ => None,
        }
    }
}
