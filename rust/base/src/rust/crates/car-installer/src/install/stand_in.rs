//! Exercise the same orchestration with inert files and a recording launcher.
use super::*;
use crate::{folder::Folder, runner::Delivery};
use std::{cell::RefCell, fs};

fn unpacked() -> Folder {
    let dir = Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-w4a-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let bin = dir.path.join("payload/app/bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("codex-auto-resume-setup.exe"), b"").unwrap();
    fs::write(dir.path.join("Install.cmd"), b"").unwrap();
    dir
}
#[test]
fn silent_keeps_both_streams_as_bytes_and_asks_before_cmd() {
    let dir = unpacked();
    let streams = RefCell::new([Vec::<u8>::new(), Vec::new()]);
    let record = |err, data: &[u8]| streams.borrow_mut()[usize::from(err)].extend_from_slice(data);
    let mut out = Output::silent(&record);
    let mut calls = vec![];
    let args = ["-Silent".to_string(), "-SkipStartup".to_string()];
    let code = install_with(
        &dir.path,
        &args,
        &mut out,
        &dir.path,
        &mut |s, mode, send| {
            calls.push(s.clone());
            assert_ne!(s.flags() & 0x08000000, 0);
            let env = s.env().unwrap();
            assert!(!env.iter().any(|(k, _)| k == VARIABLE || k == ANSWERED));
            if mode == Wait::Answers {
                assert_eq!(
                    Path::new(&s.argv()[0]),
                    dir.path.join("payload/app/bin/codex-auto-resume-setup.exe")
                );
                assert_eq!(s.argv()[1..], ["-Answers"]);
                send(false, format!("{HEADER}\nhome\ncore\ntoken\n").as_bytes());
                return Ok(0);
            }
            assert!(mode == Wait::Silent);
            assert_eq!(
                Path::new(&s.argv()[0]),
                car_platform::setup::system_directory()
                    .unwrap()
                    .join("cmd.exe")
            );
            assert_eq!(&s.argv()[1..5], ["/d", "/s", "/v:off", "/c"]);
            assert_eq!(s.flags() & 0x08000018, 0x08000000);
            assert_eq!(calls.len(), 2);
            assert!(
                s.command_line()
                    .ends_with("Install.cmd\" -Silent -SkipStartup\"")
            );
            for (name, value) in CLAIMS.into_iter().zip(["home", "core", "token"]) {
                assert!(env.contains(&(name.into(), value.into())));
            }
            send(false, b"\xff\r\n");
            send(true, b"\x80\n");
            send(false, b"\0");
            Ok(37)
        },
    );
    assert_eq!(code, 37);
    assert_eq!(
        streams.into_inner(),
        [b"\xff\r\n\0".to_vec(), b"\x80\n".to_vec()]
    );
}

#[test]
fn every_install_exit_and_the_original_switch_order_are_passed_through() {
    let dir = unpacked();
    let args = ["-SkipStartup", "-AllowEditionChange", "-Silent"].map(str::to_owned);
    for code in [0, 1, 7, 14] {
        let streams = RefCell::new([Vec::<u8>::new(), Vec::new()]);
        let record =
            |err, data: &[u8]| streams.borrow_mut()[usize::from(err)].extend_from_slice(data);
        let mut out = Output::silent(&record);
        let mut called = false;
        let result = install_with(
            &dir.path,
            &args,
            &mut out,
            &dir.path,
            &mut |s, mode, send| {
                if mode == Wait::Answers {
                    return Ok(1);
                }
                assert!(!called && mode == Wait::Silent);
                called = true;
                assert_eq!(Path::new(&s.argv()[5]), dir.path.join("Install.cmd"));
                assert_eq!(s.argv()[6..], args);
                send(false, b"said by Install.cmd\r\n");
                Ok(code)
            },
        );
        assert!(called);
        assert_eq!(result, code);
        assert_eq!(
            streams.into_inner(),
            [b"said by Install.cmd\r\n".to_vec(), vec![]]
        );
    }
}

#[test]
fn a_missing_answer_leaves_no_claim_and_uninstall_asks_nothing() {
    let dir = unpacked();
    for uninstall in [true, false] {
        let mut events = vec![];
        let mut hear = |d| {
            if let Delivery::Line(s) = d {
                events.push(s)
            }
        };
        let mut out = Output::hearing(&mut hear);
        let args = if uninstall {
            vec!["-UNINSTALL".to_owned()]
        } else {
            vec![]
        };
        let mut questions = 0;
        let code = install_with(
            &dir.path,
            &args,
            &mut out,
            &dir.path,
            &mut |s, mode, send| {
                if mode == Wait::Answers {
                    questions += 1;
                    return Err(SpawnError::Timeout);
                }
                let env = s.env().unwrap();
                for key in [VARIABLE, ANSWERED] {
                    assert!(env.contains(&(key.into(), "1".into())))
                }
                assert!(
                    !env.iter()
                        .any(|(k, _)| CLAIMS.iter().any(|name| k.eq_ignore_ascii_case(name)))
                );
                send(false, b"\xef\xbb\xbfone\r");
                send(true, b"err\r\n");
                send(false, b"\n\xed");
                send(false, b"\x95\x9c");
                Ok(0)
            },
        );
        assert_eq!(questions, usize::from(!uninstall));
        assert_eq!(code, 0);
        assert_eq!(events, ["one", "err", "한"]);
    }
}

#[test]
fn uninstall_logs_the_launch_refusal() {
    let mut lines = vec![];
    let mut hear = |d| {
        if let Delivery::Line(line) = d {
            lines.push(line)
        }
    };
    let mut out = Output::hearing(&mut hear);
    let code = uninstall_with(&Spawn::new(["powershell.exe"]), &mut out, &mut |_, _, _| {
        Err(SpawnError::Os(io::Error::from_raw_os_error(5)))
    });
    assert_eq!(code, crate::NOT_STARTED);
    assert_eq!(lines.len(), 1);
    let win32 = io::Error::from_raw_os_error(5).to_string();
    assert_eq!(
        lines[0],
        win32
            .split(" (os error ")
            .next()
            .unwrap()
            .trim_end_matches('.')
    );
}
#[test]
fn refused_after_answers_returns_only_this_claim() {
    let dir = unpacked();
    let file = dir.path.join(".setup-claim");
    let ours = "0123456789abcdef0123456789abcdef";
    let other = "fedcba9876543210fedcba9876543210";
    for (replaced, result, keep) in [
        (false, None, false),
        (false, Some(1), false),
        (true, None, true),
        (false, Some(STILL_RUNNING), true),
    ] {
        let mut out = Output::silent(&|_, _| {});
        let code = install_with(&dir.path, &[], &mut out, &dir.path, &mut |_, mode, send| {
            if mode == Wait::Answers {
                fs::write(&file, ours).unwrap();
                send(
                    false,
                    format!("{HEADER}\n{}\ncore\n{ours}\n", dir.path.display()).as_bytes(),
                );
                return Ok(0);
            }
            if replaced {
                fs::write(&file, other).unwrap();
            }
            result.ok_or_else(|| SpawnError::Os(io::Error::from_raw_os_error(5)))
        });
        assert_eq!(code, result.unwrap_or(NOT_STARTED));
        assert_eq!(file.exists(), keep);
        if replaced {
            assert_eq!(fs::read_to_string(&file).unwrap(), other)
        }
    }
}
#[test]
fn no_script_is_46_without_a_start() {
    let dir = Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-w4a-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let mut hear = |_| {};
    let mut out = Output::hearing(&mut hear);
    assert_eq!(
        install_with(&dir.path, &[], &mut out, &dir.path, &mut |_, _, _| panic!()),
        NOT_STARTED
    );
}

#[test]
fn a_launch_refusal_or_blocked_file_is_final() {
    let dir = unpacked();
    for error in [true, false] {
        let mut refusal = vec![];
        let mut hear = |d| {
            if let Delivery::Line(s) = d {
                refusal.push(s)
            }
        };
        let mut out = Output::hearing(&mut hear);
        let code = install_with(&dir.path, &[], &mut out, &dir.path, &mut |_, mode, send| {
            assert!(mode == Wait::Answers);
            if error {
                return Err(SpawnError::Os(io::Error::from_raw_os_error(225)));
            }
            send(
                false,
                lines::refusal("setup.exe", 225, false)
                    .join("\r\n")
                    .as_bytes(),
            );
            Ok(1)
        });
        assert_eq!(code, 1);
        assert_eq!(refusal.len(), 4);
        assert!(refusal[0].contains("225"));
    }
}

#[test]
fn both_windows_leave_a_slow_script_running_and_the_console_keeps_waiting() {
    let dir = unpacked();
    let limit = Duration::from_millis(SCRIPT_MS);
    assert_eq!(limit, Duration::from_secs(30 * 60));
    let mut killed = false;
    let mut probe = |mode, when| deadline(mode, when, &mut None, || killed = true);
    assert!(probe(Wait::Window, limit - Duration::from_millis(1)).is_none());
    assert!(probe(Wait::Silent, limit + Duration::from_secs(600)).is_none());
    let mut hear = |_| {};
    let mut out = Output::hearing(&mut hear);
    let mut scripts = 0;
    let mut start = |_: &Spawn, mode, _: &mut dyn FnMut(bool, &[u8])| {
        if mode == Wait::Answers {
            return Ok(1);
        }
        assert!(mode == Wait::Window);
        scripts += 1;
        probe(mode, limit).expect("a window stops waiting")
    };
    assert_eq!(
        install_with(&dir.path, &[], &mut out, &dir.path, &mut start),
        STILL_RUNNING
    );
    assert_eq!(
        uninstall_with(&Spawn::new(["powershell.exe"]), &mut out, &mut start),
        STILL_RUNNING
    );
    assert_eq!(scripts, 2);
    assert!(!killed);
    assert!(dir.path.join("Install.cmd").is_file());
    assert!(matches!(
        deadline(Wait::Answers, limit, &mut None, || killed = true),
        Some(Err(SpawnError::Timeout))
    ));
    assert!(killed);
}

/// The window's two streams and switches, through the real command builder
/// and line decoder. The recording launcher starts no process.
pub(crate) fn window_script(folder: &Path, out: &mut Output<'_>) -> i32 {
    let args = ["-SkipStartup", "-Silent"].map(str::to_owned);
    install_with(folder, &args, out, folder, &mut |plan, wait, send| {
        assert!(wait == Wait::Window);
        assert_eq!(Path::new(&plan.argv()[5]), folder.join("Install.cmd"));
        assert_eq!(plan.argv()[6..], args);
        send(false, b"said by Install.cmd\r\n");
        let switches = plan.argv()[6..].join(" ");
        send(false, format!("args=[{switches}]\r\n").as_bytes());
        send(false, b"progress: files 1/2\r\n");
        send(true, b"on its error stream\r\n");
        Ok(7)
    })
}
