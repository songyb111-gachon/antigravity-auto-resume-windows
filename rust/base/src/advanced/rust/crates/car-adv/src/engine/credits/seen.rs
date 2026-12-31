//! What a reading after a spend shows.

use car_machine::json::Value;

use super::*;

/// One fresh detailed reading after a `reset` (nothing where it fails or shows no window).
pub fn read_after(channel: &mut dyn Channel) -> Option<Value> {
    channel
        .call(credits::READ, Some(credits::detailed()))
        .ok()
        .and_then(|reply| credits::parse(&reply).ok())
        .filter(|parsed| !matches!(field(parsed, "windows"), Value::Null))
}

/// What one reading after a `reset` showed (seat rcnow): an outcome, or everything but the window's move (read again).
pub enum Seen2 {
    Judged(Outcome),
    Unmoved,
}

/// Seat nt-b (RC; NARROW-TRY-DESIGN 2.1): whether the reading `after` a `reset` shows what MR's automatic half shows -
/// the count down by exactly one, the rule's window moved (under 100 % or a new reset time) and ordinary usage allowed:
/// `Verified`; `Contradicted` where it shows otherwise; `Unknown` where it cannot tell (no reading, no count, no window).
/// Seat rcnow: the count and ordinary usage right but the window not moved yet is `Unmoved` - the caller reads once more.
pub fn spend_seen(seen: &Seen, after: Option<&Value>, family: &Family) -> Seen2 {
    let Some(after) = after else {
        return Seen2::Judged(Outcome::Unknown);
    };
    let (Value::Int(was), Value::Int(now)) = (&seen.count, field(after, "credits")) else {
        return Seen2::Judged(Outcome::Unknown);
    };
    let (Some(was), Some(now)) = (was.as_i64(), now.as_i64()) else {
        return Seen2::Judged(Outcome::Unknown);
    };
    if was.checked_sub(1) != Some(now) {
        return Seen2::Judged(Outcome::Contradicted);
    }
    match field(after, "ordinary_usage_allowed") {
        Value::Bool(true) => {}
        Value::Bool(false) => return Seen2::Judged(Outcome::Contradicted),
        _ => return Seen2::Judged(Outcome::Unknown),
    }
    let Ok(Some(window)) = resetwatch::family_window(field(after, "windows"), family) else {
        return Seen2::Judged(Outcome::Unknown);
    };
    let under = num(field(&window, "used_percent")).is_ok_and(|used| used < 100.0);
    let reset_at = field(&window, "reset_at");
    let moved =
        !matches!(reset_at, Value::Null) && !car_machine::pyval::eq(reset_at, &seen.reset_at);
    if under || moved {
        Seen2::Judged(Outcome::Verified)
    } else {
        Seen2::Unmoved
    }
}

// A crash after mark_asked may have left even the first request unwritten.
pub(super) fn retry_allowed(
    family: &Family,
    row: &Row,
    looked: &resetwatch::Looked,
    session: &mut Lazy<'_>,
) -> bool {
    let reading = looked
        .reading
        .clone()
        .filter(|reading| car_machine::pyval::truthy(field(reading, "expiry_known")))
        .or_else(|| {
            session
                .get()
                .ok()
                .and_then(|channel| read_after(channel.as_mut()))
        });
    let Some(reading) = reading else { return false };
    car_machine::pyval::truthy(field(&reading, "expiry_known"))
        && num(field(&reading, "credits")).is_ok_and(|n| n > 0.0)
        && resetwatch::family_window(field(&reading, "windows"), family)
            .ok()
            .flatten()
            .is_some_and(|window| {
                num(field(&window, "used_percent")).is_ok_and(|used| used >= 100.0)
                    && !matches!(field(&window, "reset_at"), Value::Null)
                    && field(&window, "reset_at") == get(row, "open_reset_at")
            })
}
