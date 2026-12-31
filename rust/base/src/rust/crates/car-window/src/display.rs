//! DashboardData's words and clock, shared with Pending, History and Diagnostics.
use crate::data::Data;
mod desktop;
pub(crate) mod quota;
use car_machine::{
    json::{Map, Value},
    localclock::LocalClock,
};
use car_platform::localclock::Crt;
use car_words::l10n;

pub fn text<'a>(m: &'a Map, k: &str) -> Option<&'a str> {
    if let Value::Str(s) = m.get(k)? {
        s.as_str()
    } else {
        None
    }
}
pub fn object<'a>(m: &'a Map, k: &str) -> Option<&'a Map> {
    if let Value::Object(v) = m.get(k)? {
        Some(v)
    } else {
        None
    }
}
pub fn items<'a>(m: &'a Map, k: &str) -> &'a [Value] {
    if let Some(Value::Array(v)) = m.get(k) {
        v
    } else {
        &[]
    }
}
pub fn number(m: &Map, k: &str) -> f64 {
    match m.get(k) {
        Some(Value::Int(n)) => n.as_i64().unwrap_or_default() as f64,
        Some(Value::Float(n)) => *n,
        _ => 0.,
    }
}
pub fn yes(m: &Map, k: &str) -> bool {
    m.get(k) == Some(&Value::Bool(true))
}
pub fn conversation(m: &Map) -> String {
    ["name", "project", "cwd_basename"]
        .into_iter()
        .find_map(|k| text(m, k))
        .map(str::to_owned)
        .unwrap_or_else(|| {
            text(m, "thread_id")
                .unwrap_or_default()
                .chars()
                .take(8)
                .collect()
        })
}
pub fn usage_left(used: f64) -> i32 {
    100 - used.clamp(0., 100.).floor() as i32
}

pub struct Words<'a> {
    pub locale: &'a str,
    pub data: &'a Data,
}
impl Words<'_> {
    pub fn s(&self, key: &str) -> String {
        self.data.word(self.locale, key)
    }
    pub fn embed(&self, v: impl ToString) -> String {
        l10n::embedded(&Value::from(v.to_string()), self.locale)
    }
    pub fn field(&self, key: &str, name: &str, v: impl ToString) -> String {
        self.s(key).replace(&format!("{{{name}}}"), &self.embed(v))
    }
    pub fn age(&self, secs: f64) -> String {
        let n = secs.max(0.) as u64;
        let (key, div) = match n {
            0..=4 => return self.s("time.just_now"),
            5..=59 => ("time.seconds", 1),
            60..=3599 => ("time.minutes", 60),
            3600..=86399 => ("time.hours", 3600),
            _ => ("time.days", 86400),
        };
        self.field("time.ago", "time", self.field(key, "n", n / div))
    }
    pub fn ago(&self, at: f64) -> String {
        if at <= 0. {
            self.s("time.never")
        } else {
            self.age(self.data.now - at)
        }
    }
    pub fn countdown(&self, secs: f64) -> String {
        let n = secs.max(0.) as u64;
        match n {
            0..=59 => self.field("time.seconds", "n", n),
            60..=3599 => format!("{}:{:02}", n / 60, n % 60),
            _ => format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60),
        }
    }
    // StillClock is an epoch shift, independent of the frame's elapsed time and of the host zone.
    fn date(&self, t: f64) -> Option<(String, String)> {
        let (y, m, d, h, min) = if let Some(shift) = self.data.still_shift {
            let t = (t + shift).floor() as i64;
            let mut days = t.div_euclid(86400);
            let mut year = 1970;
            if !(0..=2932896).contains(&days) {
                return None;
            }
            loop {
                let feb = if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
                    29
                } else {
                    28
                };
                if days >= 337 + feb {
                    year += 1;
                    days -= 337 + feb;
                    continue;
                }
                let mut month = 1;
                for size in [31, feb, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
                    if days < size {
                        break;
                    }
                    days -= size;
                    month += 1
                }
                break (year, month, days + 1, t / 3600 % 24, t / 60 % 60);
            }
        } else {
            let tm = Crt.localtime(t).ok()?;
            (tm.year, tm.mon, tm.mday, tm.hour, tm.min)
        };
        Some((format!("{y:04}-{m:02}-{d:02}"), format!("{h:02}:{min:02}")))
    }
    pub fn clock_time(&self, at: f64) -> String {
        if at <= 0. {
            return String::new();
        }
        let Some((date, time)) = self.date(at) else {
            return String::new();
        };
        if self
            .date(self.data.now)
            .is_some_and(|(today, _)| today == date)
        {
            time
        } else {
            format!("{date} {time}")
        }
    }
    pub fn when(&self, at: f64) -> String {
        if at <= 0. {
            return String::new();
        }
        self.date(at)
            .map(|(date, time)| format!("{date} {time}"))
            .unwrap_or_default()
    }
    pub fn window_name(&self, min: f64) -> String {
        if min <= 0. || min.fract() != 0. {
            return self.s("usage.limit");
        }
        let n = min as u64;
        if n == 10080 {
            self.s("usage.weekly")
        } else if n.is_multiple_of(1440) {
            self.field("usage.days", "n", n / 1440)
        } else if n.is_multiple_of(60) {
            self.field("usage.hours", "n", n / 60)
        } else {
            self.field("usage.minutes", "n", n)
        }
    }
    pub fn usage(&self, reading: &Map) -> Option<String> {
        self.usage_for(reading, None)
    }
    pub(crate) fn usage_for(&self, reading: &Map, record: Option<&Map>) -> Option<String> {
        let at = number(reading, "read_at");
        if at <= 0. {
            return None;
        }
        let mut parts = Vec::new();
        let mut previous = None;
        for w in quota::windows(reading, record) {
            let reset = number(w, "reset_at");
            let line = if reset > 0. {
                self.field("usage.window_resets", "time", self.clock_time(reset))
            } else {
                self.s("usage.window")
            };
            let pool = car_machine::domain::usage::pool(w.get("bucket"));
            let line = if pool != previous
                && let Some(pool) = pool
            {
                format!("{}: {line}", self.pool_label(pool))
            } else {
                line
            };
            previous = pool;
            parts.push(
                line.replace("{window}", &self.window_name(number(w, "window_minutes")))
                    .replace(
                        "{percent}",
                        &self.embed(usage_left(number(w, "used_percent"))),
                    ),
            )
        }
        (!parts.is_empty()).then(|| {
            self.s("usage.line")
                .replace("{age}", &self.age(self.data.now - at))
                .replace("{windows}", &parts.join(" · "))
        })
    }
    pub fn waiting_line(&self, w: &Map, running: bool) -> String {
        let awake = number(w, "awake_since");
        let mut parts = vec![];
        if running && awake > 0. {
            parts.push(self.field("overview.awake", "time", self.clock_time(awake)))
        }
        if let Some(line) = object(w, "usage").and_then(|r| self.usage(r)) {
            parts.push(line)
        }
        parts.join(" · ")
    }
    pub fn code_label(&self, row: &Map) -> String {
        let label = |prefix: &str, code: &str| {
            self.data
                .lookup(self.locale, &format!("{prefix}.{code}"))
                .unwrap_or_else(|| code.replace('_', " "))
        };
        let mut parts = vec![label(
            "code",
            text(row, "code")
                .or_else(|| text(row, "state"))
                .unwrap_or_default(),
        )];
        if let Some(pool) = car_machine::domain::usage::pool(row.get("blocked_pool")) {
            parts.push(self.pool_label(pool));
        }
        for o in items(row, "overlays") {
            if let Value::Str(s) = o
                && let Some(k) = s.as_str()
            {
                parts.push(label("overlay", k))
            }
        }
        let would = number(row, "would_send_at");
        if would > 0. {
            parts.push(self.field("code.would_send", "time", self.clock_time(would)))
        }
        parts.join(" · ")
    }
    pub fn rate(&self, m: &Map) -> String {
        if matches!(m.get("success_rate"), Some(Value::Int(_) | Value::Float(_))) {
            self.embed(format!(
                "{}%",
                (number(m, "success_rate") * 100.).round_ties_even() as i32
            ))
        } else {
            self.s("overview.not_enough")
        }
    }
    pub fn watcher(&self, status: &Map, w: &Map, full: bool) -> String {
        match status.get("watcher_running") {
            None | Some(Value::Null) => self.s("diag.unknown"),
            Some(Value::Bool(true)) => self.s(if w.get("ticking") == Some(&Value::Bool(false)) {
                "diag.not_responding"
            } else {
                "diag.running"
            }),
            _ => {
                let at = number(w, "ended_at");
                if at > 0.
                    && let Some(end @ ("unexpected" | "memory_guard")) = text(w, "ended")
                {
                    let name = if end == "unexpected" {
                        "unexpectedly"
                    } else {
                        end
                    };
                    if full {
                        return self.field(
                            &format!("diag.stopped_{name}"),
                            "time",
                            self.clock_time(at),
                        );
                    }
                    return self.s(&format!("overview.stopped_{name}"));
                }
                self.s("diag.not_running")
            }
        }
    }
    pub fn recovery(&self, status: &Map) -> String {
        let managed = items(status, "managed");
        let enabled = yes(status, "enabled");
        if !enabled && managed.contains(&Value::from(car_brand::names::POLICY_FLAG)) {
            return self.s("overview.off_managed");
        }
        let state = self.s(if !enabled {
            "overview.off"
        } else if yes(status, "observe_only") {
            "overview.observe_only"
        } else {
            "overview.on"
        });
        if managed.iter().any(|k| matches!(k, Value::Str(_))) {
            self.field("overview.managed", "state", state)
        } else {
            state
        }
    }
}

#[test]
fn the_percent_sign_stays_with_its_digits() {
    let data = Data::new();
    let map = car_machine::json::from_str(r#"{"success_rate":0.8}"#)
        .unwrap()
        .into_object()
        .unwrap();
    let rate = |locale| {
        Words {
            locale,
            data: &data,
        }
        .rate(&map)
    };
    assert_eq!(rate("en"), "80%");
    assert_eq!(rate("ar"), "\u{202a}80%\u{202c}");
}

#[cfg(test)]
mod gaps;
#[cfg(test)]
#[path = "display/scan_gaps.rs"]
mod scan;
