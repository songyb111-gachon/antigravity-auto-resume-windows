//! Meter rows and wrap-up reminders. A missing reset cannot trigger a threshold.
use crate::{
    digest::sha256_hex,
    errors::Pool,
    quota::{Bucket, Pools, Window},
    step_id::is_uuid,
};
use serde_json::Value;
use std::collections::BTreeSet;

pub use crate::quota::live_windows;
const WINDOWS: [u32; 2] = [300, 10080];

fn key(stage: &str, minutes: u32) -> Option<String> {
    let suffix = match minutes {
        300 => "five_hour",
        10080 => "weekly",
        _ => return None,
    };
    Some(format!("{stage}_{suffix}"))
}

pub fn percent(options: &Value, capability: &str, minutes: u32) -> Option<i64> {
    let stage = match capability {
        "usage_meter" => "warn",
        "usage_wrap_up" => "wrap",
        "usage_pause" => "pause",
        _ => return None,
    };
    options.get(key(stage, minutes)?)?.as_i64()
}

pub fn reached(row: &Value, threshold: Option<i64>, now: f64) -> bool {
    matches!((row["used_percent"].as_f64(), threshold, row["reset_at"].as_i64()),
        (Some(used), Some(limit), Some(reset)) if used >= limit as f64 && now < reset as f64 + 60.0)
}

pub fn acting(options: &Value) -> Vec<u32> {
    WINDOWS
        .into_iter()
        .filter(|m| {
            key("window", *m).is_some_and(|k| options.get(k).is_none_or(|v| v.as_i64() == Some(1)))
        })
        .collect()
}

pub fn order_problem(
    values: &Value,
    minutes: &[u32],
) -> (Option<&'static str>, Option<&'static str>) {
    let mut warning = None;
    for &m in minutes {
        let stage = |cap: &str, name: &str, default| {
            let k = key(name, m)?;
            values[cap].get(k).map_or(Some(default), Value::as_i64)
        };
        let (Some(warn), Some(wrap), Some(words), Some(forced)) = (
            stage("usage_meter", "warn", 85),
            stage("usage_wrap_up", "wrap", 90),
            stage("usage_wrap_up", "stop_words", 95),
            stage("usage_pause", "pause", 97),
        ) else {
            return (Some("order"), None);
        };
        if warn > wrap || wrap >= words {
            return (Some("order"), None);
        }
        if forced < words {
            warning = Some("stop_before_words");
        }
    }
    (None, warning)
}

pub fn windows(rows: &[Value]) -> impl Iterator<Item = &Value> {
    rows.iter()
        .filter(|row| matches!(row["minutes"].as_u64(), Some(300 | 10080)))
}

pub fn before_change(row: &Value, changed: Option<f64>) -> bool {
    changed.is_some_and(|at| at >= row["read_at"].as_f64().unwrap_or(0.0))
}

pub fn paused_until(armed: bool, rows: &[Value], pool: Pool, now: f64) -> Option<i64> {
    if !armed || pool == Pool::Unknown {
        return None;
    }
    rows.iter()
        .filter(|row| row["bucket"] == pool.as_str())
        .filter_map(|row| {
            let reset = row["paused_reset_at"].as_i64()?;
            (row["reset_at"].as_i64() == Some(reset) && now < reset as f64 + 60.0).then_some(reset)
        })
        .max()
}

pub fn pack_window(pool: Pool, window: Window, reset: u64) -> Option<u64> {
    let bits = match pool {
        Pool::Gemini => 0,
        Pool::ClaudeGpt => 2,
        Pool::Unknown => return None,
    } | u64::from(window == Window::Weekly);
    reset.checked_mul(4)?.checked_add(bits)
}

pub fn unpack_window(chain: u64) -> Option<(Option<Pool>, Window, Option<u64>)> {
    match chain {
        0 => None,
        300 => Some((None, Window::FiveHours, None)),
        10080 => Some((None, Window::Weekly, None)),
        n => Some((
            Some(if n & 2 == 0 {
                Pool::Gemini
            } else {
                Pool::ClaudeGpt
            }),
            if n & 1 == 0 {
                Window::FiveHours
            } else {
                Window::Weekly
            },
            Some(n / 4),
        )),
    }
}

/// Wrap-up uses the first matching bucket. The anchor uses the last.
pub fn bucket_of(pools: &Pools, pool: Pool, window: Window) -> Option<&Bucket> {
    pools
        .get(pool)?
        .buckets
        .iter()
        .find(|b| b.window == Some(window))
}

pub fn after_key(row: &Value) -> Option<String> {
    let thread = row["thread_id"].as_str().filter(|id| is_uuid(id))?;
    let chain = row["chain"].as_u64()?.to_string();
    let created = (row["created_at"].as_f64()? as i64).to_string();
    let bytes = serde_json::to_vec(&["after_reset", thread, "wrap", &chain, &created]).ok()?;
    Some(sha256_hex(&bytes))
}

pub fn awaited_resets(rows: &[Value]) -> Option<Vec<u64>> {
    let kept = rows
        .iter()
        .map(|r| r["answer_id"].as_str())
        .collect::<Option<BTreeSet<_>>>()?;
    let mut found = Vec::new();
    for row in rows {
        if row["kind"] != "wrap_up" || !matches!(row["reason"].as_str(), Some("delivered" | "sent"))
        {
            continue;
        }
        if let Some((_, _, Some(reset))) = row["chain"].as_u64().and_then(unpack_window)
            && !kept.contains(after_key(row)?.as_str())
        {
            found.push(reset.checked_add(60)?);
        }
    }
    Some(found)
}
