use super::*;
use crate::{measure::padding, theme::TextSize};
use car_platform::ui::painter::{Bitmap, Ground};

// DashboardActions.cs 113-126. Measure the wrapped lines at the proposed width.
pub(super) fn message(body: &str, m: Measuring<'_>) -> f32 {
    let style = Role::Body.style(m.text);
    let exact = |v| controls::exact(v * m.text.factor(), m.scale);
    let top = exact(420.);
    let line = m.measure.extent(body, &Setting::line(style));
    let (a, b) = padding(line.height, m.scale);
    let used = m
        .measure
        .extent(body, &Setting::words(style, top - a - b))
        .width;
    (used + a + b).clamp(exact(300.), top)
}

// A dialog's theme, font family and caption command are fixed for its lifetime.
// A fitting heading keeps its leading ink when only spare width changes.
#[derive(PartialEq)]
struct InkKey {
    title: String,
    text: TextSize,
    scale: f32,
    flow: Flow,
    width: i32,
    height: i32,
    close: (i32, i32),
}
struct Measurement(InkKey, Option<(i32, i32)>);
#[derive(Default)]
pub(crate) struct Ink {
    saved: RefCell<Option<Measurement>>,
}

#[cfg(test)]
thread_local! { static SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
impl Dialog {
    #[cfg(test)]
    pub(crate) fn title_scans() -> usize {
        SCANS.get()
    }

    pub fn name(&self) -> &str {
        self.tree.get::<Root>(self.tree.root()).unwrap().name()
    }
    /// SoftChrome.cs 263-310,1748-64,1927-58. Measure actual device ink,
    /// including the ellipsis, with the same painter as the window.
    fn scan(
        &self,
        widget: &dyn Widget,
        rect: Pixels,
        setter: &Typesetter,
        text: TextSize,
        from_end: bool,
    ) -> Drawn<Option<i32>> {
        let scale = self.room.scale;
        let w = rect.w.clamp(1, 4096);
        let h = rect.h.max(1);
        let mut bitmap = Bitmap::new(
            self.skin.drawing(),
            w as u32,
            h as u32,
            scale,
            Ground::Opaque,
        )?;
        let ground = self.skin.colour(Token::Canvas);
        bitmap.draw(|painter| {
            painter.clear(ground);
            let clock = Clock::new(Motion::Nothing);
            let p = Paint {
                skin: &self.skin,
                painter,
                clock: &clock,
                flow: self.room.flow,
                ground,
                setter,
                text,
            };
            widget.paint(&p, Rect::new(0., 0., w as f32 / scale, h as f32 / scale));
        })?;
        let bytes = bitmap.pixels()?;
        Ok((0..w).find(|i| {
            let x = if from_end { w - 1 - i } else { *i };
            (0..h).any(|y| {
                let p = (4 * (y * w + x)) as usize;
                bytes[p].abs_diff(ground.b) > 48
                    || bytes[p + 1].abs_diff(ground.g) > 48
                    || bytes[p + 2].abs_diff(ground.r) > 48
            })
        }))
    }
    pub(crate) fn ink(&self, setter: &Typesetter, text: TextSize) -> Drawn<Option<(i32, i32)>> {
        let Some(title) = self.tree.get::<Title>(self.title) else {
            return Ok(None);
        };
        let room = self.tree.pixels(self.title);
        let close = self.tree.pixels(self.close);
        let m = Measuring {
            measure: setter,
            text,
            scale: self.room.scale,
        };
        let width = m.up(title.0.line(&m, Role::Heading).width) + 8;
        let key = InkKey {
            title: title.name().into(),
            text,
            scale: self.room.scale,
            flow: self.room.flow,
            width: room.w.clamp(1, 4096).min(width),
            height: room.h,
            close: (close.w, close.h),
        };
        if let Some(Measurement(old, value)) = &*self.ink_cache.saved.borrow()
            && *old == key
        {
            return Ok(*value);
        }
        #[cfg(test)]
        SCANS.set(SCANS.get() + 1);
        let lead = self
            .scan(
                title,
                self.tree.pixels(self.title),
                setter,
                text,
                self.room.flow == Flow::RightToLeft,
            )?
            .unwrap_or_else(|| {
                let scale = self.room.scale;
                let line = setter
                    .paragraph("Ag", &Setting::line(Role::Heading.style(text)))
                    .map_or(0., |l| l.extent().height);
                let (a, b) = padding(line, scale);
                ((a + b) * scale).round() as i32 / 2
            });
        let x = CaptionButton::new(Command::Close, "", self.skin.theme());
        let result = self
            .scan(&x, close, setter, text, true)?
            .map(|end| (lead, end));
        self.ink_cache.saved.replace(Some(Measurement(key, result)));
        Ok(result)
    }
    /// For the first layout and every size or title change (SoftChrome.cs 2220-37).
    pub fn arrange(
        &mut self,
        setter: &Typesetter,
        m: Measuring<'_>,
        room: Room,
        title: &str,
    ) -> Drawn<()> {
        self.room = room;
        setter.set_scale(room.scale);
        self.tree.change::<Root>(self.tree.root(), |r| {
            title.clone_into(&mut r.0);
            Some(Change::Look)
        });
        self.tree.change::<Title>(self.title, |t| t.0.set(title));
        self.tree.arrange(room, m);
        let Some((lead, end)) = self.ink(setter, m.text)? else {
            return Ok(());
        };
        let band = self.tree.holder(self.title).unwrap();
        let spacer = self.tree.shown_children(band)[1];
        let mut style = *self.tree.style(band);
        let scale = room.scale;
        let reserve = self.tree.pixels(spacer).w + (style.pad.end * scale).round() as i32;
        let inset = ((style.pad.start * scale).round() as i32 + lead - end).clamp(0, reserve);
        style.pad.end = inset as f32 / scale;
        self.tree.set_style(band, style);
        self.tree.set_style(
            spacer,
            Style::default().least((reserve - inset) as f32 / scale, 0.),
        );
        self.tree.arrange(room, m);
        Ok(())
    }
}
