//! The closed tables in ISurfaces.cs. Values inside a card or a popup
//! belong to that surface. Never reconstruct a view from the snapshot.
use car_machine::json::{self, Map, NULL, Options, Str, Value};

pub fn get<'a>(v: &'a Value, key: &str) -> &'a Value {
    if let Value::Object(map) = v {
        map.get(&Str::new(key)).unwrap_or(&NULL)
    } else {
        &NULL
    }
}
pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    if let Value::Str(s) = get(v, key) {
        s.as_str().unwrap_or_default()
    } else {
        ""
    }
}
pub fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Float(f) => Some(*f),
        Value::Int(i) => i.as_i64().map(|i| i as f64),
        _ => None,
    }
}
pub fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(k, v)| (Str::new(k), v))
            .collect::<Map>(),
    )
}
pub fn encode(value: &Value) -> Option<String> {
    json::to_string(value, &Options::wire()).ok()
}
pub fn decode(input: &str) -> Value {
    json::from_str(input).unwrap_or(Value::Null)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupCall {
    ListPending,
    GetStatus,
    SetEnabled,
    SetInterruptionRecovery,
    Postpone,
    Unpostpone,
    ReleaseHold,
    SetThreadTier,
    SetProjectRule,
    SetOnceWords,
}
impl PopupCall {
    fn name(self) -> &'static str {
        match self {
            Self::ListPending => "list_pending",
            Self::GetStatus => "get_status",
            Self::SetEnabled => "set_enabled",
            Self::SetInterruptionRecovery => "set_interruption_recovery",
            Self::Postpone => "postpone",
            Self::Unpostpone => "unpostpone",
            Self::ReleaseHold => "release_hold",
            Self::SetThreadTier => "set_thread_tier",
            Self::SetProjectRule => "set_project_rule",
            Self::SetOnceWords => "set_once_words",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    TrayStarted,
    Closed,
    CardsAttached,
    CardsDetached,
    Toggle(bool),
    Stop,
    Dashboard { page: Value, row: Value },
    Chat(String),
    NoticeAction(String),
    NoticeComplete { id: Value, shown: bool },
    Popup(PopupCall, Value),
    DisarmPower(Value),
    MarkSeen,
    FailureSeen(f64),
    Log(String),
    Numbers(u64),
}
impl Action {
    pub fn request(self) -> Value {
        let mut map = Map::new();
        let mut put = |key: &str, val: Value| {
            map.insert(Str::new(key), val);
        };
        let name = match self {
            Self::TrayStarted => "tray_started",
            Self::Closed => "closed",
            Self::CardsAttached => "cards_attached",
            Self::CardsDetached => "cards_detached",
            Self::Toggle(paused) => {
                put("paused", paused.into());
                "toggle"
            }
            Self::Stop => "stop",
            Self::Dashboard { page, row } => {
                put("page", page);
                put("row", row);
                "open_dashboard"
            }
            Self::Chat(thread) => {
                put("thread", thread.into());
                "open_chat"
            }
            Self::NoticeAction(uri) => {
                put("uri", uri.into());
                "notice_action"
            }
            Self::NoticeComplete { id, shown } => {
                put("id", id);
                put("shown", shown.into());
                "notice_complete"
            }
            Self::Popup(call, args) => {
                put("call", call.name().into());
                put("args", args);
                "popup"
            }
            Self::DisarmPower(nonce) => {
                put("nonce", nonce);
                "disarm_power"
            }
            Self::MarkSeen => "mark_seen",
            Self::FailureSeen(at) => {
                put("through", at.into());
                "failure_seen"
            }
            Self::Log(line) => {
                put("line", line.into());
                "log"
            }
            Self::Numbers(popups) => {
                // There is no managed heap or collector in this host.
                put("managed", 0.into());
                put("collections", 0.into());
                put("popups", popups.into());
                "numbers"
            }
        };
        map.shift_insert(0, Str::new("action"), name.into());
        Value::Object(map)
    }
}

pub trait Surfaces {
    fn start(&mut self, event: &Value);
    fn snapshot(&mut self, snapshot: &Value, popup: &Value);
    fn strings(&mut self, event: &Value);
    fn settings(&mut self, settings: &Value);
    fn notice(&mut self, notice: &Value);
    fn paint_cards(&mut self) {}
    fn demo(&mut self, notice: &Value) {
        self.notice(notice)
    }
    fn close(&mut self);
    fn openings(&self) -> u64 {
        0
    }
    fn tick(&mut self) -> Option<std::time::Duration> {
        None
    }
}

pub fn deliver(event: &Value, ui: &mut dyn Surfaces) -> Option<i32> {
    match text(event, "kind") {
        "surfaces" => ui.start(event),
        "snapshot" => ui.snapshot(get(event, "snapshot"), get(event, "popup")),
        "strings" => ui.strings(event),
        "settings" => ui.settings(get(event, "settings")),
        kind @ ("notice" | "demo") => {
            let notice = get(event, "notice");
            if kind == "demo" {
                ui.demo(notice)
            } else {
                ui.notice(notice)
            }
            // A later notice in this drain can immediately displace this one.
            ui.paint_cards();
        }
        "close" => ui.close(),
        "ended" => return Some(number(get(event, "exit_code")).map_or(1, |n| n as i32)),
        _ => {}
    }
    None
}
