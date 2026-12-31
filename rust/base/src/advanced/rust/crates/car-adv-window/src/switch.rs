//! C# NewRow puts the caption beside the switch, where a drop-down's
//! caption would go. The stock W1 switch handles every gesture and paints
//! the track. Expose the same caption as the switch's automation name.
use car_platform::ui::Rect;
use car_ui::{
    access::Said,
    chrome::Spoken,
    clock::Clock,
    controls::{Ability, Access, Control, Input, Reply, Touch, Where, switch::Switch},
    layout::{Measuring, Widths},
    tree::{Change, Paint, Widget},
};
pub struct Toggle {
    label: String,
    face: Spoken<Switch>,
}
impl Toggle {
    pub fn new(label: String, on: bool) -> Self {
        Self {
            label,
            face: Spoken(Switch::new("", on)),
        }
    }
}
impl Widget for Toggle {
    fn name(&self) -> &str {
        &self.label
    }
    fn said(&self) -> Said<'_> {
        let mut s = self.face.said();
        s.name = self.label.as_str().into();
        s
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        self.face.widths(m)
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        self.face.height(m, width)
    }
    fn overhang(&self) -> f32 {
        self.face.overhang()
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        self.face.paint(p, r)
    }
}
impl Control for Toggle {
    type Event = <Switch as Control>::Event;
    fn handle(&mut self, at: Where<'_>, i: Input) -> Reply<Self::Event> {
        self.face.handle(at, i)
    }
    fn access(&self) -> Access<'_> {
        Access {
            name: &self.label,
            ..self.face.access()
        }
    }
    fn touch(&self) -> &Touch {
        self.face.touch()
    }
    fn set_ability(&mut self, c: &Clock, a: Ability) -> Option<Change> {
        self.face.set_ability(c, a)
    }
}
#[test]
fn a_toggle_offers_a_change_without_setting_it() {
    use car_ui::{
        clock::Motion,
        controls::{By, Key},
        layout::Flow,
    };
    let clock = Clock::new(Motion::Nothing);
    let at = Where {
        clock: &clock,
        flow: Flow::LeftToRight,
        scale: 1.,
        rect: Rect::new(0., 0., 70., 40.),
    };
    let mut toggle = Toggle::new("Example".into(), false);
    assert_eq!(toggle.said().name, "Example");
    toggle.handle(at, Input::Focus(By::Keyboard));
    toggle.handle(at, Input::KeyDown(Key::Space));
    assert!(toggle.handle(at, Input::KeyUp(Key::Space)).event.is_some());
    assert!(!toggle.face.0.is_on());
}
