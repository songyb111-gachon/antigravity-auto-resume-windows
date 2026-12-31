//! Ask only the unpacked release, then start the one batch file. The two
//! streams are drained concurrently, including while waiting for -Answers.
pub(crate) mod shortcut;
use crate::{
    SCRIPT_MS, STILL_RUNNING,
    carrier::{NOT_STARTED, Output, home},
    lines,
    progress::VARIABLE,
};
use car_platform::{
    setup,
    spawn::{Child, Spawn, SpawnError, Stream, SystemStarter},
};
use std::{
    ffi::OsString,
    io::{self, Read},
    path::Path,
    sync::mpsc::{self, SyncSender},
    time::{Duration, Instant},
};

const CLAIMS: [&str; 3] = [
    car_brand::names::ENV_SETUP_CLAIMED_HOME,
    car_brand::names::ENV_SETUP_CLAIMED_CORE,
    car_brand::names::ENV_SETUP_CLAIMED_TOKEN,
];
pub(crate) const CONFIRM: &str = car_brand::names::ENV_REMOVE_CONFIRM;
const ANSWERED: &str = car_brand::names::ENV_SETUP_SIGN_IN_ANSWERED;
const ANSWER_MS: u64 = 240_000;
const HEADER: &str = "answers: home, core, token";
type Environment = Vec<(OsString, OsString)>;

fn environment(
    inherited: impl IntoIterator<Item = (OsString, OsString)>,
    window: bool,
) -> Environment {
    let mut env: Environment = inherited
        .into_iter()
        .filter(|(key, _)| {
            !CLAIMS
                .iter()
                .chain([&VARIABLE, &ANSWERED, &CONFIRM])
                .any(|name| key.eq_ignore_ascii_case(name))
        })
        .collect();
    if window {
        for key in [VARIABLE, ANSWERED] {
            env.push((key.into(), "1".into()))
        }
    }
    env
}

fn answered(env: &mut Environment, code: i32, bytes: &[u8]) -> Result<(), Vec<String>> {
    let text = String::from_utf8_lossy(bytes).replace('\r', "");
    let parts: Vec<_> = text
        .trim_start_matches('\u{feff}')
        .trim_end_matches('\n')
        .split('\n')
        .collect();
    if code == 0 && parts.len() == 4 && parts[0] == HEADER && !text.contains('\0') {
        env.extend(
            CLAIMS
                .iter()
                .zip(&parts[1..])
                .map(|(&k, &v)| (k.into(), v.into())),
        );
    } else if code != 0 && lines::blocked_file(parts[0].trim()).is_some() {
        return Err(parts.into_iter().map(str::to_owned).collect());
    }
    Ok(())
}

fn pump(
    mut pipe: impl Read + Send + 'static,
    err: bool,
    send: SyncSender<(bool, Vec<u8>)>,
) -> io::Result<()> {
    car_machine::stack::try_spawn_deep("setup pipe", move || {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut buf = [0; 16384];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 || send.send((err, buf[..n].to_vec())).is_err() {
                    break;
                }
            }
        }));
    })
    .map(drop)
}

#[derive(Clone, Copy, PartialEq)]
enum Wait {
    Answers,
    Silent,
    Window,
    Shortcut,
}

// Only the answers probe may be killed on timeout. A script still at work owns its directory.
fn deadline(
    wait: Wait,
    now: Duration,
    closed: &mut Option<Duration>,
    kill: impl FnOnce(),
) -> Option<Result<i32, SpawnError>> {
    if wait == Wait::Answers && (setup::closing() || now >= Duration::from_millis(ANSWER_MS)) {
        kill();
        return Some(Err(SpawnError::Timeout));
    }
    if setup::closing()
        && (now.saturating_sub(*closed.get_or_insert(now)) >= Duration::from_millis(1500)
            || setup::left() <= Duration::from_secs(2))
    {
        return Some(Ok(NOT_STARTED));
    }
    if wait == Wait::Shortcut && now >= Duration::from_secs(60) {
        return Some(Err(SpawnError::Timeout));
    }
    if wait == Wait::Window && now >= Duration::from_millis(SCRIPT_MS) {
        return Some(Ok(STILL_RUNNING));
    }
    None
}

fn run(spawn: &Spawn, wait: Wait, mut got: impl FnMut(bool, &[u8])) -> Result<i32, SpawnError> {
    let mut child = SystemStarter.launch(spawn)?;
    let (send, receive) = mpsc::sync_channel(16);
    let started = Instant::now();
    let readers = |child: &mut Child| -> io::Result<()> {
        if let Some(pipe) = child.stdout.take() {
            pump(pipe, false, send.clone())?
        }
        if let Some(pipe) = child.stderr.take() {
            pump(pipe, true, send)?
        }
        Ok(())
    };
    if readers(&mut child).is_err() {
        if wait == Wait::Answers {
            let _ = child.kill();
            return Err(SpawnError::Timeout);
        }
        // A live installer must not lose its working directory.
        return Ok(STILL_RUNNING);
    }
    let mut closed = None;
    let mut ended = None;
    let mut eof = false;
    loop {
        let now = started.elapsed();
        if let Some((code, at)) = ended {
            if eof
                || now.saturating_sub(at) >= Duration::from_secs(5)
                || setup::closing() && setup::left() < Duration::from_secs(2)
            {
                return Ok(code);
            }
        } else {
            match child.try_wait() {
                Ok(Some(s)) => {
                    ended = Some((s.code().unwrap_or(1), now));
                    continue;
                }
                Err(_) if wait != Wait::Answers => return Ok(STILL_RUNNING),
                Err(e) => return Err(SpawnError::Os(e)),
                Ok(None) => {}
            }
            if let Some(result) = deadline(wait, now, &mut closed, || {
                let _ = child.kill();
            }) {
                return result;
            }
        }
        if eof {
            std::thread::sleep(Duration::from_millis(20));
        } else {
            match receive.recv_timeout(Duration::from_millis(50)) {
                Ok((error, bytes)) => got(error, &bytes),
                Err(mpsc::RecvTimeoutError::Disconnected) => eof = true,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

type Launch<'a> =
    dyn FnMut(&Spawn, Wait, &mut dyn FnMut(bool, &[u8])) -> Result<i32, SpawnError> + 'a;
fn launch(spawn: &Spawn, wait: Wait, sink: &mut dyn FnMut(bool, &[u8])) -> Result<i32, SpawnError> {
    run(spawn, wait, sink)
}

fn asked(
    folder: &Path,
    args: &[String],
    env: &mut Environment,
    installed: &Path,
    start: &mut Launch<'_>,
) -> Result<(), Vec<String>> {
    let exe = folder.join(car_brand::names::SETUP_PATH);
    if args.iter().any(|s| s.eq_ignore_ascii_case("-Uninstall")) || !exe.is_file() {
        return Ok(());
    }
    let program = exe.to_string_lossy();
    let spawn = Spawn::new([program.as_ref(), "-Answers"])
        .with_cwd(folder)
        .with_env(env.clone())
        .with_streams(Stream::Null, Stream::Piped, Stream::Own);
    let mut answer = Vec::new();
    match start(&spawn, Wait::Answers, &mut |_, bytes| {
        answer.extend_from_slice(bytes)
    }) {
        Ok(code) => answered(env, code, &answer),
        Err(SpawnError::Os(e)) => Err(lines::refusal(
            &program,
            e.raw_os_error().unwrap_or(0),
            installed.join(car_brand::names::APP_DIR).is_dir(),
        )
        .into()),
        Err(SpawnError::Timeout) => Ok(()),
    }
}

#[derive(Default)]
struct Lines {
    bytes: Vec<u8>,
    cr: bool,
    seen: bool,
}
impl Lines {
    fn flush(&mut self, out: &mut Output<'_>) {
        let line = String::from_utf8_lossy(&self.bytes);
        out.line(if self.seen {
            &line
        } else {
            line.trim_start_matches('\u{feff}')
        });
        self.seen = true;
        self.bytes.clear();
    }
    fn accept(&mut self, out: &mut Output<'_>, data: &[u8]) {
        for &byte in data {
            if byte == b'\r' || byte == b'\n' {
                if !(self.cr && byte == b'\n') {
                    self.flush(out)
                }
            } else {
                self.bytes.push(byte)
            }
            self.cr = byte == b'\r';
        }
    }
}

pub(crate) fn uninstall(plan: &Spawn, out: &mut Output<'_>) -> i32 {
    uninstall_with(plan, out, &mut launch)
}
fn uninstall_with(plan: &Spawn, out: &mut Output<'_>, start: &mut Launch<'_>) -> i32 {
    match pass(plan, Wait::Window, out, start) {
        Ok(code) => code,
        Err(SpawnError::Os(error)) => {
            out.line(&crate::lines::windows(&error));
            crate::NOT_STARTED
        }
        Err(SpawnError::Timeout) => crate::NOT_STARTED,
    }
}

fn pass(
    plan: &Spawn,
    wait: Wait,
    out: &mut Output<'_>,
    start: &mut Launch<'_>,
) -> Result<i32, SpawnError> {
    let mut streams = [Lines::default(), Lines::default()];
    let code = start(plan, wait, &mut |err, bytes| {
        if out.window() {
            streams[usize::from(err)].accept(out, bytes)
        } else {
            out.raw(err, bytes)
        }
    });
    for mut stream in streams {
        if !stream.bytes.is_empty() {
            stream.flush(out)
        }
    }
    code
}

pub(crate) fn install(folder: &Path, args: &[String], out: &mut Output<'_>) -> i32 {
    setup::outlive_ctrl_c();
    install_with(folder, args, out, &home(), &mut launch)
}

// The answer belongs to this setup until a live installer takes it.
// The root's persistent ownership marker is independent of this token.
struct Claim<'a> {
    home: &'a Path,
    token: String,
}
impl<'a> Claim<'a> {
    fn from_answer(home: &'a Path, env: &Environment) -> Option<Self> {
        let value = |name: &str| env.iter().find(|(k, _)| k == name)?.1.to_str();
        let said = Path::new(value(CLAIMS[0])?);
        if !crate::look::ordinary(home, false)
            || home.canonicalize().ok()? != said.canonicalize().ok()?
        {
            return None;
        }
        Some(Self {
            home,
            token: value(CLAIMS[2])?.to_owned(),
        })
    }
}
impl Drop for Claim<'_> {
    fn drop(&mut self) {
        if !self.token.is_empty() {
            let _ = setup::return_claim(self.home, &self.token);
        }
    }
}
fn install_with(
    folder: &Path,
    args: &[String],
    out: &mut Output<'_>,
    installed: &Path,
    start: &mut Launch<'_>,
) -> i32 {
    if !folder.join("Install.cmd").is_file() {
        return out.stop(
            NOT_STARTED,
            "This setup program stops here: the archive it carries has no Install.cmd.",
        );
    }
    let spawn = match Spawn::install_cmd(folder, args) {
        Ok(spawn) => spawn,
        Err(e) => {
            return out.stop(
                NOT_STARTED,
                &format!("This setup program stops here: Install.cmd could not be started ({e})."),
            );
        }
    };
    let mut env = environment(std::env::vars_os(), out.window());
    if let Some(value) = &out.confirmation {
        env.push((CONFIRM.into(), value.into()));
    }
    if let Err(refusal) = asked(folder, args, &mut env, installed, start) {
        for line in refusal {
            out.line(&line)
        }
        return 1;
    }
    let mut claim = Claim::from_answer(installed, &env);
    if setup::closing() {
        return NOT_STARTED;
    }
    let wait = if out.window() {
        Wait::Window
    } else {
        Wait::Silent
    };
    let cmd = spawn
        .with_env(env)
        .with_streams(Stream::Null, Stream::Piped, Stream::Piped);
    let result = pass(&cmd, wait, out, start);
    if matches!(
        result,
        Ok(STILL_RUNNING | crate::HANDED_OVER) | Err(SpawnError::Timeout)
    ) && let Some(c) = &mut claim
    {
        c.token.clear();
    }
    match result {
        Ok(code) => code,
        Err(SpawnError::Os(e)) => out.stop(
            NOT_STARTED,
            &format!("This setup program stops here: Install.cmd could not be started ({e})."),
        ),
        Err(SpawnError::Timeout) => STILL_RUNNING,
    }
}

#[cfg(test)]
pub(crate) mod stand_in;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_archives_complete_answer_can_claim() {
        let inherited = CLAIMS
            .into_iter()
            .chain([ANSWERED, VARIABLE])
            .map(|k| (k.to_lowercase().into(), "old".into()))
            .collect::<Vec<_>>();
        assert!(environment(inherited.clone(), false).is_empty());
        let mut env = environment(inherited, true);
        assert_eq!(env.len(), 2);
        let good = format!("{HEADER}\r\nhome\r\ncore\r\ntoken\r\n");
        answered(&mut env, 1, good.as_bytes()).unwrap();
        answered(&mut env, 0, format!("{good}extra").as_bytes()).unwrap();
        assert_eq!(env.len(), 2);
        let refused = lines::refusal("setup.exe", 225, true);
        assert_eq!(
            answered(&mut env, 1, refused.join("\n").as_bytes()),
            Err(refused.to_vec())
        );
        answered(&mut env, 0, good.as_bytes()).unwrap();
        for (i, key) in CLAIMS.iter().enumerate() {
            assert_eq!(
                env[i + 2],
                ((*key).into(), ["home", "core", "token"][i].into())
            );
        }
    }
    #[test]
    fn only_a_full_script_name_and_plain_words_reach_cmd() {
        let root = Path::new(r"C:\ExampleUser\temp & test");
        let spawn = Spawn::install_cmd(root, &["-Silent".into(), "-SkipStartup".into()]).unwrap();
        assert!(spawn.command_line().ends_with(
            r#" /d /s /v:off /c ""C:\ExampleUser\temp & test\Install.cmd" -Silent -SkipStartup""#
        ));
        assert_ne!(spawn.flags() & 0x08000000, 0);
        assert!(Spawn::install_cmd(root, &["a&b".into()]).is_err());
        assert!(Spawn::install_cmd(Path::new("relative"), &[]).is_err());
    }
}
