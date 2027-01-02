//! StartBootstrap: every run of the installed scripts/bootstrap.ps1 comes through here - the update check and the list of
//! versions, whose whole answer is read at the end, and an update and a pick, whose lines the setup window hears as they
//! come. Nothing here is on the UI thread, and a run that takes too long is left to end by itself, never ended.
use crate::data::Data;
use car_installer::{
    lines,
    progress::{self, counted},
    start::{self, HOME, LINE, OWNER, PAGE, Start},
};
use car_platform::{
    pwsh,
    spawn::{Child, Spawn, SpawnError, Stream, SystemStarter},
};
use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Sender},
    },
    time::{Duration, Instant},
};

/// This program's folder, which is the installation's.
pub(crate) fn home() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_owned())
}
pub(crate) fn script(root: &Path) -> PathBuf {
    root.join(r"app\scripts\bootstrap.ps1")
}
/// PageArgument: the page the new version's Dashboard opens on, or nothing for the one it opens on anyway.
pub(crate) fn page(d: &Data) -> Option<String> {
    (d.page != "overview"
        && (crate::reopen::page(&d.page) || d.extra_pages.contains(&d.page.as_str())))
    .then(|| d.page.clone())
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum End {
    Done(i32),
    /// Still at work, and not waited for any more.
    Running,
    /// Windows PowerShell or the script is not there.
    Incomplete,
    /// It could not be started: `Output::errors` says why.
    #[default]
    Failed,
}
#[derive(Default, Debug)]
pub(crate) struct Output {
    pub end: End,
    pub printed: String,
    pub errors: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Request {
    pub flags: Vec<String>,
    pub expected: Option<String>,
    pub page: Option<String>,
}
impl Request {
    fn read(flag: &str) -> Self {
        Self {
            flags: vec![flag.into()],
            expected: None,
            page: None,
        }
    }
    pub fn check() -> Self {
        Self::read("-CheckOnly")
    }
    pub fn listing() -> Self {
        Self::read("-Versions")
    }
    /// The release the check found, or the pre-release a person said yes to by its version.
    pub fn update(version: &str, prerelease: bool, page: Option<String>) -> Self {
        let mut flags: Vec<String> = if prerelease {
            vec!["-Version".into(), version.into()]
        } else {
            vec!["-Update".into()]
        };
        flags.push("-AskFirst".into());
        Self {
            flags,
            page,
            expected: Some(version.into()),
        }
    }
    fn picks(&self) -> bool {
        self.flags.first().is_some_and(|f| f == "-Pick")
    }
    /// Whether the bootstrap shows what is new and waits for an answer before it installs.
    fn asks(&self) -> bool {
        self.flags.iter().any(|f| f == "-AskFirst")
    }
    fn limit(&self) -> Duration {
        Duration::from_secs(match self.flags.first().map(String::as_str) {
            Some("-CheckOnly") => 120,
            Some("-Repair") => 300,
            Some("-Versions") => 430,
            _ => 1200,
        })
    }
    /// A pick starts a setup program only where it named the edition that program is held to (`Start`).
    fn names_edition(&self) -> bool {
        !self.picks() || self.flags.windows(2).any(|w| w[0] == "-Edition")
    }
}

/// The setup window, as a run on its worker sees it.
pub(crate) trait Hearing {
    fn line(&self, line: &str);
    /// What is new, and whether to go on.
    fn ask(&self, notes: Option<String>) -> bool;
}
impl Hearing for car_installer::live::Updates {
    fn line(&self, line: &str) {
        self.line(line)
    }
    fn ask(&self, notes: Option<String>) -> bool {
        self.ask(notes)
    }
}
/// Reads what is new out of the verified download's docs folder.
pub(crate) type Notes<'a> = &'a dyn Fn(&Path) -> Option<String>;

fn plan(shell: &Path, root: &Path, request: &Request, token: Option<&str>) -> Option<Spawn> {
    let flags: Vec<_> = request.flags.iter().map(String::as_str).collect();
    let argv = pwsh::argv(
        shell.to_str()?,
        pwsh::Switches {
            non_interactive: true,
            no_logo: false,
        },
        pwsh::Run::File(script(root).to_str()?, &flags),
    );
    let ours = [HOME, OWNER, PAGE, progress::VARIABLE, start::VARIABLE];
    // The script owns Install while it waits for setup. Even an inherited request
    // for the core to acquire the same mutex would make that setup fail.
    let repair = request.flags.first().is_some_and(|f| f == "-Repair");
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(key, _)| !ours.iter().any(|name| key.eq_ignore_ascii_case(name)))
        .filter(|(key, _)| !repair || !key.eq_ignore_ascii_case(car_brand::names::ENV_SETUP_REPAIR))
        .collect();
    env.push((HOME.into(), root.into()));
    env.push((OWNER.into(), std::process::id().to_string().into()));
    if let Some(page) = &request.page {
        env.push((PAGE.into(), page.into()));
    }
    // Only where the setup window reads the lines: counts for its bar, and this window starting the setup program.
    if let Some(token) = token {
        env.push((start::VARIABLE.into(), token.into()));
        env.push((progress::VARIABLE.into(), "1".into()));
    }
    let input = if token.is_some() {
        Stream::Piped
    } else {
        Stream::Null
    };
    Some(
        Spawn::new(argv)
            .with_program_quoted()
            .with_env(env)
            .with_streams(input, Stream::Piped, Stream::Piped),
    )
}

pub(crate) fn repair_plan(root: &Path) -> Option<(Spawn, Duration)> {
    let shell = pwsh::executable().filter(|_| script(root).is_file())?;
    let request = Request::read("-Repair");
    Some((plan(&shell, root, &request, None)?, request.limit()))
}

pub(crate) fn run(root: &Path, request: &Request, window: Option<(&dyn Hearing, Notes)>) -> Output {
    let failed = |errors: String| Output {
        errors,
        ..Output::default()
    };
    let incomplete = || Output {
        end: End::Incomplete,
        ..Output::default()
    };
    let Some(shell) = pwsh::executable().filter(|_| script(root).is_file()) else {
        return incomplete();
    };
    let talk = match window
        .map(|(window, notes)| Talk::new(root, request, window, notes))
        .transpose()
    {
        Ok(talk) => talk,
        Err(error) => return failed(format!("{error:?}")),
    };
    let token = talk.as_ref().map(|t| t.start.token().to_owned());
    let Some(plan) = plan(&shell, root, request, token.as_deref()) else {
        return incomplete();
    };
    match launch(&plan).and_then(|child| follow(child, request.limit(), talk)) {
        Ok(output) => output,
        Err(error) => failed(lines::windows(&error)),
    }
}
pub(crate) fn launch(plan: &Spawn) -> io::Result<Child> {
    SystemStarter.launch(plan).map_err(|error| match error {
        SpawnError::Os(error) => error,
        other => io::Error::other(other),
    })
}

pub(crate) fn worker(name: &str, body: impl FnOnce() + Send + 'static) -> io::Result<()> {
    car_machine::stack::try_spawn_deep(name, move || {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
    })
    .map(|_| ())
}
fn reader(stdout: impl Read + Send + 'static, tx: Sender<Option<String>>) -> io::Result<()> {
    worker("bootstrap output", move || {
        let mut read = BufReader::new(stdout);
        let mut bytes = vec![];
        while let Ok(1..) = read.read_until(b'\n', &mut bytes) {
            let text = String::from_utf8_lossy(&bytes);
            if tx
                .send(Some(text.trim_end_matches(['\r', '\n']).to_owned()))
                .is_err()
            {
                // Not waited for any more: its output still has to go somewhere.
                let _ = io::copy(&mut read, &mut io::sink());
                return;
            }
            bytes.clear();
        }
        let _ = tx.send(None);
    })
}
const DRAIN: Duration = Duration::from_secs(5);
/// Hears `child` to its end, or until `limit` - which the time its question waits for an answer is no part of.
pub(crate) fn follow(
    mut child: Child,
    limit: Duration,
    mut talk: Option<Talk<'_>>,
) -> io::Result<Output> {
    let (tx, heard) = mpsc::channel();
    let (told, errors) = mpsc::channel();
    let mut stderr = child.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
    worker("bootstrap errors", move || {
        let mut bytes = vec![];
        let _ = stderr.read_to_end(&mut bytes);
        let _ = told.send(String::from_utf8_lossy(&bytes).into_owned());
    })?;
    reader(child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?, tx)?;
    if let Some(talk) = &talk
        && let Some(input) = child.stdin.take()
    {
        talk.input.open(input);
    }
    let mut printed = String::new();
    let mut until = Instant::now() + limit;
    let mut code = None;
    let mut eof = false;
    while code.is_none() || !eof {
        if code.is_none()
            && let Some(status) = child.try_wait()?
        {
            code = Some(status.code().unwrap_or(1));
            until = Instant::now() + DRAIN;
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            if code.is_some() {
                printed.clear();
                break;
            }
            if let Some(talk) = &talk {
                talk.stop()
            }
            return Ok(Output {
                end: End::Running,
                ..Output::default()
            });
        }
        match heard.recv_timeout(left.min(Duration::from_millis(100))) {
            Ok(Some(line)) => match &mut talk {
                Some(talk) => until += talk.hear(&line, &mut printed),
                None => keep(&mut printed, &line),
            },
            Ok(None) => eof = true,
            Err(_) => {}
        }
    }
    let errors = errors.recv_timeout(DRAIN).unwrap_or_default();
    if let Some(talk) = &talk
        && !errors.is_empty()
    {
        for line in errors.replace('\r', "").split('\n') {
            talk.window.line(line)
        }
    }
    Ok(Output {
        end: End::Done(code.unwrap_or(1)),
        printed,
        errors,
    })
}
fn keep(printed: &mut String, line: &str) {
    printed.push_str(line);
    printed.push('\n');
}

/// The bootstrap's input, which its question's answer and what became of the setup program both go into: the last from
/// the thread that waits for that program, after everything else here may be over.
#[derive(Clone, Default)]
struct Input(Arc<Mutex<Option<Box<dyn Write + Send>>>>);
impl Input {
    fn open(&self, pipe: impl Write + Send + 'static) {
        if let Ok(mut input) = self.0.lock() {
            *input = Some(Box::new(pipe))
        }
    }
    fn say(&self, words: &str) {
        if let Ok(mut input) = self.0.lock()
            && let Some(pipe) = input.as_mut()
        {
            let _ = write!(pipe, "{words}\r\n").and_then(|()| pipe.flush());
        }
    }
    fn close(&self) {
        if let Ok(mut input) = self.0.lock() {
            *input = None
        }
    }
}

/// One run the setup window hears.
pub(crate) struct Talk<'a> {
    request: &'a Request,
    start: Start,
    #[cfg(test)]
    stand_in: Option<Vec<u8>>,
    window: &'a dyn Hearing,
    notes: Notes<'a>,
    input: Input,
    docs: Option<String>,
    agreed: bool,
}
impl<'a> Talk<'a> {
    fn new(
        root: &Path,
        request: &'a Request,
        window: &'a dyn Hearing,
        notes: Notes<'a>,
    ) -> Result<Self, car_platform::random::RandomError> {
        Ok(Self {
            #[cfg(test)]
            stand_in: None,
            start: Start::new(root, request.flags.clone(), request.page.clone())?,
            agreed: !request.asks(),
            request,
            window,
            notes,
            input: Input::default(),
            docs: None,
        })
    }
    /// It will not be asked any more: whatever the bootstrap still means to ask, it hears now that nobody answers.
    fn stop(&self) {
        self.start.stop(|no| self.input.say(no));
        self.input.close();
    }
    /// Takes one line in, and answers how long its question waited for the person.
    fn hear(&mut self, line: &str, printed: &mut String) -> Duration {
        // A count is the bar's alone: heard, never kept.
        if counted(line).is_none() {
            keep(printed, line)
        }
        self.window.line(line);
        if let Some(said) = line.strip_prefix(LINE) {
            // `no` has the bootstrap start the program itself. A pick that asks for something else than was agreed on
            // here starts nowhere: `refused` is the end of it.
            let (input, refuses) = (self.input.clone(), self.request.picks());
            self.start.start(
                said,
                self.agreed && self.request.names_edition(),
                |plan| {
                    #[cfg(test)]
                    if let Some(stub) = &self.stand_in {
                        return scratch::launch_stub(plan, stub);
                    }
                    SystemStarter.launch(plan)
                },
                move |answer| {
                    input.say(if refuses && answer == "no" {
                        "refused"
                    } else {
                        answer
                    })
                },
                |why| {
                    keep(printed, why);
                    self.window.line(why)
                },
            );
        } else if let Some(docs) = line.strip_prefix("notes: ") {
            self.docs = Some(docs.trim().into())
        } else if self.request.asks() && line.starts_with("ask: ") {
            let asked = Instant::now();
            if self
                .request
                .expected
                .as_deref()
                .is_none_or(|version| line.strip_prefix("ask: install v") != Some(version))
            {
                self.agreed = false;
                self.input.say("later");
                return asked.elapsed();
            }
            let notes = self
                .docs
                .as_deref()
                .and_then(|docs| (self.notes)(Path::new(docs)));
            self.agreed = self.window.ask(notes);
            self.input
                .say(if self.agreed { "install" } else { "later" });
            return asked.elapsed();
        }
        Duration::ZERO
    }
}

#[cfg(test)]
mod gaps;
#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod answer_time;

#[cfg(test)]
mod scratch;
