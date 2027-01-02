//! The Dashboard's one-shot agreement to start a downloaded setup.
use crate::{lines, look::ordinary};
use car_platform::spawn::{Child, Spawn, SpawnError};
use std::{
    ffi::OsString,
    fs::{File, Metadata, OpenOptions},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub const VARIABLE: &str = car_brand::names::ENV_DASHBOARD_STARTS_SETUP;
pub const LINE: &str = "setup: start ";
pub const HOME: &str = car_brand::names::ENV_PLUGIN_HOME;
pub const OWNER: &str = car_brand::names::ENV_UPDATING_DASHBOARD;
pub const PAGE: &str = car_brand::names::ENV_UPDATING_PAGE;
const COMPAT: &str = "__COMPAT_LAYER";

pub struct Start {
    root: PathBuf,
    flags: Vec<String>,
    page: Option<String>,
    token: String,
    asked: AtomicBool,
}
fn segment(s: &str) -> bool {
    let simple = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    !s.is_empty()
        && simple(s.as_bytes()[0])
        && simple(s.as_bytes()[s.len() - 1])
        && s.bytes().all(|c| simple(c) || c == b'.')
}
/// The program open for reading, so that nobody writes over it between the look at it and its start. Where another
/// program has it open some way that does not allow that, it is started all the same, and Windows has the last word;
/// a link in its place is not.
fn held(program: &Path) -> Result<Option<File>, i32> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(program)
        .ok();
    match &file {
        Some(open) if !open.metadata().is_ok_and(|m| plain(&m)) => Err(5),
        _ => Ok(file),
    }
}
fn plain(m: &Metadata) -> bool {
    m.is_file() && m.file_attributes() & 0x400 == 0
}
impl Start {
    pub fn new(
        root: &Path,
        flags: Vec<String>,
        page: Option<String>,
    ) -> Result<Self, car_platform::random::RandomError> {
        Ok(Self {
            root: root.into(),
            flags,
            page,
            token: car_platform::random::token_hex(16)?,
            asked: false.into(),
        })
    }
    pub fn token(&self) -> &str {
        &self.token
    }
    fn env(
        &self,
        inherited: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Vec<(OsString, OsString)> {
        let mut env: Vec<_> = inherited
            .into_iter()
            .filter(|(k, _)| {
                ![
                    VARIABLE,
                    crate::progress::VARIABLE,
                    HOME,
                    OWNER,
                    PAGE,
                    COMPAT,
                ]
                .iter()
                .any(|s| k.eq_ignore_ascii_case(s))
            })
            .collect();
        env.push((HOME.into(), self.root.as_os_str().to_owned()));
        env.push((COMPAT.into(), "RunAsInvoker".into()));
        env.push((OWNER.into(), std::process::id().to_string().into()));
        if let Some(page) = &self.page {
            env.push((PAGE.into(), page.into()))
        }
        env
    }
    fn program(
        &self,
        line: &str,
        temp: &Path,
        inspect: impl Fn(&Path, bool) -> bool,
    ) -> Option<Spawn> {
        let (path, words) = line.split_once(" -Handover ")?;
        let mut parts = words.split(' ').peekable();
        let kind = parts.next()?;
        let pick = self.flags.first().is_some_and(|s| s == "-Pick");
        if kind != if pick { "another" } else { "update" } || parts.next()? != "-Edition" {
            return None;
        }
        let edition = parts.next()?;
        if !matches!(edition, "standard" | "advanced")
            || self
                .flags
                .windows(2)
                .any(|p| p[0] == "-Edition" && !p[1].eq_ignore_ascii_case(edition))
        {
            return None;
        }
        let mut args = vec!["-Handover", kind, "-Edition", edition];
        let asked = |name: &str| self.flags.iter().any(|s| s == name);
        for switch in [
            "-SkipStartup",
            "-AllowEditionChange",
            "-DeleteSavedAccounts",
        ] {
            let alias = car_brand::names::HANDOVER_ALIAS;
            let consent = switch == "-AllowEditionChange"
                && !alias.is_empty()
                && parts.next_if_eq(&alias).is_some();
            if parts.next_if_eq(&switch).is_some() || consent {
                if switch == "-AllowEditionChange" && !(pick && asked("-Force"))
                    || switch == "-DeleteSavedAccounts" && !asked(switch)
                {
                    return None;
                }
                args.push(switch);
            }
        }
        if parts.next().is_some() {
            return None;
        }
        let folder = temp.join(format!(car_brand::product_text!(archive_name), self.token));
        let mut walked = folder.join("unpacked");
        let inside = format!("{}\\", walked.to_str()?);
        if !Path::new(path).is_absolute()
            || !path.get(..inside.len())?.eq_ignore_ascii_case(&inside)
            || !path.to_ascii_lowercase().ends_with(".exe")
            || !inspect(&folder, false)
            || !inspect(&walked, false)
        {
            return None;
        }
        let mut parts = path[inside.len()..].split('\\').peekable();
        while let Some(part) = parts.next() {
            if !segment(part) {
                return None;
            }
            walked.push(part);
            if !inspect(&walked, parts.peek().is_none()) {
                return None;
            }
        }
        Some(
            Spawn::new(std::iter::once(walked.to_str()?).chain(args))
                .with_program_quoted()
                .with_cwd(walked.parent()?)
                .with_env(self.env(std::env::vars_os())),
        )
    }
    pub fn stop(&self, answer: impl FnOnce(&str)) {
        if !self.asked.swap(true, Ordering::AcqRel) {
            answer("no")
        }
    }
    /// Pass the suffix following LINE. The answer callback writes one line to
    /// the bootstrap, including the later exit, from the waiting worker.
    pub fn start(
        &self,
        line: &str,
        agreed: bool,
        launch: impl FnOnce(&Spawn) -> Result<Child, SpawnError>,
        answer: impl FnMut(&str) + Send + 'static,
        mut hear: impl FnMut(&str),
    ) {
        self.dispatch(
            line,
            agreed,
            |s| self.program(s, &car_platform::setup::temp(), ordinary),
            |spawn| {
                let _held = held(Path::new(&spawn.argv()[0]))?;
                let mut child = launch(spawn).map_err(|error| match error {
                    SpawnError::Os(e) => e.raw_os_error().unwrap_or(0),
                    _ => 0,
                })?;
                Ok((child.id(), move || {
                    child.wait().ok().and_then(|s| s.code()).unwrap_or(1)
                }))
            },
            answer,
            &mut hear,
        );
    }
    fn dispatch<W: FnOnce() -> i32 + Send + 'static>(
        &self,
        line: &str,
        agreed: bool,
        plan: impl FnOnce(&str) -> Option<Spawn>,
        launch: impl FnOnce(&Spawn) -> Result<(u32, W), i32>,
        mut answer: impl FnMut(&str) + Send + 'static,
        hear: &mut dyn FnMut(&str),
    ) {
        if self.asked.swap(true, Ordering::AcqRel) || !agreed {
            return answer("no");
        }
        let Some(spawn) = plan(line) else {
            return answer("no");
        };
        match launch(&spawn) {
            Err(code) => {
                for line in lines::refusal(
                    &spawn.argv()[0],
                    code,
                    self.root.join(car_brand::names::APP_DIR).is_dir(),
                ) {
                    hear(&line)
                }
                answer("refused")
            }
            Ok((pid, wait)) => {
                answer(&format!("started {pid}"));
                let _ = car_machine::stack::try_spawn_deep("setup exit", move || {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        answer(&format!("ended {}", wait()))
                    }));
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gate(flags: &str) -> Start {
        Start::new(
            Path::new(r"D:\ExampleUser"),
            flags.split(' ').map(str::to_string).collect(),
            None,
        )
        .unwrap()
    }
    fn line(start: &Start, words: &str) -> String {
        format!(
            r"C:\temp\{}\unpacked\app\bin\setup.exe -Handover {words}",
            format_args!(car_brand::product_text!(archive_name), start.token())
        )
    }
    #[test]
    fn only_the_named_download_and_the_agreed_switches() {
        let g = gate("-Pick 1 -Edition standard -Force -DeleteSavedAccounts");
        let text = line(
            &g,
            "another -Edition standard -SkipStartup -AllowEditionChange -DeleteSavedAccounts",
        );
        let check = |s: &str| g.program(s, Path::new(r"C:\temp"), |_, _| true);
        assert!(check(&text).is_some());
        for bad in [
            text.replace("standard", "advanced"),
            text.replace("another", "update"),
            text.replace(g.token(), "token"),
            text.replace("app", ".."),
            text.replace("app", "a/b"),
            text.replace(".exe", ".cmd"),
            format!("{text} -Extra"),
        ] {
            assert!(check(&bad).is_none());
        }
        assert!(
            g.program(&text, Path::new(r"C:\temp"), |_, file| file)
                .is_none()
        );
        let g = gate("-Update");
        let plan = |s: &str| g.program(&line(&g, s), Path::new(r"C:\temp"), |_, _| true);
        assert!(plan("update -Edition advanced").is_some());
        assert!(plan("update -Edition advanced -AllowEditionChange").is_none());
        assert!(plan("update -Edition standard -DeleteSavedAccounts").is_none());
        let env = g.env(
            [
                VARIABLE,
                PAGE,
                OWNER,
                HOME,
                COMPAT,
                crate::progress::VARIABLE,
            ]
            .map(|s| (s.into(), "old".into())),
        );
        assert_eq!(env.len(), 3);
        assert!(!env.iter().any(|(_, v)| v == "old"));
    }
    #[test]
    fn published_handover_alias_requires_explicit_consent() {
        let temp = Path::new(r"C:\temp");
        for flags in [
            "-Pick 0.1.4 -Edition standard",
            "-Pick 0.1.4 -Edition standard -Force",
        ] {
            let g = gate(flags);
            let path = temp
                .join(format!(car_brand::product_text!(archive_name), g.token()))
                .join(r"unpacked\app\bin\setup.exe");
            for extra in ["", " -AllowEditionChange"] {
                let text = format!(
                    "{} -Handover another -Edition standard -Force{extra}",
                    path.display()
                );
                let plan = g.program(&text, temp, |_, _| true);
                let allowed = car_brand::names::ID == "antigravity" && flags.ends_with("-Force");
                assert_eq!(plan.is_some(), allowed);
                if let Some(plan) = plan {
                    assert_eq!(
                        plan.argv()[1..].join(" "),
                        "-Handover another -Edition standard -AllowEditionChange"
                    );
                }
            }
        }
    }

    /// Every word the Dashboard's own gate refused before this one took its place.
    #[test]
    fn each_word_and_each_folder_on_the_way_is_held() {
        let g = gate("-Pick 0.6.22 -Edition Standard -Force -DeleteSavedAccounts");
        let temp = Path::new(r"D:\Example Folder");
        let good = format!(
            r"{}\{}\unpacked\Release.1\Setup.exe -Handover another -Edition standard -SkipStartup -AllowEditionChange -DeleteSavedAccounts",
            temp.display(),
            format_args!(car_brand::product_text!(archive_name), g.token())
        );
        let plan = g.program(&good, temp, |_, _| true).unwrap();
        assert_eq!(
            plan.argv()[1..].join(" "),
            good.split_once(".exe ").unwrap().1
        );
        assert_ne!(plan.flags() & car_platform::spawn::CREATE_NO_WINDOW, 0);
        for (from, to) in [
            (g.token(), "different"),
            ("Release.1", ".."),
            ("Release.1", "x."),
            (r"Release.1\Setup.exe", r"Release.1\..\Setup.exe"),
            ("Setup.exe", "Setup.exe."),
            ("Setup.exe", "other.cmd"),
            ("Setup.exe", "setup:app.exe"),
            ("another", "update"),
            ("standard", "advanced"),
            ("-SkipStartup", "-Unknown"),
            ("-AllowEditionChange", "-SkipStartup"),
        ] {
            let bad = good.replace(from, to);
            assert!(g.program(&bad, temp, |_, _| true).is_none(), "{bad}");
        }
        let there = |p: &Path, _: bool| !p.ends_with("Release.1");
        assert!(g.program(&good, temp, there).is_none());
        let kept = gate("-Pick 0.6.22 -Edition Standard -Force");
        let good = good.replace(g.token(), kept.token());
        assert!(kept.program(&good, temp, |_, _| true).is_none());
        let good = good.replace(" -DeleteSavedAccounts", "");
        assert!(kept.program(&good, temp, |_, _| true).is_some());
    }
    #[test]
    fn a_program_someone_has_open_is_still_started_and_one_held_here_is_not_written_over() {
        let name = format!("car-v0629-hand-{}", gate("-Update").token());
        let dir = crate::folder::Folder::fresh(&std::env::temp_dir(), &name).unwrap();
        let file = dir.path.join("Setup.exe");
        std::fs::write(&file, b"program").unwrap();
        let write = || OpenOptions::new().write(true).open(&file);
        {
            let _held = held(&file).unwrap().unwrap();
            assert!(write().is_err());
        }
        let open = write().unwrap();
        assert!(held(&file).unwrap().is_none());
        drop(open);
        assert!(held(&dir.path.join("gone.exe")).unwrap().is_none());
    }
    #[cfg(not(car_product_file))]
    #[test]
    fn live_outside_gates_are_identical_and_repair_first_holds_the_lock() {
        let bootstrap = include_str!("../../../../../scripts/bootstrap.ps1").replace("\r\n", "\n");
        let setup = include_str!("../../../../setup/rust/install.ps1").replace("\r\n", "\n");
        fn gate(s: &str) -> &str {
            s.split_once("$script:HostAppSource = @'")
                .unwrap()
                .1
                .split_once("# <<< the outside gate")
                .unwrap()
                .0
        }
        assert_eq!(gate(&bootstrap), gate(&setup));
        let repair = bootstrap.split_once("Step 'Checking it over'").unwrap().1;
        let (_, after) = repair.split_once("$held = $lock.WaitOne(0)").unwrap();
        let (before, _) = after
            .split_once("$outsideCode = Resolve-OutsideRun")
            .unwrap();
        assert!(before.contains("if (-not $held)") && before.contains("exit 1"));
        assert!(
            !repair
                .split_once("$held = $lock.WaitOne(0)")
                .unwrap()
                .0
                .contains("Resolve-OutsideRun")
        );
    }
    #[test]
    fn once_only_and_a_refusal_has_no_retry() {
        use std::sync::mpsc;
        let (tx, rx) = mpsc::channel();
        let g = gate("-Update");
        let answer = move |s: &str| tx.send(s.to_string()).unwrap();
        let valid = line(&g, "update -Edition standard");
        type Child = (u32, fn() -> i32);
        let plan = |words: &str| g.program(words, Path::new(r"C:\temp"), |_, _| true);
        g.dispatch(
            &valid,
            true,
            plan,
            |spawn| {
                let dir = Path::new(&spawn.argv()[0]).parent().unwrap();
                assert!(format!("{spawn:?}").contains(&format!("cwd: Some({dir:?})")));
                assert_eq!(
                    spawn.argv()[1..],
                    ["-Handover", "update", "-Edition", "standard"]
                );
                let env = spawn.env().unwrap();
                assert!(env.contains(&(COMPAT.into(), "RunAsInvoker".into())));
                for key in [VARIABLE, PAGE, crate::progress::VARIABLE] {
                    assert!(!env.iter().any(|(k, _)| k.eq_ignore_ascii_case(key)));
                }
                Ok((71, || 19))
            },
            answer.clone(),
            &mut |_| panic!(),
        );
        assert_eq!(rx.recv().unwrap(), "started 71");
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap(),
            "ended 19"
        );
        g.dispatch(
            &valid,
            true,
            plan,
            |_| -> Result<Child, i32> { panic!("duplicate launch") },
            answer.clone(),
            &mut |_| panic!(),
        );
        assert_eq!(rx.recv().unwrap(), "no");
        let g = gate("-Update");
        let mut refused = vec![];
        g.dispatch(
            "",
            true,
            |_| Some(Spawn::new(["setup.exe"])),
            |_| Err::<Child, _>(225),
            answer,
            &mut |s| refused.push(s.to_string()),
        );
        assert_eq!(rx.recv().unwrap(), "refused");
        assert!(refused[0].contains("225"));
        g.stop(|_| panic!());
    }
}

#[cfg(test)]
mod scratch {
    use super::*;
    use std::{env, fmt::Write, fs};

    #[test]
    #[ignore = "test_gui_setup_start supplies files, folders and junctions"]
    fn proposed_programs() {
        let mut said = String::new();
        for line in fs::read_to_string(env::var_os("CAR_LINES").unwrap())
            .unwrap()
            .lines()
        {
            let fields: Vec<_> = line.split('\t').collect();
            let [id, proposal, temp, token, flags] = fields[..] else {
                panic!("bad fixture")
            };
            let mut gate = Start::new(
                Path::new(temp),
                flags.split_whitespace().map(str::to_owned).collect(),
                None,
            )
            .unwrap();
            token.clone_into(&mut gate.token);
            if let Some(plan) = gate.program(proposal, Path::new(temp), ordinary) {
                writeln!(
                    said,
                    "{id}\t{}|{}",
                    plan.argv()[0],
                    plan.argv()[1..].join(" ")
                )
                .unwrap();
            } else {
                writeln!(said, "{id}\t-|-").unwrap();
            }
        }
        fs::write(env::var_os("CAR_SAID").unwrap(), said).unwrap();
    }
}
