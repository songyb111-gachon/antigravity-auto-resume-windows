//! The modern map wins only when nonempty. Keep its original order and
//! distinguish an odd bucket from an omitted one.
use super::*;
use car_machine::lax::{Decode, Lax};

pub(super) struct Bucket(pub Map);

// Only a direct window can describe an additional limit. Ignore new metadata.
pub(super) fn extra_windows_clear(bucket: &Map) -> bool {
    bucket.iter().all(|(key, value)| {
        if matches!(
            key.as_str(),
            Some(
                "primary"
                    | "secondary"
                    | "limitId"
                    | "limitName"
                    | "planType"
                    | "credits"
                    | "rateLimitReachedType"
                    | "spendControlReached"
            )
        ) {
            return true;
        }
        let Value::Object(window) = value else {
            return true;
        };
        let Some(used) = window.get("usedPercent") else {
            return true;
        };
        valid_window(window) && pyval::less(used, &Value::from(100)) == Ok(true)
    })
}

impl Decode for Bucket {
    fn decode(value: &Value) -> Option<Self> {
        match value {
            Value::Object(map) => Some(Self(map.clone())),
            _ => None,
        }
    }
    fn encode(&self) -> Value {
        Value::Object(self.0.clone())
    }
}

pub(super) struct RateLimits<'a> {
    pub buckets: Vec<(&'a str, Lax<Bucket>)>,
}

impl<'a> RateLimits<'a> {
    pub fn decode(reply: &'a Map) -> Self {
        let buckets = match reply.get("rateLimitsByLimitId") {
            Some(Value::Object(map)) if !map.is_empty() => map
                .iter()
                .map(|(id, value)| {
                    let bucket = Bucket::decode(value)
                        .map(Lax::Typed)
                        .unwrap_or_else(|| Lax::Odd(value.clone()));
                    (id.as_str().unwrap_or(""), bucket)
                })
                .collect(),
            Some(value) if !matches!(value, Value::Null | Value::Object(_)) => Vec::new(),
            _ => match reply.get("rateLimits").and_then(Bucket::decode) {
                Some(bucket) => vec![("legacy", Lax::Typed(bucket))],
                None => Vec::new(),
            },
        };
        Self { buckets }
    }
}

#[test]
fn every_bucket_survives_in_order() {
    let raw = car_machine::json::from_str(
        r#"{"rateLimitsByLimitId":{"premium":{},"other":[1]},"rateLimits":{}}"#,
    )
    .unwrap()
    .into_object()
    .unwrap();
    let limits = RateLimits::decode(&raw);
    assert_eq!(limits.buckets.len(), 2);
    assert_eq!(limits.buckets[0].0, "premium");
    assert!(limits.buckets[1].1.is_odd());
    assert_eq!(
        limits.buckets[1].1.to_value(),
        Value::Array(vec![Value::from(1)])
    );
}
