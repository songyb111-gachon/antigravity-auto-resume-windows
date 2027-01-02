//! Only Spawn starts the installed core. The owner never blocks in ReadFile
//! or on a full stdin pipe, even if the child stops reading entirely.
use super::*;
use car_platform::{
    job,
    spawn::{Child, Spawn, Stream, SystemStarter},
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
};

pub struct Process {
    root: PathBuf,
    core: PathBuf,
    child: Option<Child>,
    input: Option<mpsc::Sender<(String, Arc<AtomicBool>)>>,
    sent: Arc<AtomicBool>,
    active: Vec<mpsc::Receiver<()>>,
}

impl Process {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            core: crate::start::core(root),
            child: None,
            input: None,
            sent: Arc::default(),
            active: Vec::new(),
        }
    }
    fn program(&self, once: Option<&Call>) -> Spawn {
        let mut args = vec![self.core.to_string_lossy().into_owned(), "bridge".into()];
        if let Some(call) = once {
            args.push(call.command.clone());
            if !call.argument.is_empty() {
                args.push("-".into())
            }
        } else {
            args.push("serve".into())
        }
        streams(Spawn::new(args))
    }
}

/// What it says of its own goes nowhere: a pipe nobody reads would stop it once it is full.
fn streams(program: Spawn) -> Spawn {
    program.with_streams(Stream::Piped, Stream::Piped, Stream::Null)
}

fn worker(name: &str, body: impl FnOnce() + Send + 'static) -> Result<(), Error> {
    car_machine::stack::try_spawn_deep(name, move || {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
    })
    .map(|_| ())
    .map_err(|_| Error::Start)
}

#[test]
fn the_process_streams_carry_utf8_lines_in_both_directions() {
    let mut p = Process::new(Path::new("root"));
    let (child_in, input) = std::io::pipe().unwrap();
    let (output, mut child_out) = std::io::pipe().unwrap();
    let (tx, rx) = mpsc::channel();
    p.connect(Lines { epoch: 8, tx }, input, output).unwrap();
    let mut child = BufReader::new(child_in);
    for id in 1..=2 {
        let mut call = Call::read("settings");
        call.argument = r#"{"text":"한글"}"#.into();
        let line = call.line(id).unwrap();
        p.write(line.clone()).unwrap();
        let mut heard = String::new();
        child.read_line(&mut heard).unwrap();
        assert_eq!(heard, line);
        let reply = format!(r#"{{"id":{id},"reply":{{"ok":true,"text":"한글 العربية 🪟"}}}}"#);
        writeln!(child_out, "{reply}").unwrap();
        let Event::Heard(8, Ok(answer)) = rx.recv_timeout(Duration::from_secs(3)).unwrap() else {
            panic!()
        };
        assert_eq!(answer, reply);
        let Reply::Ok(fields) = envelope(&answer, id).unwrap() else {
            panic!()
        };
        assert_eq!(fields["text"], Value::from("한글 العربية 🪟"));
    }
    drop(child_out);
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(3)),
        Ok(Event::Heard(8, Err(Error::Lost)))
    ));
}

impl Transport for Process {
    fn open(&mut self, lines: Lines) -> Result<(), Error> {
        let mut child = SystemStarter
            .launch(&self.program(None))
            .map_err(|_| Error::Start)?;
        let input = child.stdin.take();
        let output = child.stdout.take();
        self.child = Some(child);
        let (Some(input), Some(output)) = (input, output) else {
            self.close(true);
            return Err(Error::Start);
        };
        self.connect(lines, input, output)
    }
    fn write(&mut self, line: String) -> Result<(), Error> {
        self.sent = Arc::default();
        self.input
            .as_ref()
            .ok_or(Error::Lost)?
            .send((line, self.sent.clone()))
            .map_err(|_| Error::Lost)
    }
    fn sent(&self) -> bool {
        self.sent.load(Ordering::Acquire)
    }
    fn close(&mut self, busy: bool) {
        self.input = None;
        if let Some(mut child) = self.child.take()
            && (busy || !matches!(child.wait_timeout(Duration::from_secs(2)), Ok(Some(_))))
        {
            job::end_bridge(&mut child);
        }
    }
    fn once(&mut self, call: Call, limit: Duration, stop: Arc<AtomicBool>, done: Done) {
        let program = self.program(Some(&call)).with_flags(job::CREATE_SUSPENDED);
        // Retain the completion if even the worker could not be made.
        let (send, receive) = mpsc::channel::<Done>();
        self.active
            .retain(|r| matches!(r.try_recv(), Err(mpsc::TryRecvError::Empty)));
        let (finished, wait) = mpsc::channel::<()>();
        self.active.push(wait);
        if worker("bridge once", move || {
            if let Ok(done) = receive.recv() {
                let answer = std::panic::catch_unwind(|| {
                    run_once(program, call.acts(), call.argument, limit, &stop)
                })
                .unwrap_or(Err(Error::Fault));
                drop(finished);
                done(answer);
            }
        })
        .is_err()
        {
            done(Err(Error::Start))
        } else {
            let _ = send.send(done);
        }
    }

    fn note(&mut self, command: Option<&str>, what: &str, ms: Option<u64>) {
        let command = command.unwrap_or("between two requests");
        let time = ms.map_or_else(String::new, |ms| format!(", {:.1} s", ms as f64 / 1000.));
        crate::faults::trace(
            &self.root,
            &format!("the helper (bridge serve) {what} ({command}{time})"),
        );
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.close(true);
        // Keep the process alive through the stop check and selective cleanup.
        for wait in self.active.drain(..) {
            let _ = wait.recv();
        }
    }
}

fn run_once(
    program: Spawn,
    action: bool,
    argument: String,
    limit: Duration,
    stop: &AtomicBool,
) -> Answer {
    if stop.load(Ordering::Acquire) {
        return Err(Error::Closed);
    }
    let start = Instant::now();
    let child = SystemStarter.launch(&program).map_err(|_| Error::Start)?;
    collect(child, argument, limit, stop, start, action)
}

fn collect(
    mut child: Child,
    argument: String,
    limit: Duration,
    stop: &AtomicBool,
    start: Instant,
    action: bool,
) -> Answer {
    job::resume_bridge(&mut child).map_err(|_| Error::Start)?;
    finish(child, argument, limit, stop, start, action)
}

/// The answer of a helper that runs, and its end when none came.
fn finish(
    mut child: Child,
    argument: String,
    limit: Duration,
    stop: &AtomicBool,
    start: Instant,
    action: bool,
) -> Answer {
    let sent = Arc::new(AtomicBool::new(argument.is_empty()));
    let answer = read_bridge(&mut child, argument, limit, stop, start, sent.clone());
    if !matches!(answer, Ok(_) | Err(Error::Unreadable)) {
        job::end_bridge(&mut child)
    }
    answer.map_err(|e| reply::after_send(e, action && sent.load(Ordering::Acquire)))
}

fn read_bridge(
    child: &mut Child,
    argument: String,
    limit: Duration,
    stop: &AtomicBool,
    start: Instant,
    sent: Arc<AtomicBool>,
) -> Answer {
    let mut output = child.stdout.take().ok_or(Error::Lost)?;
    let mut input = child.stdin.take().ok_or(Error::Lost)?;
    let (tx, rx) = mpsc::channel();
    worker("bridge once output", move || {
        let mut bytes = Vec::new();
        let result = output
            .read_to_end(&mut bytes)
            .map(|_| bytes)
            .map_err(|_| Error::Lost);
        let _ = tx.send(result);
    })?;
    worker("bridge once input", move || {
        if input.write_all(argument.as_bytes()).is_ok() {
            sent.store(true, Ordering::Release);
        }
    })?;
    let mut exited = false;
    loop {
        if stop.load(Ordering::Acquire) {
            return Err(Error::Closed);
        }
        let left = limit.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Err(Error::Timeout);
        }
        let slice = left.min(Duration::from_millis(100));
        if !exited {
            exited = child
                .wait_timeout(slice)
                .map_err(|_| Error::Lost)?
                .is_some();
            continue;
        }
        match rx.recv_timeout(slice) {
            Ok(out) => {
                return document(&out?)
                    .and_then(Reply::read)
                    .ok_or(Error::Unreadable);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::Lost),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

#[test]
fn only_the_core_and_never_a_console() {
    let p = Process::new(Path::new("root"));
    let serve = p.program(None);
    assert_eq!(
        serve.argv(),
        &[r"root\app\bin\codex-auto-resume.exe", "bridge", "serve"]
    );
    assert_ne!(serve.flags() & car_platform::spawn::CREATE_NO_WINDOW, 0);
    let mut c = Call::read("update");
    assert_eq!(&p.program(Some(&c)).argv()[1..], &["bridge", "update"]);
    c.argument = "{}".into();
    assert_eq!(&p.program(Some(&c)).argv()[1..], &["bridge", "update", "-"]);
}

impl Process {
    fn connect(
        &mut self,
        lines: Lines,
        mut input: impl Write + Send + 'static,
        output: impl Read + Send + 'static,
    ) -> Result<(), Error> {
        let (tx, rx) = mpsc::channel::<(String, Arc<AtomicBool>)>();
        self.input = Some(tx);
        let lost = lines.clone();
        let started = worker("bridge input", move || {
            for (line, sent) in rx {
                if input.write_all(line.as_bytes()).is_err() || input.flush().is_err() {
                    lost.post(Err(Error::Lost));
                    break;
                }
                sent.store(true, Ordering::Release);
            }
        })
        .and_then(|_| {
            worker("bridge output", move || {
                for line in BufReader::new(output).lines() {
                    let Ok(text) = line else { break };
                    if !lines.post(Ok(text)) {
                        return;
                    }
                }
                lines.post(Err(Error::Lost));
            })
        });
        if started.is_err() {
            self.close(true)
        }
        started
    }
}

#[cfg(test)]
mod lifetime {
    use super::*;
    use std::ffi::OsString;
    use std::fs;
    use std::path::Path;

    const ROOT: &str = "CAR_WINDOW_TEST_TREE";
    fn launch(dir: &Path, name: &str, role: &str, flags: u32) -> Child {
        let mut env: Vec<_> = std::env::vars_os()
            .filter(|(k, _)| k != ROOT && k != "CAR_WINDOW_ROLE")
            .collect();
        env.push((ROOT.into(), dir.as_os_str().into()));
        env.push(("CAR_WINDOW_ROLE".into(), OsString::from(role)));
        let path = dir.join(name);
        let program = Spawn::new([
            path.to_str().unwrap(),
            "--exact",
            "bridge::process::lifetime::stand_in",
            "--nocapture",
        ])
        .with_env(env)
        .with_flags(flags);
        if role == "flood" {
            return SystemStarter.start_listed(&streams(program)).unwrap();
        }
        let program = program.with_streams(
            Stream::Piped,
            if flags == 0 {
                Stream::Null
            } else {
                Stream::Piped
            },
            Stream::Inherit,
        );
        SystemStarter.start_listed(&program).unwrap()
    }

    fn wait(dir: &Path, name: &str) -> bool {
        let start = Instant::now();
        while !dir.join(name).exists() && start.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(20));
        }
        dir.join(name).exists()
    }

    #[test]
    fn stand_in() {
        let Some(dir) = std::env::var_os(ROOT).map(PathBuf::from) else {
            return;
        };
        let role = std::env::var("CAR_WINDOW_ROLE").unwrap();
        if role == "flood" {
            // More than a pipe holds, before a byte of the argument is read.
            let mut said = std::io::stderr().lock();
            said.write_all(&[b'x'; 400_000]).unwrap();
            let mut argument = Vec::new();
            std::io::stdin().read_to_end(&mut argument).unwrap();
            fs::write(dir.join(role), argument.len().to_string()).unwrap();
            return;
        }
        if role.starts_with("helper") {
            for (name, role) in [
                ("CodexAutoResume.exe", "host"),
                ("pythonw.exe", "legacy"),
                ("probe.exe", "probe"),
            ] {
                drop(launch(&dir, name, role, 0));
                assert!(wait(&dir, role));
            }
            fs::write(dir.join("ready"), []).unwrap();
            if role == "helper" {
                return;
            }
        }
        fs::write(dir.join(&role), []).unwrap();
        if wait(&dir, "poll") {
            fs::write(dir.join(format!("{role}.alive")), []).unwrap();
        }
    }

    #[test]
    fn bridge_children_survive_success_and_only_watchers_survive_timeout() {
        for mode in ["helper", "helper-timeout", "helper-close"] {
            let dir =
                std::env::temp_dir().join(format!("car-window-tree-{}-{mode}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            for name in [
                "helper.exe",
                "probe.exe",
                "CodexAutoResume.exe",
                "pythonw.exe",
            ] {
                fs::copy(std::env::current_exe().unwrap(), dir.join(name)).unwrap();
            }
            let mut child = launch(&dir, "helper.exe", mode, job::CREATE_SUSPENDED);
            let stop = Arc::new(AtomicBool::new(false));
            let long = Duration::from_secs(240);
            let (ready, result) = if mode == "helper-timeout" {
                // The limit is counted from a tree that stands: how long three programs take to start is the PC's.
                job::resume_bridge(&mut child).unwrap();
                let ready = wait(&dir, "ready");
                let limit = Duration::from_millis(300);
                (
                    ready,
                    finish(child, String::new(), limit, &stop, Instant::now(), false),
                )
            } else {
                let done = stop.clone();
                let worker = car_machine::stack::spawn_deep(move || {
                    collect(child, String::new(), long, &done, Instant::now(), false)
                });
                let ready = wait(&dir, "ready");
                if mode == "helper-close" {
                    stop.store(true, Ordering::Release)
                }
                (ready, worker.join().unwrap())
            };
            std::thread::sleep(Duration::from_millis(150));
            fs::write(dir.join("poll"), []).unwrap();
            let host = ready && wait(&dir, "host.alive");
            let legacy = host && wait(&dir, "legacy.alive");
            std::thread::sleep(Duration::from_millis(300));
            let probe = dir.join("probe.alive").exists();
            let helper = dir.join(format!("{mode}.alive")).exists();
            fs::remove_dir_all(&dir).unwrap();
            assert!(
                ready && host && legacy && !helper && probe == (mode == "helper"),
                "{mode}: {ready} {host} {legacy} {helper} {probe}"
            );
            match mode {
                "helper-timeout" => assert!(matches!(result, Err(Error::Timeout))),
                "helper-close" => assert!(matches!(result, Err(Error::Closed))),
                // The stand-in test harness writes a test summary, not a wire envelope.
                _ => assert!(matches!(result, Err(Error::Unreadable))),
            }
        }
    }

    // tests/test_gui_v0620_audit.py: BuiltTests.
    #[test]
    fn a_child_that_floods_what_it_says_before_reading_its_argument_still_answers() {
        let dir = std::env::temp_dir().join(format!("car-window-flood-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::copy(std::env::current_exe().unwrap(), dir.join("helper.exe")).unwrap();
        let mut child = launch(&dir, "helper.exe", "flood", job::CREATE_SUSPENDED);
        job::resume_bridge(&mut child).unwrap();
        let stop = AtomicBool::new(false);
        let argument = "a".repeat(200_000);
        let limit = Duration::from_secs(60);
        let answer = finish(child, argument, limit, &stop, Instant::now(), false);
        let read = fs::read_to_string(dir.join("flood"));
        fs::remove_dir_all(&dir).unwrap();
        // The test harness' own lines are no envelope: that they were read to their end is the answer.
        assert!(matches!(answer, Err(Error::Unreadable)), "{answer:?}");
        assert_eq!(read.unwrap(), "200000");
    }
}
