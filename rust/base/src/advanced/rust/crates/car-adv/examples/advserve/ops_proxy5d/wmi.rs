//! `p5d` `wmi.*`: car-adv's `codex::wmi_escape` for a test's own fakes (advproxy `proxy5d_wmi.py`): MW's heartbeat and
//! helper roles over **asked hands** - the test's `pwsh.run` and `kernel.process_context` as it has them patched, its
//! process id - and the probe over a chain whose launcher is the test's patched `startup.python_launcher`.
//!
//! **Nothing of this PC is started here**: an unpatched `pwsh.run` refuses (PowerShellError, as no PowerShell), an
//! unpatched launcher is none (nothing started), and the probe's job object is never made (a CreateJobObject that
//! failed: the probe ends with nothing started) - no helper, no WMI create, no heartbeat process. The waits come with
//! each call as the test has them patched (car-adv `wmi_escape::tune`).

use car_adv_codex::codex::wmi_escape;
use car_adv_codex::codex::wmi_escape::{
    Chain, Handle, PythonRole, Raised, RoleHands, Route, Tuned,
};
use car_machine::json::Value;

use super::{arg, ask, number, object, ok};
use crate::Fault;
use crate::wire::{field, text, word};

/// The waits of the call, as the test's module has them; put back when dropped.
struct Tuning(Option<Tuned>);

impl Tuning {
    fn enter(line: &Value) -> Tuning {
        let tuned = field(line, "waits");
        let found = match (
            number(field(tuned, "heartbeat")),
            number(field(tuned, "helper")),
            number(field(tuned, "wmi")),
            number(field(tuned, "settle")),
        ) {
            (
                Some(heartbeat_seconds),
                Some(helper_seconds),
                Some(wmi_timeout),
                Some(settle_seconds),
            ) => Some(Tuned {
                heartbeat_seconds,
                helper_seconds,
                wmi_timeout,
                settle_seconds,
            }),
            _ => None,
        };
        Tuning(wmi_escape::tune(found))
    }
}

impl Drop for Tuning {
    fn drop(&mut self) {
        wmi_escape::tune(self.0);
    }
}

/// A raise the test asked back said as a class car-adv keeps (`Raised` holds a `&'static str`).
fn class_of(found: &Value) -> &'static str {
    match word(found).unwrap_or_default() {
        "TimeoutExpired" => "TimeoutExpired",
        "OSError" => "OSError",
        "FileNotFoundError" => "FileNotFoundError",
        "PermissionError" => "PermissionError",
        "RuntimeError" => "RuntimeError",
        _ => "PowerShellError",
    }
}

/// The test's hands: its `pwsh.run` and `kernel.process_context()` as patched, its `os.getpid()`; the record's write and
/// replace car-adv's own (the product's `measuring::role_write_text`, `role_replace`) in the test's folder.
struct AskedHands {
    asker: Value,
}

impl RoleHands for AskedHands {
    fn pwsh_run(
        &mut self,
        script: &str,
        values: &[(String, String)],
        timeout: f64,
    ) -> Result<i32, Raised> {
        let values = Value::Array(
            values
                .iter()
                .map(|(name, value)| Value::Array(vec![text(name), text(value)]))
                .collect(),
        );
        let found = ask(
            &self.asker,
            "pwsh_run",
            vec![
                ("script", text(script)),
                ("values", values),
                ("timeout", Value::Float(timeout)),
            ],
        )
        .map_err(|_| Raised("PowerShellError"))?;
        if let Value::Int(code) = &found {
            return Ok(code.as_i64().unwrap_or(0) as i32);
        }
        match field(&found, "raised") {
            Value::Null => Ok(0),
            raised => Err(Raised(class_of(raised))),
        }
    }
    fn sleep(&mut self, seconds: f64) {
        if seconds > 0.0 && seconds.is_finite() {
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
        }
    }
    fn process_context(&mut self) -> (Option<bool>, Option<bool>) {
        let found = ask(&self.asker, "process_context", Vec::new()).unwrap_or(Value::Null);
        let truth = |value: &Value| match value {
            Value::Bool(truth) => Some(*truth),
            _ => None,
        };
        (
            truth(field(&found, "in_job")),
            truth(field(&found, "kill_on_close")),
        )
    }
    fn pid(&mut self) -> i64 {
        match &ask(&self.asker, "pid", Vec::new()) {
            Ok(Value::Int(pid)) => pid.as_i64().unwrap_or(0),
            _ => 0,
        }
    }
    fn write_text(&mut self, path: &str, text: &str) -> Result<(), Raised> {
        car_adv::product::measuring::role_write_text(path, text)
    }
    fn replace(&mut self, from: &str, to: &str) -> Result<(), Raised> {
        car_adv::product::measuring::role_replace(from, to)
    }
}

/// The probe's chain: the reference's route, its launcher the test's patched one, its scratch folder made and removed
/// on the test's side, and the job object never made - so nothing is started.
struct AskedChain {
    asker: Value,
}

impl Chain for AskedChain {
    fn route(&self) -> Route {
        Route::Python
    }
    fn windows(&self) -> bool {
        cfg!(windows)
    }
    fn launcher(&mut self) -> Option<String> {
        match &ask(&self.asker, "launcher", Vec::new()) {
            Ok(Value::Str(found)) => found.as_str().map(str::to_owned),
            _ => None,
        }
    }
    fn make_workdir(&mut self, prefix: &str) -> Result<String, Raised> {
        match &ask(&self.asker, "workdir", vec![("prefix", text(prefix))]) {
            Ok(Value::Str(found)) => Ok(found.as_str().unwrap_or_default().to_owned()),
            _ => Err(Raised("OSError")),
        }
    }
    fn write_text(&mut self, path: &str, text: &str) -> Result<(), Raised> {
        car_adv::product::measuring::role_write_text(path, text)
    }
    fn create_job_object(&mut self) -> Handle {
        0 // never made through the proxy: the probe ends as where CreateJobObject failed
    }
    fn set_information_job_object(&mut self, _job: Handle, _class: i32, _flags: u32) -> bool {
        false
    }
    fn assign_process_to_job_object(&mut self, _job: Handle, _process: Handle) -> bool {
        false
    }
    fn open_process(&mut self, _access: u32, _inherit: bool, _pid: i64) -> Handle {
        0
    }
    fn terminate_process(&mut self, _process: Handle, _code: u32) -> bool {
        false
    }
    fn wait_for_single_object(&mut self, _handle: Handle, _millis: u32) -> u32 {
        wmi_escape::WAIT_TIMEOUT
    }
    fn close_handle(&mut self, _handle: Handle) -> bool {
        false
    }
    fn spawn(&mut self, _argv: &[String], _flags: u32) -> Result<i64, Raised> {
        Err(Raised("OSError"))
    }
    fn wait_child(&mut self, _pid: i64, _timeout: f64) -> Result<(), Raised> {
        Ok(())
    }
    fn resume_process(&mut self, _process: Handle) {}
    fn await_json(&mut self, _path: &str, _timeout: f64) -> Option<Value> {
        None
    }
    fn sleep(&mut self, _seconds: f64) {}
    fn remove(&mut self, directory: &str) {
        let _ = ask(&self.asker, "remove", vec![("folder", text(directory))]);
    }
}

fn raised(class: &str) -> Value {
    object([("raised", text(class))])
}

fn maybe(found: Option<bool>) -> Value {
    found.map_or(Value::Null, Value::Bool)
}

pub fn call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    let _tuning = Tuning::enter(line);
    let asker = field(line, "asker").clone();
    let words = |at: usize| word(&arg(args, at)).unwrap_or_default().to_owned();
    Ok(match method {
        "heartbeat_main" => {
            let mut hands = AskedHands { asker };
            match wmi_escape::heartbeat_main(&mut hands, &words(0)) {
                Ok(()) => ok(Value::Null),
                Err(Raised(class)) => raised(class),
            }
        }
        "helper_main" => {
            let mut hands = AskedHands { asker };
            wmi_escape::python_helper_main(&mut hands, &words(0), &words(1), &words(2), &words(3));
            ok(Value::Null)
        }
        "role" => {
            let rest = match &arg(args, 1) {
                Value::Int(count) => usize::try_from(count.as_i64().unwrap_or(0)).unwrap_or(0),
                _ => 0,
            };
            match wmi_escape::python_role(&arg(args, 0), rest) {
                Ok(PythonRole::Helper) => ok(text("helper")),
                Ok(PythonRole::Heartbeat) => ok(text("heartbeat")),
                Ok(PythonRole::Nothing) => ok(Value::Null),
                Err(Raised(class)) => raised(class),
            }
        }
        "probe" => {
            let mut chain = AskedChain { asker };
            match wmi_escape::probe(&mut chain, &words(0)) {
                Ok(facts) => ok(object([
                    ("started", Value::Bool(facts.started)),
                    ("in_job", maybe(facts.in_job)),
                    ("job_kills_on_close", maybe(facts.job_kills_on_close)),
                    ("kill_on_close", Value::Bool(facts.kill_on_close)),
                    ("survived", Value::Bool(facts.survived)),
                ])),
                Err(Raised(class)) => raised(class),
            }
        }
        other => return Err(Fault::new("AttributeError", other)),
    })
}
