//! Answers is thread-local. Resolve it here and let the ordinary owner
//! write its request, then return that id with the prepared reply.
use car_ui::render_job::{Answers, Json};
use car_window::{
    bridge::{Answer, Call, Client, Error, Lines, Transport},
    data::{Data, Read},
    page::Book,
};
use std::{
    sync::{Arc, Mutex, atomic::AtomicBool, mpsc},
    time::Duration,
};
struct Pipe {
    lines: Option<Lines>,
    reply: Arc<Mutex<Option<Json>>>,
}
impl Transport for Pipe {
    fn open(&mut self, lines: Lines) -> Result<(), Error> {
        self.lines = Some(lines);
        Ok(())
    }
    fn write(&mut self, line: String) -> Result<(), Error> {
        let request: Json = line.parse().map_err(|_| Error::Unreadable)?;
        let reply = self.reply.lock().unwrap().take().ok_or(Error::Lost)?;
        self.lines
            .as_ref()
            .ok_or(Error::Lost)?
            .post(Ok(format!(r#"{{"id":{},"reply":{reply}}}"#, request["id"])));
        Ok(())
    }
    fn close(&mut self, _: bool) {
        self.lines = None
    }
    fn once(
        &mut self,
        _: Call,
        _: Duration,
        _: Arc<AtomicBool>,
        done: Box<dyn FnOnce(Answer) + Send>,
    ) {
        let reply = self.reply.lock().unwrap().take();
        let answer = reply.ok_or(Error::Lost).and_then(|value| {
            car_machine::json::from_str(&value.to_string())
                .ok()
                .and_then(car_surface::wire::Reply::read)
                .ok_or(Error::Unreadable)
        });
        done(answer)
    }
}
pub struct Canned {
    client: Client,
    reply: Arc<Mutex<Option<Json>>>,
}
impl Canned {
    pub fn new() -> Result<Self, String> {
        let reply = Arc::default();
        let client = Client::start(Pipe {
            lines: None,
            reply: Arc::clone(&reply),
        })
        .map_err(|e| e.to_string())?;
        Ok(Self { client, reply })
    }
    pub fn settle(&self, d: &mut Data, a: &Answers, book: &mut Book) -> Result<(), String> {
        for _ in 0..64 {
            book.flush(d, 0);
            let batch = d.drain();
            if batch.is_empty() {
                return Ok(());
            }
            for (read, call) in batch {
                let argument = if call.argument.is_empty() {
                    None
                } else {
                    Some(call.argument.parse().map_err(|_| "bad argument")?)
                };
                let mut reply = a.ask(&call.command, argument.as_ref());
                if reply["ok"] == false && reply["error_code"].is_null() {
                    reply["error_code"] = "unanswered".into()
                }
                *self.reply.lock().unwrap() = Some(reply);
                let (tx, rx) = mpsc::channel();
                self.client
                    .ask(call, move |r| {
                        let _ = tx.send(r);
                    })
                    .map_err(|e| format!("{e:?}"))?;
                let answer = rx
                    .recv_timeout(Duration::from_secs(5))
                    .map_err(|e| e.to_string())?;
                if let Read::Page(id) = read {
                    book.reply(id, answer, d);
                    continue;
                }
                d.complete(read, answer, 0);
                if read == Read::Settings && !d.settings_failed {
                    d.editors_ready()
                }
            }
        }
        Err("the canned page did not settle".into())
    }
}

#[test]
fn once_uses_the_same_recording_without_a_process() {
    use car_window::bridge::Mode;
    let pipe = Canned::new().unwrap();
    *pipe.reply.lock().unwrap() = Some(r#"{"ok":true,"status":{"enabled":true}}"#.parse().unwrap());
    let (tx, rx) = mpsc::channel();
    let mut ask = Call::read("status");
    ask.mode = Mode::Once;
    pipe.client
        .ask(ask, move |reply| {
            let _ = tx.send(reply);
        })
        .unwrap();
    let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert!(matches!(reply, car_surface::wire::Reply::Ok(m) if m.contains_key("status")));
}

#[cfg(test)]
pub fn replies(root: &std::path::Path) -> Json {
    let mut list = Vec::new();
    for command in [
        "strings",
        "describe",
        "settings",
        "status",
        "dashboard",
        "statistics",
        "plugin-copy",
        "state-access",
        "host-app",
        "compatibility",
        "power-action",
        "home-suggestion",
    ] {
        let path = root.join(format!("{command}.json"));
        let file: Json = std::fs::read_to_string(path).unwrap().parse().unwrap();
        let mut entry = Json::Null;
        entry["command"] = command.into();
        entry["reply"] = file["cases"][0]["reply"].clone();
        list.push(entry);
    }
    Json::Array(list)
}
