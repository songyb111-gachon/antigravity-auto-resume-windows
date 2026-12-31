//! One journal and its delivery receipts in stable time order.
use crate::{
    actions::table,
    display::{Words, conversation, items, number, text},
    page::{Ask, Effect, View},
    plug::WindowPlug,
};
use car_machine::json::{Map, Value};
use car_platform::ui::{Drawn, text::Typesetter, window::Event};
use car_surface::wire::PendingRow;
use car_ui::{
    clock::{Clock, Motion},
    controls::Where,
    dialog::{Answer, Dialog, Prompt, Session, Sizing},
    layout::{Edges, Measuring, Style},
    list::{List, Row},
    paint::Skin,
    render_job::{Answers, Json, window::Frame},
    theme::Token,
    tree::{Change, NodeId, Paint, Room, Widget},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

#[cfg(test)]
mod tests;
struct Line {
    event: Option<PendingRow>,
    row: Row,
    time: f64,
}

use car_platform::ui::{Colour, Drawing, Pixels, Point, Rect, text::Reading};
use car_ui::layout::Flow;

/// A picture job looks targets up in the laid-out tree. These placements have
/// no widget and take no space in the page. Keep the actual device rectangles
/// of virtual rows and overlays, including on a mirrored page.
pub(crate) fn target(v: &mut View<'_>, name: crate::page::Key, at: Option<Pixels>) {
    let id = v.nodes.id(name);
    let Some(at) = at else {
        if let Some(id) = id {
            v.tree.show(id, false)
        }
        return;
    };
    let host = v.tree.pixels(v.host);
    let scale = v.room.scale;
    let left = at.x - host.x;
    let right = host.w - at.w - left;
    let top = at.y - host.y - host.h;
    let rtl = v.room.flow == Flow::RightToLeft;
    let style = table::column().pad(Edges {
        top: top as f32 / scale,
        bottom: (-top - at.h) as f32 / scale,
        start: if rtl { right } else { left } as f32 / scale,
        end: if rtl { left } else { right } as f32 / scale,
    });
    let id = id.unwrap_or_else(|| {
        let slot = v.tree.add(v.host, style, None).unwrap();
        let id = v.tree.add(slot, Style::default(), None).unwrap();
        v.nodes.name(name, id);
        id
    });
    v.tree.show(id, true);
    v.tree
        .set_style(id, Style::default().least(0., at.h as f32 / scale));
    v.tree.set_style(v.tree.holder(id).unwrap(), style);
}
struct Still {
    close: CloseGlides,
    dialog: RefCell<Option<Dialog>>,
    room: Room,
    alpha: u8,
    separate_veil: bool,
    by: Point,
}
impl Widget for Still {
    fn apart(&self) -> bool {
        true
    }
    fn overhang(&self) -> f32 {
        if self.dialog.borrow().is_some() {
            self.room.height.max(self.room.width) as f32 / self.room.scale
        } else {
            0.
        }
    }
    fn paint(&self, p: &Paint<'_, '_>, _: Rect) {
        let mut dialog = self.dialog.borrow_mut();
        let Some(d) = dialog.as_mut() else { return };
        if !self.separate_veil
            && let Some([a, r, g, b]) = car_ui::dialog::veil(p.skin.theme(), self.alpha)
        {
            let room = self.room;
            let all = Rect::new(
                0.,
                0.,
                room.width as f32 / room.scale,
                room.height as f32 / room.scale,
            );
            p.painter.fill(all, Colour { r, g, b, a })
        }
        let rect = d.tree.rect(d.tree.root());
        p.painter.faded(self.alpha as f32 / 255., |painter| {
            painter.shifted(self.by, |painter| {
                let paint = Paint {
                    painter,
                    ground: p.skin.colour(Token::Canvas),
                    ..*p
                };
                // A file job has no native region or companion. Clip the body
                // inside the hairline and fade it together with the window's rim.
                use car_platform::ui::{edge::rim, painter::Stamp};
                let theme = p.skin.theme();
                let frame = car_ui::chrome::framed(theme);
                if !frame.corner || theme.is_contrast() {
                    return d.tree.paint(&paint, rect);
                }
                let size = (d.room.width, d.room.height);
                let rim = rim::Corners::default().rim(&frame.look, size, d.room.scale);
                if !rim.fits() {
                    return d.tree.paint(&paint, rect);
                }
                // Direct2D antialiases the inner clip. Give it the same opaque
                // backing as the native region so the veil cannot show through.
                let dip = |n| car_platform::ui::to_dips(n, d.room.scale);
                for r in rim.region() {
                    painter.fill(
                        Rect::new(dip(r.x), dip(r.y), dip(r.w), dip(r.h)),
                        paint.ground,
                    );
                }
                p.skin
                    .in_well(painter, rect, car_ui::theme::Corner::Card, |painter| {
                        d.tree.paint(&Paint { painter, ..paint }, rect)
                    });
                let (w, h) = rim.companion();
                let mut bytes = vec![0; w as usize * h as usize * 4];
                rim.compose(&frame.look, rim::Cover::Edge, &mut bytes);
                let edge = Stamp::new(w as u32, h as u32, bytes, (0, 0), (0, 0)).unwrap();
                let at = -rim.margin();
                painter.stamp(&edge, Pixels::new(at, at, w, h));
            })
        })
    }
}
fn active_veil(
    tree: &car_ui::tree::Tree,
    theme: &car_ui::theme::Theme,
) -> Option<(NodeId, [u8; 4])> {
    let mut layer = None;
    tree.walk(|node| {
        if let Some(still) = tree.get::<Still>(node.id)
            && still.dialog.borrow().is_some()
        {
            layer = Some((node.id, still.alpha));
        }
    });
    let (id, alpha) = layer?;
    let colour = car_ui::dialog::veil(theme, alpha)?;
    (colour[0] > 0).then_some((id, colour))
}

/// The file renderer blends the veil into the cut owner before painting the dialog.
#[doc(hidden)]
pub fn separate_veil(
    tree: &mut car_ui::tree::Tree,
    theme: &car_ui::theme::Theme,
) -> Option<[u8; 4]> {
    let (id, colour) = active_veil(tree, theme)?;
    tree.change::<Still>(id, |s| {
        s.separate_veil = true;
        Some(Change::Look)
    });
    Some(colour)
}

/// The veil a frame lays over the window under its dialog; None where it lays none.
#[doc(hidden)]
pub fn veil(tree: &car_ui::tree::Tree, theme: &car_ui::theme::Theme) -> Option<[u8; 4]> {
    active_veil(tree, theme).map(|(_, colour)| colour)
}
pub(crate) fn mount(v: &mut View<'_>) {
    let id = v
        .tree
        .add(
            v.host,
            Style::default(),
            Some(Box::new(Still {
                close: CloseGlides::default(),
                dialog: Default::default(),
                room: v.room,
                alpha: 255,
                separate_veil: false,
                by: Point::new(0., 0.),
            })),
        )
        .unwrap();
    v.nodes.name("timeline.overlay", id);
}
pub(crate) fn result(a: &Answers, command: &str, row: &Map) -> Option<Map> {
    let mut arg = Json::Null;
    arg["interruption_id"] = text(row, "interruption_id")?.into();
    let reply = a.ask(command, Some(&arg));
    if reply["ok"] != true {
        return None;
    }
    car_machine::json::from_str(&reply["result"].to_string())
        .ok()?
        .into_object()
        .ok()
}

fn still(v: &View<'_>, mut j: Journal) -> Drawn<Dialog> {
    let room = v.room;
    let drawing = Drawing::new()?;
    let skin = Skin::new(&drawing, v.theme.clone());
    let reading = if room.flow == Flow::RightToLeft {
        Reading::RightToLeft
    } else {
        Reading::LeftToRight
    };
    let setter = Typesetter::new(&drawing, v.locale, reading);
    j.maximise = maximise(v);
    j.extend(v.plug);
    let (d, _) = j.build(&setter, crate::page::measure(&setter, room), room, &skin)?;
    Ok(d)
}

/// A job rebuilds the dialog on every frame. Replay its two inputs at their
/// original times, leaving the shared clock at the time of the paint.
#[derive(Default)]
struct CloseGlides {
    over: Option<Duration>,
    down: Option<Duration>,
}
impl CloseGlides {
    fn apply(&mut self, f: Frame<'_>, dialog: Option<&mut Dialog>) {
        use car_ui::{
            chrome::CaptionButton,
            controls::{Control, Input},
        };
        let down = f.text("pressed") == Some("dialog.close");
        let over = down || f.text("hover") == Some("dialog.close");
        let Some(d) = dialog.filter(|_| over) else {
            *self = Self::default();
            return;
        };
        let moment = f
            .number("moment")
            .and_then(|ms| Duration::try_from_secs_f64(ms / 1000.).ok());
        self.over = moment.map(|now| self.over.unwrap_or(now));
        self.down = moment.filter(|_| down).map(|now| self.down.unwrap_or(now));
        let clock = Clock::new(if moment.is_some() {
            Motion::All
        } else {
            Motion::Nothing
        });
        let at = Where {
            clock: &clock,
            rect: d.tree.rect(d.close),
            scale: d.room.scale,
            flow: d.room.flow,
        };
        d.tree.change::<CaptionButton>(d.close, |button| {
            clock.tick(self.over.unwrap_or_default());
            button.handle(at, Input::Move(at.rect.centre()));
            if down {
                clock.tick(self.down.unwrap_or_default());
                button.handle(at, Input::Down(at.rect.centre()));
            }
            Some(Change::Look)
        });
    }
}

pub(crate) fn render(
    f: Frame<'_>,
    v: &mut View<'_>,
    a: &Answers,
    row: Option<&Map>,
    notes: &mut Vec<String>,
) {
    let dialog = f.map("dialog");
    let id = v.nodes.id("timeline.overlay").unwrap();
    let mut next = None;
    if dialog["kind"] == "timeline" {
        if let Some(row) = row.filter(|m| crate::actions::real(m))
            && let Some(r) = result(a, "timeline", row)
        {
            let j = Journal::read(
                row,
                &r,
                &Words {
                    locale: v.locale,
                    data: v.data,
                },
            );
            match still(v, j) {
                Ok(d) => next = Some(d),
                Err(e) => notes.push(format!("Timeline layout failed {e:?}")),
            }
        } else {
            notes.push("No timeline answer for the selected record".into())
        }
    }
    let [place, close] = overlay(v.tree, id, v.room, f, next);
    target(v, "dialog.window", place);
    target(v, "dialog.close", close);
}

// Tools may be opened from any page. Anchor their veil and targets to
// the client, outside the page layout and scroll clip.
#[doc(hidden)]
pub fn tool_frame(shell: &mut crate::header::Shell, f: Frame<'_>, next: Option<Dialog>) {
    let tree = &mut shell.tree;
    let room = shell.room;
    let root = tree.root();
    let id = match shell.nodes.id("tool.overlay") {
        Some(id) => id,
        None if next.is_none() => return,
        None => {
            let id = tree
                .add(
                    root,
                    Style::default(),
                    Some(Box::new(Still {
                        close: CloseGlides::default(),
                        dialog: Default::default(),
                        room,
                        alpha: 255,
                        separate_veil: false,
                        by: Point::new(0., 0.),
                    })),
                )
                .unwrap();
            shell.nodes.name("tool.overlay", id);
            shell
                .slots
                .push((id, Pixels::new(0, 0, room.width, room.height)));
            id
        }
    };
    let boxes = overlay(tree, id, room, f, next);
    for (name, at) in ["tool.window", "tool.close"].into_iter().zip(boxes) {
        let id = shell.nodes.id(name).unwrap_or_else(|| {
            let id = tree.add(root, Style::default(), None).unwrap();
            shell.nodes.name(name, id);
            shell.slots.push((id, Pixels::new(0, 0, 0, 0)));
            id
        });
        tree.show(id, at.is_some());
        if let Some(mut at) = at {
            // Dialog pixels are already physical. Undo the outer slot mirror.
            if room.flow == Flow::RightToLeft {
                at.x = room.width - at.x - at.w;
            }
            shell.slots.iter_mut().find(|x| x.0 == id).unwrap().1 = at
        }
    }
}
fn overlay(
    tree: &mut car_ui::tree::Tree,
    id: NodeId,
    room: Room,
    frame: Frame<'_>,
    mut next: Option<Dialog>,
) -> [Option<Pixels>; 2] {
    let mut by = Point::new(0., 0.);
    let mut place = None;
    let mut close = None;
    if let Some(d) = &next {
        let x = (room.width - d.room.width) / 2;
        let y = (room.height - d.room.height) / 2;
        by = Point::new(x as f32 / room.scale, y as f32 / room.scale);
        place = Some(Pixels::new(x, y, d.room.width, d.room.height));
        let b = d.tree.pixels(d.close);
        close = Some(Pixels::new(x + b.x, y + b.y, b.w, b.h))
    }
    tree.change::<Still>(id, |s| {
        s.close.apply(frame, next.as_mut());
        s.dialog.replace(next);
        s.separate_veil = false;
        s.by = by;
        s.alpha = frame.map("dialog")["appear_ms"]
            .as_f64()
            .filter(|ms| ms.is_finite() && *ms >= 0.)
            .map_or(255, |ms| {
                car_ui::dialog::Fade::alpha(std::time::Duration::from_secs_f64(
                    ms.min(1000.) / 1000.,
                ))
            });
        Some(Change::Look)
    });
    [place, close]
}
fn maximise(v: &View<'_>) -> String {
    let mut name = String::new();
    v.tree.walk(|node| {
        if let Some(b) = v.tree.get::<car_ui::chrome::CaptionButton>(node.id)
            && b.command == car_platform::ui::frame::Button::Maximise
        {
            name = b.name().into()
        }
    });
    name
}
struct Journal {
    maximise: String,
    lines: Vec<Line>,
    title: String,
    name: String,
    locale: String,
    close: String,
    headings: [String; 3],
}
impl Journal {
    fn read(row: &Map, result: &Map, w: &Words<'_>) -> Self {
        let mut lines = vec![];
        let mut prev = 0.;
        for k in ["events", "receipts"] {
            for item in items(result, k) {
                let Value::Object(m) = item else { continue };
                let (event, word, detail) = if k == "events" {
                    let code = text(m, "code").unwrap_or("other");
                    let word = w
                        .data
                        .lookup(w.locale, &format!("event.{code}"))
                        .unwrap_or_else(|| code.into());
                    let detail = text(m, "to_code").map_or_else(String::new, |to| {
                        w.data
                            .lookup(w.locale, &format!("code.{to}"))
                            .unwrap_or_else(|| to.replace('_', " "))
                    });
                    (PendingRow::read(item.clone()), word, detail)
                } else {
                    let Some(kind @ ("seen" | "uncertain" | "queued")) = text(m, "kind") else {
                        continue;
                    };
                    (None, w.s(&format!("receipt.{kind}")), String::new())
                };
                let stamp = number(m, "at");
                if stamp > 0. {
                    prev = stamp
                }
                let row = Row::new(
                    lines.len().to_string(),
                    vec![w.embed(w.when(stamp)), word, detail],
                );
                lines.push(Line {
                    event,
                    row,
                    time: prev,
                });
            }
        }
        lines.sort_by(|a, b| a.time.total_cmp(&b.time));
        let name = w.s("timeline.title");
        Self {
            maximise: String::new(),
            lines,
            title: format!("{name} - {}", conversation(row)),
            name,
            locale: w.locale.into(),
            close: w.s("action.close"),
            headings: [
                "timeline.col_time",
                "timeline.col_event",
                "timeline.col_detail",
            ]
            .map(|k| w.s(k)),
        }
    }
    fn extend(&mut self, plug: &dyn WindowPlug) {
        for l in &mut self.lines {
            if let Some(event) = l.event.take() {
                plug.timeline_line(&event, &mut l.row.cells[2])
            }
        }
    }
    fn build(
        self,
        setter: &Typesetter,
        m: Measuring<'_>,
        room: Room,
        skin: &Skin,
    ) -> Drawn<(Dialog, NodeId)> {
        let mut d = Dialog::build(
            Prompt {
                title: &self.title,
                close: &self.close,
                body: "",
                answer: Answer::Page {
                    width: 640.,
                    height: 420.,
                    sizing: Sizing::Resizable { minimum: (0., 0.) },
                    maximise: Some(&self.maximise),
                },
            },
            setter,
            m,
            room.flow,
            skin,
        )?;
        let mut list = table::list(
            self.name,
            &self.locale,
            &[
                (&self.headings[0], 140),
                (&self.headings[1], 250),
                (&self.headings[2], 220),
            ],
            m,
        );
        let rows = self.lines.into_iter().map(|l| l.row).collect::<Vec<_>>();
        table::sample(&mut list, &rows, m);
        let clock = Clock::new(Motion::Nothing);
        let at = Where {
            clock: &clock,
            flow: room.flow,
            scale: room.scale,
            rect: d.tree.rect(d.body),
        };
        list.replace(at, rows);
        table::select(&mut list, at, None);
        d.tree
            .set_style(d.card, table::column().pad(Edges::all(8.)).grow(1));
        let id = d
            .tree
            .add(d.body, Style::default().grow(1), Some(Box::new(list)))
            .unwrap();
        d.arrange(setter, m, d.room, &self.title)?;
        d.focus = Some(id);
        table::sync_focus(&mut d.tree, id, at, true);
        Ok((d, id))
    }
}
#[derive(Default)]
pub(crate) struct Timeline {
    journal: Rc<RefCell<Option<Journal>>>,
    list: Rc<Cell<Option<NodeId>>>,
    mouse: table::Mouse,
    maximise: String,
}
impl Timeline {
    pub fn open(&mut self, row: &Map, result: &Map, w: &Words<'_>, out: &mut Vec<Effect>) {
        self.mouse = Default::default();
        let mut j = Journal::read(row, result, w);
        j.maximise = self.maximise.clone();
        self.journal = Rc::new(RefCell::new(Some(j)));
        let next = self.journal.clone();
        let list = self.list.clone();
        out.push(Effect::Ask(
            "timeline",
            Ask::Dialog(Box::new(move |setter, m, room, skin| {
                let (d, id) = next
                    .borrow_mut()
                    .take()
                    .unwrap()
                    .build(setter, m, room, skin)?;
                list.set(Some(id));
                Ok(d)
            })),
        ))
    }
    pub fn update(&mut self, v: &View<'_>) {
        if self.maximise.is_empty() {
            self.maximise = maximise(v)
        }
    }
    pub fn prepare(&self, plug: &dyn WindowPlug) {
        if let Some(j) = self.journal.borrow_mut().as_mut() {
            j.extend(plug)
        }
    }
    pub fn dialog(&mut self, s: &Session, e: Option<&Event>) {
        let Some(id) = self.list.get() else { return };
        let clock = s.clock();
        let beat = Event::Beat;
        let e = e.or_else(|| self.mouse.due(&clock).then_some(&beat));
        s.with_dialog(|d| {
            let at = Where {
                clock: &clock,
                rect: d.tree.rect(id),
                flow: d.room.flow,
                scale: d.room.scale,
            };
            table::sync_focus(&mut d.tree, id, at, d.focus == Some(id));
            if let Some(e) = e {
                d.tree.change::<List>(id, |l| {
                    self.mouse
                        .route(l, at, e, d.focus == Some(id), false)
                        .0
                        .then_some(Change::Look)
                });
            }
        });
    }
}
