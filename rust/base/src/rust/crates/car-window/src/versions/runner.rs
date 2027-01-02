//! What the picker asks of the installation around it. The UI owns a receiver, never a child process or a pipe: dropping
//! a listing abandons its answer.
use crate::bootstrap::{self, Hearing, Output, Request};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver},
};

/// The pick itself, for the setup window's worker.
pub(super) type Install = Box<dyn Fn(&dyn Hearing) -> Output + Send + Sync>;

pub(super) trait Runner {
    fn root(&self) -> PathBuf;
    fn listing(&self) -> Receiver<Output>;
    fn install(&self, request: Request) -> Install;
    fn accounts(&self) -> bool;
    fn open_dashboard(&self, page: Option<&str>) -> bool;
    fn has_dashboard(&self) -> bool;
}

type Listener = std::sync::Arc<std::sync::Mutex<Option<mpsc::Sender<Output>>>>;
fn listing(root: PathBuf, start: impl FnOnce(Listener)) -> Receiver<Output> {
    let (tx, rx) = mpsc::channel();
    // A closing picker drops its receiver. While the worker still owns the
    // sender, a new picker for the same installation can take its place.
    type Active = (
        PathBuf,
        std::sync::Weak<std::sync::Mutex<Option<mpsc::Sender<Output>>>>,
    );
    thread_local! {
        static ACTIVE: std::cell::RefCell<Option<Active>> = const {std::cell::RefCell::new(None)};
    }
    ACTIVE.with_borrow_mut(|active| {
        if let Some((home, pending)) = active
            && *home == root
            && let Some(listener) = pending.upgrade()
            && let Ok(mut slot) = listener.lock()
            && slot.is_some()
        {
            *slot = Some(tx);
            return;
        }
        let listener = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));
        *active = Some((root, std::sync::Arc::downgrade(&listener)));
        start(listener);
    });
    rx
}

pub(super) struct Installed(PathBuf);
impl Installed {
    pub fn here() -> Option<Self> {
        let root = bootstrap::home()?;
        bootstrap::script(&root).is_file().then_some(Self(root))
    }
}
impl Runner for Installed {
    fn root(&self) -> PathBuf {
        self.0.clone()
    }
    fn listing(&self) -> Receiver<Output> {
        let root = self.0.clone();
        listing(root.clone(), |listener| {
            let _ = bootstrap::worker("version listing", move || {
                let output = bootstrap::run(&root, &Request::listing(), None);
                if let Some(tx) = listener.lock().unwrap().take() {
                    let _ = tx.send(output);
                }
            });
        })
    }
    fn install(&self, request: Request) -> Install {
        let root = self.0.clone();
        // A pick shows no notes: the bootstrap never asks it anything.
        Box::new(move |window| bootstrap::run(&root, &request, Some((window, &|_| None))))
    }
    fn accounts(&self) -> bool {
        car_brand::names::IS_CODEX && car_installer::look::accounts(&self.0)
    }
    fn has_dashboard(&self) -> bool {
        self.0.join(car_brand::names::SETTINGS).is_file()
    }
    fn open_dashboard(&self, page: Option<&str>) -> bool {
        car_installer::dashboard::open(&self.0, page)
    }
}

#[test]
fn hunt_reopening_shares_the_active_listing_only() {
    let mut jobs = vec![];
    let ask = |jobs: &mut Vec<_>| listing("example".into(), |job| jobs.push(job));
    drop(ask(&mut jobs));
    drop(ask(&mut jobs));
    let current = ask(&mut jobs);
    assert_eq!(jobs.len(), 1);
    jobs[0]
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .send(Output::default())
        .unwrap();
    assert!(current.try_recv().is_ok());
    drop(ask(&mut jobs));
    assert_eq!(jobs.len(), 2);
}
