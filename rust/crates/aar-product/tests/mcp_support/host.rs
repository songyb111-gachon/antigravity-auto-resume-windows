//! Deterministic `Host` and UTC `LocalClock` for `tests/mcp_words.rs`.
use car_control::{
    host::{Boot, Event, Host, Judge, Launched, Raised},
    parts::Parts,
};
use car_machine::{
    json::{Map, Value},
    pyval::Py,
};
use car_policy::{
    classify::clock::{LocalClock, Tm},
    settings::{managed::Managed, os::Os},
};
use car_store::open::{AdapterError, Windows};
use std::{
    any::Any,
    fs::File,
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Default)]
pub struct Scenario {
    pub running: bool,
    pub after_running: bool,
    pub ends_with_job: Option<bool>,
    pub exits: bool,
    pub launched: bool,
}

impl Scenario {
    pub fn apply(&mut self, name: Option<&str>) {
        let (running, after_running, ends_with_job, exits) = match name {
            Some("start_running_false") => (false, true, Some(false), false),
            Some("start_running_true") => (false, true, Some(true), false),
            Some("start_running_none") => (false, true, None, false),
            Some("start_already_running") => (true, false, None, false),
            Some("start_exited_false") => (false, false, Some(false), true),
            _ => (false, false, None, false),
        };
        *self = Self {
            running,
            after_running,
            ends_with_job,
            exits,
            launched: false,
        };
    }
}

pub struct StubLaunched(pub bool);

impl Launched for StubLaunched {
    fn pid(&self) -> u32 {
        4242
    }
    fn poll(&mut self) -> Option<i64> {
        self.0.then_some(0)
    }
}

/// Deterministic UTC clock matching `export_mcp.py`'s patched `time.gmtime` / `calendar.timegm`.
struct UtcClock;

impl LocalClock for UtcClock {
    fn localtime(&self, seconds: f64) -> Py<Tm> {
        if !seconds.is_finite() {
            return Err("ValueError");
        }
        let whole = seconds.floor() as i64;
        let (days, rem) = (whole.div_euclid(86_400), whole.rem_euclid(86_400));
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let mon = if mp < 10 { mp + 3 } else { mp - 9 };
        Ok(Tm {
            year: yoe + era * 400 + i64::from(mon <= 2),
            mon,
            mday: doy - (153 * mp + 2) / 5 + 1,
            hour: rem / 3600,
            min: (rem % 3600) / 60,
            sec: rem % 60,
            wday: (days + 3).rem_euclid(7),
        })
    }

    fn mktime(&self, year: i64, mon: i64, mday: i64, hour: i64, min: i64, sec: i64) -> Py<f64> {
        let y = year - i64::from(mon <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = if mon > 2 { mon - 3 } else { mon + 9 };
        let doy = (153 * m + 2) / 5 + mday - 1;
        let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
        Ok((days * 86_400 + hour * 3600 + min * 60 + sec) as f64)
    }
}

macro_rules! delegate_host {
    ($($name:ident ( $($arg:ident : $ty:ty),* ) -> $ret:ty;)*) => {
        $(fn $name(&self, $($arg: $ty),*) -> $ret { self.inner.$name($($arg),*) })*
    };
}
macro_rules! const_host {
    ($($name:ident ( $($arg:ty),* ) -> $ret:ty = $val:expr;)*) => {
        $(fn $name(&self, $(_: $arg),*) -> $ret { $val })*
    };
}

pub struct FixedHost {
    pub inner: Arc<dyn Host>,
    pub now: f64,
    pub version: String,
    pub scenario: Arc<Mutex<Scenario>>,
    pub monotonic: Mutex<f64>,
}

impl Windows for FixedHost {
    fn install_in_progress(&self) -> Option<bool> {
        Some(false)
    }
    fn watcher_mutex(&self, d: &Path) -> Result<Box<dyn Any>, AdapterError> {
        self.inner.watcher_mutex(d)
    }
    fn links(&self) -> Arc<dyn car_store::session::Links> {
        self.inner.links()
    }
}

impl Host for FixedHost {
    delegate_host! {
        os() -> Arc<dyn Os + Send + Sync>;
        codex_home() -> String;
        parts() -> Arc<dyn Parts>;
        compat_view(d: &Path, s: &Map) -> Value;
        state_access(p: &Path) -> String;
        host_app(pid: Option<u32>, at: Option<f64>) -> Value;
        is_symlink(p: &Path) -> bool;
        file_id(p: &Path) -> Option<u128>;
        read_file(p: &Path) -> std::io::Result<Vec<u8>>;
        open_file(p: &Path) -> std::io::Result<File>;
        create_file(p: &Path) -> std::io::Result<File>;
        replace(a: &Path, b: &Path) -> std::io::Result<()>;
        rename(a: &Path, b: &Path) -> std::io::Result<()>;
        lock(n: &str, t: f64) -> Result<Box<dyn Any>, AdapterError>;
        checkup(h: &Path) -> Result<Value, Raised>;
        rescan_judge(h: &Path) -> Result<Box<dyn Judge>, Raised>;
    }
    const_host! {
        managed() -> Managed = Managed::default();
        windows_languages() -> Vec<String> = vec!["en-US".to_owned()];
        startup_value() -> Option<String> = None;
        startup_read() -> Result<Option<String>, Raised> = Ok(None);
        boot() -> Boot = Boot::default();
        edition_name() -> String = "standard".to_owned();
        superseded() -> bool = false;
        installed() -> bool = false;
        account_codex_home() -> Option<String> = None;
        app_homes() -> Vec<car_machine::json::Str> = Vec::new();
        local_clock() -> Box<dyn LocalClock> = Box::new(UtcClock);
        signal(Event, &Path) -> Result<bool, Raised> = Ok(false);
        text_size() -> Value = Value::Float(1.0);
        ui_face() -> Option<String> = None;
        face_lacks(&str, &str) -> String = String::new();
    }
    fn now(&self) -> f64 {
        self.now
    }
    fn store_clock(&self) -> Option<f64> {
        Some(self.now)
    }
    fn version(&self) -> String {
        self.version.clone()
    }
    fn environ(&self, name: &str) -> Option<String> {
        (name == car_brand::names::THIS.env_lang).then(|| "en".to_owned())
    }
    fn watcher_running(&self, _: &Path) -> Option<bool> {
        let s = self.scenario.lock().unwrap();
        Some(if s.launched {
            s.after_running
        } else {
            s.running
        })
    }
    fn monotonic(&self) -> f64 {
        *self.monotonic.lock().unwrap()
    }
    fn sleep(&self, seconds: f64) {
        *self.monotonic.lock().unwrap() += seconds.max(1.0);
    }
}
