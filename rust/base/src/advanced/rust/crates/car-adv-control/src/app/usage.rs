//! The generic meter displays only what the app reports. A reading is never a send decision.
use super::*;
use crate::control::kit::{object, text};
use car_machine::app::{error::Reason, evidence::Reset};

pub(super) fn display(answer: Answer<Value>) -> Value {
    match answer {
        Answer::Known(view) => view,
        Answer::Unknown(why) => object(vec![("unknown", text(why.as_str()))]),
    }
}

pub(super) fn view(
    spec: &Spec,
    meter: &dyn Meter,
    scope: &Scope,
    key: &QuotaKey,
    now: f64,
) -> Answer<Value> {
    let Some(pool) = spec.quotas.iter().find(|pool| pool.pool == key.pool) else {
        return Answer::Unknown(Reason::NOT_THE_QUESTION);
    };
    if scope.product() != spec.product.id
        || !key
            .owner
            .as_ref()
            .holds(|owner| owner.product() == scope.product())
    {
        return Answer::Unknown(key.owner.why_unknown().unwrap_or(Reason::NOT_THE_QUESTION));
    }
    let reading = match meter.usage(scope, key) {
        Ok(reading) => reading,
        Err(fault) => return Answer::Unknown(fault.reason),
    };
    if !matches!(reading.quota.same(key), Answer::Known(true)) {
        return Answer::Unknown(Reason::NOT_THE_QUESTION);
    }
    reading.live.and_then(|live| {
        if !now.is_finite() || live.read_at.seconds() > now {
            return Answer::Unknown(Reason::FROM_LATER);
        }
        if live.windows.is_empty() || !live.complete(pool.windows.iter().map(|window| &window.id)) {
            return Answer::Unknown(Reason::new("incomplete_windows"));
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut rows = Vec::new();
        for window in live.windows {
            let Answer::Known(id) = window.id else {
                return Answer::Unknown(Reason::UNNAMED);
            };
            if !seen.insert(id.clone()) {
                return Answer::Unknown(Reason::AMBIGUOUS);
            }
            let used = match window.used_percent {
                // A pool can be over its quota. Preserve the observation, including overage.
                Answer::Known(value) if value.is_finite() && value >= 0.0 => Value::Float(value),
                Answer::Known(_) => return Answer::Unknown(Reason::new("invalid_percent")),
                Answer::Unknown(why) => return Answer::Unknown(why),
            };
            let minutes = match window.length {
                Answer::Known(span)
                    if span.as_secs() > 0
                        && span.as_secs().is_multiple_of(60)
                        && span.subsec_nanos() == 0 =>
                {
                    Value::from((span.as_secs() / 60) as i64)
                }
                _ => Value::Null,
            };
            let reset = match window.reset {
                Answer::Known(Reset::At(at)) => Value::Float(at.seconds()),
                _ => Value::Null,
            };
            rows.push(object(vec![
                ("bucket", text(key.pool.as_str())),
                ("window", text(id.as_str())),
                ("window_minutes", minutes),
                ("used_percent", used),
                ("reset_at", reset),
            ]));
        }
        Answer::Known(object(vec![
            ("read_at", Value::Float(live.read_at.seconds())),
            ("windows", Value::Array(rows)),
        ]))
    })
}
