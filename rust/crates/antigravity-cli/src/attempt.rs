//! One file per attempt. Never erase a claim or reuse a number. Only a complete
//! closing line on the same handle permits another attempt under run.guard.
use super::*;
use antigravity_io::files::{self, Sharing};
use std::fs::File;
use std::io::{Read, Write};

pub(super) struct Attempt(File);

#[derive(Clone, Copy)]
pub(super) enum Empty {
    Start,
    Init,
    Recheck,
    LastLook,
    Discarded,
    Pipe,
}

impl Empty {
    fn line(self) -> &'static str {
        match self {
            Self::Start => "not sent start\n",
            Self::Init => "not sent init\n",
            Self::Recheck => "not sent recheck\n",
            Self::LastLook => "not sent last-look\n",
            Self::Discarded => "not sent discarded\n",
            Self::Pipe => "not sent pipe\n",
        }
    }
}

enum State {
    Free(PathBuf, String),
    Occupied,
}

fn state(program: &Program, stop: &Occurrence, marker: &str) -> Option<State> {
    let event = stop.failed().as_str();
    let identity = format!(
        "{}\n{}\n{}\n{}\n{}",
        stop.conversation().scope().root.as_str(),
        stop.conversation().id(),
        stop.position().index.get(),
        stop.identity_at().seconds().to_bits(),
        marker
    );
    let mut number = 1u64;
    loop {
        let name = if number == 1 {
            format!("{event}.claim")
        } else {
            format!("{event}.{number}.claim")
        };
        let path = program.state.join(name);
        if !plain(&path) {
            return None;
        }
        let header = format!("{identity}\nattempt {number}\n");
        if !files::is_there(&path)? {
            return Some(State::Free(path, header));
        }
        let data = files::read(&path, 1024, Sharing::Everyone).ok()?;
        let saved = std::str::from_utf8(&data).ok()?;
        // A claim from before numbered attempts still supports positive proof.
        if saved == header || (number == 1 && saved == identity) {
            return Some(State::Occupied);
        }
        let end = saved.strip_prefix(&header)?;
        use Empty::*;
        if ![Start, Init, Recheck, LastLook, Discarded, Pipe]
            .into_iter()
            .any(|why| end == why.line())
        {
            return None;
        }
        number = number.checked_add(1)?;
    }
}

impl Attempt {
    pub fn begin(program: &Program, stop: &Occurrence, marker: &str) -> Option<Self> {
        let State::Free(path, header) = state(program, stop, marker)? else {
            return None;
        };
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(1)
            .open(path)
            .ok()?;
        file.write_all(header.as_bytes()).ok()?;
        file.sync_all().ok()?;
        Some(Self(file))
    }

    pub fn occupied(program: &Program, stop: &Occurrence, marker: &str) -> bool {
        matches!(state(program, stop, marker), Some(State::Occupied))
    }

    pub fn close(mut self, why: Empty) -> std::io::Result<()> {
        self.0.write_all(why.line().as_bytes())?;
        self.0.sync_all()
    }
}

/// Write a fresh per-run settings document and read it back under a shared-read handle.
pub(super) fn write_settings(path: &Path) -> Option<File> {
    let document = gate::settings_document().to_string();
    let mut file = File::create_new(path).ok()?;
    file.write_all(document.as_bytes()).ok()?;
    file.sync_all().ok()?;
    drop(file);
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .ok()?;
    let mut saved = String::new();
    std::io::Read::by_ref(&mut file)
        .take(1024)
        .read_to_string(&mut saved)
        .ok()?;
    (plain(path) && saved == document).then_some(file)
}
