//! Views after the byte and JSON limits have been applied. An odd field
//! fails only the particular question asked of it.
use super::*;

pub(super) struct SessionMeta(pub Map);
impl SessionMeta {
    pub fn decode(value: Value) -> Option<Self> {
        let mut event = value.into_object().ok()?;
        if !pyval::is(event.get("type")?, "session_meta") {
            return None;
        }
        Some(Self(event.shift_remove("payload")?.into_object().ok()?))
    }
}

pub(super) struct ScanLine<'a> {
    pub kind: Option<&'a Value>,
    pub turn: Option<&'a Value>,
    pub error: Option<&'a Map>,
    pub limits: Option<&'a Map>,
    payload: &'a Map,
}
fn map(value: &Value) -> Option<&Map> {
    if let Value::Object(map) = value {
        Some(map)
    } else {
        None
    }
}
impl<'a> ScanLine<'a> {
    pub fn decode(event: &'a Map) -> Option<Self> {
        if !pyval::is(event.get("type")?, "event_msg") {
            return None;
        }
        let payload = map(event.get("payload")?)?;
        Some(Self {
            kind: payload.get("type"),
            turn: payload.get("turn_id"),
            error: payload.get("error").and_then(map),
            limits: payload.get("rate_limits").and_then(map),
            payload,
        })
    }

    pub fn trigger(&self, turn: Option<&str>) -> Option<TurnTrigger<'a>> {
        if !pyval::is(self.kind?, "task_started")
            || turn.is_some_and(|id| !self.turn.is_some_and(|v| pyval::is(v, id)))
        {
            return None;
        }
        let trigger = self
            .payload
            .get("turn_attribution")
            .and_then(map)
            .and_then(|m| m.get("turn_trigger"));
        Some(TurnTrigger(match trigger {
            Some(Value::Str(s)) => s.as_str(),
            _ => None,
        }))
    }
}
pub(super) struct TurnTrigger<'a>(pub Option<&'a str>);

#[test]
fn odd_trigger_is_a_matching_start_with_no_trigger() {
    let raw=car_machine::json::from_str(r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"x","turn_attribution":{"turn_trigger":3},"unknown":true}}"#).unwrap().into_object().unwrap();
    let line = ScanLine::decode(&raw).unwrap();
    assert!(line.trigger(Some("y")).is_none());
    assert_eq!(line.trigger(Some("x")).unwrap().0, None);
    assert_eq!(line.payload.get("unknown"), Some(&Value::Bool(true)));
}
