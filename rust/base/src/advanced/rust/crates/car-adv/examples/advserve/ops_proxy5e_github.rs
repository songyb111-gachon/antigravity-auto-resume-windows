//! advserve's `p5e` calls of report.github (seat proxy5e; advproxy `proxy5e_github.py`): gh as the report runs it,
//! car-adv's `report::github`. A runner the test handed is asked for every gh (`{"ask": "p5e", "name": "runner"}`):
//! nothing is started and nothing reaches the network. Where the test hands none - the reference's own `run_process`,
//! GhSession's default - car-adv's `ProcessRunner` over car-platform's job object runs it, as the product does:
//! `run_process` itself is that, over the test's own argument list.

use std::sync::Arc;

use car_adv_control::report::github;
use car_adv_control::report::github::{
    Answer, Call, GhError, Inspected, ProcessRunner, Ready, RunError, Runner, SystemJobs,
};
use car_adv_machine::vocabulary::ReportRefusal;
use car_machine::json::{Map, Str, Value};

use crate::wire::{field, word};
use crate::{Fault, integer, list, object};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

fn text_of(value: &Value) -> String {
    word(value).unwrap_or_default().to_owned()
}

fn bytes_of(value: &Value) -> Vec<u8> {
    list(value)
        .iter()
        .map(|each| u8::try_from(integer(each)).unwrap_or(0))
        .collect()
}

fn pairs_of(value: &Value) -> Vec<(String, String)> {
    list(value)
        .iter()
        .map(|pair| {
            let pair = list(pair);
            (text_of(&arg(&pair, 0)), text_of(&arg(&pair, 1)))
        })
        .collect()
}

fn gh_fault(error: GhError) -> Fault {
    match error {
        GhError::Refused(code) => Fault {
            class: "ReportRefused".to_owned(),
            message: code.as_str().to_owned(),
            word: Some(code.as_str().to_owned()),
        },
        GhError::Stopped(code) => Fault {
            class: "ReportRefused".to_owned(),
            message: code.clone(),
            word: Some(code),
        },
        GhError::Raised(class) => Fault::class(&class),
    }
}

fn ask(
    line: &Value,
    name: &str,
    fields: Vec<(&str, Value)>,
) -> Result<Value, car_adv::capabilities::Raised> {
    let mut all = vec![
        ("session", field(line, "asker").clone()),
        ("name", crate::wire::text(name)),
    ];
    all.extend(fields);
    crate::wire::ask("p5e", all)
}

/// The test's runner, asked for one gh.
struct AskedRunner {
    line: Value,
}

pub(crate) fn call_value(call: &Call) -> Value {
    object([
        (
            "argv",
            Value::Array(
                call.argv
                    .iter()
                    .map(|each| Value::from(each.as_str()))
                    .collect(),
            ),
        ),
        (
            "env",
            Value::Array(
                call.env
                    .iter()
                    .map(|(name, value)| {
                        Value::Array(vec![
                            Value::from(name.as_str()),
                            Value::from(value.as_str()),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("cwd", Value::from(call.cwd.as_str())),
        (
            "stdin",
            call.stdin.as_ref().map_or(Value::Null, |bytes| {
                Value::Array(
                    bytes
                        .iter()
                        .map(|byte| Value::from(i64::from(*byte)))
                        .collect(),
                )
            }),
        ),
        (
            "timeout",
            Value::from(i64::try_from(call.timeout).unwrap_or(i64::MAX)),
        ),
        ("flags", Value::from(i64::from(call.flags))),
    ])
}

impl Runner for AskedRunner {
    fn run(&self, call: &Call) -> Result<Answer, RunError> {
        let found = ask(&self.line, "runner", vec![("call", call_value(call))])
            .map_err(|raised| RunError::Raised(raised.class))?;
        if matches!(field(&found, "timeout"), Value::Bool(true)) {
            return Err(RunError::Timeout);
        }
        if let Some(class) = word(field(&found, "failed")) {
            return Err(RunError::Failed(match class {
                "ValueError" => "ValueError",
                "SubprocessError" => "SubprocessError",
                _ => "OSError",
            }));
        }
        let answer = list(field(&found, "answer"));
        Ok((
            integer(&arg(&answer, 0)),
            text_of(&arg(&answer, 1)),
            text_of(&arg(&answer, 2)),
        ))
    }
}

fn runner_for(line: &Value, asked: bool) -> Box<dyn Runner> {
    if asked {
        Box::new(AskedRunner { line: line.clone() })
    } else {
        Box::new(ProcessRunner {
            jobs: Arc::new(SystemJobs),
        })
    }
}

fn ready_value(ready: &Ready) -> Value {
    object([
        ("exe", Value::from(ready.exe.as_str())),
        ("who", Value::from(ready.who.as_str())),
        ("login", Value::from(ready.login.as_str())),
        ("fork", Value::from(ready.fork.as_str())),
        ("branch", Value::from(ready.branch.as_str())),
        ("target", Value::from(ready.target.as_str())),
        ("base", Value::from(ready.base.as_str())),
        ("has_fork", Value::Bool(ready.has_fork)),
        ("has_branch", Value::Bool(ready.has_branch)),
        ("cwd", Value::from(ready.cwd.as_str())),
        ("written", Value::Array(ready.written.clone())),
    ])
}

fn ready_of(value: &Value) -> Ready {
    let flag = |name: &str| matches!(field(value, name), Value::Bool(true));
    Ready {
        exe: text_of(field(value, "exe")),
        who: text_of(field(value, "who")),
        login: text_of(field(value, "login")),
        fork: text_of(field(value, "fork")),
        branch: text_of(field(value, "branch")),
        target: text_of(field(value, "target")),
        base: text_of(field(value, "base")),
        has_fork: flag("has_fork"),
        has_branch: flag("has_branch"),
        cwd: text_of(field(value, "cwd")),
        written: list(field(value, "written")),
    }
}

fn inspected_value(found: Inspected) -> Value {
    match found {
        Inspected::Web(web) => object([
            ("kind", Value::from("web")),
            ("why", Value::from(web.why.as_str())),
            ("who", web.who.as_deref().map_or(Value::Null, Value::from)),
        ]),
        Inspected::Sent(sent) => object([
            ("kind", Value::from("sent")),
            ("url", Value::from(sent.url.as_str())),
        ]),
        Inspected::Ready(ready) => object([
            ("kind", Value::from("ready")),
            ("ready", ready_value(&ready)),
        ]),
    }
}

fn answer_value((code, out, err): Answer) -> Value {
    Value::Array(vec![
        Value::from(code),
        Value::from(out.as_str()),
        Value::from(err.as_str()),
    ])
}

pub fn call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    match method {
        "github.find_gh" => {
            let path = text_of(&arg(args, 0));
            let unsafe_places: Vec<String> = list(&arg(args, 1)).iter().map(text_of).collect();
            let cwd = text_of(&arg(args, 2));
            Ok(github::find_gh(
                &car_codex::system::PolicyOs,
                Some(&path),
                &unsafe_places,
                &cwd,
            )
            .map_or(Value::Null, |found| Value::from(found.as_str())))
        }
        "github.environment" => {
            let mut map = Map::new();
            for (name, value) in github::environment_from(pairs_of(&arg(args, 0))) {
                map.insert(Str::from(name.as_str()), Value::from(value.as_str()));
            }
            Ok(Value::Object(map))
        }
        "github.blob_sha" => Ok(Value::from(
            github::blob_sha(&bytes_of(&arg(args, 0))).as_str(),
        )),
        "github.run_process" => {
            let stdin = match arg(args, 3) {
                Value::Null => None,
                given => Some(bytes_of(&given)),
            };
            let call = Call {
                argv: list(&arg(args, 0)).iter().map(text_of).collect(),
                env: pairs_of(&arg(args, 1)),
                cwd: text_of(&arg(args, 2)),
                stdin,
                timeout: u64::try_from(integer(&arg(args, 4))).unwrap_or(0),
                flags: github::FLAGS,
            };
            let runner = ProcessRunner {
                jobs: Arc::new(SystemJobs),
            };
            match runner.run(&call) {
                Ok(answer) => Ok(answer_value(answer)),
                Err(RunError::Refused(code)) => Err(gh_fault(GhError::Refused(code))),
                Err(RunError::Timeout) => Err(Fault::class("GhTimeout")),
                Err(RunError::Failed(class)) => Err(Fault::class(class)),
                Err(RunError::Raised(class)) => Err(Fault::class(&class)),
            }
        }
        "github.inspect" => {
            let raw = bytes_of(&arg(args, 0));
            let report = arg(args, 1);
            let login = arg(args, 2);
            let Some(login) = word(&login) else {
                return Err(Fault::class("TypeError"));
            };
            let exe = arg(args, 3);
            let cwd = text_of(&arg(args, 4));
            let asked = matches!(arg(args, 5), Value::Bool(true));
            let runner = runner_for(line, asked);
            github::inspect(&raw, &report, login, word(&exe), &cwd, runner.as_ref())
                .map(inspected_value)
                .map_err(gh_fault)
        }
        "github.publish" => {
            let mut ready = ready_of(&arg(args, 0));
            let raw = bytes_of(&arg(args, 1));
            let report = arg(args, 2);
            let asked = matches!(arg(args, 3), Value::Bool(true));
            let runner = runner_for(line, asked);
            let mut before = |written: &[Value]| -> Result<(), GhError> {
                let found = ask(
                    line,
                    "before",
                    vec![("written", Value::Array(written.to_vec()))],
                )
                .map_err(|raised| GhError::Raised(raised.class))?;
                if let Some(code) = word(field(&found, "refused")) {
                    return Err(match ReportRefusal::parse(code) {
                        Some(code) => GhError::Refused(code),
                        None => GhError::Stopped(code.to_owned()),
                    });
                }
                if let Some(class) = word(field(&found, "raised")) {
                    return Err(GhError::Raised(class.to_owned()));
                }
                Ok(())
            };
            let sleep = |seconds: f64| {
                let _ = ask(line, "sleep", vec![("seconds", Value::Float(seconds))]);
            };
            let sent = github::publish_told(
                &mut ready,
                &raw,
                &report,
                &mut before,
                runner.as_ref(),
                &sleep,
            );
            let _ = ask(
                line,
                "written",
                vec![("written", Value::Array(ready.written.clone()))],
            );
            sent.map(|url| Value::from(url.as_str())).map_err(gh_fault)
        }
        _ => Err(Fault::class("UnknownOp")),
    }
}
