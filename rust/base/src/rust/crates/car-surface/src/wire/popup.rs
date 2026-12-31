use super::{array, object, text};
use car_machine::json::{Map, Str, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Monitoring,
    Waiting,
    Checking,
    Recovering,
    Paused,
    Attention,
}

owned_view!(PopupView);
impl PopupView {
    pub fn state(&self) -> Option<Activity> {
        match text(&self.map, "state")?.as_str()? {
            "monitoring" => Some(Activity::Monitoring),
            "waiting" => Some(Activity::Waiting),
            "checking" => Some(Activity::Checking),
            "recovering" => Some(Activity::Recovering),
            "paused" => Some(Activity::Paused),
            "attention" => Some(Activity::Attention),
            _ => None,
        }
    }
    pub fn title(&self) -> Option<&Str> {
        text(&self.map, "title")
    }
    pub fn light(&self) -> Option<&Str> {
        text(&self.map, "light")
    }
    pub fn state_text(&self) -> Option<&Str> {
        text(&self.map, "state_text")
    }
    pub fn more(&self) -> Option<&Str> {
        text(&self.map, "more")
    }
    pub fn empty(&self) -> Option<&Str> {
        text(&self.map, "empty")
    }
    pub fn zero_note(&self) -> Option<&Str> {
        text(&self.map, "zero_note")
    }
    pub fn notice(&self) -> Option<&Str> {
        text(&self.map, "notice")
    }
    pub fn error(&self) -> Option<&Str> {
        text(&self.map, "error")
    }
    pub fn toggle_text(&self) -> Option<&Str> {
        text(&self.map, "toggle_text")
    }
    pub fn dashboard_text(&self) -> Option<&Str> {
        text(&self.map, "dashboard_text")
    }
    pub fn observe_note(&self) -> Option<&Str> {
        text(&self.map, "observe_note")
    }
    pub fn usage_note(&self) -> Option<&Str> {
        text(&self.map, "usage_note")
    }

    pub fn counts(&self) -> Option<&[Value]> {
        array(&self.map, "counts")
    }
    pub fn tasks(&self) -> Option<&[Value]> {
        array(&self.map, "tasks")
    }
    pub fn paused(&self) -> Option<bool> {
        flag(&self.map, "paused")
    }
    pub fn toggle_busy(&self) -> Option<bool> {
        flag(&self.map, "toggle_busy")
    }
}

fn flag(map: &Map, key: &str) -> Option<bool> {
    match map.get(key)? {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotReady {
    NeverRead,
    ReadFailed,
    NoStatus,
}

#[derive(Debug)]
pub struct PopupField {
    pub view: Option<PopupView>,
    pub menus: Vec<(Value, Value)>,
    pub read: bool,
    pub attention: bool,
}

impl PopupField {
    pub fn read(value: Value) -> Option<Self> {
        let mut map = object(value)?;
        let view = match map.shift_remove("view")? {
            Value::Null => None,
            view => Some(PopupView::read(view)?),
        };
        let items = map.shift_remove("menus")?.into_array().ok()?;
        let mut menus = Vec::with_capacity(items.len());
        for item in items {
            let pair = item.into_array().ok()?;
            let [id, menu]: [Value; 2] = pair.try_into().ok()?;
            menus.push((id, menu));
        }
        Some(Self {
            view,
            menus,
            read: flag(&map, "read")?,
            attention: flag(&map, "attention")?,
        })
    }
    pub fn ready(&self) -> Result<(), NotReady> {
        if !self.read {
            return Err(NotReady::NeverRead);
        }
        let view = self.view.as_ref().ok_or(NotReady::NoStatus)?;
        if view.error().is_some() {
            return Err(NotReady::ReadFailed);
        }
        view.paused().ok_or(NotReady::NoStatus)?;
        Ok(())
    }
    pub fn into_value(self) -> Value {
        let mut map = Map::new();
        map.insert(
            "view".into(),
            self.view.map_or(Value::Null, PopupView::into_value),
        );
        map.insert(
            "menus".into(),
            Value::Array(
                self.menus
                    .into_iter()
                    .map(|(id, menu)| Value::Array(vec![id, menu]))
                    .collect(),
            ),
        );
        map.insert("read".into(), Value::Bool(self.read));
        map.insert("attention".into(), Value::Bool(self.attention));
        Value::Object(map)
    }
}
