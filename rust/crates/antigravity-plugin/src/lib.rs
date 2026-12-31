//! The three programs Antigravity starts in the plugin folder.
#![deny(unsafe_code)]

mod agentapi;
mod conversation;
mod desktop;
mod enabled;
pub mod holders;
pub mod payload;
mod published;
pub mod reservation;
pub mod remove;
mod stop;
#[allow(unsafe_code)]
mod win;

use antigravity_io::{
    clock::SystemClock,
    home,
    relay::{
        Folders,
        child::Launcher,
        worker::{Asked, Ground, Relay, Standing},
    },
};
use app_antigravity::relay::worker::Evidence;
pub use conversation::Model;
pub use remove::{RemoveOutcome, SidecarData, remove_antigravity_plugin};
use std::{
    env,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
pub use stop::{read_stop, stop_hook};

const HOME: &str = "ANTIGRAVITY_AUTO_RESUME_HOME";
const RELAY_HOME: &str = "ANTIGRAVITY_AUTO_RESUME_RELAY_HOME";
const EDITION: &str = "ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION";

fn folder(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn local(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    path.is_absolute()
        && matches!(path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
}

fn product(path: &Path) -> Option<PathBuf> {
    if !local(path) {
        return None;
    }
    home::resolved(path).ok().filter(|real| local(real))
}

/// The core owns reservations. The write lock must surround the one call
/// to go (including spawn) and be released before returning to the worker.
pub trait Store: Sync {
    fn under_lock(&self, asked: &Asked, go: &mut dyn FnMut(Evidence<'_>)) -> bool;

    /// Read the reservation again under that same lock, including absence
    /// of a model. Return None on any unknown policy, account or paid use.
    fn model(&self, asked: &Asked) -> Option<Model<'_>>;
}

struct Site<'a> {
    tree: Option<desktop::Tree>,
    data: Option<PathBuf>,
    supplied: Option<bool>,
    store: &'a dyn Store,
}

impl Ground for Site<'_> {
    fn launcher(&self) -> Option<Launcher> {
        // A wrapper added later cannot grant this run a launcher. A
        // wrapper removed after startup cannot authorize a new request.
        if !self.supplied? {
            return None;
        }
        let tree = self.tree.as_ref()?;
        agentapi::launcher(tree)
    }
    fn standing(&self, asked: &Asked) -> Standing {
        self.data
            .as_deref()
            .and_then(|path| conversation::standing(path, asked))
            .unwrap_or_default()
    }
    fn app_alive(&self) -> Option<bool> {
        self.tree.as_ref()?.alive()
    }
    fn plugin_enabled(&self) -> Option<bool> {
        enabled::check(self.data.as_deref()?)
    }
    fn model_permitted(&self, asked: &Asked) -> Option<bool> {
        let permitted =
            conversation::permitted(self.data.as_deref()?, asked, self.store.model(asked)?)?;
        // A slow read must not outlive the two original processes.
        Some(permitted && self.app_alive()?)
    }
    fn under_lock(&self, asked: &Asked, go: &mut dyn FnMut(Evidence<'_>)) -> bool {
        self.store.under_lock(asked, go)
    }
}

/// The source argument of the Python sidecar remains valid and is never loaded.
pub fn sidecar(store: &dyn Store) -> u8 {
    win::listen();
    serve(Some(store), &STOP_SIGNAL)
}

pub fn native_sidecar() -> u8 {
    win::listen();
    serve(None, &STOP_SIGNAL)
}

static STOP_SIGNAL: AtomicBool = AtomicBool::new(false);

fn serve(store: Option<&dyn Store>, stop: &AtomicBool) -> u8 {
    let Some(root) = folder(HOME)
        .or_else(|| folder(RELAY_HOME))
        .and_then(|p| product(&p))
    else {
        return 1;
    };
    let Ok(folders) = Folders::open(&root.join("relay")) else {
        return 1;
    };
    let tree = desktop::Tree::bind();
    let data = desktop::data();
    let native = reservation::Native::new(
        &root,
        data.as_deref(),
        env::var(EDITION).as_deref() == Ok("standard"),
        &SystemClock,
    );
    let site = Site {
        supplied: tree.as_ref().and_then(|_| agentapi::wrapper()),
        tree,
        data,
        store: store.unwrap_or(&native),
    };
    Relay::new(&folders, &site, &SystemClock, payload::version(), stop).serve();
    0
}
