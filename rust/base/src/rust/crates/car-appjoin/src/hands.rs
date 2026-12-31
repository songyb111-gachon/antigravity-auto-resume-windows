//! The one thing done to an app, and what came back of it.
//!
//! A hand is told what to do once. It answers whether nothing happened at all, whether that is not clear, or that it was
//! done and how to read the reply. The first is said only of what certainly did not happen: a write that failed half way
//! is not clear.

use crate::fill::Filled;
use car_machine::app::traits::{Claim, Undo, Variable};
use car_platform::spawn::{Child, Spawn, Stream, SystemStarter};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The most of a reply that is read. A longer one is no reply: its receipt could not be told from what was cut off.
const MAX_REPLY: u64 = 1024 * 1024;
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// What the other side answered. `exit` is a program's, where it was one.
pub struct Reply {
    pub bytes: Vec<u8>,
    pub exit: Option<i32>,
}

/// Something done whose answer is still to come. It is read with no lock held.
pub trait Answering {
    /// `None`: nothing in time, or nothing whole.
    fn reply(self: Box<Self>, wait: Duration) -> Option<Reply>;
}

pub enum Did {
    /// Certainly nothing left us.
    Untouched(&'static str),
    /// It may have left us.
    Unclear(&'static str),
    Done(Box<dyn Answering>),
}

pub trait Hands {
    /// Do it, once. Called inside the store's write lock: start it and return.
    fn act(&self, what: &Filled) -> Did;
    /// Carry a withdrawal out, within `wait`. Whether it worked is looked up in the app afterwards, never taken from here.
    fn undo(&self, undo: &Undo, wait: Duration);
}

/// The two acts that need nothing of a product: a program started without a window, and a file published for a relay below
/// one folder. A request to a helper, a pipe or a hook is framed by the product's own protocol, so its hands do that and
/// may hand the other two on to these.
pub struct SystemHands {
    /// Where a relay's files are. Without one nothing is published.
    pub folder: Option<PathBuf>,
}

impl Hands for SystemHands {
    fn act(&self, what: &Filled) -> Did {
        match what {
            Filled::Start {
                program,
                arguments,
                environment,
                folder,
                home,
            } => start(program, arguments, environment.iter().chain(home), folder),
            Filled::Publish {
                file,
                answer_at,
                claim,
                body,
            } => match &self.folder {
                Some(root) => publish(root, file, answer_at, claim, body),
                None => Did::Untouched("no_relay_folder"),
            },
            Filled::Write { .. } | Filled::Reply(_) => Did::Untouched("no_hand_for_it"),
        }
    }

    fn undo(&self, undo: &Undo, _wait: Duration) {
        if let (Undo::Claim { claim, then_remove }, Some(root)) = (undo, &self.folder)
            && let (Some(make), Some(request)) =
                (below(root, &claim.make), below(root, then_remove))
        {
            take_back(&make, &claim.body, &request);
        }
    }
}

fn start<'a>(
    program: &str,
    arguments: &[String],
    variables: impl Iterator<Item = &'a Variable>,
    folder: &str,
) -> Did {
    let mut environment: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    for variable in variables {
        environment.retain(|(name, _)| !name.eq_ignore_ascii_case(&variable.name));
        environment.push((variable.name.clone().into(), variable.value.clone().into()));
    }
    let line = std::iter::once(program).chain(arguments.iter().map(String::as_str));
    let spawn = Spawn::new(line)
        .with_env(environment)
        .with_cwd(folder)
        .with_streams(Stream::Null, Stream::Piped, Stream::Null);
    match SystemStarter.start_listed(&spawn) {
        // Windows made no process.
        Err(_) => Did::Untouched("program_not_started"),
        Ok(child) => Did::Done(Box::new(Running(child))),
    }
}

struct Running(Child);

impl Answering for Running {
    fn reply(mut self: Box<Self>, wait: Duration) -> Option<Reply> {
        let began = Instant::now();
        let output = self.0.stdout.take()?;
        let (tell, told) = mpsc::channel();
        // Read apart: a program that fills the pipe would otherwise never end. It ends with the program, or with the limit.
        let reader = std::thread::Builder::new().spawn(move || {
            let mut bytes = Vec::new();
            let read = output
                .take(MAX_REPLY.saturating_add(1))
                .read_to_end(&mut bytes);
            let _ = tell.send(read.is_ok().then_some(bytes));
        });
        let ended = match reader {
            Ok(_) => self.0.wait_timeout(wait).ok().flatten(),
            Err(_) => None,
        };
        let Some(ended) = ended else {
            // Only this child of ours. What it already did stays unknown.
            let _ = self.0.kill();
            return None;
        };
        // A program of its own that it left behind can hold the pipe open.
        let left = wait.saturating_sub(began.elapsed()).max(LOOK_EVERY);
        let bytes = told.recv_timeout(left).ok().flatten()?;
        let whole = u64::try_from(bytes.len()).is_ok_and(|length| length <= MAX_REPLY);
        whole.then(|| Reply {
            bytes,
            exit: ended.code(),
        })
    }
}

/// A place below `root`, spelled as a relative path without a step up, a drive or a stream of a file.
fn below(root: &Path, place: &str) -> Option<PathBuf> {
    let plain = |part| matches!(part, Component::Normal(_));
    let inside =
        !place.is_empty() && !place.contains(':') && Path::new(place).components().all(plain);
    inside.then(|| root.join(place))
}

/// Whether nothing is there. A place that cannot be read is not empty.
fn empty(place: &Path) -> bool {
    matches!(std::fs::symlink_metadata(place), Err(why) if why.kind() == ErrorKind::NotFound)
}

fn publish(root: &Path, file: &str, answer_at: &str, claim: &Claim, body: &[u8]) -> Did {
    let places = (
        below(root, file),
        below(root, answer_at),
        below(root, &claim.make),
    );
    let (Some(file), Some(answer), Some(make)) = places else {
        return Did::Untouched("place_outside_the_folder");
    };
    if ![&file, &answer, &make]
        .into_iter()
        .all(|place| empty(place))
    {
        return Did::Untouched("place_not_empty");
    }
    let mut draft = file.clone().into_os_string();
    draft.push(format!(".{}.draft", std::process::id()));
    let draft = PathBuf::from(draft);
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&draft)
        .and_then(|mut out| out.write_all(body).and_then(|()| out.sync_all()));
    if written.is_err() {
        let _ = std::fs::remove_file(&draft);
        return Did::Untouched("request_not_written");
    }
    // A second name for the whole file: it appears at once, and never in the place of another.
    let linked = std::fs::hard_link(&draft, &file);
    let _ = std::fs::remove_file(&draft);
    match linked {
        Ok(()) => Did::Done(Box::new(Published {
            file,
            answer,
            make,
            claim: claim.body.clone(),
        })),
        Err(why) if why.kind() == ErrorKind::AlreadyExists || empty(&file) => {
            Did::Untouched("request_not_published")
        }
        Err(_) => Did::Unclear("request_perhaps_published"),
    }
}

struct Published {
    file: PathBuf,
    answer: PathBuf,
    make: PathBuf,
    claim: Vec<u8>,
}

fn answer_in(place: &Path) -> Option<Reply> {
    let mut bytes = Vec::new();
    let file = File::open(place).ok()?;
    file.take(MAX_REPLY.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    let whole = u64::try_from(bytes.len()).is_ok_and(|length| length <= MAX_REPLY);
    whole.then_some(Reply { bytes, exit: None })
}

impl Answering for Published {
    fn reply(self: Box<Self>, wait: Duration) -> Option<Reply> {
        let began = Instant::now();
        loop {
            if let Some(reply) = answer_in(&self.answer) {
                return Some(reply);
            }
            let left = wait.saturating_sub(began.elapsed());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(LOOK_EVERY));
        }
        // Nobody waits any more, so nobody may take it up later. Whoever made the claim first decides.
        take_back(&self.make, &self.claim, &self.file);
        answer_in(&self.answer)
    }
}

/// Claim a request and, only where the claim is ours, take the request away.
fn take_back(make: &Path, body: &[u8], request: &Path) {
    let claimed = OpenOptions::new().write(true).create_new(true).open(make);
    if claimed.is_ok_and(|mut claim| claim.write_all(body).is_ok()) {
        let _ = std::fs::remove_file(request);
    }
}
