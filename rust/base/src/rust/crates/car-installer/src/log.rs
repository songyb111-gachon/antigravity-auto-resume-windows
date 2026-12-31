use car_platform::ui::{Colour, Rect};
use car_ui::{
    access::Said,
    edit::{Editor, Field},
    layout::{Measuring, Widths},
    paint::Skin,
    tree::{Paint, Widget},
};
pub(crate) struct Log(Editor);
impl Log {
    pub fn new(field: Field) -> Self {
        Self(Editor::new(field))
    }
}
impl std::ops::Deref for Log {
    type Target = Editor;
    fn deref(&self) -> &Editor {
        &self.0
    }
}
impl std::ops::DerefMut for Log {
    fn deref_mut(&mut self) -> &mut Editor {
        &mut self.0
    }
}
impl Widget for Log {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn said(&self) -> Said<'_> {
        self.0.said()
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        self.0.widths(m)
    }
    fn height(&self, m: &Measuring<'_>, w: f32) -> f32 {
        self.0.height(m, w)
    }
    fn ground(&self, s: &Skin) -> Option<Colour> {
        self.0.ground(s)
    }
    fn ink(&self, s: &Skin) -> Option<Colour> {
        self.0.ink(s)
    }
    fn paint(&self, w: &Paint<'_, '_>, r: Rect) {
        if let Err(e) = self.0.installer_well(w, r) {
            w.setter.fail(e)
        }
    }
}
