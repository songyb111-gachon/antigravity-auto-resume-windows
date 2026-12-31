use super::*;
pub(super) fn stops(tree: &Tree) -> Vec<NodeId> {
    let mut ids = vec![];
    tree.walk(|seen| {
        if let Some(w) = seen.widget {
            let said = w.said();
            if said.focus == access::Focus::Can && said.ready == access::Ready::Yes {
                ids.push(seen.id);
            }
        }
    });
    ids
}
pub fn tab(stops: &[NodeId], focus: Option<NodeId>, back: bool) -> Option<NodeId> {
    let n = stops.len();
    if n == 0 {
        return None;
    }
    let at = stops.iter().position(|id| Some(*id) == focus);
    Some(
        stops[if back {
            (at.unwrap_or(0) + n - 1) % n
        } else {
            at.map_or(0, |i| (i + 1) % n)
        }],
    )
}
type Check = Spoken<controls::check::Check>;
impl Dialog {
    pub fn checked(&self) -> Option<bool> {
        Some(self.tree.get::<Check>(self.choice?)?.0.is_on())
    }
    pub fn choose(&mut self, clock: &Clock, on: bool) {
        let Some(id) = self.choice else { return };
        self.tree.change::<Check>(id, |c| c.0.set_on(clock, on));
        if let Some(messages) = &self.messages {
            let text = &messages[usize::from(on)];
            self.tree.change::<Label>(self.body, |l| l.set_text(text));
            self.tree.change::<Editor>(self.body, |e| {
                e.load(text);
                Some(Change::Look)
            });
        }
    }
    pub fn cues(&mut self, show: bool) {
        for &(_, id) in &self.keys {
            self.tree.change::<AnswerButton>(id, |b| {
                b.show = show;
                Some(Change::Look)
            });
        }
    }
    pub(crate) fn character(&self, key: char, alt: bool) -> Option<Outcome> {
        if !alt
            && self
                .focus
                .is_some_and(|id| self.tree.get::<Editor>(id).is_some())
        {
            return None;
        }
        self.mnemonic(key)
    }
    pub fn activation(&mut self, clock: &Clock, on: bool) {
        if on {
            self.repair(clock);
            if let Some(id) = self.focus {
                self.focus(clock, id, By::Pointer)
            }
        } else if let Some(id) = self.focus {
            controls::tell::<Check>(&mut self.tree, id, clock, self.room.flow, Input::Blur);
            controls::tell::<AnswerButton>(&mut self.tree, id, clock, self.room.flow, Input::Blur);
            self.tree.change::<Editor>(id, |e| {
                e.focus(clock, false);
                Some(Change::Look)
            });
        }
    }
    fn repair(&mut self, clock: &Clock) -> bool {
        let ids = self.stops();
        if self.focus.is_none_or(|id| ids.contains(&id)) {
            return false;
        }
        self.activation(clock, false);
        self.focus = None;
        if let Some(&id) = ids.first() {
            self.focus(clock, id, By::Keyboard)
        }
        true
    }
    pub fn stops(&self) -> Vec<NodeId> {
        stops(&self.tree)
    }
    pub fn focus(&mut self, clock: &Clock, id: NodeId, by: By) {
        if !self.stops().contains(&id) {
            return;
        }
        for (node, input) in [(self.focus, Input::Blur), (Some(id), Input::Focus(by))] {
            if let Some(node) = node {
                controls::tell::<Check>(&mut self.tree, node, clock, self.room.flow, input);
                controls::tell::<AnswerButton>(&mut self.tree, node, clock, self.room.flow, input);
                self.tree.change::<Editor>(node, |e| {
                    e.focus(clock, input != Input::Blur);
                    Some(Change::Look)
                });
            }
        }
        self.focus = Some(id);
        access::show(&mut self.tree, clock, id);
    }
    /// The character from the current keyboard layout, after IME handling.
    pub(crate) fn mnemonic(&self, key: char) -> Option<Outcome> {
        self.keys
            .iter()
            .filter(|(c, _)| c.to_uppercase().eq(key.to_uppercase()))
            .find_map(|(_, id)| self.press(*id))
    }
    pub(crate) fn press(&self, id: NodeId) -> Option<Outcome> {
        if id == self.close {
            return Some(Outcome::Cancel);
        }
        if !self.stops().contains(&id) {
            return None;
        }
        if Some(id) == self.accept {
            Some(Outcome::Accept)
        } else if Some(id) == self.cancel {
            Some(Outcome::Cancel)
        } else {
            None
        }
    }
    pub(super) fn own_button(&self) -> bool {
        self.focus.is_some_and(|id| {
            Some(id) != self.accept
                && Some(id) != self.cancel
                && (self.tree.get::<Spoken<Button>>(id).is_some()
                    || self.tree.get::<Button>(id).is_some()
                    || self.tree.get::<Spoken<controls::link::Link>>(id).is_some())
        })
    }
    /// Give controls hosted by a dialog their own keys before trying its default.
    pub fn page_key(&self, k: Key) -> bool {
        if matches!(k.code, 13 | 27) {
            let mut open = false;
            self.tree.walk(|seen| {
                if let Some(w) = seen.widget {
                    open |= w.said().opened == Some(access::Opened::Open);
                }
            });
            if open {
                return true;
            }
        }
        if let Some(list) = self
            .focus
            .and_then(|id| self.tree.get::<crate::list::List>(id))
            && list.sortable
        {
            if k.code == 9 {
                return list.heading_focus.is_some() != k.held.shift;
            }
            if list.heading_focus.is_some() && matches!(k.code, 13 | 27) {
                return true;
            }
        }
        if k.code == 13 && self.own_button() {
            return true;
        }
        match k.code {
            13 => self
                .focus
                .and_then(|id| self.tree.get::<Editor>(id))
                .is_some_and(|e| e.field().multiline() && e.field().writable()),
            32 => self.focus.is_none_or(|id| {
                Some(id) != self.choice && self.tree.get::<AnswerButton>(id).is_none()
            }),
            _ => false,
        }
    }
    /// WinForms also processes repeat keydowns. Only the session commits an answer.
    pub fn key(&mut self, clock: &Clock, key: Key) -> Option<Outcome> {
        if self.page_key(key) {
            return None;
        }
        let lost = self.repair(clock);
        if key.code == 32 && !key.held.alt && !key.held.control {
            let id = self.focus?;
            let space = controls::Key::Space;
            let input = if key.down {
                Input::KeyDown(space)
            } else {
                Input::KeyUp(space)
            };
            if Some(id) == self.choice {
                if let Some(controls::Turned(on)) =
                    controls::tell::<Check>(&mut self.tree, id, clock, self.room.flow, input).event
                {
                    self.choose(clock, on)
                }
                return None;
            }
            controls::tell::<AnswerButton>(&mut self.tree, id, clock, self.room.flow, input)
                .event?;
            return self.press(id);
        }
        if !key.down || key.held.alt || key.held.control {
            return None;
        }
        let stops = self.stops();
        match key.code {
            9 => {
                if let Some(id) = tab(&stops, self.focus, key.held.shift) {
                    self.focus(clock, id, By::Keyboard);
                    if !key.held.shift {
                        let at = controls::Where {
                            clock,
                            rect: self.tree.rect(id),
                            scale: self.room.scale,
                            flow: self.room.flow,
                        };
                        self.tree.change::<crate::list::List>(id, |l| {
                            l.focus_heading(at, 0);
                            l.sortable.then_some(crate::tree::Change::Look)
                        });
                    }
                }
                None
            }
            13 if !lost => self
                .focus
                .and_then(|id| self.press(id))
                .or_else(|| self.default.and_then(|id| self.press(id))),
            27 => self.press(
                self.cancel
                    .filter(|id| self.tree.holds(*id))
                    .unwrap_or(self.close),
            ),
            _ => None,
        }
    }
}
