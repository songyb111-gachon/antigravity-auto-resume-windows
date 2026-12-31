//! SoftTextArea. The scrollbar takes space only while needed. Both the
//! content clip and the track are mirrored, never the glyphs.
use super::Editor;
use crate::{
    clock::{Clock, TRANSITION},
    controls::exact,
    layout::{Measuring, Widths},
    paint::{Body, RING_WIDTH, Skin},
    scroll::{Extents, TRACK_WIDTH},
    theme::{Corner, Recipe, Token},
    tree::{Paint, Widget},
};
use car_platform::ui::{Colour, Drawn, Point, Rect, text::Setting, to_pixels};
use std::ops::Range;

impl Editor {
    pub fn focus(&mut self, clock: &Clock, on: bool) {
        if !on {
            self.finish();
            self.release();
            self.entering = false;
        }
        self.ring.go(clock, if on { 1. } else { 0. }, TRANSITION);
        self.follow.set(on);
        self.focused = on;
        self.caret_on = true;
    }
    /// Set by the window's blink timer, reset by input.
    pub fn blink(&mut self, visible: bool) {
        self.caret_on = visible;
    }
    pub fn rectangles(&self, range: Range<usize>) -> Drawn<Vec<Rect>> {
        self.refresh()?;
        let l = self.layout.borrow();
        let mut rects = Vec::new();
        for (i, b) in l.blocks.iter().enumerate() {
            if range.start > b.start + b.len || range.end <= b.start {
                continue;
            }
            let start = range.start.saturating_sub(b.start);
            let end = (range.end - b.start).min(b.len);
            let at = l.at(b);
            for r in b.text.boxes(start..end)? {
                rects.push(r.moved(at.x, at.y));
            }
            if range.end > b.start + b.len && !l.blocks.get(i + 1).is_some_and(|b| b.continued) {
                let r = b.text.caret(b.len, false)?.moved(at.x, at.y);
                rects.push(Rect::new(
                    if l.rtl() { r.x - 3. } else { r.x },
                    r.y,
                    3.,
                    r.h,
                ));
            }
        }
        Ok(rects)
    }
    pub fn caret(&self) -> Drawn<Option<Rect>> {
        self.refresh()?;
        let l = self.layout.borrow();
        if l.blocks.is_empty() {
            return Ok(None);
        }
        l.caret(self.visible_cursor(), self.sel.upstream).map(Some)
    }
    pub(crate) fn inside(&self, with: &Paint<'_, '_>, mut room: Rect, ink: Colour) -> Drawn<()> {
        let p = with.painter;
        let style = self.field.role.style(with.text);
        if !self.field.multiline() {
            let height = with
                .setter
                .paragraph("0", &Setting::line(style))?
                .extent()
                .height;
            room.y += (room.h - height).max(0.) / 2.;
            room.h = room.h.min(height);
        }
        let caret = self.arrange(with.setter, style, room)?;
        let l = self.layout.borrow();
        let skin = with.skin;
        let px = 1. / p.scale();
        let selected = self.focused && self.compose.text.is_empty() && !self.sel.range().is_empty();
        let rects = if selected {
            self.rectangles(self.sel.range())?
        } else {
            Vec::new()
        };
        p.clipped(room, |p| -> Drawn<()> {
            let draw = |clip: Rect, colour| {
                let first = l
                    .blocks
                    .partition_point(|b| l.at(b).y + b.text.extent().height <= clip.y);
                for b in &l.blocks[first..] {
                    let at = l.at(b);
                    if at.y > clip.end_y() {
                        break;
                    }
                    if at.y + b.text.extent().height > clip.y {
                        p.text(&b.text, at, colour);
                    }
                }
            };
            if self.value.is_empty()
                && self.compose.text.is_empty()
                && !self.field.placeholder.is_empty()
            {
                let hint = with
                    .setter
                    .paragraph(&self.field.placeholder, l.blocks[0].text.setting())?;
                p.text(&hint, room.at(), skin.colour(Token::Muted));
            } else {
                draw(room, ink);
            }
            for r in rects {
                p.fill(r, skin.colour(Token::Accent));
                p.clipped(r, |_| draw(r, skin.colour(Token::OnAccent)));
            }
            for (range, attr) in self.clauses() {
                for r in self.rectangles(range)? {
                    let thick = if matches!(attr, 1 | 3) { 2. * px } else { px };
                    let colour = if attr == 4 {
                        skin.colour(Token::Danger)
                    } else {
                        ink
                    };
                    let y = r.end_y() - thick;
                    if attr == 0 {
                        let mut x = r.x;
                        while x < r.end_x() {
                            p.fill(Rect::new(x, y, px, px), colour);
                            x += px * 2.;
                        }
                    } else {
                        p.fill(Rect::new(r.x, y, (r.w - px).max(px), thick), colour);
                    }
                }
            }
            if self.focused
                && self.caret_on
                && caret.x >= room.x - px
                && caret.x <= room.end_x() + px
            {
                p.fill(
                    Rect::new(caret.x.min(room.end_x() - px), caret.y, px, caret.h),
                    ink,
                );
            }
            Ok(())
        })
    }
    pub fn track(&self) -> Option<Rect> {
        self.track.get()
    }
    pub fn bar(&mut self, clock: &Clock, at: Point, action: Bar) {
        let Some(track) = self.track.get() else {
            return;
        };
        let mut bar = self.bar.borrow_mut();
        let height = to_pixels(track.h, self.scale.get());
        let pos = bar.along(track, at);
        let before = bar.target();
        match action {
            Bar::Down => bar.press(clock, height, pos),
            Bar::Move => bar.point(height, pos, track.contains(at)),
            Bar::Held => bar.held(clock, height, pos),
            Bar::Release => bar.release(track.contains(at)),
        }
        if before != bar.target() {
            self.layout
                .borrow_mut()
                .scroll(bar.target() as f32 / self.scale.get());
        }
    }
    fn well(&self, with: &Paint<'_, '_>, rect: Rect) -> Drawn<()> {
        let p = with.painter;
        let s = p.scale();
        self.scale.set(s);
        let px = |x| exact(x, s);
        let skin = with.skin;
        let fill = skin.colour(Token::Inset);
        skin.body(
            p,
            rect,
            Body {
                corner: Corner::Control,
                fill,
                edge: skin.colour(Token::Line),
                depth: Some(Recipe::Inset),
            },
        );
        skin.edge(
            p,
            rect,
            Corner::Control,
            skin.colour(Token::Focus)
                .at(self.ring.value(with.clock).into()),
            RING_WIDTH,
        );
        let (start, end) = (px(14.), px(6.));
        let pad = if self.field.multiline() { px(12.) } else { 0. };
        let wide = (rect.w - start - end).max(0.);
        let place = |x, w| {
            with.flow
                .place(Rect::new(x, pad, w, (rect.h - 2. * pad).max(0.)), rect.w)
                .moved(rect.x, rect.y)
        };
        let mut room = place(start, wide);
        let track = px(TRACK_WIDTH);
        self.track.set(None);
        if self.field.multiline() {
            let style = self.field.role.style(with.text);
            let mut full = self.full.borrow_mut();
            full.set(
                &self.display(),
                with.setter,
                Setting::words(style, wide.max(1.)),
                self.field.kind == super::Kind::Log,
                Some(room.h),
            )?;
            if full.height > room.h {
                room = place(start, (wide - track).max(0.));
                self.track.set(Some(place(start + wide - track, track)));
            }
        }
        self.inside(with, room, skin.colour(Token::Ink))?;
        if let Some(track) = self.track.get() {
            let l = self.layout.borrow();
            let mut bar = self.bar.borrow_mut();
            bar.set_extents(
                Extents {
                    viewport: to_pixels(room.h, s),
                    extent: to_pixels(l.height, s),
                },
                s,
            );
            bar.jump(to_pixels(l.dy, s));
            bar.paint(p, skin, with.clock, p.pixels(track), fill);
        }
        Ok(())
    }
}
pub enum Bar {
    Down,
    Move,
    Held,
    Release,
}

impl Widget for Editor {
    fn said(&self) -> crate::access::Said<'_> {
        self.accessible()
    }
    fn name(&self) -> &str {
        &self.field.name
    }
    fn widths(&self, _: &Measuring<'_>) -> Widths {
        Widths {
            least: 48.,
            ideal: 240.,
        }
    }
    fn height(&self, m: &Measuring<'_>, _: f32) -> f32 {
        let min = if self.field.multiline() { 96. } else { 36. };
        exact(min, m.scale)
            .max(m.measure.font_height(self.field.role.style(m.text)) + exact(2., m.scale))
    }
    fn ink(&self, s: &Skin) -> Option<Colour> {
        Some(s.colour(Token::Ink))
    }
    fn ground(&self, s: &Skin) -> Option<Colour> {
        Some(s.colour(Token::Inset))
    }
    fn paint(&self, with: &Paint<'_, '_>, r: Rect) {
        if let Err(err) = self.well(with, r) {
            with.setter.fail(err);
        }
    }
}
