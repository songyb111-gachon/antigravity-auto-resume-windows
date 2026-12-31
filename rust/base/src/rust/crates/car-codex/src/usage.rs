//! `codex/usage.py`: Codex's usage reply, read to an allowlist of numbers.
//!
//! Never the account it belongs to, never a plan name, never a balance: the fields below and nothing else, so a
//! reply that grows cannot start carrying something this product then logs.

mod wire;
use car_machine::domain::states;
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::{self, Py};

fn entry(pairs: Vec<(&'static str, Value)>) -> Map {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::lit(key), value);
    }
    map
}

fn unknown() -> Map {
    entry(vec![
        ("available", Value::Null),
        ("reset_at", Value::Null),
        ("limit_type", Value::lit("unknown")),
        ("reason", Value::lit("usage_snapshot_unknown")),
    ])
}

use car_machine::json::NULL;

fn field<'a>(map: &'a Map, key: &str) -> &'a Value {
    map.get(key).unwrap_or(&NULL)
}

/// `machine.epoch(value, *EPOCH_USAGE, integer=True, exact=True, finite=False)`.
fn usage_epoch(value: &Value) -> Py<bool> {
    let (low, high) = states::EPOCH_USAGE;
    states::epoch(value, low, high, true, false)
}

// All directly exposed windows must use the same units and numeric domains.
// Percentages at or above 100 still prove exhaustion for known windows.
// A number past every comparison is not a valid one.
fn valid_window(window: &Map) -> bool {
    let zero = Value::from(0);
    let used = field(window, "usedPercent");
    let duration = field(window, "windowDurationMins");
    let reset = field(window, "resetsAt");
    pyval::is_number(used)
        && pyval::is_finite(used) == Ok(true)
        && pyval::less(used, &zero) == Ok(false)
        && (matches!(duration, Value::Null)
            || pyval::is_int(duration) && pyval::greater(duration, &zero) == Ok(true))
        && (matches!(reset, Value::Null) || usage_epoch(reset) == Ok(true))
}

/// `parse_usage(value)`: allowlist numeric usage fields. Never retain account IDs, banners or credits.
pub fn parse_usage(value: &Value) -> Py<Map> {
    let Value::Object(reply) = value else {
        return Ok(unknown());
    };
    // Codex's own word on the included usage. It answers null, with good windows beside it, whenever the backend's
    // reply names no account to match with the one signed in: null says no more than a reply without the field.
    let ordinary_usage = reply.get("ordinaryUsageAllowed");
    if !matches!(ordinary_usage, None | Some(Value::Null | Value::Bool(_))) {
        return Ok(unknown());
    }
    let buckets = wire::RateLimits::decode(reply).buckets;
    let mut windows: Vec<Value> = Vec::new();
    let mut blocked: Vec<Map> = Vec::new();
    let (mut spending, mut explicit_limit, mut named) = (false, false, !buckets.is_empty());
    let mut understood = true;
    for (word, bucket) in &buckets {
        let word = *word;
        let Some(wire::Bucket(bucket)) = bucket.typed() else {
            return Ok(unknown());
        };
        named &= bucket.contains_key("primary") && bucket.contains_key("secondary");
        let safe_id = if ["codex", "premium", "legacy"].contains(&word) {
            word
        } else {
            "other"
        };
        if !matches!(
            field(bucket, "spendControlReached"),
            Value::Null | Value::Bool(_)
        ) {
            return Ok(unknown());
        }
        // The spend cap can be reached while Codex still permits included usage.
        spending |= !matches!(ordinary_usage, Some(Value::Bool(true)))
            && matches!(bucket.get("spendControlReached"), Some(Value::Bool(true)));
        understood &= wire::extra_windows_clear(bucket);
        match field(bucket, "rateLimitReachedType") {
            Value::Null => {}
            Value::Str(kind) => match kind.as_str() {
                Some("rate_limit_reached") => explicit_limit = true,
                Some(
                    "workspace_owner_credits_depleted"
                    | "workspace_member_credits_depleted"
                    | "workspace_owner_usage_limit_reached"
                    | "workspace_member_usage_limit_reached",
                ) => spending = true,
                _ => understood = false,
            },
            _ => return Ok(unknown()),
        }
        for slot in ["primary", "secondary"] {
            let window = field(bucket, slot);
            if matches!(window, Value::Null) {
                continue;
            }
            let Value::Object(window) = window else {
                return Ok(unknown());
            };
            let used = field(window, "usedPercent");
            if !pyval::is_number(used) || !pyval::is_finite(used)? || !valid_window(window) {
                return Ok(unknown());
            }
            let duration = field(window, "windowDurationMins");
            let resets_at = field(window, "resetsAt");
            let found = entry(vec![
                ("bucket", Value::from(safe_id)),
                ("window", Value::from(slot)),
                ("used_percent", used.clone()),
                ("window_minutes", duration.clone()),
                ("reset_at", resets_at.clone()),
            ]);
            windows.push(Value::Object(found.clone()));
            if !pyval::less(used, &Value::from(100))? {
                blocked.push(found);
            }
        }
    }
    let any_windows = !windows.is_empty();
    let windows_value = Value::Array(windows);
    if spending {
        return Ok(entry(vec![
            ("available", Value::Bool(false)),
            ("reset_at", Value::Null),
            ("limit_type", Value::lit("spend_or_credits")),
            ("reason", Value::lit("account_spend_or_credit_block")),
            ("windows", windows_value),
        ]));
    }
    if !blocked.is_empty() {
        let resets: Vec<&Value> = blocked.iter().map(|each| field(each, "reset_at")).collect();
        let reset = if resets.iter().all(|each| !matches!(each, Value::Null)) {
            pyval::max(&resets)?.clone()
        } else {
            Value::Null
        };
        let mut kinds: Vec<String> = blocked
            .iter()
            .map(|each| {
                let minutes = field(each, "window_minutes");
                let word = if pyval::truthy(minutes) {
                    car_machine::pytext::py_str(minutes)
                } else {
                    "unknown".to_owned()
                };
                format!("{word}m")
            })
            .collect();
        kinds.sort();
        kinds.dedup();
        return Ok(entry(vec![
            ("available", Value::Bool(false)),
            ("reset_at", reset),
            ("limit_type", Value::from(kinds.join(","))),
            (
                "reason",
                Value::lit("one_or_more_exposed_windows_exhausted_blocking_bucket_not_attributed"),
            ),
            ("windows", windows_value),
        ]));
    }
    if explicit_limit {
        return Ok(entry(vec![
            ("available", Value::Bool(false)),
            ("reset_at", Value::Null),
            ("limit_type", Value::lit("unattributed")),
            ("reason", Value::lit("server_reports_rate_limit_reached")),
            ("windows", windows_value),
        ]));
    }
    if matches!(ordinary_usage, Some(Value::Bool(false))) {
        return Ok(entry(vec![
            ("available", Value::Bool(false)),
            ("reset_at", Value::Null),
            ("limit_type", Value::lit("unattributed")),
            (
                "reason",
                Value::lit("server_reports_ordinary_usage_blocked"),
            ),
            ("windows", windows_value),
        ]));
    }
    // Preserve a proven block. No partially understood reply can grant availability.
    if !understood && any_windows {
        return Ok(unknown());
    }
    if any_windows {
        return Ok(entry(vec![
            ("available", Value::Bool(true)),
            ("reset_at", Value::Null),
            ("limit_type", Value::lit("exposed_windows")),
            (
                "reason",
                Value::lit("exposed_windows_available_specific_model_bucket_not_guaranteed"),
            ),
            ("windows", windows_value),
        ]));
    }
    if named {
        // Fourth round A2: every bucket names both windows and exposes neither (null): a known answer that tells
        // nothing, as a refusal does: the record waits usage_unknown, and the method is not "Codex changed".
        return Ok(entry(vec![
            ("available", Value::Null),
            ("reset_at", Value::Null),
            ("limit_type", Value::lit("unknown")),
            ("reason", Value::lit("usage_no_exposed_windows")),
            ("windows", Value::Array(Vec::new())),
        ]));
    }
    Ok(unknown())
}
