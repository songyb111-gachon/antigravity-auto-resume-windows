//! What is wrong with a page as it stands, said in lines (WINDOW-DESIGN.md 6.1, step W0c): the layout audit of
//! src/gui/WindowAudit.cs over a [`Tree`]. A line is `where :: what`, a clean page has none, and the readers of the C#
//! audit's report read this one.
//!
//! | finding | what is measured |
//! |---|---|
//! | cut off | a thing has less room than its words need, or reaches past what holds it |
//! | overlap | two things held by the same one lie over each other |
//! | too small | something to be pressed is under 24 by 24 and has no room round it (WCAG 2.5.8) |
//! | contrast | words under 4.5 to 1 on what they stand on (WCAG 1.4.3) |
//! | focus order | the keyboard goes back up, or back along a line, or cannot come to something that can be used |
//! | no name | something that can be used, or a picture, says nothing to a screen reader |
//!
//! [`compare`] is its other half: two pictures laid over each other.

pub mod compare;
mod contracts;
mod driver;
mod page;
pub use driver::*;
pub use page::*;
#[cfg(test)]
mod caption;
#[cfg(test)]
mod dialogs;
#[cfg(test)]
mod faults;

use car_brand::colour;
use car_platform::ui::{Colour, Rect, frame::Bounds};

use crate::access::{Focus, Key, Ready, Role, Said};
use crate::layout::{Flow, Kind, Measuring};
use crate::paint::Skin;
use crate::tree::{NodeId, Tree, Widget};

/// A target's least side, in DIPs.
pub const LEAST_TARGET: f32 = 24.0;
/// The least contrast of words. No text of these windows is large enough at its own size to need less.
pub const LEAST_CONTRAST: f64 = 4.5;
/// What rounding to whole pixels may take of a thing.
const PIXEL: f32 = 1.0;

/// A thing as the audit sees it.
struct Thing<'a> {
    id: NodeId,
    rect: Rect,
    said: Option<Said<'a>>,
    ground: Colour,
}

impl Thing<'_> {
    fn is_used(&self) -> bool {
        self.said
            .as_ref()
            .is_some_and(|said| said.can_act() && said.ready == Ready::Yes)
    }

    fn is_stop(&self) -> bool {
        self.said
            .as_ref()
            .is_some_and(|said| said.focus == Focus::Can && said.ready == Ready::Yes)
    }

    fn role(&self) -> Option<Role> {
        self.said.as_ref().map(|said| said.role)
    }
}

/// Everything wrong with `tree`, laid out and settled, as lines that begin with `place`. `measuring` is what it was
/// laid out with and `skin` what it is drawn in.
pub fn audit(
    place: &str,
    tree: &Tree,
    skin: &Skin,
    measuring: Measuring<'_>,
    flow: Flow,
) -> Vec<String> {
    audit_tree(place, tree, skin, measuring, flow, true)
}

impl Checks {
    /// A dialog constrained by the screen is still audited for names. Use the
    /// same track limit as the dialog geometry check for the editor line.
    pub fn tree(
        &mut self,
        place: &str,
        tree: &Tree,
        skin: &Skin,
        measuring: Measuring<'_>,
        flow: Flow,
    ) {
        self.lines.extend(audit_tree(
            place,
            tree,
            skin,
            measuring,
            flow,
            !self.limited,
        ))
    }
}

fn audit_tree(
    place: &str,
    tree: &Tree,
    skin: &Skin,
    measuring: Measuring<'_>,
    flow: Flow,
    audit_lines: bool,
) -> Vec<String> {
    measuring.measure.set_scale(measuring.scale);
    let mut things: Vec<Thing<'_>> = Vec::new();
    let mut report = Report {
        place,
        tree,
        lines: Vec::new(),
    };
    tree.walk(|seen| {
        let holder = tree
            .holder(seen.id)
            .and_then(|holder| things.iter().rfind(|each| each.id == holder));
        let own = seen.widget.and_then(|widget| widget.ground(skin));
        let behind = holder.map_or(skin.colour(crate::theme::Token::Canvas), |each| each.ground);
        let thing = Thing {
            id: seen.id,
            rect: seen.rect,
            said: seen.widget.map(|widget| widget.said()),
            ground: own.unwrap_or(behind),
        };
        let style = tree.style(seen.id);
        if matches!(style.kind, Kind::Wrap { .. }) && style.grow == 0 {
            let at = tree.pixels(seen.id);
            let mut checks = Checks::new(tree.scale(), flow);
            let px = |d: f32| (d * tree.scale()).round_ties_even() as i32;
            let bottom = tree
                .shown_children(seen.id)
                .into_iter()
                .map(|child| tree.pixels(child).bottom() - at.y)
                .fold(px(style.pad.top), i32::max);
            checks.flow(at.h, bottom + px(style.pad.bottom));
            for line in checks.lines {
                report.say(&thing, line)
            }
        }
        if audit_lines && thing.role() == Some(Role::Edit) {
            let mut shown = tree.pixels(seen.id);
            let mut node = seen.id;
            while let Some(id) = tree.holder(node) {
                if tree.page(id).is_some() {
                    break;
                }
                shown = shown.common(tree.pixels(id));
                node = id;
            }
            let height = measuring
                .measure
                .font_height(crate::theme::Role::Body.style(measuring.text));
            if shown.h < (height * tree.scale()).round() as i32 {
                report.say(&thing, "text line cut by ancestor".into());
            }
        }
        if let Some(widget) = seen.widget {
            if tree.style(seen.id).kind == Kind::Leaf {
                room_for_words(&mut report, &thing, widget, measuring);
            }
            if let Some(ink) = widget.ink(skin)
                && thing
                    .said
                    .as_ref()
                    .is_none_or(|said| said.ready == Ready::Yes)
                && let Some(ratio) = contrast(ink, thing.ground)
                && ratio < LEAST_CONTRAST
            {
                report.say(
                    &thing,
                    format!("is {ratio:.2} to 1 on its ground, needs {LEAST_CONTRAST}"),
                );
            }
        }
        if let Some(holder) = holder {
            reaches_past(&mut report, &thing, holder);
        }
        things.push(thing);
    });
    overlaps(&mut report, &things);
    let said: Vec<&Thing<'_>> = things.iter().filter(|each| each.said.is_some()).collect();
    names(&mut report, &said);
    targets(&mut report, &said);
    focus_order(&mut report, &said, flow);
    report.lines
}

/// A thing that holds nothing else has the room its own words ask for, within its pads.
fn room_for_words(
    report: &mut Report<'_>,
    thing: &Thing<'_>,
    widget: &dyn Widget,
    measuring: Measuring<'_>,
) {
    let measuring = Measuring {
        scale: report.tree.scale(),
        ..measuring
    };
    let pad = report.tree.style(thing.id).pad;
    let (wide, high) = (
        thing.rect.w - pad.start - pad.end,
        thing.rect.h - pad.top - pad.bottom,
    );
    let need = widget.widths(&measuring).least;
    if need > wide + PIXEL / measuring.scale {
        report.say(thing, format!("needs {need:.0} wide, has {wide:.0}"));
    }
    let need = widget.height(&measuring, wide);
    if need > high + 0.001 {
        report.say(thing, format!("needs {need:.0} high, has {high:.0}"));
    }
}

struct Report<'a> {
    place: &'a str,
    tree: &'a Tree,
    lines: Vec<String>,
}

impl Report<'_> {
    fn say(&mut self, of: &Thing<'_>, what: String) {
        let line = format!("{}/{} :: {what}", self.place, self.name(of));
        self.lines.push(line);
    }

    /// What a person would call it: its kind and its words, or those of the nearest thing in it that has some.
    fn name(&self, of: &Thing<'_>) -> String {
        let said = |id: NodeId| self.tree.widget(id).map(|widget| widget.said());
        let mut waiting = vec![of.id];
        while let Some(next) = waiting.pop() {
            if let Some(said) = said(next).filter(|said| !said.name.is_empty()) {
                let kind = of.role().unwrap_or_default();
                let within = if next == of.id { "" } else { "with " };
                return format!("{} {within}{:?}", kind_name(kind), said.name);
            }
            waiting.extend(self.tree.shown_children(next).into_iter().rev());
        }
        let Key(key) = of.id.key();
        format!(
            "{} {}",
            kind_name(of.role().unwrap_or_default()),
            key as u32
        )
    }
}

/// A kind as the report writes it.
fn kind_name(role: Role) -> String {
    match role {
        Role::Heading(_) => "heading".to_owned(),
        other => format!("{other:?}").to_lowercase(),
    }
}

pub(crate) fn contrast(ink: Colour, ground: Colour) -> Option<f64> {
    let hex = |colour: Colour| format!("#{:02x}{:02x}{:02x}", colour.r, colour.g, colour.b);
    colour::contrast(&hex(ink), &hex(ground)).ok()
}

fn reaches_past(report: &mut Report<'_>, thing: &Thing<'_>, holder: &Thing<'_>) {
    let (rect, mut room) = (thing.rect, holder.rect);
    let paged = report.tree.page(holder.id).is_some();
    if let Some(track) = report.tree.track(holder.id) {
        let scale = report.tree.scale();
        let gutter = (crate::scroll::GUTTER * scale).round_ties_even() / scale;
        if track.x < room.centre().x {
            room.x += gutter;
        }
        room.w -= gutter;
    }
    let along = rect.x < room.x - 0.001 || rect.end_x() > room.end_x() + 0.001;
    let down = !paged && (rect.y < room.y - 0.001 || rect.end_y() > room.end_y() + 0.001);
    let at = |rect: Rect| format!("{:.0},{:.0} {:.0}x{:.0}", rect.x, rect.y, rect.w, rect.h);
    if along && paged {
        let what = format!(
            "reaches past the side of its page, {} in {}",
            at(rect),
            at(room)
        );
        report.say(thing, what);
    } else if along || down {
        report.say(thing, format!("is cut off, {} in {}", at(rect), at(room)));
    }
}

fn overlaps(report: &mut Report<'_>, things: &[Thing<'_>]) {
    for (at, one) in things.iter().enumerate() {
        let holder = report.tree.holder(one.id);
        for other in &things[at + 1..] {
            if holder.is_none() || report.tree.holder(other.id) != holder {
                continue;
            }
            let both = one.rect.meet(&other.rect);
            if both.w > PIXEL && both.h > PIXEL {
                let what = format!(
                    "lies over {}, {:.0}x{:.0} of it",
                    report.name(one),
                    both.w,
                    both.h
                );
                report.say(other, what);
            }
        }
    }
}

fn names(report: &mut Report<'_>, said: &[&Thing<'_>]) {
    for thing in said {
        let Some(said) = &thing.said else { continue };
        if said.name.contains('\u{2060}') || said.help.contains('\u{2060}') {
            report.say(thing, "has a display joiner in its spoken words".to_owned());
        }
        if said.name.trim().is_empty()
            && (said.can_act()
                || matches!(
                    said.role,
                    Role::Image
                        | Role::Combo
                        | Role::List
                        | Role::Edit
                        | Role::Number
                        | Role::Button
                        | Role::Link
                        | Role::Check
                        | Role::Radio
                        | Role::Switch
                        | Role::Tab
                ))
        {
            report.say(thing, "has no name a screen reader can say".to_owned());
        }
    }
}

/// A target may be small where a finger's width round its middle meets no other: WCAG 2.5.8's spacing.
fn targets(report: &mut Report<'_>, said: &[&Thing<'_>]) {
    let small = |rect: Rect| rect.w < LEAST_TARGET - 0.5 || rect.h < LEAST_TARGET - 0.5;
    let used: Vec<&&Thing<'_>> = said.iter().filter(|each| each.is_used()).collect();
    let half = LEAST_TARGET / 2.0;
    for thing in &used {
        if !small(thing.rect) {
            continue;
        }
        let middle = thing.rect.centre();
        let crowded = used.iter().any(|other| {
            if other.id == thing.id {
                return false;
            }
            let rect = other.rect;
            let gap = |at: f32, from: f32, to: f32| (from - at).max(at - to).max(0.0);
            let near =
                gap(middle.x, rect.x, rect.end_x()).hypot(gap(middle.y, rect.y, rect.end_y()));
            let apart = rect.centre();
            near < half
                || small(rect) && (apart.x - middle.x).hypot(apart.y - middle.y) < LEAST_TARGET
        });
        if crowded {
            let what = format!(
                "is {:.0}x{:.0} with another beside it, a target needs {LEAST_TARGET}x{LEAST_TARGET}",
                thing.rect.w, thing.rect.h
            );
            report.say(thing, what);
        }
    }
}

fn focus_order(report: &mut Report<'_>, said: &[&Thing<'_>], flow: Flow) {
    // How far along the line it is read a thing begins and ends.
    let along = |rect: Rect| match flow {
        Flow::LeftToRight => (rect.x, rect.end_x()),
        Flow::RightToLeft => (-rect.end_x(), -rect.x),
    };
    let stops: Vec<&&Thing<'_>> = said.iter().filter(|each| each.is_stop()).collect();
    for pair in stops.windows(2) {
        let [before, next] = [pair[0], pair[1]];
        let ((start, _), (next_start, _)) = (along(before.rect), along(next.rect));
        let end = along(before.rect).1;
        let above = next.rect.end_y() <= before.rect.y + PIXEL;
        let middle = next.rect.centre().y;
        let one_line = middle > before.rect.y && middle < before.rect.end_y();
        // The top of the next column is above and further on; that is the way a page is read.
        if one_line
            && report
                .tree
                .get::<crate::dialog::AnswerButton>(before.id)
                .is_some_and(|b| b.affirmative)
            && report
                .tree
                .get::<crate::dialog::AnswerButton>(next.id)
                .is_some_and(|b| !b.affirmative)
            && report.tree.holder(before.id) == report.tree.holder(next.id)
        {
            if next_start >= start {
                report.say(next, "dismissal must precede the action on screen".into())
            }
            continue;
        }
        let what = if above && next_start < end - PIXEL {
            "stands above"
        } else if one_line && next_start < start - PIXEL {
            "stands before"
        } else {
            continue;
        };
        let what = format!(
            "{what} {}, which the keyboard comes to first",
            report.name(before)
        );
        report.say(next, what);
    }
    for thing in said {
        // Of tabs, rows and choices the arrow keys go to the others, where one of them is a stop.
        let grouped = matches!(
            thing.role(),
            Some(Role::Tab | Role::Radio | Role::Row | Role::MenuItem)
        ) && stops.iter().any(|stop| {
            stop.role() == thing.role()
                && report.tree.holder(stop.id) == report.tree.holder(thing.id)
        });
        // SoftChrome.cs 1520. The window menu gives every caption command
        // its keyboard path. No other button may claim this exception.
        let menu = report
            .tree
            .get::<crate::chrome::CaptionButton>(thing.id)
            .is_some()
            || report
                .tree
                .get::<crate::chrome::Spoken<crate::controls::icon::Icon>>(thing.id)
                .is_some();
        if thing.is_used() && !thing.is_stop() && !grouped && !menu {
            report.say(thing, "cannot be reached with the keyboard".to_owned());
        }
    }
}

/// Where everything stands, for one page to be held against another: `== place`, then a line for each thing with its
/// place among those beside it, its kind and its rectangle in pixels.
pub fn record(place: &str, tree: &Tree) -> String {
    let mut text = format!("== {place}\n");
    let mut waiting = vec![(String::new(), tree.root())];
    while let Some((path, id)) = waiting.pop() {
        let kind = tree
            .widget(id)
            .map_or_else(|| "box".to_owned(), |widget| kind_name(widget.said().role));
        let at = tree.pixels(id);
        text.push_str(&format!(
            "{path}/:{kind} {},{},{},{}\n",
            at.x, at.y, at.w, at.h
        ));
        let children = tree.shown_children(id);
        let held = children.into_iter().enumerate();
        let held: Vec<_> = held
            .map(|(at, child)| (format!("{path}/{at}"), child))
            .collect();
        waiting.extend(held.into_iter().rev());
    }
    text
}

#[cfg(test)]
mod tests;
