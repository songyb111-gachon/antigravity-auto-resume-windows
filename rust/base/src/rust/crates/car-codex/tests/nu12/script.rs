//! The scratch stdio server and clock shared by the reader and engine repeat checks.
use super::ID;
use car_codex::{
    Result,
    paths::{Kind, kind},
    system::{System, object},
};
use car_machine::{
    compat::loads,
    json::{Map, Value, to_string},
    pyval,
};
use rusqlite::{Connection, params};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) const PRIVATE: &str = "private-iris-3793";

#[derive(Default)]
pub(super) struct Clock(
    pub(super) AtomicU64,
    pub(super) std::sync::atomic::AtomicBool,
);
impl System for Clock {
    fn env(&self, _: &str) -> Option<String> {
        None
    }
    fn processes_named(&self, _: &[&str], _: &[&str]) -> Result<Vec<Value>> {
        panic!()
    }
    fn resource_users(&self, _: &[String]) -> Result<Vec<Value>> {
        panic!()
    }
    fn process_identity(&self, pid: &Value) -> Result<Value> {
        Ok(object(vec![
            ("pid", pid.clone()),
            ("created", Value::from(42)),
        ]))
    }
    fn signer(&self, _: &str) -> std::result::Result<String, Option<&'static str>> {
        Ok("OpenAI OpCo, LLC".to_owned())
    }
    fn own_pid(&self) -> i64 {
        i64::from(std::process::id())
    }
    fn monotonic(&self) -> f64 {
        let now = self.0.load(Ordering::SeqCst) as f64;
        if self.1.load(Ordering::SeqCst) && std::thread::current().name() == Some("read-idle") {
            self.0.fetch_add(60, Ordering::SeqCst) as f64 + 60.
        } else {
            now
        }
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _: &str) -> Result<Vec<String>> {
        Ok(vec![])
    }
}

fn record(home: &Path, line: &str) {
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.join("calls"))
        .unwrap();
    writeln!(log, "{line}").unwrap();
}

pub(crate) fn server(home: &Path) {
    record(home, "start");
    let mut lines = std::io::stdin().lines();
    while let Some(Ok(line)) = lines.next() {
        let request = loads(&line).unwrap().into_object().unwrap();
        let method = pyval::text(&request["method"]).unwrap();
        record(home, method);
        let mode = std::fs::read_to_string(home.join("mode")).unwrap_or_default();
        if method == "initialized" {
            continue;
        }
        let Value::Object(params) = &request["params"] else {
            panic!()
        };
        let id = &request["id"];
        let result = if method == "initialize" {
            object(vec![
                (
                    "codexHome",
                    Value::from(if mode == "home" {
                        "."
                    } else {
                        home.to_str().unwrap()
                    }),
                ),
                (
                    "platformOs",
                    Value::from(if mode == "os" { "other" } else { "windows" }),
                ),
            ])
        } else {
            if mode != "ok" {
                assert_eq!(pyval::text(&params["threadId"]), Some(ID));
            }
            match mode.as_str() {
                "late" => {
                    // Both calls are individually faster than the budget.
                    let first = !params.contains_key("cursor");
                    std::thread::sleep(std::time::Duration::from_secs(if first { 5 } else { 17 }));
                    if first {
                        println!(
                            r#"{{"id":{},"result":{{"data":[],"nextCursor":"again"}}}}"#,
                            encode(id.clone())
                        );
                        continue;
                    }
                }
                "dies" if params.contains_key("cursor") => return,
                "dies" => {
                    println!(
                        "{}",
                        encode(object(vec![
                            ("id", id.clone()),
                            (
                                "result",
                                object(vec![
                                    ("data", Value::Array(vec![])),
                                    ("nextCursor", Value::lit("again"))
                                ])
                            )
                        ]))
                    );
                    continue;
                }
                "cut" => {
                    print!(r#"{{"id":2,"result":{{"data":[]"#);
                    return;
                }
                "large" => {
                    println!(
                        r#"{{"id":{},"result":{{"data":[],"nextCursor":null,"private":"{}"}}}}"#,
                        encode(id.clone()),
                        PRIVATE.repeat(70_000)
                    );
                    continue;
                }
                "oversize" => {
                    println!(
                        r#"{{"id":2,"result":{{"data":[],"nextCursor":null,"private":"{}"}}}}"#,
                        PRIVATE.repeat(550_000)
                    );
                    return;
                }
                "malformed" => {
                    println!(r#"{{"id":2,"result":{{"data":[]}}}}"#);
                    continue;
                }
                "refuse" => {
                    println!(
                        "{}",
                        encode(object(vec![
                            ("id", id.clone()),
                            ("error", Value::from(PRIVATE))
                        ]))
                    );
                    continue;
                }
                "ask" => {
                    println!(r#"{{"method":"unwanted","id":95}}"#);
                    let refusal = loads(&lines.next().unwrap().unwrap())
                        .unwrap()
                        .into_object()
                        .unwrap();
                    assert_eq!(refusal["id"], Value::from(95));
                    assert!(refusal.contains_key("error"));
                    record(home, "refused");
                }
                _ => {}
            }
            match mode.parse() {
                Ok(n) => serve(home, n, method, params),
                Err(_) => object(vec![
                    ("data", Value::Array(vec![])),
                    ("nextCursor", Value::Null),
                ]),
            }
        };
        println!(
            "{}",
            encode(object(vec![("id", id.clone()), ("result", result)]))
        );
    }
    record(home, "end");
}

fn encode(value: Value) -> String {
    to_string(&value, &Default::default()).unwrap()
}

pub(super) fn file(home: &Path, spec: &Kind, n: u32) -> PathBuf {
    home.join(format!("{}{n}.sqlite", spec.prefix))
}

pub(super) fn open(home: &Path, name: &str, n: u32) -> Connection {
    Connection::open(file(home, kind(name).unwrap(), n)).unwrap()
}

fn serve(home: &Path, n: u32, method: &str, p: &Map) -> Value {
    let thread = pyval::text(&p["threadId"]).unwrap();
    assert_eq!(thread, ID);
    let (name,sql)=match method {
        "thread/turns/list"=>{
            assert!(matches!(pyval::text(&p["sortDirection"]),Some("desc"|"asc")));
            assert_eq!(pyval::text(&p["itemsView"]),Some("notLoaded"));
            ("history","SELECT json_object('id',turn_id,'startedAt',started_at,'completedAt',completed_at,
             'status',status,'error',json(error_json)) FROM thread_turns WHERE thread_id=?1
             ORDER BY rollout_ordinal DESC LIMIT ?2 OFFSET ?3")
        }
        "thread/items/list"=>{
            assert!(matches!(pyval::text(&p["sortDirection"]),Some("asc"|"desc")));
            ("history","SELECT item_json FROM thread_items WHERE thread_id=?1 AND turn_id=?4 ORDER BY rowid LIMIT ?2 OFFSET ?3")
        }
        "thread/queue/list"=>("queue","SELECT json_object('id',id,'input',json_extract(payload_json,'$.UserInput.content'),
            'clientUserMessageId',json_extract(payload_json,'$.UserInput.client_id')) FROM queued_items
            WHERE thread_id=?1 ORDER BY rowid LIMIT ?2 OFFSET ?3"),
        _=>panic!()
    };
    let offset: usize = p
        .get("cursor")
        .map(|v| pyval::text(v).unwrap().parse().unwrap())
        .unwrap_or(0);
    let Value::Int(limit) = &p["limit"] else {
        panic!()
    };
    assert!((1..=16).contains(&limit.as_i64().unwrap()));
    let limit = limit.as_i64().unwrap().min(2);
    let db = open(home, name, n);
    let sql = match (method, p.get("sortDirection").and_then(pyval::text)) {
        ("thread/turns/list", Some("asc")) => {
            assert_eq!(limit, 1);
            sql.replace("ordinal DESC", "ordinal ASC")
        }
        ("thread/items/list", Some("desc")) => {
            assert_eq!(limit, 1);
            sql.replace("BY rowid", "BY rowid DESC")
        }
        _ => sql.to_owned(),
    };
    let mut stmt = db.prepare(&sql).unwrap();
    let mut rows = if let Some(turn) = p.get("turnId") {
        stmt.query(params![
            thread,
            limit + 1,
            offset as i64,
            pyval::text(turn).unwrap()
        ])
    } else {
        stmt.query(params![thread, limit + 1, offset as i64])
    }
    .unwrap();
    let mut data = Vec::new();
    let mut cursor = Value::Null;
    while let Some(row) = rows.next().unwrap() {
        if data.len() == limit as usize {
            cursor = Value::from((offset + data.len()).to_string().as_str());
            break;
        }
        data.push(loads(&row.get::<_, String>(0).unwrap()).unwrap());
    }
    object(vec![("data", Value::Array(data)), ("nextCursor", cursor)])
}
