//! The pictures of the message being written (AdvancedEditor.cs, "pictures"): chosen, pasted or dropped, each looked at before
//! it is taken, and shown small. A small one is made on a thread of its own, one after another: whatever a file holds, the
//! dialog goes on. What a paste wrote is deleted with the editor; the core has made its own copies by then.
use crate::model::*;
use car_machine::json::Map;
use car_platform::ui::{
    clipboard::Pictures,
    painter::Stamp,
    thumb::{Kind, thumbnail},
};
use car_window::display::text;
use std::{
    cell::Cell,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, SystemTime},
};

/// How the file prompt names them, and what it lists.
pub const PATTERNS: &str = "*.png;*.jpg;*.jpeg;*.gif;*.webp";
const PASTED: &str = car_brand::names::PASTE_PREFIX;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone)]
enum Small {
    Unasked,
    Asked,
    /// None where Windows cannot draw it.
    Made(Option<Rc<Stamp>>),
}
#[derive(Clone)]
pub struct Image {
    /// As the request names it: a new one by its file, one the message had by its copy's id.
    pub said: Map,
    file: Option<PathBuf>,
    pub number: u64,
    small: Small,
    // The preview and the save read this same private copy, even if the original is replaced.
    _copy: Option<Rc<Selection>>,
}
struct Selection(PathBuf);
impl Drop for Selection {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Image {
    pub fn selected(path: &Path, most: u64) -> Option<Self> {
        use std::io::Write;
        // Do not turn a link refused by the bridge into an ordinary file.
        if car_platform::links::is_name_surrogate(path) || !path.is_absolute() {
            return None;
        }
        let mut bytes = Vec::new();
        File::open(path)
            .ok()?
            .take(most.saturating_add(1))
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > most {
            return None;
        }
        Kind::of(&bytes)?;
        let token = car_platform::random::token_hex(16).ok()?;
        let file = std::env::temp_dir().join(format!("{PASTED}{token}.png"));
        let mut out = File::options()
            .write(true)
            .create_new(true)
            .open(&file)
            .ok()?;
        let copy = Rc::new(Selection(file));
        out.write_all(&bytes).ok()?;
        drop(out);
        let mut image = Self::new_file(&copy.0)?;
        image._copy = Some(copy);
        Some(image)
    }
    fn new(said: Map, file: Option<PathBuf>) -> Self {
        thread_local! { static NEXT: Cell<u64> = const { Cell::new(0) }; }
        NEXT.set(NEXT.get() + 1);
        Self {
            said,
            file,
            number: NEXT.get(),
            small: Small::Unasked,
            _copy: None,
        }
    }
    /// One a waiting message has already.
    pub fn kept(row: &Map) -> Option<Self> {
        Some(Self::new(
            fields([("id", text(row, "id")?.into())]),
            text(row, "path").map(PathBuf::from),
        ))
    }
    pub fn new_file(path: &Path) -> Option<Self> {
        Some(Self::new(
            fields([("path", path.to_str()?.into())]),
            Some(path.into()),
        ))
    }
    pub fn small(&self) -> Option<&Rc<Stamp>> {
        match &self.small {
            Small::Made(small) => small.as_ref(),
            _ => None,
        }
    }
}

fn kind(path: &Path) -> Option<Kind> {
    let mut head = Vec::new();
    File::open(path)
        .ok()?
        .take(12)
        .read_to_end(&mut head)
        .ok()?;
    Kind::of(&head)
}
/// Why the file is no picture that is taken, by the catalog's word for it.
pub fn problem(path: &Path, most: u64) -> Option<&'static str> {
    match path.metadata() {
        Ok(about) if about.is_file() && about.len() > most => Some("refused.image_too_large"),
        Ok(about) if about.is_file() && kind(path).is_some() => None,
        _ => Some("refused.image_refused"),
    }
}

struct Job {
    number: u64,
    file: PathBuf,
    most: u64,
    side: u32,
}
type Done = (u64, Option<Stamp>);
struct Bench {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}
/// It ends with the editor: at once where it waits, else after the picture it is at.
fn bench() -> Bench {
    let (jobs, asked) = channel::<Job>();
    let (answer, done) = channel();
    let _ = car_machine::stack::try_spawn_deep("message pictures", move || {
        car_machine::caught::catch(|| {
            for job in asked {
                let small = car_machine::caught::catch(|| thumbnail(&job.file, job.most, job.side));
                if answer.send((job.number, small.ok().flatten())).is_err() {
                    break;
                }
            }
        })
        .is_ok()
    });
    Bench { jobs, done }
}

pub struct Shelf {
    folder: PathBuf,
    pasted: Vec<PathBuf>,
    bench: Option<Bench>,
    pub clip: Box<dyn Pictures>,
}
impl Default for Shelf {
    fn default() -> Self {
        Self::at(std::env::temp_dir())
    }
}
impl Shelf {
    pub fn at(folder: PathBuf) -> Self {
        Self {
            folder,
            pasted: vec![],
            bench: None,
            clip: Box::new(car_platform::ui::clipboard::System(0)),
        }
    }
    /// What a window that was killed with its editor open left behind: only what a paste wrote, and only a day old or more,
    /// for a younger one may be another window's. What cannot be removed is tried again the next time.
    pub fn sweep(&self) {
        let Some(before) = SystemTime::now().checked_sub(DAY) else {
            return;
        };
        for entry in std::fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry.file_name().to_string_lossy().starts_with(PASTED)
                && entry
                    .metadata()
                    .and_then(|about| about.modified())
                    .is_ok_and(|at| at < before)
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    /// What Ctrl+V brings: the files copied in Explorer where the first is a picture, or the picture on the clipboard,
    /// written to a file. None where it holds neither, and the words are pasted as ever.
    pub fn paste(&mut self) -> Option<Vec<PathBuf>> {
        if let Some(files) = self.clip.files() {
            return files.first().and_then(|f| kind(f)).map(|_| files);
        }
        let name = car_platform::random::token_hex(16).ok()?;
        let file = self.folder.join(format!("{PASTED}{name}.png"));
        if !self.clip.save(&file) {
            return None;
        }
        self.pasted.push(file.clone());
        Some(vec![file])
    }
    /// Asks for the small pictures there are none of yet, `side` pixels square, and takes those that are ready.
    pub fn turn(&mut self, images: &mut [Image], most: u64, side: u32) {
        for image in images.iter_mut() {
            if !matches!(image.small, Small::Unasked) {
                continue;
            }
            let Some(file) = image.file.clone() else {
                image.small = Small::Made(None);
                continue;
            };
            let job = Job {
                number: image.number,
                file,
                most,
                side,
            };
            image.small = match self.bench.get_or_insert_with(bench).jobs.send(job) {
                Ok(()) => Small::Asked,
                Err(_) => Small::Made(None),
            };
        }
        let Some(bench) = &self.bench else { return };
        while let Ok((number, small)) = bench.done.try_recv() {
            if let Some(image) = images.iter_mut().find(|i| i.number == number) {
                image.small = Small::Made(small.map(Rc::new));
            }
        }
    }
}
impl Drop for Shelf {
    fn drop(&mut self) {
        for file in &self.pasted {
            let _ = std::fs::remove_file(file);
        }
    }
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
pub mod tests;
