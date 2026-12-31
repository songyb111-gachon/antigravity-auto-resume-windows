use super::*;
use crate::{Facts, HANDED_OVER, Words};
use car_ui::clock::Clock;

#[test]
fn restore_directly_hidden_modal_until_closed() {
    let c = Clock::at_moment(Duration::ZERO);
    for pick in [false, true] {
        let mut w = Window::new(Flow::update(Facts::default(), pick), Words::new("en"));
        let mut f = Follow::default();
        w.shown(&c);
        assert_eq!(f.restore(&w, true), Some(false));
        w.modal = true;
        assert_eq!(f.restore(&w, false), Some(false));
        assert_eq!(f.restore(&w, true), Some(true));
        assert_eq!(f.consider(Duration::ZERO, true, true), Some(true));
        assert_eq!(f.restore(&w, true), Some(false));
        assert_eq!(f.consider(Duration::ZERO, false, false), Some(false));
        w.ended(&c, 0, false);
        assert_eq!(f.restore(&w, true), Some(true));
        w.close(Close::User);
        assert_eq!(f.restore(&w, true), None);
        let mut outgoing = Window::new(Flow::update(Facts::default(), pick), Words::new("en"));
        outgoing.shown(&c);
        f.consider(Duration::ZERO, true, true);
        outgoing.ended(&c, HANDED_OVER, false);
        assert_eq!(f.restore(&outgoing, true), None);
    }
}
