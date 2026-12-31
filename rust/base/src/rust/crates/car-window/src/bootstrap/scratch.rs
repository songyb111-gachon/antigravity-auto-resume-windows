//! tests/test_gui_setup_start.py supplies the scratch installation, wrapper and recording stand-in.
use super::*;
use std::{env, fmt::Write as _, fs};

fn path(name: &str) -> PathBuf {
    PathBuf::from(env::var_os(name).unwrap())
}

pub(super) fn launch_stub(plan: &Spawn, stub: &[u8]) -> Result<Child, SpawnError> {
    // No downloaded program. Only the test's recorder or its deliberately truncated header.
    assert_eq!(fs::read(&plan.argv()[0]).unwrap(), stub);
    SystemStarter.start_listed(plan)
}

#[test]
#[ignore = "called by test_gui_setup_start with its scratch plugin"]
fn scratch_handover() {
    let mut said = String::new();
    writeln!(said, "host\t{}", std::process::id()).unwrap();
    let mode = env::var("CAR_SCENARIO").unwrap();
    let stub = fs::read(path("CAR_PROGRAM")).unwrap();
    if mode == "twice" {
        let start = Start::new(
            &env::temp_dir(),
            vec!["-Update".into(), "-AskFirst".into()],
            None,
        )
        .unwrap();
        // The bootstrap says a path in whole names, whatever TEMP is spelled with.
        let exe = car_platform::setup::temp()
            .join(format!("codex-auto-resume-{}", start.token()))
            .join("unpacked/setup.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, &stub).unwrap();
        let (tx, rx) = mpsc::channel();
        for choice in env::var("CAR_ANSWERS").unwrap().split(',') {
            let send = tx.clone();
            start.start(
                &format!(
                    "{} -Handover update -Edition standard",
                    exe.display().to_string().replace('/', "\\")
                ),
                choice == "yes",
                |plan| launch_stub(plan, &stub),
                move |s| send.send(s.to_owned()).unwrap(),
                |s| panic!("{s}"),
            );
        }
        drop(tx);
        said.clear();
        loop {
            match rx.recv_timeout(Duration::from_secs(10)) {
                Ok(line) => writeln!(said, "answer\t{line}").unwrap(),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(e) => panic!("{e}"),
            }
        }
    } else {
        let home = path("CAR_HOME");
        let window = tests::Window::answering(mode == "yes");
        let mut request = Request::update("9.9.9", false, Some("pending".into()));
        let hurried = mode == "hurried";
        if hurried || mode == "silent" {
            request.flags.truncate(1);
        }
        let mut talk =
            (mode != "silent").then(|| Talk::new(&home, &request, &window, &|_| None).unwrap());
        if let Some(t) = &mut talk {
            t.stand_in = Some(stub);
        }
        let plan = plan(
            &pwsh::executable().unwrap(),
            &home,
            &request,
            talk.as_ref().map(|t| t.start.token()),
        )
        .unwrap();
        let child = SystemStarter.start_listed(&plan).unwrap();
        let limit = if hurried {
            Duration::from_millis(1)
        } else {
            Duration::from_secs(240)
        };
        let output = follow(child, limit, talk).unwrap();
        if hurried {
            let handed = path("CAR_HANDED");
            let until = Instant::now() + Duration::from_secs(120);
            while Instant::now() < until {
                if handed.exists()
                    && !fs::read_dir(env::temp_dir()).unwrap().flatten().any(|f| {
                        f.file_name()
                            .to_string_lossy()
                            .starts_with("codex-auto-resume-")
                    })
                {
                    said.push_str("meanwhile\thanded over\n");
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        match output.end {
            End::Done(code) => writeln!(said, "ran\tdone\ncode\t{code}").unwrap(),
            End::Running => said.push_str("ran\trunning\n"),
            _ => panic!("{output:?}"),
        }
        for line in window.heard() {
            writeln!(said, "heard\t{line}").unwrap();
        }
        for line in output.printed.lines() {
            writeln!(said, "printed\t{line}").unwrap();
        }
        writeln!(said, "errors\t{}", output.errors.replace(['\n', '\r'], " ")).unwrap();
    }
    fs::write(path("CAR_SAID"), said).unwrap();
}
