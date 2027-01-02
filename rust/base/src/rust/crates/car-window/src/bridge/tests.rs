use super::*;
use std::path::Path;

#[derive(Default)]
pub(super) struct StandIn {
    thread: Option<Arc<std::sync::Mutex<Option<std::thread::ThreadId>>>>,
    starts: usize,
    writes: Vec<String>,
    once: Vec<(String, u64)>,
    notes: Vec<(&'static str, u64)>,
    record: Option<Process>,
    slow: Option<mpsc::Sender<Done>>,
    fail_open: bool,
    fail_write: bool,
    lines: Option<Lines>,
    echo: bool,
}

impl StandIn {
    fn record_thread(&self) {
        if let Some(slot) = &self.thread {
            let old = slot.lock().unwrap().replace(std::thread::current().id());
            assert!(old.is_none(), "duplicate request");
        }
    }
}

impl Transport for StandIn {
    fn open(&mut self, lines: Lines) -> Result<(), Error> {
        self.starts += 1;
        if self.fail_open {
            return Err(Error::Start);
        }
        self.lines = Some(lines);
        Ok(())
    }
    fn write(&mut self, line: String) -> Result<(), Error> {
        self.record_thread();
        self.writes.push(line);
        if self.fail_write {
            return Err(Error::Lost);
        }
        if self.echo {
            self.lines
                .as_ref()
                .unwrap()
                .post(Ok(ok(self.writes.len() as u32)));
        }
        Ok(())
    }
    fn close(&mut self, _: bool) {
        self.lines = None
    }
    fn once(&mut self, c: Call, limit: Duration, _: Arc<AtomicBool>, done: Done) {
        self.record_thread();
        self.once.push((c.command, limit.as_secs()));
        match &self.slow {
            Some(slow) => slow.send(done).unwrap_or_default(),
            None => done(Ok(Reply::Ok(Default::default()))),
        }
    }
    fn note(&mut self, command: Option<&str>, msg: &str, ms: Option<u64>) {
        if let Some(record) = &mut self.record {
            record.note(command, msg, ms)
        }
        self.notes.push((
            match msg {
                "answered late and was kept" => "answered",
                "is late and was kept" => "late",
                "was replaced: timeout" => "timeout",
                _ => "failure",
            },
            ms.unwrap_or_default(),
        ))
    }
}

fn ok(id: u32) -> String {
    format!(r#"{{"id":{id},"reply":{{"ok":true}}}}"#)
}
type Pipe = Owner<StandIn>;
pub(super) fn pipe() -> Pipe {
    Owner::new(
        StandIn::default(),
        mpsc::channel().0,
        Arc::new(AtomicBool::new(false)),
    )
}
pub(super) fn ask(p: &mut Pipe, now: u64, c: Call) -> mpsc::Receiver<Answer> {
    let (tx, rx) = mpsc::channel();
    p.step(
        now,
        0,
        Some(Event::Ask(Waiting {
            call: c,
            waited: 0,
            done: Box::new(move |a| {
                let _ = tx.send(a);
            }),
        })),
    );
    rx
}
fn tick(p: &mut Pipe, from: u64, to: u64) {
    for sec in from + 1..=to {
        p.step(sec * 1000, 1000, None)
    }
}
fn reply(p: &mut Pipe, now: u64, id: u32) {
    p.step(now, 0, Some(Event::Heard(p.epoch, Ok(ok(id)))))
}

#[test]
fn late_but_kept_and_only_one_at_a_time() {
    let mut p = pipe();
    let mut c = Call::read("status");
    c.argument = r#"{"key":"한글"}"#.into();
    let a = ask(&mut p, 0, c);
    tick(&mut p, 0, 30);
    let b = ask(&mut p, 30_000, Call::read("dashboard"));
    tick(&mut p, 30, 89);
    assert_eq!(
        p.io.writes,
        [concat!(
            r#"{"id":1,"command":"status","argument":{"key":"한글"}}"#,
            "\n"
        )]
    );
    assert!(a.try_recv().is_err());
    reply(&mut p, 89000, 1);
    assert!(a.try_recv().unwrap().is_ok());
    assert_eq!(p.io.notes, [("answered", 89000)]);
    assert_eq!(p.io.writes.len(), 2);
    reply(&mut p, 89100, 2);
    assert!(b.try_recv().unwrap().is_ok());
    assert_eq!(p.io.starts, 1)
}

#[test]
fn only_the_same_read_can_take_up_the_late_answer() {
    let mut p = pipe();
    let a = ask(&mut p, 0, Call::read("status"));
    tick(&mut p, 0, 90);
    assert_eq!(a.try_recv().unwrap().unwrap_err(), Error::Timeout);
    let b = ask(&mut p, 90000, Call::read("history"));
    let c = ask(&mut p, 90000, Call::read("status"));
    reply(&mut p, 91000, 1);
    assert!(c.try_recv().unwrap().is_ok());
    assert!(b.try_recv().is_err());
    assert_eq!(p.io.writes.len(), 2);
    reply(&mut p, 92000, 2);
    assert!(b.try_recv().unwrap().is_ok());
    assert!(p.io.once.is_empty())
}

#[test]
fn an_intervening_action_invalidates_the_old_read() {
    let mut p = pipe();
    let _a = ask(&mut p, 0, Call::read("status"));
    tick(&mut p, 0, 30);
    let b = ask(&mut p, 30000, Call::read("cancel-all"));
    assert!(b.try_recv().unwrap().is_ok());
    assert_eq!(p.io.once, [("cancel-all".into(), 60)]);
    tick(&mut p, 30, 90);
    let c = ask(&mut p, 90000, Call::read("status"));
    reply(&mut p, 91000, 1);
    assert!(c.try_recv().is_err());
    reply(&mut p, 92000, 2);
    assert!(c.try_recv().unwrap().is_ok());
}

#[test]
fn silence_is_not_a_failure_and_sleep_is_not_a_wait() {
    let mut p = pipe();
    let a = ask(&mut p, 0, Call::read("status"));
    p.step(310000, 1000, None);
    reply(&mut p, 310001, 1);
    assert!(a.try_recv().unwrap().is_ok());
    let _b = ask(&mut p, 311000, Call::read("status"));
    tick(&mut p, 311, 401);
    let c = ask(&mut p, 581000, Call::read("status"));
    tick(&mut p, 581, 610);
    assert!(p.open);
    tick(&mut p, 610, 611);
    assert_eq!(c.try_recv().unwrap().unwrap_err(), Error::Timeout);
    assert!(!p.open);
    assert_eq!(p.failures, 0);
    let _d = ask(&mut p, 612000, Call::read("status"));
    assert_eq!(p.io.starts, 2);
    assert!(p.io.once.is_empty());
}

#[test]
fn every_action_is_sent_at_most_once() {
    // The previous Dashboard's complete no-retry list. The command partition below
    // also checks the list against the core's current vocabulary.
    const EXPECTED: &[&str] = &[
        "cancel",
        "cancel-all",
        "cancel-thread",
        "clear-history",
        "compat-import",
        "conversation-message",
        "demo",
        "diagnostics",
        "enabled",
        "failure-seen",
        "home-dismiss",
        "interruption-recovery",
        "once-words",
        "postpone",
        "power-arm",
        "power-disarm",
        "project-rule",
        "release-hold",
        "rescan",
        "reset-budget",
        "retry-now",
        "start-watcher",
        "startup",
        "stop-watcher",
        "thread-enabled",
        "thread-tier",
        "unpostpone",
        "update",
    ];
    assert_eq!(ACTIONS, EXPECTED);
    for action in ACTIONS {
        for failure in 0..4 {
            let mut p = pipe();
            p.io.fail_write = failure == 0;
            let a = ask(&mut p, 0, Call::read(action));
            match failure {
                1 => p.hear(1, Err(Error::Lost)),
                2 => reply(&mut p, 1, 999),
                3 => tick(&mut p, 0, 90),
                _ => {}
            }
            assert!(a.try_recv().unwrap().is_err());
            assert!(p.io.once.is_empty());
            assert_eq!(p.io.writes.len(), 1)
        }
    }
    let mut p = pipe();
    p.io.fail_open = true;
    let _a = ask(&mut p, 0, Call::read("update"));
    assert_eq!(p.io.once.len(), 1);
    assert!(p.io.writes.is_empty());
}

#[test]
fn three_failures_then_a_single_probe_after_five_minutes() {
    let mut p = pipe();
    for i in 0..3 {
        let a = ask(&mut p, i, Call::read("status"));
        p.hear(i, Ok("bad".into()));
        assert!(a.try_recv().unwrap().is_ok());
    }
    let _b = ask(&mut p, 300001, Call::read("dashboard"));
    assert_eq!((p.io.starts, p.io.once.len()), (3, 4));
    let c = ask(&mut p, 300002, Call::read("dashboard"));
    assert_eq!(p.io.starts, 4);
    p.step(300003, 1, Some(Event::Heard(3, Ok(ok(4)))));
    assert!(c.try_recv().is_err());
    reply(&mut p, 300004, 4);
    assert_eq!(p.failures, 0);
    assert!(c.try_recv().unwrap().is_ok());
}

#[test]
fn edition_never_falls_back_and_explicit_once_has_three_minutes() {
    let mut p = pipe();
    p.failures = 3;
    let mut c = Call::read("status");
    c.mode = Mode::Edition { action: false };
    let a = ask(&mut p, 0, c.clone());
    assert!(matches!(a.try_recv(), Ok(Ok(Reply::Refused(_)))));
    c.mode = Mode::Edition { action: true };
    let b = ask(&mut p, 1, c.clone());
    assert_eq!(p.io.starts, 1);
    p.hear(2, Err(Error::Lost));
    assert!(matches!(b.try_recv(), Ok(Ok(Reply::Refused(_)))));
    c.mode = Mode::Once;
    let _d = ask(&mut p, 3, c);
    assert_eq!(p.io.once, [("status".into(), 180)]);
}

#[test]
fn owner_serves_a_queue_and_stop_does_not_wait_for_the_child() {
    let client = Client::start(StandIn {
        echo: true,
        ..StandIn::default()
    })
    .unwrap();
    let start = Instant::now();
    let (tx, rx) = mpsc::channel();
    for i in 0..7 {
        let tx = tx.clone();
        client
            .ask(Call::read("status"), move |a| {
                tx.send((i, a.is_ok(), std::thread::current().id()))
                    .unwrap()
            })
            .unwrap();
    }
    let mut worker = None;
    for i in 0..7 {
        let (index, ok, id) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!((index, ok), (i, true));
        assert_eq!(*worker.get_or_insert(id), id);
    }
    assert!(start.elapsed() < Duration::from_secs(2));
    let client = Client::start(StandIn::default()).unwrap();
    let (tx, rx) = mpsc::channel();
    client
        .ask(Call::read("dashboard"), move |a| tx.send(a).unwrap())
        .unwrap();
    let closing = Instant::now();
    drop(client);
    assert!(closing.elapsed() < Duration::from_millis(1500));
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(3)),
        Ok(Err(Error::Closed))
    ));
}

#[test]
fn closing_during_page_preparation_releases_every_callback_before_returning() {
    let client = Client::start(StandIn::default()).unwrap();
    let page = Arc::new(());
    let weak = Arc::downgrade(&page);
    let (tx, rx) = mpsc::channel();
    for query in ["dashboard", "describe", "settings"] {
        let owner = page.clone();
        let tx = tx.clone();
        client
            .ask(Call::read(query), move |answer| {
                tx.send((query, matches!(answer, Err(Error::Closed))))
                    .unwrap();
                drop(owner);
            })
            .unwrap();
    }
    drop(page);
    drop(tx);
    assert!(weak.upgrade().is_some());
    drop(client);
    assert!(weak.upgrade().is_none());
    assert_eq!(
        rx.try_iter().collect::<Vec<_>>(),
        [("dashboard", true), ("describe", true), ("settings", true)]
    );
}

#[test]
fn recorded_envelopes_and_replies() {
    let mut counts = (0, 0);
    for item in std::fs::read_dir(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tests/golden/bridge"),
    )
    .unwrap()
    {
        let path = item.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let file = json::from_slice(&std::fs::read(path).unwrap())
            .unwrap()
            .into_object()
            .unwrap();
        let Value::Array(cases) = &file["cases"] else {
            panic!()
        };
        for case in cases {
            let Value::Object(m) = case else { panic!() };
            if let Some(Value::Array(replies)) = m.get("replies") {
                for reply in replies {
                    assert_eq!(Envelope::read(reply).unwrap().into_value(), *reply);
                    counts.1 += 1
                }
            } else {
                let value = m["reply"].clone();
                let line = format!(
                    r#"{{"id":1,"reply":{}}}"#,
                    json::to_string(&value, &Options::wire()).unwrap()
                );
                assert_eq!(envelope(&line, 1).unwrap().into_value(), value);
                counts.0 += 1
            }
        }
    }
    assert!(counts.0 >= 171 && counts.1 >= 10, "{counts:?}");
}

/// LateTests.test_a_record_holds_no_argument_and_no_path, and why each helper was replaced: in errors.log, as C# has it.
#[test]
fn each_replacement_leaves_its_reason_in_the_log_and_nothing_of_the_call() {
    let home = crate::faults::tests::Home::new();
    let mut p = pipe();
    p.io.record = Some(Process::new(&home.0));
    let mut call = Call::read("status");
    call.argument = r#"{"path":"C:\\Users\\ExampleUser\\secret.txt"}"#.into();
    let at = |second: u64| second * 1000;
    let _a = ask(&mut p, 0, call.clone());
    p.hear(1200, Err(Error::Lost));
    let _b = ask(&mut p, at(2), call.clone());
    p.hear(2500, Ok(r#"{"secret":"text"}"#.into()));
    // The third answers late, and says something more that nobody asked for.
    let _c = ask(&mut p, at(3), call.clone());
    reply(&mut p, at(34), 3);
    p.step(at(35), 0, Some(Event::Heard(p.epoch, Ok(ok(3)))));
    p.failures = 0;
    let _d = ask(&mut p, at(36), call.clone());
    tick(&mut p, 36, 336);
    let _e = ask(&mut p, at(337), call.clone());
    tick(&mut p, 337, 368);
    let _f = ask(&mut p, at(369), call.clone());
    reply(&mut p, at(369), 5);
    p.step(at(370), 0, Some(Event::Heard(p.epoch, Err(Error::Lost))));
    p.io.fail_open = true;
    let _g = ask(&mut p, at(371), call);
    let written = home.written();
    assert_eq!(
        written.lines().collect::<Vec<_>>(),
        [
            "was replaced: closed (status, 1.2 s)",
            "was replaced: unreadable (status, 0.5 s)",
            "answered late and was kept (status, 31.0 s)",
            "was replaced: unreadable (between two requests)",
            "is late and was kept (status, 90.0 s)",
            "was replaced: timeout (status, 331.0 s)",
            "was replaced: closed (between two requests)",
            "did not start (status)",
        ]
        .map(|line| format!("the window: the helper (bridge serve) {line}"))
    );
    assert!(!written.contains("secret") && !written.contains("Users"));
}

/// LateTests.test_every_command_of_the_bridge_is_a_read_or_an_action, of the core's own table.
#[test]
fn every_command_of_the_bridge_is_a_read_or_an_action() {
    const READS: &[&str] = &[
        "check-setting",
        "compatibility",
        "dashboard",
        "defaults",
        "describe",
        "detection-check",
        "history",
        "home-suggestion",
        "host-app",
        "logs",
        "own-report",
        "pending",
        "pending-all",
        "plugin-copy",
        "power-action",
        "preview-continuation",
        "settings",
        "state-access",
        "statistics",
        "status",
        "strings",
        "timeline",
    ];
    // Never on the helper's line (Mode::Once), so in neither list.
    const ONE_SHOT: &[&str] = &["compat-refresh"];
    let mut commands = bridge_commands();
    let mut listed = [ACTIONS, READS, ONE_SHOT].concat();
    commands.sort_unstable();
    listed.sort_unstable();
    assert_eq!(listed, commands, "each command once, in one list");
}

fn bridge_commands() -> Vec<&'static str> {
    let source = include_str!("../../../car-control/src/bridge/command.rs");
    let table = source.split_once("commands! {").unwrap().1;
    let table = table.split_once("\n}").unwrap().0;
    let commands: Vec<_> = table
        .lines()
        .filter_map(|line| line.split_once("=> \"")?.1.strip_suffix("\","))
        .collect();
    assert!(commands.len() > 40, "{commands:?}");
    commands
}

#[test]
fn every_command_leaves_the_calling_thread_on_both_routes() {
    let caller = std::thread::current().id();
    let thread = Arc::new(std::sync::Mutex::new(None));
    let client = Client::start(StandIn {
        thread: Some(thread.clone()),
        echo: true,
        ..Default::default()
    })
    .unwrap();
    for command in bridge_commands() {
        for mode in [Mode::Normal, Mode::Once] {
            let mut call = Call::read(command);
            call.mode = mode;
            let (done, reply) = mpsc::channel();
            client
                .ask(call, move |answer| done.send(answer).unwrap())
                .unwrap();
            let limit = Duration::from_secs(10);
            assert!(
                reply.recv_timeout(limit).unwrap().is_ok(),
                "{command} {mode:?}"
            );
            assert_ne!(
                thread.lock().unwrap().take().unwrap(),
                caller,
                "{command} {mode:?}"
            );
        }
    }
}

/// FallbackPastTheLockTests: the one-shot answer runs past the helper, which goes on answering.
#[test]
fn a_slow_one_shot_answer_holds_no_other_read() {
    let mut p = pipe();
    let (slow, waits) = mpsc::channel();
    p.io.slow = Some(slow);
    let a = ask(&mut p, 0, Call::read("status"));
    p.hear(1, Err(Error::Lost));
    let fallback = waits.try_recv().expect("the failed read has its one-shot");
    let b = ask(&mut p, 2, Call::read("history"));
    assert_eq!(p.io.writes.len(), 2, "asked of the long-lived bridge first");
    reply(&mut p, 3, 2);
    assert!(b.try_recv().unwrap().is_ok());
    assert!(a.try_recv().is_err(), "still on its way");
    fallback(Ok(Reply::Ok(Default::default())));
    assert!(a.try_recv().unwrap().is_ok());
}

#[test]
fn replies_accept_sixty_four_levels_and_reject_the_next_one_as_unreadable() {
    let nested = |levels| format!("{}{}", "[".repeat(levels), "]".repeat(levels));
    let wrapped = |levels| {
        format!(
            r#"{{"id":1,"reply":{{"ok":true,"data":{}}}}}"#,
            nested(levels)
        )
    };
    assert!(envelope(&wrapped(62), 1).is_ok());
    assert!(matches!(envelope(&wrapped(63), 1), Err(Error::Unreadable)));
    assert!(document(nested(64).as_bytes()).is_some());
    assert!(document(nested(65).as_bytes()).is_none());
    // Ordinary machine data keeps the shared reader's own limit.
    assert!(json::from_slice(nested(65).as_bytes()).is_ok());
    assert!(json::from_str(&nested(65)).is_ok());
    for (last, accepted) in [("2.5", true), ("{}", false), ("[]", false), ("null", true)] {
        let text = format!("{}{last}{}", "[".repeat(64), "]".repeat(64));
        assert_eq!(document(text.as_bytes()).is_some(), accepted, "{last}");
    }
    for levels in [64, 65] {
        let object = format!("{}0{}", r#"{"a":"#.repeat(levels), "}".repeat(levels));
        assert_eq!(document(object.as_bytes()).is_some(), levels == 64);
    }
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            for bad in [
                "[".repeat(20_000),
                r#"{"a":"#.repeat(20_000),
                r#"{"a": [1, 2"#.into(),
                r#"{"a": "abc"#.into(),
            ] {
                assert!(document(bad.as_bytes()).is_none());
            }
            let answer =
                document(br#"{"ok":true,"strings":{"x":"\uc790\ub3d9"},"n":[1,2.5,-3]}"#).unwrap();
            assert!(matches!(Reply::read(answer), Some(Reply::Ok(_))));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn changing_a_dashboard_reply_never_reuses_a_cut_or_displaced_member() {
    let row = r#"{"name":"a \"quoted\" {name}, [with] \\ and 한국어 \n","at":1.5,"due":null,"on":true,"gates":{"usage":["PASS","ok"],"none":[]}}"#;
    let rows = |n| std::iter::repeat_n(row, n).collect::<Vec<_>>().join(",");
    let history = rows(30);
    for (tick, count) in [(100, 30), (100, 30), (101, 30), (102, 29), (103, 30)] {
        let pending = rows(count);
        let status = format!(r#"{{"watcher":{{"last_tick_at":{tick}}},"text":"}}]\\"}}"#);
        let reply = format!(
            r#"{{"ok":true,"status":{status},"pending":[{pending}],"history":[{history}],"week":{{}},"none":null}}"#
        );
        let expected = json::from_str(&reply).unwrap();
        let compact = format!(r#"{{"id":7,"reply":{reply}}}"#);
        let reversed = format!(r#" {{ "reply" : {{ "none": null, "week": {{}}, "history": [{history}], "pending": [{pending}], "status": {status}, "ok": true }}, "id": 7 }} "#)
            .replace("한국어", r#"\ud55c\uad6d\uc5b4"#);
        for line in [&compact, &reversed] {
            assert!(matches!(envelope(line, 8), Err(Error::Unreadable)));
            for (cut, _) in line.char_indices().step_by(611) {
                assert!(matches!(envelope(&line[..cut], 7), Err(Error::Unreadable)));
                assert_eq!(envelope(line, 7).unwrap().into_value(), expected);
            }
        }
    }
}

mod late;

#[test]
fn card_boundary_only_a_sent_action_can_lose_its_answer() {
    let mut p = pipe();
    p.io.fail_write = true;
    let failed = ask(&mut p, 0, Call::read("rescan"));
    assert_eq!(failed.try_recv().unwrap().unwrap_err(), Error::Lost);
    p.io.fail_write = false;
    let sent = ask(&mut p, 1, Call::read("rescan"));
    p.hear(2, Err(Error::Lost));
    let actual = sent.try_recv().unwrap().unwrap_err();
    let key = car_brand::product_text!(no_answer_word, "");
    assert_eq!(
        actual,
        if Some(key).filter(|s| !s.is_empty()).is_some() {
            Error::NoAnswer
        } else {
            Error::Lost
        }
    );
    assert!(p.io.once.is_empty());
    let refused = ask(&mut p, 3, Call::read("rescan"));
    p.hear(
        4,
        Ok(r#"{"id":3,"reply":{"ok":false,"error":"no","error_code":"request_failed"}}"#.into()),
    );
    assert!(matches!(refused.try_recv(), Ok(Ok(Reply::Refused(_)))));
}
