use super::*;
use crate::{layout::Side, theme::Token};
use car_platform::ui::Pixels as P;

impl Checks {
    // WindowAudit.cs 647-652. Do not flag a wrap where the whole line cannot fit.
    pub fn fact(&mut self, at: P, line: (i32, i32), available: i32) {
        self.require(line.0 > available || at.h <= line.1, "fact name wraps");
    }
    // WindowAudit.cs 1018-25. Check membership, not just coincident boxes.
    pub fn watcher(&mut self, t: &Tree, card: NodeId, start: NodeId, pause: NodeId) {
        let mut shown = vec![];
        t.walk(|n| shown.push(n.id));
        self.require(
            t.holder(start).is_some()
                && t.holder(start) == t.holder(pause)
                && inside(t, start, card),
            "watcher outside card",
        );
        self.require(shown.contains(&start), "Start absent");
        self.require(!shown.contains(&pause), "Pause beside Start");
    }
    // WindowAudit.cs 1037-80. Supply the ordered commands that reached paint.
    pub fn painted(
        &mut self,
        header: &crate::chrome::Header,
        hero: usize,
        paint: &[(car_platform::ui::frame::Button, P, usize)],
    ) {
        use car_platform::ui::frame::Button::*;
        let c = &header.caption;
        for (cmd, slot) in [
            (Minimise, c.minimise),
            (Maximise, c.maximise),
            (Close, c.close),
        ] {
            self.require(
                slot.is_some_and(|s| {
                    paint
                        .iter()
                        .any(|&(b, r, index)| cmd == b && r == s.at && index > hero)
                }),
                "caption absent or under hero",
            );
        }
    }
    // WindowAudit.cs 1319-81. Enumerate every displayed descendant of the block.
    pub fn pinned(&mut self, t: &Tree, block: NodeId, inner: P, id: NodeId, side: Side, gap: i32) {
        let mut ink = vec![];
        t.walk(|s| {
            if s.widget.is_some_and(|w| !w.name().is_empty())
                && inside(t, s.id, block)
                && !inside(t, s.id, id)
                && s.id != block
            {
                ink.push(t.pixels(s.id));
            }
        });
        self.pin(inner, t.pixels(id), side, gap, &ink)
    }
    // WindowAudit.cs 1564-79. Check the actual surfaces up to the next page.
    pub fn seated(
        &mut self,
        t: &Tree,
        skin: &Skin,
        list: NodeId,
        card: NodeId,
        columns: &[Column],
    ) {
        let mut node = list;
        let mut got_card = false;
        let mut canvas = false;
        let mut wrong = false;
        while let Some(up) = t.holder(node) {
            node = up;
            if let Some(colour) = t.widget(node).and_then(|w| w.ground(skin)) {
                if node == card {
                    got_card = colour == skin.colour(Token::Card);
                } else if got_card && colour == skin.colour(Token::Canvas) {
                    canvas = true;
                } else {
                    wrong = true;
                }
            }
            if t.page(node).is_some() {
                break;
            }
        }
        self.require(got_card && canvas && !wrong, "wrong list ground");
        self.list(t.pixels(list), Some(t.pixels(card)), columns);
    }
    pub fn answers(&mut self, first: P, second: P) {
        self.require(
            if first.y == second.y {
                if self.is_rtl() {
                    first.x < second.x
                } else {
                    first.x > second.x
                }
            } else {
                first.y < second.y
            },
            "wrong first button",
        );
    }
}
fn inside(t: &Tree, mut node: NodeId, block: NodeId) -> bool {
    loop {
        if node == block {
            return true;
        }
        let Some(id) = t.holder(node) else {
            return false;
        };
        node = id;
    }
}
