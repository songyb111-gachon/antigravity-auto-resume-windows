//! WindowRender.RenderCombo, RenderComboOpen and RenderDropList.
use super::*;
use car_platform::ui::Point;
use car_ui::render_job::{Answers, Json, window::Frame};

impl Settings {
    pub fn frame(
        &mut self,
        f: Frame<'_>,
        v: &mut View<'_>,
        answers: &Answers,
        notes: &mut Vec<String>,
    ) {
        let pick = f
            .map("combo")
            .as_object()
            .and_then(|o| o.iter().next_back())
            .and_then(|(field, value)| {
                let key = self.rows.names.iter().find(|(_, n)| *n == field)?.0;
                let index = self
                    .rows
                    .combos
                    .get(key)?
                    .iter()
                    .position(|s| value.as_str() == Some(s))?;
                Some((*key, index))
            });
        if self
            .rendered
            .as_ref()
            .is_some_and(|(k, _)| Some(*k) != pick.map(|p| p.0))
            && let Some((key, value)) = self.rendered.take()
            && let Some(name) = key.strip_prefix("setting.")
        {
            self.model.set(name, value.into());
            self.rebuild = true;
        }
        if let Some((key, index)) = pick
            && let Some(n) = self.rows.names.get(key)
            && self.rows.combos[key][index] != self.model.get(n)
        {
            if self.rendered.is_none() {
                self.rendered = Some((key, self.model.get(n).into()))
            }
            self.pick(key, index, v.data, &mut vec![]);
            if let Some(field) = v
                .nodes
                .id(key)
                .and_then(|id| v.tree.get::<dropdown::Field>(id))
            {
                field.combo.borrow_mut().select(Some(index));
            }
        }
        if self.section == "continuation"
            && let Some(c) = &mut self.continuation
            && let Some(payload) = c.payload(&self.model)
            && let Ok(arg) = payload.parse::<Json>()
        {
            let a = answers.ask("preview-continuation", Some(&arg));
            if let Ok(Value::Object(m)) = &car_machine::json::from_str(&a.to_string()) {
                let read = object(m, "result").cloned();
                if read != c.read {
                    c.read = read;
                    continuation::refresh(v, c.read.as_ref());
                }
            }
        }
        if self.rebuild {
            self.layout(v)
        } else if self.card {
            self.redraw(v)
        }
        self.update_controls(v);
        self.render_face(v, f.text("pressed"), f.text("hover"));
        let list = f.map("droplist");
        let time = |name: &str| {
            list[name]
                .as_f64()
                .filter(|x| *x >= 0.)
                .map(|t| std::time::Duration::from_millis(t.min(60000.) as u64))
        };
        let opening = |ms| car_ui::combo::Combo::opening(v.room.scale, ms);
        if let Some(close) = time("close_ms") {
            if self.rows.layer.pinned().is_none() {
                notes.push("the drop list closes with no picture of it open".into());
                return;
            }
            // The field closes on the frame's own clock; the list's last picture fades from what it was.
            let (from, rise) = opening(self.appearing);
            let part = close.as_secs_f64() / car_ui::clock::PRESS.as_secs_f64();
            let left = 1. - car_brand::motion::ease(part.min(1.));
            let alpha = (f64::from(from) * left).round_ties_even() as u8;
            self.rows.layer.pin((alpha, rise));
            if let Some(id) = list["field"]
                .as_str()
                .and_then(|name| v.nodes.id(&format!("setting.{name}")))
                && let Some(field) = v.tree.get::<dropdown::Field>(id)
            {
                field.combo.borrow_mut().close(v.clock, false);
                v.tree.change_all(Change::Look);
            }
            return;
        }
        let wanted = list["field"]
            .as_str()
            .filter(|_| list["close_ms"].as_f64().is_none_or(|t| t < 0.));
        let target = wanted.and_then(|n| v.nodes.id(&format!("setting.{n}")));
        if let Some(open) = self.rows.layer.open()
            && Some(open) != target
        {
            input::feed(v.tree, open, v.clock, v.room, Input::Blur);
            v.tree.change_all(Change::Look);
        }
        if let Some(id) = target
            && let Some(field) = v.tree.get::<dropdown::Field>(id)
        {
            let combo = field.combo.clone();
            combo.borrow_mut().expand(v.clock, false);
            self.appearing = time("appear_ms").unwrap_or(car_ui::clock::TRANSITION);
            self.rows.layer.show(v.tree, id, v.room);
            self.rows.layer.pin(opening(self.appearing));
            combo
                .borrow_mut()
                .pointer(v.clock, v.room.flow, Input::Leave);
            if let Some(value) = list["hover"].as_str()
                && let Some(options) = v.nodes.key(id).and_then(|k| self.rows.combos.get(k))
                && let Some(i) = options.iter().position(|s| s == value)
            {
                let mut c = combo.borrow_mut();
                if let Some(d) = c.position() {
                    let r = d.item(i, c.offset(v.clock));
                    c.pointer(
                        v.clock,
                        v.room.flow,
                        Input::Move(Point::new(r.x + r.w / 2., r.y + r.h / 2.)),
                    );
                }
            }
        } else if let Some(name) = wanted {
            notes.push(format!("no drop-down is called {name}"))
        } else {
            self.rows.layer.clear()
        }
    }
    fn render_face(&mut self, v: &mut View<'_>, pressed: Option<&str>, hover: Option<&str>) {
        let face = pressed
            .or(hover)
            .and_then(|key| v.nodes.id(key))
            .filter(|id| !v.nodes.buttons.contains(id))
            .map(|id| (id, pressed.is_some()));
        if self.face == face {
            return;
        }
        if let Some((id, _)) = self.face.take() {
            input::feed(v.tree, id, v.clock, v.room, Input::Lost);
            input::feed(v.tree, id, v.clock, v.room, Input::Leave);
        }
        if let Some((id, down)) = face {
            let at = v.tree.rect(id).centre();
            input::feed(v.tree, id, v.clock, v.room, Input::Move(at));
            if down && v.tree.get::<dropdown::Field>(id).is_none() {
                input::feed(v.tree, id, v.clock, v.room, Input::Down(at));
            }
        }
        self.face = face
    }
}
