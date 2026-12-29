//! Bounded live quota parser (quota.parse_usage and its helpers).
use crate::{
    errors::Pool,
    quota::{Bucket, Pools, QuotaReason, Reading, Window, unread},
    time,
};
use serde_json::Value;
pub(crate) fn epoch(s: &str) -> Option<f64> {
    let offset = if s.ends_with(['Z', 'z']) {
        0
    } else {
        let tail = s.get(s.len().checked_sub(6)?..)?;
        let sign = match tail.get(..1)? {
            "+" => 1,
            "-" => -1,
            _ => return None,
        };
        if tail.get(3..4)? != ":" {
            return None;
        }
        let h = time::digits(tail.get(1..3)?)?;
        let m = time::digits(tail.get(4..6)?)?;
        if h < 0 || m < 0 || h > 23 || m > 59 {
            return None;
        }
        sign * (h * 3600 + m * 60)
    };
    let core = s.get(
        ..s.len()
            .checked_sub(if s.ends_with(['Z', 'z']) { 1 } else { 6 })?,
    )?;
    if core.len() > 29 {
        return None;
    }
    Some(time::utc(&format!("{core}Z"))? - offset as f64)
}

fn bucket(raw: &Value) -> Option<Bucket> {
    let obj = raw.as_object()?;
    let disabled = match obj.get("disabled") {
        Some(v) => v.as_bool()?,
        None => false,
    };
    let fraction = obj.contains_key("remaining_fraction");
    let remaining = raw[if fraction {
        "remaining_fraction"
    } else {
        "remaining_amount"
    }]
    .as_f64()
    .filter(|n| n.is_finite() && *n >= 0.0);
    let reset_at = raw["reset_time"].as_str().and_then(epoch);
    if !disabled && (remaining.is_none() || !raw["reset_time"].is_null() && reset_at.is_none()) {
        return None;
    }
    let window = match raw["window"].as_str() {
        Some("5h") => Some(Window::FiveHours),
        Some("weekly") => Some(Window::Weekly),
        _ => None,
    };
    Some(Bucket {
        id: raw["id"].as_str()?.to_owned(),
        window,
        disabled,
        remaining,
        fraction,
        reset_at,
    })
}

fn pool_reading(pool: Pool, buckets: Vec<Bucket>) -> Reading {
    let mut binding = buckets.iter().filter(|b| !b.disabled).peekable();
    let mut result = if buckets.is_empty() {
        Reading::new(pool, None, None, QuotaReason::PoolAbsent)
    } else if binding.peek().is_none() {
        Reading::new(pool, None, None, QuotaReason::NoBindingBucket)
    } else {
        let empty: Vec<_> = binding.filter(|b| b.remaining == Some(0.0)).collect();
        let reset_at = if empty.iter().all(|b| b.reset_at.is_some()) {
            empty.iter().filter_map(|b| b.reset_at).reduce(f64::max)
        } else {
            None
        };
        Reading::new(
            pool,
            Some(empty.is_empty()),
            reset_at,
            QuotaReason::LiveReading,
        )
    };
    result.buckets = buckets;
    result
}

/// Parse measured JSON quota output under the 256 KiB cap (`quota.parse_usage`).
pub fn parse_usage(raw: &[u8]) -> Pools {
    fn parse(raw: &[u8]) -> Option<Pools> {
        if raw.len() > 256 * 1024 {
            return None;
        }
        let data = crate::json_input::parse(raw)?;
        let obj = data.as_object()?;
        if obj
            .get("status")
            .is_some_and(|v| v.as_str() != Some("SUCCESS"))
        {
            return None;
        }
        let groups = data["command"]["data"]["groups"].as_array()?;
        let mut gemini = Vec::new();
        let mut claude_gpt = Vec::new();
        for group in groups {
            for raw in group["buckets"].as_array()? {
                let id = raw["id"].as_str()?;
                let target = if id.starts_with("gemini-") {
                    &mut gemini
                } else if id.starts_with("3p-")
                    || group["name"].as_str().is_some_and(|n| {
                        let n = n.to_lowercase();
                        n.contains("claude") || n.contains("gpt")
                    })
                {
                    &mut claude_gpt
                } else {
                    continue;
                };
                if raw["remaining_fraction"].is_number()
                    && raw["remaining_fraction"]
                        .as_f64()
                        .is_none_or(|n| !(0.0..=1.0).contains(&n))
                {
                    return Some(unread(QuotaReason::InvalidFraction));
                }
                target.push(bucket(raw)?);
            }
        }
        Some(Pools {
            gemini: pool_reading(Pool::Gemini, gemini),
            claude_gpt: pool_reading(Pool::ClaudeGpt, claude_gpt),
        })
    }
    parse(raw).unwrap_or_else(|| unread(QuotaReason::AgyOutputUnreadable))
}
