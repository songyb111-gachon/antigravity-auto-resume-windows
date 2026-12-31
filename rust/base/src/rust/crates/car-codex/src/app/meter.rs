//! Keep the timestamp of the actual read. No cache, retry or inference
//! from an old reset belongs here.
use super::*;

pub fn usage_reply(reply: &Value, read_at: Time) -> Read<Usage> {
    let map = crate::usage::parse_usage(reply).map_err(|_| malformed())?;
    usage(&map, read_at)
}

fn window(value: &Value) -> Read<Window> {
    let Value::Object(row) = value else {
        return Err(malformed());
    };
    let used = number(row, "used_percent")
        .filter(|u| u.is_finite() && *u >= 0.0)
        .ok_or_else(malformed)?;
    let bucket = word(row, "bucket").ok_or_else(malformed)?;
    let slot = word(row, "window").ok_or_else(malformed)?;
    let id = WindowId::read(&format!("{bucket}:{slot}")).filter(|name| {
        SPEC.quotas
            .iter()
            .any(|q| q.pool == POOL && q.windows.iter().any(|w| w.id == *name))
    });
    let length = int(row, "window_minutes")
        .and_then(|n| u64::try_from(n).ok())
        .and_then(|n| n.checked_mul(60))
        .map(Duration::from_secs);
    Ok(Window {
        used_percent: match row.get("used_percent") {
            Some(Value::Int(n)) if format!("{used:.0}") != n.to_string() => {
                Answer::of(None, "inexact_percent")
            }
            _ => Answer::Known(used),
        },
        length: Answer::of(length, "duration_unreported"),
        id: Answer::of(id, "unrecognized_window"),
        remaining: Answer::of(
            Remaining::share((1.0 - used / 100.0).max(0.0)),
            "unknown_remaining",
        ),
        reset: Answer::of(time(row, "reset_at").map(Reset::At), "unknown_reset"),
    })
}

fn usage(map: &Map, read_at: Time) -> Read<Usage> {
    let windows = match map.get("windows") {
        Some(Value::Array(rows)) => rows.iter().map(window).collect::<Read<Vec<_>>>()?,
        _ => Vec::new(),
    };
    let blocked = match word(map, "limit_type") {
        Some("spend_or_credits") => Some(Reason::new("account_spend_or_credit_block")),
        Some("unattributed") => Some(Reason::new("server_reports_rate_limit_reached")),
        _ => None,
    };
    let live = Live {
        windows,
        blocked: Answer::Known(blocked),
        read_at,
    };
    let live = match yes(map, "available") {
        None => Answer::of(None, "usage_unknown"),
        Some(old) if live.some_left().holds(|v| *v == old) => Answer::Known(live),
        Some(_) => return Err(malformed()),
    };
    Ok(Usage {
        quota: QuotaKey {
            pool: POOL,
            owner: Answer::of(None, "never_kept"),
        },
        live,
        last_stop: Found::partial(Vec::new(), "no_account_history"),
        paid: Answer::of(None, "paid_use_not_reported"),
    })
}

impl Meter for Codex<'_> {
    fn usage(&self, scope: &Scope, key: &QuotaKey) -> Read<Usage> {
        self.require(scope)?;
        if key.pool != POOL || matches!(key.owner, Answer::Known(_)) {
            return Err(wrong());
        }
        let at = (self.clock)();
        let answer = self.endpoint()?.limits()?;
        if (self.clock)() < at {
            return Err(ReadFault {
                kind: FaultKind::Changed,
                reason: Reason::FROM_LATER,
            });
        }
        usage(&answer, at)
    }
}
