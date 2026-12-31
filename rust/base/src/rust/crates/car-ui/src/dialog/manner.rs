//! What the window over which a dialog stands does for it, beside drawing it and closing it. Whoever builds the dialog says so.
use super::*;

/// What becomes of an answer that would close it with yes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answers {
    #[default]
    Taken,
    /// The page looks at it first ([`Session::requested`]), and the dialog goes on meanwhile: it can be typed in, and closed.
    Open,
}

/// How tall it stands when what it shows changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Height {
    #[default]
    Kept,
    /// As tall as what it holds, about the same middle.
    Centred,
    /// As tall as what it holds, from the same top: at least `least`, and `margin` less than the screen at most. What does
    /// not fit is scrolled to.
    Grown { least: f32, margin: f32 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Manner {
    pub answers: Answers,
    pub height: Height,
    /// Files may be dropped on it.
    pub files: bool,
}

impl Dialog {
    /// Lays it out as tall as its manner says on a screen with `work` to stand in.
    pub fn fit(&mut self, setter: &Typesetter, m: Measuring<'_>, work: Pixels) -> Drawn<()> {
        let mut room = self.room;
        let px = |v: f32| (v * room.scale).round_ties_even() as i32;
        room.height = match self.manner.height {
            Height::Kept => room.height,
            Height::Centred => self.tree.tall(room.width, m),
            Height::Grown { least, margin } => self
                .tree
                .tall(room.width, m)
                .min(work.h - px(margin))
                .max(px(least)),
        };
        let title = self.name().to_owned();
        self.arrange(setter, m, room, &title)
    }

    /// [`Dialog::fit`], where something in it changed: whether it was laid out again. What was not showing has no room
    /// until then.
    pub fn follow(&mut self, setter: &Typesetter, m: Measuring<'_>, work: Pixels) -> Drawn<bool> {
        if !self.tree.is_stale(self.room) {
            return Ok(false);
        }
        self.fit(setter, m, work)?;
        Ok(true)
    }
}
