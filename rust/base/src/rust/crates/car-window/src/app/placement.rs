//! The Dashboard's last ordinary close. Replacements have their own placement.
use super::*;
use std::io::{Read as _, Write as _};

const FILE: &str = car_brand::names::DASHBOARD_PLACE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub bounds: Pixels,
    pub dpi: Dpi,
    pub maximized: bool,
}

pub(super) fn save(ordinary: bool, place: Option<Place>, root: &Path, window: &Window) {
    if ordinary && let Some(place) = place {
        place.close(root, window);
    }
}

impl Place {
    pub fn new(bounds: Pixels, dpi: Dpi, maximized: bool) -> Self {
        Self {
            bounds,
            dpi,
            maximized,
        }
    }

    fn close(mut self, root: &Path, window: &Window) {
        let stance = window.stance();
        self.resized(stance);
        if stance == Stance::Normal {
            self.bounds = window.place();
            self.dpi = window.dpi();
        } else if stance == Stance::Maximised {
            self.anchor(&Screens::now(), window.place());
        }
        self.write(root);
    }

    // Windows can move a maximised window directly to another screen.
    fn anchor(&mut self, screens: &Screens, at: Pixels) {
        if let Some(m) = screens.of(at)
            && screens.of(self.bounds) != Some(m)
        {
            let w = m.dpi.pixels(self.dpi.dips(self.bounds.w)).min(m.work.w);
            let h = m.dpi.pixels(self.dpi.dips(self.bounds.h)).min(m.work.h);
            let (x, y) = screen::centred(m.work, (w, h), m.work);
            self.bounds = Pixels::new(x, y, w, h);
            self.dpi = m.dpi;
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let mut fields = text.split_ascii_whitespace();
        let mut number = || fields.next()?.parse::<i32>().ok();
        let (x, y, w, h, dots, max) = (
            number()?,
            number()?,
            number()?,
            number()?,
            number()?,
            number()?,
        );
        if fields.next().is_some()
            || ![x, y, w, h].iter().all(|&v| i16::try_from(v).is_ok())
            || w <= 0
            || h <= 0
            || !(96..=768).contains(&dots)
            || !matches!(max, 0 | 1)
        {
            return None;
        }
        Some(Self {
            bounds: Pixels::new(x, y, w, h),
            dpi: Dpi::new(dots as u32),
            maximized: max == 1,
        })
    }

    fn read(path: &Path) -> Option<Self> {
        let mut text = String::new();
        std::fs::File::open(path)
            .ok()?
            .take(81)
            .read_to_string(&mut text)
            .ok()?;
        if text.len() > 80 {
            return None;
        }
        Self::parse(&text)
    }

    fn write(self, root: &Path) -> bool {
        let config = root.join(car_brand::names::STATE_DIR);
        let path = config.join(FILE);
        if Self::read(&path) == Some(self) {
            return false;
        }
        let Pixels { x, y, w, h } = self.bounds;
        let text = format!(
            "{x} {y} {w} {h} {} {}\n",
            self.dpi.dots(),
            u8::from(self.maximized)
        );
        if Self::parse(&text) != Some(self) {
            return false;
        }
        let tmp = config.join(car_brand::names::DASHBOARD_PLACE_TEMP);
        // A previous process may have stopped before the rename.
        if tmp.is_file() && std::fs::remove_file(&tmp).is_err() {
            return false;
        }
        let Ok(mut file) = std::fs::File::create_new(&tmp) else {
            return false;
        };
        let written = file.write_all(text.as_bytes());
        drop(file);
        if written.and_then(|_| std::fs::rename(&tmp, &path)).is_err() {
            let _ = std::fs::remove_file(tmp);
            return false;
        }
        true
    }

    fn apply(self, monitor: &screen::Monitor, request: &mut Request) {
        let mut at = self.bounds;
        let scale = |n| monitor.dpi.pixels(self.dpi.dips(n));
        at.w = scale(at.w);
        at.h = scale(at.h);
        // Reuse the Dashboard's minimum size and work-area limits. If either
        // would move or resize the saved rectangle, use the usual centre.
        request.bounds = Some(at);
        if opening(monitor.work, monitor.dpi, request, 0) == at {
            request.maximized = self.maximized;
        } else {
            request.bounds = None;
        }
    }

    pub fn resized(&mut self, stance: Stance) {
        if stance != Stance::Minimised {
            self.maximized = stance == Stance::Maximised;
        }
    }
}

fn ordinary(request: &Request, probe: bool) -> bool {
    !probe
        && request.bounds.is_none()
        && !request.maximized
        && !request.after_update
        && request.generation == 0
        && !request.late_words
        && request.frame == [0; 4]
}

pub(super) fn restore(
    root: &Path,
    screens: &Screens,
    request: &mut Request,
    probe: bool,
) -> (bool, Option<Pixels>) {
    if !ordinary(request, probe) {
        return (false, request.bounds);
    }
    let saved = Place::read(&root.join(car_brand::names::STATE_DIR).join(FILE));
    if let Some(place) = saved
        && let Some(monitor) = screens.of(place.bounds)
    {
        place.apply(monitor, request);
    }
    // Even an unusable rectangle tells us which monitor is nearest.
    (true, saved.map(|place| place.bounds))
}

#[cfg(test)]
mod tests;
