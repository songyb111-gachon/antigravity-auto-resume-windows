//! WindowAudit.cs 79-329, 436-531, 697-824, 2170-2244.
//! The closure receives both logical orders with identical words and a frozen clock.
use super::*;
use car_platform::ui::Pixels;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Open,
    Resize,
    Return,
    Reopen,
    AtHeight(i32),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Match {
    Rigid,
    Words,
    Caption(i32),
    Fixed,
}
pub struct Sample {
    pub width: i32,
    pub height: i32,
    pub extent: i32,
    pub needed: i32,
    pub slots: Vec<(String, Pixels, Match)>,
    pub lines: Vec<String>,
}
/// Return the actual extent from a fresh layout at the requested height.
/// Both orders re-open after visiting the resized form.
pub fn drive<T: std::fmt::Debug>(
    states: &[T],
    mut layout: impl FnMut(&T, Flow, Phase) -> Sample,
) -> Vec<String> {
    let mut lines = vec![];
    for state in states {
        let mut across = Vec::new();
        for flow in [Flow::LeftToRight, Flow::RightToLeft] {
            let mut opening = None;
            for (i, phase) in [Phase::Open, Phase::Resize, Phase::Return, Phase::Reopen]
                .into_iter()
                .enumerate()
            {
                let mut s = layout(state, flow, phase);
                let mut c = Checks::new(1., flow);
                c.lines.append(&mut s.lines);
                if let Some(need) = opening {
                    if phase != Phase::Resize {
                        c.require(s.needed == need, "reopening changed measured need");
                    }
                } else {
                    opening = Some(s.needed);
                }
                if phase == Phase::Open {
                    let mut lo = 1;
                    let mut hi = s.height;
                    while lo < hi {
                        let mid = lo + (hi - lo) / 2;
                        let x = layout(state, flow, Phase::AtHeight(mid));
                        if x.extent <= mid {
                            hi = mid
                        } else {
                            lo = mid + 1
                        }
                    }
                    let mut fit = layout(state, flow, Phase::AtHeight(lo));
                    let smaller = layout(state, flow, Phase::AtHeight(lo - 1));
                    c.shortest(lo, fit.extent, smaller.extent);
                    c.lines.append(&mut fit.lines);
                }
                if flow == Flow::LeftToRight {
                    across.push(s)
                } else {
                    let old = &across[i];
                    c.require(old.width == s.width, "mirror holder changed");
                    c.slots(old.width, &old.slots, &s.slots);
                }
                for line in c.lines {
                    lines.push(format!("{state:?} {phase:?} {flow:?} {line}"));
                }
            }
        }
    }
    lines
}
impl Checks {
    pub fn slots(
        &mut self,
        width: i32,
        left: &[(String, Pixels, Match)],
        right: &[(String, Pixels, Match)],
    ) {
        let mut across = vec![];
        let mut back = vec![];
        for (id, rect, kind) in left {
            let mut r = *rect;
            if let Some((_, other, k)) = right.iter().find(|(name, ..)| name == id) {
                match (kind, k) {
                    (Match::Words, Match::Words) => r.w = other.w,
                    (Match::Caption(a), Match::Caption(b)) => r.x -= b - a,
                    (Match::Fixed, Match::Fixed) => r.x = width - r.right(),
                    (Match::Rigid, Match::Rigid) => {}
                    _ => self.require(false, "mirror kind changed"),
                }
            }
            across.push((id.as_str(), r));
        }
        for (id, r, _) in right {
            back.push((id.as_str(), *r));
        }
        self.mirror(width, &across, &back);
    }
}
