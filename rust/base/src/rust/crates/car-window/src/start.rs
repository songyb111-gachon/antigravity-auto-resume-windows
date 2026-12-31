//! SettingsApp.Program.Main. Validate the complete command line before touching a peer.
use crate::reopen::{self, Request};
use car_platform::{cmdline, kernel, ui::peer};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Identity,
    Faults,
    Pointer,
    Remove,
    SetupProgress,
    RenderJob,
    HandOver,
    Outside,
    CheckCore,
    Look,
    Monitor,
    Text,
    Bridge,
    FollowFaults,
    Day,
    Behind,
    Build,
    Front,
    Run,
}

// The CLR's JIT profile, font warmup and WinForms switches have no Rust counterpart.
pub const ORDER: &[Step] = {
    use Step::*;
    &[
        Identity,
        Faults,
        Pointer,
        Remove,
        SetupProgress,
        RenderJob,
        HandOver,
        Outside,
        CheckCore,
        Look,
        Monitor,
        Text,
        Bridge,
        FollowFaults,
        Day,
        Behind,
        Build,
        Front,
        Run,
    ]
};

pub fn core(root: &Path) -> PathBuf {
    root.join(car_brand::names::APP_DIR)
        .join(car_brand::names::APP_BIN)
        .join(car_brand::names::LAUNCHER)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    // car-installer takes these before anything is drawn, read or asked of a peer (`first`).
    Uninstall {
        root: String,
        parent: Option<i32>,
    },
    /// `--uninstall` or `--uninstall-from` with words it is never given: said in the uninstall's own window.
    NotUninstall,
    Progress(String),
    Window(Request),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Unknown(pub String);

pub fn parse(args: &[String]) -> Result<Start, Unknown> {
    parse_with(args, |_, _| false)
}

pub fn parse_with(
    args: &[String],
    mut edition: impl FnMut(&str, &mut Request) -> bool,
) -> Result<Start, Unknown> {
    match args {
        [a, root] if a == "--uninstall" => {
            return Ok(Start::Uninstall {
                root: root.clone(),
                parent: None,
            });
        }
        [a, root, pid] if a == "--uninstall-from" && pid.bytes().all(|b| b.is_ascii_digit()) => {
            return Ok(pid
                .parse()
                .map_or(Start::NotUninstall, |parent| Start::Uninstall {
                    root: root.clone(),
                    parent: Some(parent),
                }));
        }
        [a, ..] if a == "--uninstall" || a == "--uninstall-from" => {
            return Ok(Start::NotUninstall);
        }
        [a, mode]
            if a == "--setup-progress"
                && matches!(mode.as_str(), "update" | "another" | "install") =>
        {
            return Ok(Start::Progress(mode.clone()));
        }
        _ => {}
    }
    let mut request = Request::default();
    for arg in args {
        let known = request.take(arg);
        if !edition(arg, &mut request) && !known {
            return Err(Unknown(arg.clone()));
        }
    }
    if request.row.is_some() {
        request.page = Some("pending".into());
    }
    Ok(Start::Window(request))
}

/// The three entries that are the setup program's window and no Dashboard, each ending with its own code, before the
/// installed core is looked for: an uninstall runs beside an installation it is about to remove, and a handover beside
/// one that is not there yet. Everything else is the Dashboard's to open.
pub fn first(
    args: &[String],
    edition: impl FnMut(&str, &mut Request) -> bool,
    remove: impl FnOnce(Option<(&str, Option<i32>)>) -> i32,
    progress: impl FnOnce(&str) -> i32,
) -> Result<Request, i32> {
    match parse_with(args, edition) {
        Ok(Start::Window(request)) => Ok(request),
        Ok(Start::Uninstall { root, parent }) => Err(remove(Some((&root, parent)))),
        Ok(Start::NotUninstall) => Err(remove(None)),
        Ok(Start::Progress(kind)) => Err(progress(&kind)),
        Err(_) => Err(2),
    }
}

pub fn hand_over(args: &[String], request: &Request, capture: bool) -> Option<peer::Request> {
    if capture
        || !(request.after_update
            || args.iter().all(|arg| {
                matches!(arg.as_str(), "" | "--settings" | "--outside")
                    || arg.strip_prefix("--page=").is_some_and(reopen::page)
                    || arg.strip_prefix("--dialog=").is_some_and(reopen::row)
            }))
    {
        return None;
    }
    Some(peer::Request {
        page: request.page.clone().filter(|p| reopen::page(p)),
        row: request.row.clone(),
    })
}

pub fn ask_peer(exe: &Path, ask: &peer::Request) -> bool {
    peer::to_an_open_one(
        &exe.to_string_lossy(),
        ask.page.as_deref(),
        ask.row.as_deref(),
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum View {
    Outside,
    Relaunched,
    Stuck(String),
}

pub fn host() -> Option<String> {
    kernel::host_app(None, None).family
}

/// HostApp.Inside / Arguments / Relaunch. The platform owns foreground permission
/// and the Shell then WMI launch. Never retry a marked run, even on failure.
pub fn outside(
    args: &[String],
    capture: bool,
    inside: impl FnOnce() -> Option<String>,
    relaunch: impl FnOnce(&str) -> bool,
) -> View {
    let Some(family) = (!capture).then(inside).flatten() else {
        return View::Outside;
    };
    if !args.iter().any(|a| a == "--outside") {
        let mut line = cmdline::quote_all(args);
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str("--outside");
        if relaunch(&line) {
            return View::Relaunched;
        }
    }
    View::Stuck(family)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }
    #[test]
    fn dispatch_before_peer_and_core() {
        use Step::*;
        assert_eq!(
            &ORDER[3..10],
            &[
                Remove,
                SetupProgress,
                RenderJob,
                HandOver,
                Outside,
                CheckCore,
                Look
            ]
        );
        assert_eq!(
            core(Path::new("root")),
            Path::new("root/app/bin/codex-auto-resume.exe")
        );
        assert!(matches!(
            parse(&args("--uninstall root")),
            Ok(Start::Uninstall { parent: None, .. })
        ));
        assert!(matches!(
            parse(&args("--uninstall-from root 10")),
            Ok(Start::Uninstall {
                parent: Some(10),
                ..
            })
        ));
        assert!(matches!(
            parse(&args("--setup-progress another")),
            Ok(Start::Progress(_))
        ));
        for bad in [
            "--setup-progress x",
            "--settings --new",
            "--after-update --new",
        ] {
            assert!(parse(&args(bad)).is_err());
        }
    }
    /// SettingsRemove.IsAsked and InstallerHandover.IsAsked: the first word decides, the rest is the refusal's.
    #[test]
    fn uninstall_and_handover_answer_with_the_setup_windows_code() {
        let ask = |line: &str| {
            let told = std::cell::RefCell::new(String::new());
            let code = first(
                &args(line),
                |_, _| false,
                |named| {
                    told.replace(format!("remove {named:?}"));
                    31
                },
                |kind| {
                    told.replace(format!("progress {kind}"));
                    32
                },
            );
            (code.map(|_| ()), told.into_inner())
        };
        let removing = |s: &str| (Err(31), format!("remove {s}"));
        assert_eq!(
            ask("--uninstall script"),
            removing(r#"Some(("script", None))"#)
        );
        assert_eq!(
            ask("--uninstall-from home 10"),
            removing(r#"Some(("home", Some(10)))"#)
        );
        for bad in [
            "--uninstall",
            "--uninstall root --new",
            "--uninstall-from root",
            "--uninstall-from root -1",
            "--uninstall-from root 2147483648",
            "--uninstall-from root 1 2",
        ] {
            assert_eq!(ask(bad), removing("None"), "{bad}");
        }
        for kind in ["update", "another", "install"] {
            assert_eq!(
                ask(&format!("--setup-progress {kind}")),
                (Err(32), format!("progress {kind}"))
            );
        }
        // The command Settings > Apps keeps for this program, as Windows splits it.
        let home = std::env::temp_dir().join(format!(
            "car-v0629-hand {}",
            car_platform::random::token_hex(8).unwrap()
        ));
        std::fs::create_dir(&home).unwrap();
        std::fs::write(home.join("CodexAutoResumeSettings.exe"), "").unwrap();
        let kept = car_platform::addremove::uninstall_command(&home, false);
        std::fs::remove_dir_all(&home).unwrap();
        let words: Vec<_> = kept
            .trim_matches('"')
            .split("\" \"")
            .map(String::from)
            .collect();
        let script = home.join(r"uninstall\install.ps1");
        assert_eq!(
            parse(&words[1..]).unwrap(),
            Start::Uninstall {
                root: script.to_str().unwrap().into(),
                parent: None
            }
        );
        assert_eq!(ask("--setup-progress later"), (Err(2), String::new()));
        assert_eq!(ask("--settings"), (Ok(()), String::new()));
    }
    #[test]
    fn a_second_start_hands_over_only_the_requested_page() {
        // The overlay parses its own extra switches before the shared handover decision.
        let extra = args(
            "--page=advanced --capability=codex_chat --chat=11111111-0000-7000-8000-000000000000",
        );
        let advanced = Request {
            page: Some("advanced".into()),
            ..Request::default()
        };
        assert!(hand_over(&extra, &advanced, false).is_none());
        for (line, page) in [
            ("", Some("")),
            ("--page=history", Some("history")),
            ("--settings", Some("settings")),
            ("--outside --page=pending", Some("pending")),
            ("--outside", Some("")),
            ("--page=pending --bounds=10,20,800,600 --reopened=1", None),
            (
                "--page=pending --bounds=10,20,800,600 --reopened=1 --after-update",
                Some("pending"),
            ),
            ("--page=nowhere", None),
            ("--section=general", None),
            ("--theme=dark", None),
        ] {
            let argv = args(line);
            let Start::Window(request) = parse(&argv).unwrap() else {
                panic!("{line}")
            };
            let ask = hand_over(&argv, &request, false);
            assert_eq!(
                ask.as_ref().map(|a| a.page.as_deref().unwrap_or_default()),
                page,
                "{line}"
            );
            assert!(hand_over(&argv, &request, true).is_none(), "{line}");
        }
    }

    #[test]
    fn only_complete_requests_are_handed_over() {
        for (line, can) in [
            ("", true),
            ("--outside --settings", true),
            ("--page=x", false),
            ("--reopened=1", false),
            ("--reopened=1 --after-update", true),
            ("--maximized", false),
        ] {
            let a = args(line);
            let Start::Window(r) = parse(&a).unwrap() else {
                panic!()
            };
            assert_eq!(hand_over(&a, &r, false).is_some(), can);
            assert!(hand_over(&a, &r, true).is_none());
            assert_eq!(r.behind(false), line.ends_with("--after-update"));
            assert!(!r.behind(true));
        }
    }
    #[test]
    fn once_outside_or_keep_the_family() {
        let inside = || Some("family".to_owned());
        assert_eq!(
            outside(&args("--settings"), false, inside, |s| s
                == r#""--settings" --outside"#),
            View::Relaunched
        );
        assert_eq!(
            outside(&args("--outside"), false, inside, |_| panic!()),
            View::Stuck("family".into())
        );
        assert_eq!(
            outside(&[], false, inside, |_| false),
            View::Stuck("family".into())
        );
        assert_eq!(outside(&[], true, || panic!(), |_| panic!()), View::Outside);
        assert_eq!(outside(&[], false, || None, |_| panic!()), View::Outside);
    }
}
